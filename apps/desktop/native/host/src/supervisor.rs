use std::time::{Duration, Instant};

const RESTART_DELAYS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

#[derive(Default)]
pub(crate) struct RestartBudget {
    attempts: usize,
    due: Option<Instant>,
    stopped: bool,
}

impl RestartBudget {
    pub(crate) fn observe_exit(&mut self, now: Instant) {
        if !self.stopped && self.due.is_none() {
            self.due = RESTART_DELAYS.get(self.attempts).map(|delay| now + *delay);
        }
    }

    pub(crate) fn take(&mut self, now: Instant) -> bool {
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        self.due = None;
        self.attempts += 1;
        true
    }

    pub(crate) fn stop(&mut self) {
        self.stopped = true;
        self.due = None;
    }
}


#[cfg(windows)]
pub(crate) mod windows {
    use super::RestartBudget;
    use std::{
        fs::{self, OpenOptions},
        io,
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    use yokai_ipc::{Endpoint, Enrollment, Remote, Reply, Request, VERSION, read_control};
    use yokai_platform::{
        InstanceLock,
        local_ipc::{ImagePin, IoError, Peer, ProcessIdentity, publish_new_file},
    };

    use crate::{connection::RuntimeInput, first_run, intent, lifecycle::Launch};

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    const RECOVERED_ENDPOINT: &str = "supervisor-recovered-epoch-2.json";

    pub(crate) fn run_independent() -> Result<()> {
        use windows::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath},
        };

        // Resolve the enrolled Windows user's path without accepting a directory from the caller.
        let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None) }?;
        let folder = unsafe { raw.to_string() };
        unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        let app_data = PathBuf::from(folder?).join("com.useyokai.desktop");
        intent::ordinary(&app_data.join("enrollment.json"), false)?;
        let input = Launch::from_app_data(&app_data)?.runtime.ok_or("Desktop enrollment is absent.")?;

        let mut supervisor = Supervisor::new(&app_data);
        let (_owner, initial) = supervisor.claim_independent(&input)?;
        supervisor.run_owned(&input, initial)
    }

    fn owner_busy(error: &io::Error) -> bool {
        use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
        error.kind() == io::ErrorKind::WouldBlock
            || error.raw_os_error().is_some_and(|code| {
                code == ERROR_SHARING_VIOLATION.0 as i32 || code == ERROR_LOCK_VIOLATION.0 as i32
            })
    }

    #[cfg(test)]
    mod lease_tests {
        use super::owner_busy;
        use std::io;
        use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

        #[test]
        fn only_lock_contention_counts_as_an_existing_owner() {
            for error in [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION] {
                assert!(owner_busy(&io::Error::from_raw_os_error(error.0 as i32)));
            }
            assert!(owner_busy(&io::Error::from(io::ErrorKind::WouldBlock)));
            assert!(!owner_busy(&io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32)));
            assert!(!owner_busy(&io::Error::from(io::ErrorKind::NotFound)));
        }
    }

    #[cfg(test)]
    mod adoption_tests {
        use super::*;
        use yokai_ipc::Epoch;

        #[test]
        fn recovered_epoch_uses_the_already_spent_restart() {
            let test_root = PathBuf::from(std::env::var_os("YOKAI_HOST_TEST_ROOT").unwrap())
                .join(yokai_ipc::nonce().unwrap());
            let supervisor = Supervisor::new(&test_root);
            let input = RuntimeInput {
                control: supervisor.attempt.join("control"),
                enrollment: Enrollment {
                    peer_image: test_root.join("yokai-runtime.exe"),
                    peer_sha256: "a".repeat(64),
                    instance: "14dd6a35-4d73-f5fa-ff21-723800356c11".into(),
                },
            };
            fs::create_dir_all(&input.control).unwrap();
            let endpoint = Endpoint {
                epoch: Epoch {
                    version: VERSION,
                    instance: input.enrollment.instance.clone(),
                    runtime_epoch: 2,
                    nonce: "c".repeat(32),
                },
                pid: 17,
                creation_time: 123,
                build: "synthetic".into(),
            };

            let record = supervisor.attempt.join(RECOVERED_ENDPOINT);
            assert_eq!(supervisor.adoption_restart_count(&input, &endpoint, true).unwrap(), None);
            fs::write(&record, yokai_ipc::encode(&endpoint, yokai_ipc::CONTROL_MAX).unwrap()).unwrap();
            assert_eq!(supervisor.adoption_restart_count(&input, &endpoint, true).unwrap(), Some(1));
            assert_eq!(supervisor.adoption_restart_count(&input, &endpoint, false).unwrap(), None);

            let mut different = endpoint.clone();
            different.epoch.nonce = "d".repeat(32);
            assert!(supervisor.adoption_restart_count(&input, &different, true).is_err());
            different = endpoint.clone();
            different.creation_time += 1;
            assert!(supervisor.adoption_restart_count(&input, &different, true).is_err());
        }
    }

    #[cfg(test)]
    mod recovery_tests {
        use super::*;
        use yokai_ipc::Epoch;

        fn fixture() -> (Supervisor, RuntimeInput, Endpoint) {
            let root = PathBuf::from(std::env::var_os("YOKAI_HOST_TEST_ROOT").unwrap())
                .join(yokai_ipc::nonce().unwrap());
            let supervisor = Supervisor::new(&root);
            let control = supervisor.attempt.join("control");
            fs::create_dir_all(&control).unwrap();
            let endpoint = Endpoint {
                epoch: Epoch {
                    version: VERSION,
                    instance: "14dd6a35-4d73-f5fa-ff21-723800356c11".into(),
                    runtime_epoch: 2,
                    nonce: "c".repeat(32),
                },
                pid: 17, creation_time: 123, build: "synthetic".into(),
            };
            let input = RuntimeInput {
                control,
                enrollment: Enrollment {
                    peer_image: root.join("yokai-runtime.exe"),
                    peer_sha256: "a".repeat(64),
                    instance: endpoint.epoch.instance.clone(),
                },
            };
            (supervisor, input, endpoint)
        }

        #[test]
        fn quit_at_confirmed_exit_writes_stop_without_stale_authentication() {
            let (mut supervisor, input, endpoint) = fixture();
            drop(InstanceLock::create_and_lock(&supervisor.owner_path()).unwrap());
            first_run::write_record(&input.control.join("endpoint.json"), &endpoint).unwrap();
            supervisor.pending = Some(endpoint.clone());
            supervisor.stop(&input, None).unwrap();
            assert!(supervisor.stop_path().is_file());

            let (mut supervisor, input, endpoint) = fixture();
            drop(InstanceLock::create_and_lock(&supervisor.owner_path()).unwrap());
            first_run::write_record(&input.control.join("endpoint.json"), &endpoint).unwrap();
            let mut different = endpoint;
            different.creation_time += 1;
            supervisor.pending = Some(different);
            assert!(supervisor.stop(&input, None).is_err());
            assert!(!supervisor.stop_path().exists());
        }

        #[test]
        fn dispatch_contention_preserves_the_pending_restart_and_blocks_desktop_recovery() {
            let (mut supervisor, input, endpoint) = fixture();
            let owner = InstanceLock::create_and_lock(&supervisor.owner_path()).unwrap();
            first_run::write_record(&input.control.join("endpoint.json"), &endpoint).unwrap();
            supervisor.pending = Some(endpoint);
            let now = Instant::now();
            supervisor.budget.observe_exit(now);
            let due = now + Duration::from_secs(1);
            let guard = supervisor.dispatch_lock().unwrap();
            assert!(supervisor.restart_dispatch(due).unwrap().is_none());
            assert_eq!(supervisor.budget.attempts, 0);
            assert!(matches!(supervisor.desktop_recovery(&input).unwrap(), Some(DesktopRecovery::Waiting)));
            drop(guard);
            assert!(supervisor.restart_dispatch(due).unwrap().is_some());
            assert!(matches!(supervisor.desktop_recovery(&input).unwrap(), Some(DesktopRecovery::Waiting)));
            drop(owner);
            assert!(matches!(supervisor.desktop_recovery(&input).unwrap(), Some(DesktopRecovery::Stopped)));
            assert_eq!(supervisor.budget.attempts, 0);
        }

        #[test]
        fn published_endpoint_waits_for_recovery_dispatch_before_reconnect() {
            let (mut supervisor, input, endpoint) = fixture();
            let _owner = InstanceLock::create_and_lock(&supervisor.owner_path()).unwrap();
            let mut previous = endpoint.clone();
            previous.epoch.runtime_epoch = 1;
            previous.pid -= 1;
            supervisor.pending = Some(previous);
            first_run::write_record(&input.control.join("endpoint.json"), &endpoint).unwrap();

            let dispatch = supervisor.dispatch_lock().unwrap();
            assert!(matches!(supervisor.desktop_recovery(&input).unwrap(), Some(DesktopRecovery::Waiting)));
            drop(dispatch);
            match supervisor.desktop_recovery(&input).unwrap() {
                Some(DesktopRecovery::Reconnect(current)) => assert!(same_runtime(&current, &endpoint)),
                _ => panic!("The settled epoch 2 endpoint was not eligible for reconnect."),
            }
            let settled = supervisor.settled_recovery_endpoint(&input).unwrap().unwrap();
            assert!(same_runtime(&settled, &endpoint));
            assert_eq!(supervisor.budget.attempts, 0);
        }

        #[test]
        fn interrupted_recovery_reports_supervision_unavailable() {
            let (mut supervisor, input, endpoint) = fixture();
            assert!(supervisor.start_if_needed(&input, &endpoint).unwrap());
            drop(InstanceLock::create_and_lock(&supervisor.owner_path()).unwrap());
            fs::write(supervisor.attempt.join("supervisor-recovered-epoch-2.tmp"), b"{").unwrap();
            assert!(!supervisor.start_if_needed(&input, &endpoint).unwrap());
            assert!(supervisor.launched.is_none());
            fs::write(supervisor.attempt.join(RECOVERED_ENDPOINT), b"{").unwrap();
            assert!(!supervisor.start_if_needed(&input, &endpoint).unwrap());
            assert!(supervisor.launched.is_none());
        }
    }

    fn retain_uncertain(reason: &str) -> ! {
        eprintln!("STOP | {reason} Preserve the supervisor and its resources.");
        loop { thread::park(); }
    }

    fn confirm<T>(result: std::result::Result<T, IoError>) -> std::result::Result<T, IoError> {
        if matches!(result, Err(IoError::PendingRetained)) {
            retain_uncertain("Supervisor IPC completion is uncertain.");
        }
        result
    }

    pub(crate) enum DesktopRecovery {
        Waiting,
        Reconnect(Endpoint),
        Stopped,
    }

    fn same_runtime(left: &Endpoint, right: &Endpoint) -> bool {
        left.pid == right.pid && left.creation_time == right.creation_time && left.epoch == right.epoch
    }

    pub(crate) struct Supervisor {
        attempt: PathBuf,
        budget: RestartBudget,
        watched: Option<(Peer, Endpoint)>,
        pending: Option<Endpoint>,
        launched: Option<Child>,
    }

    impl Supervisor {
        pub(crate) fn new(app_data: &Path) -> Self {
            Self {
                attempt: app_data.join("first-run").join("attempt"),
                budget: RestartBudget::default(),
                watched: None,
                pending: None,
                launched: None,
            }
        }

        pub(crate) fn manages(&self, input: &RuntimeInput) -> bool {
            input.control == self.attempt.join("control")
        }

        pub(crate) fn enabled(&self, input: &RuntimeInput) -> io::Result<bool> {
            if self.budget.stopped || !self.manages(input) {
                return Ok(false);
            }
            first_run::missing(&self.stop_path())
        }

        pub(crate) fn watch(&mut self, peer: Peer, endpoint: Endpoint) {
            self.watched = Some((peer, endpoint));
            self.pending = None;
            self.budget.due = None;
        }

        pub(crate) fn peer_exited(&self) -> io::Result<bool> {
            match &self.watched {
                Some((peer, _)) => peer.has_exited(),
                None => Ok(false),
            }
        }

        fn observe_exit(&mut self, now: Instant) -> io::Result<bool> {
            if !self.peer_exited()? {
                return Ok(false);
            }
            self.record_exit(now, true);
            Ok(true)
        }

        pub(crate) fn observe_desktop_exit(&mut self, now: Instant) -> io::Result<bool> {
            if !self.peer_exited()? {
                return Ok(false);
            }
            let schedule = !self.independent()?;
            self.record_exit(now, schedule);
            Ok(true)
        }

        fn record_exit(&mut self, now: Instant, schedule: bool) {
            self.pending = self.watched.take().map(|(_, endpoint)| endpoint);
            if schedule {
                self.budget.observe_exit(now);
            }
        }

        pub(crate) fn desktop_waiting(&self) -> io::Result<bool> {
            Ok(self.waiting() || self.pending.is_some() && self.independent()?)
        }

        pub(crate) fn desktop_recovery(&self, input: &RuntimeInput) -> io::Result<Option<DesktopRecovery>> {
            let Some(previous) = &self.pending else { return Ok(None) };
            if !self.independent()? {
                return Ok(None);
            }
            let Some(_dispatch) = self.try_dispatch()? else {
                return Ok(Some(DesktopRecovery::Waiting));
            };
            let current = self.endpoint(input)?;
            if same_runtime(&current, previous) {
                return Ok(Some(if self.owner_live()? { DesktopRecovery::Waiting } else { DesktopRecovery::Stopped }));
            }
            if current.epoch.version != VERSION || current.epoch.instance != previous.epoch.instance
                || previous.epoch.runtime_epoch.checked_add(1) != Some(current.epoch.runtime_epoch)
            {
                return Err(io::Error::other("The independent runtime recovery endpoint differs."));
            }
            Ok(Some(DesktopRecovery::Reconnect(current)))
        }

        pub(crate) fn waiting(&self) -> bool {
            self.budget.due.is_some()
        }

        pub(crate) fn take(&mut self, now: Instant) -> Option<Endpoint> {
            if self.budget.take(now) {
                return self.pending.take();
            }
            None
        }

        pub(crate) fn disable(&mut self) {
            self.budget.stop();
            self.watched = None;
            self.pending = None;
        }

        fn dispatch_lock(&self) -> io::Result<InstanceLock> {
            intent::ordinary(&self.attempt, true).map_err(io::Error::other)?;
            let path = self.attempt.join("supervisor-dispatch.guard");
            if first_run::missing(&path)? {
                match InstanceLock::create_and_lock(&path) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                    result => return result,
                }
            }
            intent::ordinary(&path, false).map_err(io::Error::other)?;
            InstanceLock::open_and_lock(&path)
        }

        fn try_dispatch(&self) -> io::Result<Option<InstanceLock>> {
            match self.dispatch_lock() {
                Ok(guard) => Ok(Some(guard)),
                Err(error) if owner_busy(&error) => Ok(None),
                Err(error) => Err(error),
            }
        }

        fn restart_dispatch(&self, now: Instant) -> io::Result<Option<InstanceLock>> {
            match self.budget.due {
                Some(due) if now >= due => self.try_dispatch(),
                _ => Ok(None),
            }
        }

        pub(crate) fn settled_recovery_endpoint(&self, input: &RuntimeInput) -> io::Result<Option<Endpoint>> {
            if !self.manages(input) || !self.independent()? {
                return Ok(None);
            }
            // Let the existing runtime startup, authentication, and Status bounds settle.
            let deadline = Instant::now() + Duration::from_secs(30);
            while Instant::now() < deadline {
                if let Some(_dispatch) = self.try_dispatch()? {
                    return self.endpoint(input).map(Some);
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(io::Error::new(io::ErrorKind::TimedOut, "Independent runtime recovery is still in progress."))
        }

        fn owner_live(&self) -> io::Result<bool> {
            match InstanceLock::open_and_lock(&self.owner_path()) {
                Ok(_) => Ok(false),
                Err(error) if owner_busy(&error) => Ok(true),
                Err(error) => Err(error),
            }
        }

        fn owner_path(&self) -> PathBuf {
            self.attempt.join("supervisor-independent.guard")
        }

        fn independent(&self) -> io::Result<bool> {
            let path = self.owner_path();
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    intent::ordinary(&path, false).map_err(io::Error::other)?;
                    Ok(true)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            }
        }

        fn endpoint(&self, input: &RuntimeInput) -> io::Result<Endpoint> {
            let path = input.control.join("endpoint.json");
            intent::ordinary(&path, false).map_err(io::Error::other)?;
            read_control(&path)
        }

        fn adoption_restart_count(
            &self,
            input: &RuntimeInput,
            endpoint: &Endpoint,
            independent: bool,
        ) -> io::Result<Option<usize>> {
            match endpoint.epoch.runtime_epoch {
                1 => {
                    first_run::verify_initial_runtime(&self.attempt, input, endpoint)?;
                    Ok(Some(0))
                }
                2 if independent => {
                    let path = self.attempt.join(RECOVERED_ENDPOINT);
                    if first_run::missing(&path)? {
                        return Ok(None);
                    }
                    intent::ordinary(&path, false).map_err(io::Error::other)?;
                    let recovered: Endpoint = read_control(&path)?;
                    if endpoint.epoch.version != VERSION || endpoint.epoch.instance != input.enrollment.instance
                        || recovered.epoch != endpoint.epoch || recovered.pid != endpoint.pid
                        || recovered.creation_time != endpoint.creation_time || recovered.build != endpoint.build
                    {
                        return Err(io::Error::other("The recovered endpoint differs from the admitted runtime."));
                    }
                    // The independent supervisor publishes this record after its one restart.
                    Ok(Some(1))
                }
                _ => Ok(None),
            }
        }

        fn publish_recovered_endpoint(&self, endpoint: &Endpoint) -> Result<()> {
            let temporary = self.attempt.join("supervisor-recovered-epoch-2.tmp");
            first_run::write_record(&temporary, endpoint)?;
            publish_new_file(&temporary, &self.attempt.join(RECOVERED_ENDPOINT))?;
            Ok(())
        }

        pub(crate) fn start_if_needed(&mut self, input: &RuntimeInput, endpoint: &Endpoint) -> Result<bool> {
            if !self.enabled(input)? {
                return Ok(true);
            }

            if !matches!(endpoint.epoch.runtime_epoch, 1 | 2) {
                return Ok(!self.independent()?);
            }
            // Recovery publication and adoption read the same proof under the dispatch guard.
            {
                let _dispatch = self.dispatch_lock()?;
                if !self.enabled(input)? {
                    return Ok(true);
                }
                let independent = self.independent()?;
                match self.adoption_restart_count(input, endpoint, independent) {
                    Ok(Some(_)) => (),
                    Ok(None) => return Ok(!independent),
                    Err(error) if independent && endpoint.epoch.runtime_epoch == 2 => {
                        eprintln!("Supervisor re-adoption is unavailable: {error}");
                        return Ok(false);
                    }
                    Err(error) => return Err(error.into()),
                }
                if independent && self.owner_live()? {
                    return Ok(true);
                }
                if let Some(child) = &mut self.launched
                    && child.try_wait()?.is_none()
                {
                    return Ok(true);
                }
            }
            // The child acquires the dispatch guard itself before claiming the
            // lease. Never hold the guard across this launch.
            let id = yokai_ipc::nonce()?;
            let child = Command::new(std::env::current_exe()?)
                .arg("--supervise")
                .current_dir(&self.attempt)
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .stdin(Stdio::null())
                .stdout(first_run::create_file(&self.attempt.join(format!("supervisor-{id}.stdout.log")))?)
                .stderr(first_run::create_file(&self.attempt.join(format!("supervisor-{id}.stderr.log")))?)
                .spawn()?;
            self.launched = Some(child);
            Ok(true)
        }

        fn claim_independent(&mut self, input: &RuntimeInput) -> Result<(InstanceLock, Endpoint)> {
            let _dispatch = self.dispatch_lock()?;
            if !self.enabled(input)? {
                return Err("Independent supervision requires a running managed Instance.".into());
            }
            let endpoint = self.endpoint(input)?;
            let independent = self.independent()?;
            let restart_count = self.adoption_restart_count(input, &endpoint, independent)?
                .ok_or("The runtime has no verified supervisor adoption record.")?;
            let desktop = std::env::current_exe()?;
            if input.enrollment.peer_image != desktop.with_file_name("yokai-runtime.exe")
                || option_env!("YOKAI_RUNTIME_SHA256") != Some(input.enrollment.peer_sha256.as_str())
            {
                return Err("The saved enrollment does not use the pinned companion runtime.".into());
            }
            let pin = ImagePin::open(&input.enrollment.peer_image, &input.enrollment.peer_sha256)?;
            let identity = ProcessIdentity { pid: endpoint.pid, creation_time: endpoint.creation_time };
            let peer = Peer::watch_verified(identity, &pin)?;
            let owner = if independent {
                InstanceLock::open_and_lock(&self.owner_path())?
            } else {
                InstanceLock::create_and_lock(&self.owner_path())?
            };
            self.budget.attempts = restart_count;
            self.watch(peer, endpoint.clone());
            Ok((owner, endpoint))
        }

        fn run_owned(&mut self, input: &RuntimeInput, initial: Endpoint) -> Result<()> {
            println!(
                "SUPERVISOR Watching {} {} {} {}",
                initial.epoch.runtime_epoch, initial.pid, initial.creation_time, std::process::id(),
            );
            println!("SUPERVISOR Restart attempts spent {}", self.budget.attempts);
            while self.enabled(input)? {
                let now = Instant::now();
                if self.observe_exit(now)? && self.budget.attempts != 0 {
                    return Err("Supervisor restart budget exhausted.".into());
                }
                if let Some(_dispatch) = self.restart_dispatch(now)?
                    && self.enabled(input)?
                    && let Some(previous) = self.take(now)
                {
                    let next = self.restart_locked(input, &previous, true)?;
                    let mut remote = confirm(Remote::connect(&next, &input.enrollment))?;
                    let request = confirm(remote.send(Request::Status))?;
                    let reply = confirm(remote.receive(Instant::now() + Duration::from_secs(3)))?;
                    if reply.request != request
                        || !matches!(reply.body, Reply::Status { lifecycle, store } if lifecycle == "running" && store == "running")
                    {
                        return Err("Replacement runtime did not confirm Running.".into());
                    }
                    self.watch(remote.watch_process()?, next.clone());
                    drop(remote);
                    match self.publish_recovered_endpoint(&next) {
                        Ok(()) => println!(
                            "SUPERVISOR Recovered {} {} {}", next.epoch.runtime_epoch, next.pid, next.creation_time,
                        ),
                        Err(error) => eprintln!("Supervisor could not record the recovered runtime: {error}"),
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
            println!("SUPERVISOR Stopped");
            Ok(())
        }

        pub(crate) fn stop(
            &mut self, input: &RuntimeInput, authenticated: Option<&Endpoint>,
        ) -> io::Result<()> {
            self.budget.stop();
            if !self.manages(input) {
                return Ok(());
            }
            let _dispatch = self.dispatch_lock()?;
            let path = self.stop_path();
            if self.independent()? && first_run::missing(&path)? {
                let current = self.endpoint(input)?;
                let authenticated_current = authenticated.is_some_and(|old| same_runtime(old, &current));
                let confirmed_exited = self.pending.as_ref().is_some_and(|old| same_runtime(old, &current));
                // Only an authenticated live peer or an exit observed through its verified
                // process handle can authorize Stop. Dispatch excludes a concurrent restart.
                if !authenticated_current && !confirmed_exited {
                    return Err(io::Error::other("Reconnect to the current runtime before stopping it."));
                }
            }
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file.sync_all(),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    intent::ordinary(&path, false).map_err(io::Error::other)
                }
                Err(error) => Err(error),
            }
        }

        fn stop_path(&self) -> PathBuf {
            self.attempt.join("supervisor-stopped")
        }

        pub(crate) fn restart(
            &self,
            input: &RuntimeInput,
            previous: &Endpoint,
        ) -> Result<Endpoint> {
            if self.independent()? {
                return Err("The independent supervisor owns restart. Reconnect after it completes.".into());
            }
            let _dispatch = self.dispatch_lock()?;
            if self.independent()? {
                return Err("The independent supervisor owns restart. Reconnect after it completes.".into());
            }
            self.restart_locked(input, previous, false)
        }

        fn restart_locked(
            &self, input: &RuntimeInput, previous: &Endpoint, retain_child: bool,
        ) -> Result<Endpoint> {
            if !self.enabled(input)? || previous.epoch.instance != input.enrollment.instance {
                return Err("Instance is not eligible for automatic restart.".into());
            }
            let desktop = std::env::current_exe()?;
            let image = desktop.with_file_name("yokai-runtime.exe");
            if input.enrollment.peer_image != image
                || option_env!("YOKAI_RUNTIME_SHA256") != Some(input.enrollment.peer_sha256.as_str())
            {
                return Err("Restart requires the enrolled packaged companion runtime.".into());
            }
            let _runtime_pin = ImagePin::open(&image, &input.enrollment.peer_sha256)?;
            let (_desktop_pin, desktop_digest) = ImagePin::current_image()?;
            intent::ordinary(&self.attempt, true)?;
            intent::ordinary(&input.control, true)?;
            let locator = input.control.join("endpoint.json");
            intent::ordinary(&locator, false)?;
            let saved: Endpoint = read_control(&locator)?;
            if saved.pid != previous.pid || saved.creation_time != previous.creation_time
                || saved.epoch != previous.epoch
            {
                return Err("Endpoint changed before automatic restart.".into());
            }
            intent::id(&previous.epoch.instance)?;
            let data = self.attempt.join("data");
            intent::ordinary(&data, true)?;
            let root = data.join(previous.epoch.instance.replace('-', ""));
            intent::ordinary(&root, true)?;

            let config = self.attempt.join("runtime-peer.json");
            intent::ordinary(&config, false)?;
            let peer: Enrollment = read_control(&config)?;
            if peer.peer_image != desktop || peer.peer_sha256 != desktop_digest
                || (!peer.instance.is_empty() && peer.instance != previous.epoch.instance)
            {
                return Err("The saved runtime peer configuration differs.".into());
            }
            let next_epoch = previous.epoch.runtime_epoch.checked_add(1).ok_or("Epoch exhausted.")?;
            let mut child = Command::new(image)
                .args(["open", "--instance"]).arg(root)
                .arg("--control").arg(&input.control)
                .arg("--peer-config").arg(config)
                .current_dir(&self.attempt)
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .stdin(Stdio::null())
                .stdout(first_run::create_file(&self.attempt.join(format!("runtime-epoch-{next_epoch}.stdout.log")))?)
                .stderr(first_run::create_file(&self.attempt.join(format!("runtime-epoch-{next_epoch}.stderr.log")))?)
                .spawn()?;
            let result = (|| -> Result<Endpoint> {
                let identity = ProcessIdentity::from_child(&child)?;
                let deadline = Instant::now() + Duration::from_secs(20);
                while Instant::now() < deadline {
                    if child.try_wait()?.is_some() {
                        return Err("Replacement runtime exited during startup.".into());
                    }
                    intent::ordinary(&locator, false)?;
                    let endpoint: Endpoint = read_control(&locator)?;
                    if endpoint.epoch != previous.epoch {
                        if endpoint.pid != identity.pid || endpoint.creation_time != identity.creation_time
                            || endpoint.epoch.version != VERSION || endpoint.epoch.runtime_epoch != next_epoch
                            || endpoint.epoch.instance != previous.epoch.instance
                        {
                            return Err("Replacement endpoint identity differs.".into());
                        }
                        return Ok(endpoint);
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err("Replacement runtime endpoint was not confirmed.".into())
            })();
            if retain_child && result.is_err() && !matches!(child.try_wait(), Ok(Some(_))) {
                retain_uncertain("Replacement runtime ownership is unconfirmed.");
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn crash_restart_waits_and_stops_at_the_session_limit() {
        let mut budget = RestartBudget::default();
        let now = Instant::now();
        budget.observe_exit(now);
        assert!(!budget.take(now));
        assert!(budget.take(now + Duration::from_secs(1)));
        assert!(!budget.take(now + Duration::from_secs(1)));
        budget.observe_exit(now + Duration::from_secs(1));
        assert!(budget.take(now + Duration::from_secs(3)));
        budget.observe_exit(now + Duration::from_secs(3));
        assert!(!budget.take(now + Duration::from_secs(30)));
    }

    #[test]
    fn stop_cancels_a_scheduled_restart_and_prevents_rescheduling() {
        let mut budget = RestartBudget::default();
        let now = Instant::now();
        budget.observe_exit(now);
        budget.stop();
        budget.observe_exit(now + Duration::from_secs(2));
        assert!(!budget.take(now + Duration::from_secs(10)));
    }
}

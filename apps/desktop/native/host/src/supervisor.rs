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
        fs::OpenOptions,
        io,
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    use yokai_ipc::{Endpoint, Enrollment, VERSION, read_control};
    use yokai_platform::local_ipc::{ImagePin, Peer, ProcessIdentity};

    use crate::{connection::RuntimeInput, first_run, intent};

    pub(crate) struct Supervisor {
        attempt: PathBuf,
        budget: RestartBudget,
        watched: Option<(Peer, Endpoint)>,
        pending: Option<Endpoint>,
    }

    impl Supervisor {
        pub(crate) fn new(app_data: &Path) -> Self {
            Self {
                attempt: app_data.join("first-run").join("attempt"),
                budget: RestartBudget::default(),
                watched: None,
                pending: None,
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
        }

        pub(crate) fn peer_exited(&self) -> io::Result<bool> {
            match &self.watched {
                Some((peer, _)) => peer.has_exited(),
                None => Ok(false),
            }
        }

        pub(crate) fn observe_exit(&mut self, now: Instant) -> io::Result<bool> {
            if !self.peer_exited()? {
                return Ok(false);
            }
            self.pending = self.watched.take().map(|(_, endpoint)| endpoint);
            self.budget.observe_exit(now);
            Ok(true)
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

        pub(crate) fn stop(&mut self, input: &RuntimeInput) -> io::Result<()> {
            self.budget.stop();
            if !self.manages(input) {
                return Ok(());
            }
            intent::ordinary(&self.attempt, true).map_err(io::Error::other)?;
            let path = self.stop_path();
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
        ) -> Result<Endpoint, Box<dyn std::error::Error>> {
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

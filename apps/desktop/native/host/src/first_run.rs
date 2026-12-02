//! Native first-run setup for the one local Instance.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use yokai_desktop_contract::SetupState;
use yokai_ipc::{Endpoint, Enrollment, VERSION, encode, read_control};
use yokai_platform::local_ipc::{ImagePin, ProcessIdentity, publish_new_file};

use crate::{connection::RuntimeInput, intent, lifecycle::DesktopEnrollment};

const RUNTIME_IMAGE: &str = "yokai-runtime.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ENDPOINT_WAIT: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub(crate) struct Setup {
    app_data: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) webview_version: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LaunchRecord {
    pid: u32,
    creation_time: u64,
    runtime_image: PathBuf,
    runtime_sha256: String,
}

pub(crate) fn verify_initial_runtime(
    attempt: &Path, runtime: &RuntimeInput, endpoint: &Endpoint,
) -> io::Result<()> {
    let path = attempt.join("launch.json");
    intent::ordinary(&path, false).map_err(io::Error::other)?;
    let launch: LaunchRecord = read_control(&path)?;
    if launch.pid != endpoint.pid || launch.creation_time != endpoint.creation_time
        || launch.runtime_image != runtime.enrollment.peer_image
        || launch.runtime_sha256 != runtime.enrollment.peer_sha256
        || endpoint.epoch.version != VERSION
        || endpoint.epoch.runtime_epoch != 1
        || endpoint.epoch.instance != runtime.enrollment.instance
    {
        return Err(io::Error::other("Enrollment does not match the initial runtime launch."));
    }
    Ok(())
}

pub(crate) struct Prepared {
    pub(crate) endpoint: Endpoint,
    pub(crate) runtime: RuntimeInput,
}

impl Setup {
    pub(crate) fn new(app_data: &Path, webview_version: String) -> Result<Self, String> {
        ensure_directory(app_data)?;
        let root = app_data.join("first-run");
        ensure_directory(&root)?;
        for name in ["client", "profile", "evidence"] {
            ensure_directory(&root.join(name))?;
        }
        Ok(Self { app_data: app_data.into(), root, webview_version })
    }

    pub(crate) fn state(&self) -> SetupState {
        match fs::symlink_metadata(self.root.join("attempt")) {
            Ok(_) => SetupState::Interrupted,
            Err(error) if error.kind() == io::ErrorKind::NotFound => SetupState::Ready,
            Err(_) => SetupState::Unavailable,
        }
    }

    pub(crate) fn prepare(&self, create: bool) -> Result<Prepared, Box<dyn std::error::Error>> {
        if !missing(&self.app_data.join("enrollment.json"))? {
            return Err("Desktop enrollment already exists.".into());
        }
        let desktop = std::env::current_exe()?;
        intent::ordinary(&desktop, false)?;
        let runtime_image = desktop.with_file_name(RUNTIME_IMAGE);
        intent::ordinary(&runtime_image, false)?;
        let runtime_sha256 = option_env!("YOKAI_RUNTIME_SHA256")
            .ok_or("This desktop was built without a companion runtime pin.")?;
        let _runtime_pin = ImagePin::open(&runtime_image, runtime_sha256)?;

        let attempt = self.root.join("attempt");
        let data = attempt.join("data");
        let control = attempt.join("control");
        if create {
            let previous_clients = self.app_data.join("instances");
            if !missing(&previous_clients)? {
                intent::ordinary(&previous_clients, true)?;
                if fs::read_dir(previous_clients)?.next().transpose()?.is_some() {
                    return Err("Existing desktop Instance records require enrollment recovery.".into());
                }
            }
            Self::reserve_attempt(&attempt)?;
            for path in [&data, &control] {
                fs::create_dir(path)?;
                intent::ordinary(path, true)?;
            }
            let (_desktop_pin, desktop_sha256) = ImagePin::current_image()?;
            let peer = attempt.join("runtime-peer.json");
            write_record(&peer, &Enrollment {
                peer_image: desktop,
                peer_sha256: desktop_sha256,
                instance: String::new(),
            })?;
            let child = Command::new(&runtime_image)
                .args(["create", "--parent"]).arg(&data)
                .arg("--control").arg(&control)
                .arg("--peer-config").arg(&peer)
                .current_dir(&attempt)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(create_file(&attempt.join("runtime.stdout.log"))?)
                .stderr(create_file(&attempt.join("runtime.stderr.log"))?)
                .spawn()?;
            let identity = ProcessIdentity::from_child(&child)?;
            write_record(&attempt.join("launch.json"), &LaunchRecord {
                pid: identity.pid,
                creation_time: identity.creation_time,
                runtime_image: runtime_image.clone(),
                runtime_sha256: runtime_sha256.into(),
            })?;
        }

        intent::ordinary(&attempt, true)?;
        intent::ordinary(&data, true)?;
        intent::ordinary(&control, true)?;
        let launch_path = attempt.join("launch.json");
        intent::ordinary(&launch_path, false)?;
        let launch: LaunchRecord = read_control(&launch_path)?;
        if launch.runtime_image != runtime_image || launch.runtime_sha256 != runtime_sha256 {
            return Err("Saved setup uses a different runtime image.".into());
        }
        let locator = control.join("endpoint.json");
        let deadline = Instant::now() + ENDPOINT_WAIT;
        while missing(&locator)? {
            if Instant::now() >= deadline {
                return Err("The original launch did not publish an endpoint.".into());
            }
            thread::sleep(Duration::from_millis(25));
        }
        intent::ordinary(&locator, false)?;
        let endpoint: Endpoint = read_control(&locator)?;
        intent::id(&endpoint.epoch.instance)?;
        if endpoint.pid != launch.pid || endpoint.creation_time != launch.creation_time
            || endpoint.epoch.version != VERSION || endpoint.epoch.runtime_epoch != 1
        {
            return Err("Endpoint identity differs from the saved launch.".into());
        }
        intent::ordinary(&data.join(endpoint.epoch.instance.replace('-', "")), true)?;
        let runtime = RuntimeInput {
            control,
            enrollment: Enrollment {
                peer_image: runtime_image,
                peer_sha256: runtime_sha256.into(),
                instance: endpoint.epoch.instance.clone(),
            },
        };
        Ok(Prepared { endpoint, runtime })
    }

    // The attempt is reserved before any runtime launch. Nothing in a check can reserve or launch.
    fn reserve_attempt(path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }

    pub(crate) fn prepare_client(&self, instance: &str) -> Result<PathBuf, String> {
        intent::id(instance)?;
        let parent = self.app_data.join("instances");
        ensure_directory(&parent)?;
        let root = parent.join(instance);
        ensure_directory(&root)?;
        for name in ["client", "profile", "evidence"] {
            ensure_directory(&root.join(name))?;
        }
        Ok(root.join("client"))
    }

    pub(crate) fn publish(&self, runtime: RuntimeInput) -> Result<(), Box<dyn std::error::Error>> {
        intent::ordinary(&self.app_data, true)?;
        let nonce = yokai_platform::random_instance_id()?;
        let target = self.app_data.join("enrollment.json");
        let temporary = self.app_data.join(format!("enrollment-{nonce}.tmp"));
        write_record(&temporary, &DesktopEnrollment {
            version: 1, webview_version: self.webview_version.clone(), runtime, auto_connect: true,
        })?;
        publish_new_file(&temporary, &target)?;
        Ok(())
    }
}

pub(crate) fn missing(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    intent::ordinary(path.parent().ok_or("Missing directory parent.")?, true)?;
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(format!("Cannot create desktop directory: {error}")),
    }
    intent::ordinary(path, true)
}

pub(crate) fn create_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

pub(crate) fn write_record(path: &Path, record: &impl Serialize) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = encode(record, yokai_ipc::CONTROL_MAX)?;
    let mut file = create_file(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let root = PathBuf::from(std::env::var_os("YOKAI_HOST_TEST_ROOT").expect("test root"));
        let path = root.join(yokai_platform::random_instance_id().unwrap().to_string());
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn reserved_attempt_is_recovered_as_interrupted_and_cannot_be_reserved_twice() {
        let root = fixture();
        let setup = Setup::new(&root, "1.0.0.0".into()).unwrap();
        assert_eq!(setup.state(), SetupState::Ready);
        let attempt = setup.root.join("attempt");
        Setup::reserve_attempt(&attempt).unwrap();
        let reopened = Setup::new(&root, "1.0.0.0".into()).unwrap();
        assert_eq!(reopened.state(), SetupState::Interrupted);
        assert_eq!(Setup::reserve_attempt(&attempt).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(fs::read_dir(attempt).unwrap().next().is_none());
    }

    #[test]
    fn enrollment_publication_preserves_an_existing_enrollment_and_temporary_file() {
        let root = fixture();
        let existing = root.join("enrollment.json");
        let new = root.join("enrollment.tmp");
        fs::write(&existing, b"existing").unwrap();
        fs::write(&new, b"new").unwrap();
        assert!(publish_new_file(&new, &existing).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"existing");
        assert_eq!(fs::read(new).unwrap(), b"new");
    }
}

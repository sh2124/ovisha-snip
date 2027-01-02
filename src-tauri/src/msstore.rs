//! The app when it comes from the Microsoft Store. The Store installs and updates it there, Windows keeps its
//! files in the app's own folder, and starting with Windows goes through a task named in the package
//! (`store/AppxManifest.xml`). The same program also runs from our own installer: then `packaged` is false.
use std::path::PathBuf;

#[cfg(windows)]
mod real {
    use super::*;
    use std::sync::OnceLock;
    use windows::core::{Result, HSTRING, PWSTR};
    use windows::ApplicationModel::{Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState};
    use windows::Storage::ApplicationData;
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    /// The same as `TaskId` in the package
    const TASK: &str = "OvishaSnipStart";

    pub fn packaged() -> bool {
        static YES: OnceLock<bool> = OnceLock::new();
        // Without a package the answer is APPMODEL_ERROR_NO_PACKAGE.
        *YES.get_or_init(|| unsafe { GetCurrentPackageFullName(&mut 0, None::<PWSTR>) } == ERROR_INSUFFICIENT_BUFFER)
    }

    /// Windows answers these on a thread that does nothing else, so that waiting never holds up the screens.
    fn ask<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Option<T> {
        if !packaged() {
            return None;
        }
        std::thread::spawn(f).join().ok()?.map_err(|e| eprintln!("store: {e}")).ok()
    }

    /// The real folder. Under the usual name Windows shows a private copy, which other programs cannot open,
    /// so a recording could not be pasted into them.
    pub fn folder() -> Option<PathBuf> {
        static AT: OnceLock<Option<PathBuf>> = OnceLock::new();
        AT.get_or_init(|| ask(|| Ok(PathBuf::from(ApplicationData::Current()?.LocalFolder()?.Path()?.to_os_string())))).clone()
    }

    pub fn started_by_windows() -> bool {
        ask(|| Ok(AppInstance::GetActivatedEventArgs()?.Kind()? == ActivationKind::StartupTask)).unwrap_or(false)
    }

    pub fn start_with_windows(on: bool) -> bool {
        ask(move || {
            let task = StartupTask::GetAsync(&HSTRING::from(TASK))?.get()?;
            if !on {
                task.Disable()?;
                return Ok(true);
            }
            let now = task.RequestEnableAsync()?.get()?;
            Ok(now == StartupTaskState::Enabled || now == StartupTaskState::EnabledByPolicy)
        })
        .unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod real {
    use super::*;
    pub fn packaged() -> bool {
        false
    }
    pub fn folder() -> Option<PathBuf> {
        None
    }
    pub fn started_by_windows() -> bool {
        false
    }
    pub fn start_with_windows(_: bool) -> bool {
        false
    }
}

/// Is this the app from the Store?
pub fn packaged() -> bool {
    real::packaged()
}

/// Where the Store app keeps its files. Windows removes it together with the app.
pub fn folder() -> Option<PathBuf> {
    real::folder()
}

/// Windows started the app, not a person. The package cannot pass `--hidden`.
pub fn started_by_windows() -> bool {
    real::started_by_windows()
}

/// False when Windows did not allow it, such as after the person turned it off in Task Manager.
pub fn start_with_windows(on: bool) -> bool {
    real::start_with_windows(on)
}

#[cfg(test)]
mod tests {
    #[test]
    fn outside_the_store_nothing_changes() {
        assert!(!super::packaged());
        assert!(super::folder().is_none());
        assert!(!super::started_by_windows());
    }
}

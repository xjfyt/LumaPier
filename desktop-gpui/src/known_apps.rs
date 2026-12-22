//! Local actions for an authorized desktop. Nothing supplied by the peer
//! becomes an executable name, path, command-line argument or URL.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum App {
    Calculator,
    Notes,
    Files,
    Monitor,
}

impl App {
    fn parse(id: &str) -> Option<Self> {
        match id {
            "calculator" => Some(Self::Calculator),
            "notes" => Some(Self::Notes),
            "files" => Some(Self::Files),
            "monitor" => Some(Self::Monitor),
            _ => None,
        }
    }

    #[cfg(any(windows, test))]
    fn executable(self) -> &'static str {
        match self {
            Self::Calculator => "calc.exe",
            Self::Notes => "notepad.exe",
            Self::Files => "explorer.exe",
            Self::Monitor => "Taskmgr.exe",
        }
    }

    #[cfg(any(target_os = "macos", test))]
    fn bundle(self) -> &'static str {
        match self {
            Self::Calculator => "com.apple.calculator",
            Self::Notes => "com.apple.TextEdit",
            Self::Files => "com.apple.finder",
            Self::Monitor => "com.apple.ActivityMonitor",
        }
    }
}

/// Call only on the sharing side of a same-account control session.
pub(super) fn launch(app: &str) -> Result<(), String> {
    let app = App::parse(app).ok_or("不支持此应用")?;
    platform::launch(app)
}

/// Call on the foreground UI thread only after an explicit local approval.
/// Success means the system accepted a dialog request, never that the
/// computer has powered off or that the user confirmed in that dialog.
pub(super) fn confirm_power(restart: bool) -> Result<(), String> {
    platform::confirm_power(restart)
}

#[cfg(windows)]
mod platform {
    use super::App;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, process::Command};
    use windows::Win32::{
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW},
        },
        UI::Shell::{IShellDispatch, Shell},
    };

    pub(super) fn launch(app: App) -> Result<(), String> {
        const ERROR: &str = "无法打开应用，请检查本机是否已安装";
        let mut buf = [0u16; 1024];
        // SAFETY: both APIs get a writable slice and its exact capacity.
        // Explorer lives under Windows itself, not the system directory.
        let n = unsafe {
            if app == App::Files {
                GetSystemWindowsDirectoryW(Some(&mut buf))
            } else {
                GetSystemDirectoryW(Some(&mut buf))
            }
        } as usize;
        if n == 0 || n >= buf.len() {
            return Err(ERROR.into());
        }
        let dir = PathBuf::from(OsString::from_wide(&buf[..n]));
        if !dir.is_absolute() {
            return Err(ERROR.into());
        }
        Command::new(dir.join(app.executable()))
            .current_dir(dir)
            .spawn()
            .map(|_| ())
            .map_err(|_| ERROR.into())
    }

    pub(super) fn confirm_power(_restart: bool) -> Result<(), String> {
        const ERROR: &str = "无法打开 Windows 电源选项，请从开始菜单选择电源操作";
        // Windows provides one chooser for both actions. Never select the
        // operation for the user or fall back to a noninteractive shutdown.
        // SAFETY: the apartment is entered and left on this thread. The
        // dispatch interface is released before balancing either S_OK or S_FALSE.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|_| ERROR)?;
            let result = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)
                .and_then(|shell: IShellDispatch| shell.ShutdownWindows());
            CoUninitialize();
            result.map_err(|_| ERROR.into())
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::App;

    unsafe extern "C" {
        fn lp_mac_power_dialog(restart: bool) -> bool;
    }

    pub(super) fn launch(app: App) -> Result<(), String> {
        if std::process::Command::new("/usr/bin/open")
            .args(["-b", app.bundle()])
            .status()
            .is_ok_and(|status| status.success())
        {
            Ok(())
        } else {
            Err("无法打开应用，请检查本机是否已安装".into())
        }
    }

    pub(super) fn confirm_power(restart: bool) -> Result<(), String> {
        // SAFETY: the native entry point accepts only a boolean and checks
        // both the main thread and application activation before requesting UI.
        if unsafe { lp_mac_power_dialog(restart) } {
            Ok(())
        } else {
            Err("无法打开系统确认窗口，请检查 Mac 的自动化权限或使用苹果菜单".into())
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub(super) fn launch(_: super::App) -> Result<(), String> {
        Err("当前系统不支持快速启动".into())
    }
    pub(super) fn confirm_power(_: bool) -> Result<(), String> {
        Err("当前系统不支持电源请求".into())
    }
}

#[cfg(test)]
mod tests {
    use super::App;

    #[test]
    fn shortcuts_use_only_fixed_system_apps() {
        for (id, exe, bundle) in [
            ("calculator", "calc.exe", "com.apple.calculator"),
            ("notes", "notepad.exe", "com.apple.TextEdit"),
            ("files", "explorer.exe", "com.apple.finder"),
            ("monitor", "Taskmgr.exe", "com.apple.ActivityMonitor"),
        ] {
            let app = App::parse(id).unwrap();
            assert_eq!(app.executable(), exe);
            assert_eq!(app.bundle(), bundle);
        }
    }

    #[test]
    fn paths_arguments_and_unrecognized_identifiers_are_rejected() {
        for value in [
            "",
            "Files",
            "files ",
            "files /",
            "notes\0",
            "notes.txt",
            "/bin/files",
            "https://example.test",
            "terminal",
            "restart",
            "shutdown",
        ] {
            assert!(App::parse(value).is_none());
        }
    }
}

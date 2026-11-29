//! Opening at login, started in the tray.
//!
//! NSH's login item records only the executable, so a login launch would open the window. On
//! Windows this writes the same `Run` value NSH would, with `--background` after the path, so the
//! app starts in the tray with no window; elsewhere it defers to NSH, which starts the app
//! without arguments until NSH can pass them.

#[cfg(target_os = "windows")]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = crate::APP_ID;
    /// `reg.exe` is a console program; without this a window flashes on every call.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg(args: &[&str]) -> std::io::Result<std::process::Output> {
        Command::new("reg")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
    }

    /// The command line the `Run` value holds: this executable, quoted, and `--background`.
    pub fn command_line() -> std::io::Result<String> {
        let exe = std::env::current_exe()?;
        Ok(format!("\"{}\" --background", exe.display()))
    }

    pub async fn launch_at_login() -> bool {
        let Ok(out) = reg(&["query", KEY, "/v", NAME]) else {
            return false;
        };
        out.status.success()
    }

    pub async fn set_launch_at_login(enabled: bool) -> Result<(), String> {
        let out = if enabled {
            let line = command_line().map_err(|e| e.to_string())?;
            reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &line, "/f"])
        } else {
            if !launch_at_login().await {
                return Ok(());
            }
            reg(&["delete", KEY, "/v", NAME, "/f"])
        }
        .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub async fn launch_at_login() -> bool {
        nsh_core::element::desktop::launch_at_login().await
    }

    pub async fn set_launch_at_login(enabled: bool) -> Result<(), String> {
        nsh_core::element::desktop::set_launch_at_login(enabled)
            .await
            .map_err(|e| e.to_string())
    }
}

pub use imp::{launch_at_login, set_launch_at_login};

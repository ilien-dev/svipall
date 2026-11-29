//! Runs Svipall Desk on the machine's native backend (`cargo run`). `nsh run` and `nsh package`
//! build their own runner from `nsh.json` and mount the same root.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

/// One id everywhere: `nsh.json` `id`, the single-instance mutex, the login item's name, the
/// notifications' AppUserModelID and the Storage directory all key on it.
use svipall_desk::APP_ID;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::run_app(
        // The root carries the id too: Storage keeps the app's data under it (without it, under
        // `default`, shared with every other id-less app).
        platform::AppSource::Rust(platform::Root::of::<svipall_desk::App>().app_id(APP_ID)),
        platform::AppOptions {
            title: "Svipall Desk".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: APP_ID.to_owned(),
            size: (1440, 920),
            // A second launch hands its arguments to the running app, which shows its window.
            #[cfg(target_os = "windows")]
            single_instance: true,
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("Svipall Desk runs on macOS, Windows and Linux.");

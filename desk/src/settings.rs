//! The user's choices, kept in NSH Storage (`%APPDATA%\<app id>\storage.json` on Windows): read
//! once when the app starts, written back whenever a signal changes.

use nsh_core::platform::Appearance;
use nsh_core::prelude::*;
use nsh_core::storage::Storage;

/// The appearance the user picked; `System` follows Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn parse(s: &str) -> Theme {
        match s {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    /// System, then light, then dark, then back.
    pub fn next(self) -> Theme {
        match self {
            Theme::System => Theme::Light,
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::System,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Theme::System => "theme.system",
            Theme::Light => "theme.light",
            Theme::Dark => "theme.dark",
        }
    }

    pub fn appearance(self) -> Appearance {
        match self {
            Theme::System => Appearance::System,
            Theme::Light => Appearance::Light,
            Theme::Dark => Appearance::Dark,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub theme: Signal<Theme>,
    /// Check every 6 h and after the machine wakes.
    pub check_updates: Signal<bool>,
    /// Show a system notification when the window is closed.
    pub notify_closed: Signal<bool>,
    /// The version whose notice the user dismissed: it is not offered again.
    pub dismissed: Signal<String>,
    /// The version a system notification was already shown for: once per version.
    pub notified: Signal<String>,
    /// Start `svipall serve` when Desk starts, unless something already listens on its port.
    pub serve_with_desk: Signal<bool>,
}

/// Set once launching at login was turned on for the first run, so the app never turns it on
/// again behind the user's back.
pub const LOGIN_DEFAULT_APPLIED: &str = "login_default_applied";

fn flag(key: &str, default: bool) -> bool {
    Storage::get_item(key).map(|v| v == "1").unwrap_or(default)
}

fn save(key: &str, value: String) {
    if let Err(full) = Storage::set_item(key, value) {
        log::warn!("settings not saved: {full}");
    }
}

impl Settings {
    /// Reads the stored values and keeps them stored as they change. Call it where it can own
    /// effects for the app's whole life (the root component).
    pub fn load() -> Settings {
        let s = Settings {
            theme: signal(Theme::parse(
                &Storage::get_item("theme").unwrap_or_default(),
            )),
            check_updates: signal(flag("check_updates", true)),
            notify_closed: signal(flag("notify_closed", true)),
            dismissed: signal(Storage::get_item("dismissed_version").unwrap_or_default()),
            notified: signal(Storage::get_item("notified_version").unwrap_or_default()),
            serve_with_desk: signal(flag("serve_with_desk", false)),
        };
        effect(move || {
            let theme = s.theme.get();
            set_color_scheme(theme.appearance());
            save("theme", theme.as_str().into());
        });
        effect(move || save("check_updates", bit(s.check_updates.get())));
        effect(move || save("notify_closed", bit(s.notify_closed.get())));
        effect(move || save("dismissed_version", s.dismissed.get()));
        effect(move || save("notified_version", s.notified.get()));
        effect(move || save("serve_with_desk", bit(s.serve_with_desk.get())));
        s
    }
}

fn bit(b: bool) -> String {
    if b { "1".into() } else { "0".into() }
}

pub fn mark_login_default_applied() {
    save(LOGIN_DEFAULT_APPLIED, "1".into());
}

pub fn login_default_applied() -> bool {
    Storage::get_item(LOGIN_DEFAULT_APPLIED).is_some()
}

/// Set once the Set up screen was shown by itself on the first run: afterwards it waits in the
/// navigation.
pub const SETUP_OFFERED: &str = "setup_offered";

pub fn setup_offered() -> bool {
    Storage::get_item(SETUP_OFFERED).is_some()
}

pub fn mark_setup_offered() {
    save(SETUP_OFFERED, "1".into());
}

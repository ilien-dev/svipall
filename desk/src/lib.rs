//! Svipall Desk: a reader of the journal svipall writes for every call it serves.
//!
//! The root component owns everything that must outlive the window: the state, the tray, the
//! timers and the update check. The window's content is made each time it opens and dropped when
//! it closes; with the quit mode `explicit` the app keeps running in the tray meanwhile.

/// The app id: Storage, notifications, the single-instance lock and the login item use it.
pub const APP_ID: &str = "dev.illien.svipall.desk";

use login::{launch_at_login, set_launch_at_login};

mod brand;
mod detail;
mod format;
mod install;
mod login;
mod palette;
mod settings;
mod setup;
mod setup_screen;
mod store;
mod traffic;
mod ui;
mod update;
mod update_screen;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_core::desktop::QuitMode;
use nsh_core::element::desktop::{
    MenuItem, current_window, on_reopen, quit, set_quit_mode, set_tray, tray, window as app_window,
};
use nsh_core::notifications::Notification;
use nsh_core::prelude::*;

use crate::brand::{DISPLAY, SANS};
use crate::palette::*;
use crate::settings::Settings;
use crate::store::{Chips, Range, Snapshot};
use crate::ui::*;

/// The crate's set for a TSX entry (`nsh.json` `"rust"`).
#[native_module("svipall/desk")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// Started at login: the tray only, no window.
const BACKGROUND_ARG: &str = "--background";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Traffic,
    Setup,
    Update,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Log,
    Content,
    Json,
}

/// How the page of calls is ordered. The journal lists newest first only, so the other orders
/// sort the page shown, not the whole result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Oldest,
    Slowest,
    MostAttempts,
}

/// The app's state: signals, all `Copy`, owned by the root so they survive the window closing.
#[derive(Clone, Copy)]
pub struct State {
    pub settings: Settings,
    pub shown: Signal<bool>,
    /// The window is on screen: open, not minimized, not hidden. Read from the window itself,
    /// because NSH 0.7.1's `lifecycle()` on Windows reads the hidden host window of a Rust app
    /// and stays `Background` whatever the app's window shows.
    pub seen: Signal<bool>,
    pub screen: Signal<Screen>,
    pub text: Signal<String>,
    pub range: Signal<Range>,
    pub chips: Signal<Chips>,
    pub page: Signal<u32>,
    pub sort: Signal<Sort>,
    pub follow: Signal<bool>,
    pub snapshot: Signal<Option<Rc<Snapshot>>>,
    pub stats: Signal<Option<store::Stats>>,
    pub loading: Signal<bool>,
    pub selected: Signal<Option<i64>>,
    pub detail: Signal<Option<Rc<svipall_journal::Call>>>,
    pub tab: Signal<Tab>,
    pub technical: Signal<bool>,
    pub find: Signal<String>,
    pub report: Signal<Option<update::Report>>,
    pub check_error: Signal<Option<String>>,
    pub checking: Signal<bool>,
    pub last_check: Signal<Option<i64>>,
    pub processes: Signal<Vec<update::Process>>,
    pub toast_closed: Signal<bool>,
    pub launch_at_login: Signal<bool>,
    pub login_error: Signal<Option<String>>,
    /// `Update now` is running.
    pub updating: Signal<bool>,
    /// What the last `Update now` did, or why it stopped.
    pub applied: Signal<Option<Result<update::Applied, String>>>,
    /// The Set up screen: the first install, the harnesses and their installs.
    pub setup: Signal<setup::Model>,
    /// The local REST API, as last read.
    pub rest: Signal<Option<install::Rest>>,
    pub rest_error: Signal<Option<String>>,
    pub key_shown: Signal<bool>,
    /// The root component's owner. A task started from a button runs under it, not under the
    /// button: a button inside a list that the task itself redraws would end the task with it.
    pub root: Owner,
}

impl State {
    /// An update the user has not dismissed.
    pub fn pending_update(&self) -> Option<update::Report> {
        let r = self.report.get()?;
        (r.update_available && r.latest != self.settings.dismissed.get()).then_some(r)
    }

    /// Reloads the journal off the engine thread. A newer request wins over an older one.
    pub fn refresh(&self, stats: bool) {
        thread_local! { static GENERATION: Cell<u64> = const { Cell::new(0) }; }
        let generation = GENERATION.with(|g| {
            g.set(g.get() + 1);
            g.get()
        });
        let q = store::Query {
            text: self.text.get_untracked(),
            range: self.range.get_untracked(),
            chips: self.chips.get_untracked(),
            page: self.page.get_untracked(),
            now_ms: format::now_ms(),
            stats,
        };
        let s = *self;
        s.loading.set(true);
        spawn(async move {
            let Ok(snap) = blocking(move || store::load(&q)).await else {
                return;
            };
            if GENERATION.with(Cell::get) != generation {
                return;
            }
            let had_stats = snap.stats.is_some();
            if let Some(stats) = snap.stats.clone() {
                s.stats.set(Some(stats));
            }
            // New calls arrived on a cheap tick: the medians are stale. Scan for them now, but at
            // most every 10 s, so a busy journal does not turn every tick into a 5,000-call scan.
            thread_local! { static LAST_SCAN: Cell<i64> = const { Cell::new(0) }; }
            let now = format::now_ms();
            if had_stats {
                LAST_SCAN.with(|l| l.set(now));
            }
            let before = s
                .snapshot
                .get_untracked()
                .map(|p| (p.exists, p.totals.total));
            let changed = before != Some((snap.exists, snap.totals.total));
            if !had_stats && changed && now - LAST_SCAN.with(Cell::get) >= 10_000 {
                LAST_SCAN.with(|l| l.set(now));
                s.refresh(true);
                return;
            }
            // Nothing picked yet: the newest call, so the panel is never empty on arrival.
            let first = snap.calls.first().map(|c| c.id);
            s.snapshot.set(Some(Rc::new(snap)));
            if let (None, Some(id)) = (s.selected.get_untracked(), first) {
                s.select(id);
            }
            s.loading.set(false);
        });
    }

    /// Loads the selected call with its content.
    pub fn select(&self, id: i64) {
        let s = *self;
        s.selected.set(Some(id));
        s.find.set(String::new());
        spawn(async move {
            let Ok(Ok(call)) = blocking(move || store::get(id)).await else {
                return;
            };
            if s.selected.get_untracked() == Some(id) {
                s.detail.set(call.map(Rc::new));
            }
        });
    }

    /// Changes what is filtered and goes back to the first page.
    pub fn narrow(&self, f: impl FnOnce(&mut Chips)) {
        self.chips.update(f);
        self.page.set(0);
    }

    /// Runs `svipall update --check` and tells the user once about a new version.
    pub fn check_updates(&self) {
        if self.checking.get_untracked() {
            return;
        }
        let s = *self;
        s.checking.set(true);
        spawn(async move {
            let result = blocking(update::check)
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            s.checking.set(false);
            s.last_check.set(Some(format::now_ms()));
            match result {
                Ok(report) => {
                    s.check_error.set(None);
                    s.report.set(Some(report));
                    s.notify_if_closed();
                }
                Err(e) => s.check_error.set(Some(e)),
            }
        });
    }

    /// The window shows the toast itself; with it closed, a system notification, once per version.
    fn notify_if_closed(&self) {
        let Some(r) = self.pending_update() else {
            return;
        };
        let s = self.settings;
        if self.shown.get_untracked()
            || !s.notify_closed.get_untracked()
            || s.notified.get_untracked() == r.latest
        {
            return;
        }
        s.notified.set(r.latest.clone());
        let n = Notification::new(
            "update",
            t!("notify.title", version = r.latest),
            t!("notify.body", current = r.current),
        );
        let shown = show_notification(n);
        spawn(async move {
            if !shown.await {
                log::warn!("the system did not take the update notification");
            }
        });
    }

    /// Runs what the report says is behind, then checks again. Nothing is closed: a running
    /// svipall keeps the old build until its harness restarts.
    pub fn update_now(&self) {
        let Some(r) = self.report.get_untracked() else {
            return;
        };
        if self.updating.get_untracked() {
            return;
        }
        let s = *self;
        let plan = update::plan(&r);
        s.updating.set(true);
        s.applied.set(None);
        self.bg(async move {
            let result = blocking(move || update::apply(plan))
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
            s.updating.set(false);
            s.applied.set(Some(result));
            s.check_updates();
            s.refresh_processes();
        });
    }

    pub fn refresh_processes(&self) {
        let s = *self;
        spawn(async move {
            if let Ok(list) = blocking(update::processes).await {
                s.processes.set(list);
            }
        });
    }

    pub fn open_window(&self, screen: Option<Screen>) {
        if let Some(screen) = screen {
            self.go(screen);
        }
        self.shown.set(true);
    }

    /// Runs `task` for as long as the app runs, whatever started it.
    fn bg(&self, task: impl std::future::Future<Output = ()> + 'static) {
        self.root.run(|| {
            spawn(task);
        });
    }

    /// Shows a screen, reading what it shows when it needs it.
    pub fn go(&self, screen: Screen) {
        self.screen.set(screen);
        match screen {
            Screen::Update => self.refresh_processes(),
            Screen::Setup => {
                if self.setup.get_untracked().phase == setup::Phase::Idle {
                    self.detect_harnesses();
                }
                self.refresh_rest();
            }
            Screen::Traffic => {}
        }
    }

    /// Asks the CLI which harnesses are here. Not while an install runs.
    pub fn detect_harnesses(&self) {
        let m = self.setup.get_untracked();
        if m.installing() || matches!(m.bootstrap, setup::Bootstrap::Installing(_)) {
            return;
        }
        let s = *self;
        s.setup.update(setup::Model::start_detect);
        s.bg(async move {
            let found = blocking(|| {
                let cli = update::find_cli();
                let detection = match &cli {
                    Some(path) => setup::detect_with(path),
                    None => Err(setup::Failure::NotFound),
                };
                (cli.map(|p| p.display().to_string()), detection)
            })
            .await;
            let (cli, detection) =
                found.unwrap_or_else(|e| (None, Err(setup::Failure::Failed(e.to_string()))));
            s.setup.update(|m| {
                m.cli = cli;
                m.detected(detection);
            });
        });
    }

    /// Installs into every harness ticked, one after the other.
    pub fn install_selected(&self) {
        self.setup.update(setup::Model::queue_selected);
        self.pump();
    }

    /// Moves an installed harness to another method.
    pub fn switch_method(&self, id: &str, method: &str) {
        self.setup.update(|m| m.switch(id, method));
        self.pump();
    }

    /// Runs the next queued install; each one starts the next as it ends.
    fn pump(&self) {
        let mut next = None;
        self.setup.update(|m| next = m.next());
        let Some((id, method)) = next else {
            return;
        };
        let s = *self;
        s.bg(async move {
            let harness = id.clone();
            let result = blocking(move || setup::install(&harness, method.as_deref()))
                .await
                .unwrap_or_else(|e| Err(setup::Failure::Failed(e.to_string())));
            s.setup.update(|m| m.finished(&id, result));
            s.pump();
        });
    }

    /// No svipall here: runs the release installer, then goes on to what it was installed for.
    pub fn install_cli(&self, goal: setup::Goal) {
        let mut started = false;
        self.setup.update(|m| started = m.choose(goal));
        if !started {
            return;
        }
        let s = *self;
        let log = Arc::new(Mutex::new(Vec::new()));
        let shared = log.clone();
        s.bg(async move {
            let job = blocking(move || install::install_binaries(shared));
            let mut seen = 0;
            let drain = |seen: &mut usize| {
                let lines: Vec<String> = {
                    let all = log.lock().unwrap_or_else(|e| e.into_inner());
                    all[*seen..].to_vec()
                };
                *seen += lines.len();
                if !lines.is_empty() {
                    s.setup.update(|m| m.log_lines(lines));
                }
            };
            while !job.is_finished() {
                timer(Duration::from_millis(250)).await;
                drain(&mut seen);
            }
            let result = job.await.unwrap_or_else(|e| Err(e.to_string()));
            drain(&mut seen);
            s.setup.update(|m| m.installed(result));
            match s.setup.get_untracked().phase {
                setup::Phase::Detecting => s.detect_harnesses(),
                setup::Phase::Installed(_) => s.refresh_rest(),
                _ => {}
            }
        });
    }

    pub fn refresh_rest(&self) {
        let s = *self;
        s.bg(async move {
            if let Ok(r) = blocking(install::rest_status).await {
                s.rest.set(Some(r));
            }
        });
    }

    /// Starts or stops the `svipall serve` Desk runs.
    pub fn serve(&self, start: bool) {
        let s = *self;
        s.bg(async move {
            let result = blocking(move || {
                if start {
                    install::start_serve()
                } else {
                    install::stop_serve();
                    Ok(())
                }
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            s.rest_error.set(result.err());
            s.refresh_rest();
        });
    }

    /// Turns launching at login on or off, then reads back what the system holds.
    pub fn set_login(&self, enabled: bool) {
        let s = *self;
        spawn(async move {
            match set_launch_at_login(enabled).await {
                Ok(()) => s.login_error.set(None),
                Err(e) => s.login_error.set(Some(e.to_string())),
            }
            s.launch_at_login.set(launch_at_login().await);
        });
    }
}

/// English and Spanish, compiled in. The language follows the system's preferred languages
/// (NSH picks the first one the app has); `SVIPALL_DESK_LANG=es` (or `en`) overrides it.
fn install_translations() {
    let map: HashMap<String, HashMap<String, String>> =
        serde_json::from_str(include_str!("strings.json")).expect("strings.json is valid");
    add_translations(map);
    if let Some(lang) = std::env::var("SVIPALL_DESK_LANG")
        .ok()
        .and_then(|l| nsh_core::platform::Locale::parse(&l))
    {
        set_locale(Some(lang));
    }
}

/// The application root: the tray, the timers and the one window.
#[component]
pub fn App() -> impl IntoElement {
    install_translations();
    brand::register_fonts();
    set_quit_mode(QuitMode::Explicit);

    let background = std::env::args().any(|a| a == BACKGROUND_ARG);
    let state = State {
        settings: Settings::load(),
        shown: signal(!background),
        seen: signal(false),
        screen: signal(Screen::Traffic),
        text: signal(String::new()),
        range: signal(Range::Day1),
        chips: signal(Chips::default()),
        page: signal(0),
        sort: signal(Sort::Newest),
        follow: signal(true),
        snapshot: signal(None),
        stats: signal(None),
        loading: signal(false),
        selected: signal(None),
        detail: signal(None),
        tab: signal(Tab::Summary),
        technical: signal(false),
        find: signal(String::new()),
        report: signal(None),
        check_error: signal(None),
        checking: signal(false),
        last_check: signal(None),
        processes: signal(Vec::new()),
        toast_closed: signal(false),
        launch_at_login: signal(false),
        login_error: signal(None),
        updating: signal(false),
        applied: signal(None),
        setup: signal(setup::Model::default()),
        rest: signal(None),
        rest_error: signal(None),
        key_shown: signal(false),
        root: Owner::current(),
    };
    let s = state;

    // The journal: again whenever what is asked changes, and every 2 s while followed and seen.
    effect(move || {
        let _ = (s.text.get(), s.range.get(), s.chips.get(), s.page.get());
        untracked(|| s.refresh(true));
    });
    let ticks = Rc::new(Cell::new(0_u32));
    set_interval(Duration::from_secs(2), move || {
        let visible = s.shown.get_untracked() && s.seen.get_untracked();
        if s.follow.get_untracked() && visible {
            ticks.set(ticks.get() + 1);
            // The medians scan up to 5000 calls: every 30 s, not every tick.
            s.refresh(ticks.get().is_multiple_of(15));
        }
    });

    // Updates: at start, every 6 h, and after each wake from sleep.
    if s.settings.check_updates.get_untracked() {
        s.check_updates();
    }
    set_interval(Duration::from_secs(6 * 3600), move || {
        if s.settings.check_updates.get_untracked() {
            s.check_updates();
        }
    });
    effect(move || {
        if wake_count() > 0 && untracked(|| s.settings.check_updates.get()) {
            untracked(|| s.check_updates());
        }
    });

    // Set up: what is installed where, for the navigation's mark and the tray; shown by itself the
    // first time the window opens (a login start shows it once the window is opened).
    s.detect_harnesses();
    effect(move || {
        if s.shown.get() && !settings::setup_offered() {
            settings::mark_setup_offered();
            untracked(|| s.go(Screen::Setup));
        }
    });
    // With no svipall at all, the install comes first: once per run of Desk, when the window
    // shows and the detection has said so. "Not now" holds until Desk starts again.
    let offered_install = Rc::new(Cell::new(false));
    effect(move || {
        let missing = s.setup.get().phase == setup::Phase::Missing;
        if missing && s.shown.get() && !offered_install.get() {
            offered_install.set(true);
            untracked(|| s.go(Screen::Setup));
        }
    });
    if s.settings.serve_with_desk.get_untracked() {
        s.serve(true);
    }
    set_interval(Duration::from_secs(5), move || {
        if s.shown.get_untracked() && s.screen.get_untracked() == Screen::Setup {
            s.refresh_rest();
        }
    });

    // Processes: for the header's count and the update screen.
    s.refresh_processes();
    set_interval(Duration::from_secs(60), move || {
        if s.shown.get_untracked() {
            s.refresh_processes();
        }
    });

    // Launching at login: on by default the first time, then the user's choice.
    spawn(async move {
        if !settings::login_default_applied() && set_launch_at_login(true).await.is_ok() {
            settings::mark_login_default_applied();
        }
        s.launch_at_login.set(launch_at_login().await);
    });

    // Asked to show itself: a second launch, the OS, a press on the notification.
    on_reopen(move || s.open_window(None));
    spawn(async move {
        loop {
            let _ = next_second_instance().await;
            s.open_window(None);
        }
    });
    spawn(async move {
        loop {
            let _ = next_notification_press().await;
            s.open_window(Some(Screen::Update));
        }
    });

    // The tray follows the login setting, the update found and the language.
    effect(move || {
        let login = s.launch_at_login.get();
        let pending = s.pending_update();
        let needs_setup = s.setup.get().needs_setup();
        let mut items = vec![
            MenuItem::new(t!("tray.open")).on_select(move || s.open_window(Some(Screen::Traffic))),
            MenuItem::new(if needs_setup {
                t!("tray.install")
            } else {
                t!("tray.setup")
            })
            .on_select(move || s.open_window(Some(Screen::Setup))),
        ];
        if let Some(r) = pending {
            items.push(
                MenuItem::new(t!("tray.update_to", version = r.latest))
                    .on_select(move || s.open_window(Some(Screen::Update))),
            );
        }
        items.push(MenuItem::new(t!("tray.check")).on_select(move || s.check_updates()));
        items.push(MenuItem::separator());
        items.push(
            MenuItem::new(t!("tray.login"))
                .checked(login)
                .on_select(move || s.set_login(!login)),
        );
        items.push(MenuItem::new(t!("tray.quit")).on_select(quit));
        set_tray(
            tray()
                .icon(brand::tray_icon())
                .tooltip("Svipall Desk")
                .on_click(move |_| s.open_window(None))
                .menu(items),
        );
    });

    app_window()
        .id("main")
        .title("Svipall Desk")
        .default_size(size(px(1440.0), px(920.0)))
        .open(s.shown)
        .on_open_change(move |e| s.shown.set(e.open))
        .content(move || root(s))
}

/// The window's content.
fn root(s: State) -> impl IntoElement {
    let win = current_window();
    effect(move || {
        let on_screen = win.state().is_some_and(|w| w.visible && !w.minimized);
        s.seen.set(on_screen);
    });
    cleanup(move || s.seen.set(false));
    view()
        .flex_1()
        .bg(BG)
        .text_color(TX)
        .font_family(SANS)
        .child(header(s))
        .child(
            scroll().flex_1().child(
                column()
                    .test_id("content")
                    .px(px(28.0))
                    .pt(px(4.0))
                    .pb(px(40.0))
                    .gap(px(16.0))
                    .child(dynamic(move || match s.screen.get() {
                        Screen::Traffic => traffic::screen(s).into_element(),
                        Screen::Setup => setup_screen::screen(s).into_element(),
                        Screen::Update => update_screen::screen(s).into_element(),
                    })),
            ),
        )
        .child(when(
            move || {
                s.screen.get() != Screen::Update
                    && !s.toast_closed.get()
                    && s.pending_update().is_some()
            },
            move || toast(s),
        ))
}

/// The widest the header and the screens grow: past it, an ultra-wide window adds margin, not
/// longer lines and emptier rows.
const MAX_WIDTH: f32 = 1440.0;

/// A full-width view held to [`MAX_WIDTH`] and centered in the window.
fn column() -> View {
    view().w_full().max_w(px(MAX_WIDTH)).self_center()
}

fn header(s: State) -> impl IntoElement {
    column()
        .test_id("header")
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .px(px(28.0))
        .py(px(14.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(logo(34.0))
                .child(
                    text("SVIPALL")
                        .font_family(DISPLAY)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(22.0))
                        .letter_spacing(px(0.9)),
                )
                .child(
                    view()
                        .pl(px(10.0))
                        .border_l_1()
                        .border_color(LN2)
                        .child(cap("Desk")),
                ),
        )
        .child(
            view()
                .role(AccessibilityRole::Tablist)
                .label(t!("nav.label"))
                .flex_row()
                .gap(px(4.0))
                .p(px(4.0))
                .border_1()
                .border_color(LN)
                .rounded(px(12.0))
                .bg(PN)
                .child(segment(
                    move || t!("nav.traffic"),
                    move || s.screen.get() == Screen::Traffic,
                    move || s.go(Screen::Traffic),
                ))
                .child(
                    // While nothing of svipall is installed, the way to install it stands out.
                    segment(
                        move || {
                            if s.setup.get().needs_setup() {
                                t!("nav.install")
                            } else {
                                t!("nav.setup")
                            }
                        },
                        move || s.screen.get() == Screen::Setup,
                        move || s.go(Screen::Setup),
                    )
                    .gap(px(8.0))
                    .border_1()
                    .border_color(move || {
                        if s.setup.get().needs_setup() && s.screen.get() != Screen::Setup {
                            RED
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .child(when(
                        move || s.setup.get().needs_setup(),
                        || view().w(px(7.0)).h(px(7.0)).rounded_full().bg(RED),
                    )),
                )
                .child(
                    segment(
                        move || t!("nav.update"),
                        move || s.screen.get() == Screen::Update,
                        move || s.go(Screen::Update),
                    )
                    .gap(px(8.0))
                    .child(dynamic(move || {
                        s.pending_update().map(|r| {
                            mono(r.latest, 11.0)
                                .text_color(RED_TEXT)
                                .bg(RED_SOFT)
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                        })
                    })),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .child(
                    text(move || {
                        let n = s
                            .processes
                            .get()
                            .iter()
                            .filter(|p| p.image.to_ascii_lowercase().starts_with("svipall-mcp"))
                            .count();
                        t!("header.sessions", count = n)
                    })
                    .text_size(px(13.0))
                    .text_color(TX2),
                )
                .child(
                    button(
                        move || t!(s.settings.theme.get().key()),
                        move || s.settings.theme.update(|t| *t = t.next()),
                    )
                    .label(move || t!("theme.toggle", theme = t!(s.settings.theme.get().key()))),
                ),
        )
}

/// The in-app notice of a new version, bottom right.
fn toast(s: State) -> impl IntoElement {
    let r = s.pending_update().unwrap_or_default();
    let latest = r.latest.clone();
    view()
        .role(AccessibilityRole::Alert)
        .absolute()
        .right(px(24.0))
        .bottom(px(24.0))
        .w(px(360.0))
        .p(px(16.0))
        .gap(px(12.0))
        .rounded(px(14.0))
        .bg(PN)
        .border_1()
        .border_color(LN2)
        .shadow([BoxShadow {
            offset_x: px(0.0),
            offset_y: px(24.0),
            blur: px(48.0),
            spread: px(0.0),
            color: rgba(0x00000060).into(),
            inset: false,
        }])
        .child(
            view()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .child(logo(34.0))
                .child(
                    view()
                        .flex_1()
                        .gap(px(4.0))
                        .child(
                            text(t!("toast.title", version = r.latest))
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            text(t!("toast.body", current = r.current))
                                .text_size(px(13.0))
                                .line_height(nsh_core::LineHeight::Multiple(1.45))
                                .text_color(TX2),
                        ),
                )
                .child(
                    view()
                        .role(AccessibilityRole::Button)
                        .label(t!("toast.close"))
                        .cursor_pointer()
                        .p(px(6.0))
                        .on_press(move || s.toast_closed.set(true))
                        .child(text("\u{2715}").text_size(px(13.0)).text_color(TX2)),
                ),
        )
        .child(
            view()
                .flex_row()
                .justify_end()
                .gap(px(8.0))
                .child(button(t!("toast.later"), move || {
                    s.settings.dismissed.set(latest.clone())
                }))
                .child(primary(t!("toast.update"), move || {
                    s.screen.set(Screen::Update)
                })),
        )
}

/// Used by the screens: a mono caption in the red text color.
pub(crate) fn red_cap(label: impl IntoReactive<SharedString>) -> Text {
    cap(label).text_color(RED_TEXT)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    /// Every key the code asks for exists in English and in Spanish, and the two have the same set.
    #[test]
    fn every_key_is_translated_in_both_languages() {
        let map: HashMap<String, HashMap<String, String>> =
            serde_json::from_str(include_str!("strings.json")).unwrap();
        let en: BTreeSet<_> = map["en"].keys().cloned().collect();
        let es: BTreeSet<_> = map["es"].keys().cloned().collect();
        assert_eq!(en, es, "English and Spanish differ");
        let sources = [
            include_str!("lib.rs"),
            include_str!("traffic.rs"),
            include_str!("detail.rs"),
            include_str!("update_screen.rs"),
            include_str!("store.rs"),
            include_str!("settings.rs"),
            include_str!("setup.rs"),
            include_str!("setup_screen.rs"),
            include_str!("install.rs"),
        ];
        let mut missing = Vec::new();
        for src in sources {
            for (i, _) in src.match_indices('"') {
                let rest = &src[i + 1..];
                let Some(end) = rest.find('"') else { continue };
                let key = &rest[..end];
                // A key: dotted, lower case, not a file name nor one of the prefixes below.
                let looks_like_key = key.contains('.')
                    && !key.ends_with('.')
                    && !key.ends_with(".rs")
                    && key.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'
                    })
                    && [
                        "nav.",
                        "kpi.",
                        "range.",
                        "facet.",
                        "result.",
                        "calls.",
                        "sort.",
                        "col.",
                        "pager.",
                        "detail.",
                        "tab.",
                        "reach.",
                        "log.",
                        "content.",
                        "json.",
                        "toast.",
                        "notify.",
                        "tray.",
                        "update.",
                        "theme.",
                        "empty.",
                        "search.",
                        "filters.",
                        "header.",
                        "who.",
                        "model.",
                        "delivered.",
                        "setup.",
                    ]
                    .iter()
                    .any(|p| key.starts_with(p));
                if looks_like_key && !en.contains(key) {
                    missing.push(key.to_string());
                }
            }
        }
        for key in crate::setup::KIND_KEYS {
            if !en.contains(key) {
                missing.push(key.to_string());
            }
        }
        for tier in crate::store::TIERS {
            if !en.contains(&format!("tier.{tier}")) {
                missing.push(format!("tier.{tier}"));
            }
        }
        assert!(
            missing.is_empty(),
            "keys without a translation: {missing:?}"
        );
    }
}

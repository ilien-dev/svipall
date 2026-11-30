//! The Update screen: installed against available, what will close, how the user is told.
//!
//! "Update now" runs `svipall update` for the binary and the skills copied by hand, and Claude
//! Code's `plugin update` for its plugin. The command the CLI gave stays on screen to run by hand.

use nsh_core::LineHeight;
use nsh_core::prelude::*;

use crate::palette::*;
use crate::ui::*;
use crate::{Screen, State, format, red_cap};

pub fn screen(s: State) -> impl IntoElement {
    view()
        .gap(px(20.0))
        .child(status_line(s))
        .child(dynamic(move || match s.report.get() {
            None => not_checked(s).into_element(),
            Some(r) => view()
                .gap(px(20.0))
                .child(hero(&r))
                .child(when(r.update_available, move || warning(s)))
                .child(harnesses(&r))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_start()
                        .gap(px(20.0))
                        .child(
                            install(s, &r)
                                .flex_grow(1.0)
                                .basis(px(560.0))
                                .min_w(px(0.0)),
                        )
                        .child(notices(s).flex_grow(1.0).basis(px(340.0))),
                )
                .child(actions(s, &r))
                .into_element(),
        }))
}

fn status_line(s: State) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(10.0))
        .child(
            mono(
                move || {
                    if s.checking.get() {
                        return t!("update.checking");
                    }
                    match (s.last_check.get(), s.check_error.get()) {
                        (_, Some(e)) => t!("update.failed", error = e),
                        (Some(at), None) => t!(
                            "update.last",
                            minutes = format::ago_minutes(at, format::now_ms())
                        ),
                        (None, None) => t!("update.never"),
                    }
                },
                12.0,
            )
            .text_color(move || {
                if s.check_error.get().is_some() {
                    RED_TEXT
                } else {
                    TX3
                }
            }),
        )
        .child(button(t!("update.check_now"), move || s.check_updates()))
}

fn not_checked(s: State) -> impl IntoElement {
    panel()
        .p(px(24.0))
        .gap(px(8.0))
        .child(
            text(t!("update.none_title"))
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || {
                s.check_error
                    .get()
                    .unwrap_or_else(|| t!("update.none_body"))
            })
            .text_size(px(14.0))
            .text_color(TX2),
        )
}

fn hero(r: &crate::update::Report) -> impl IntoElement {
    let behind = r.behind().count();
    let (kicker, title, body) = if r.update_available {
        (t!("update.kicker"), t!("update.title"), t!("update.body"))
    } else if behind > 0 {
        (
            t!("update.behind_kicker"),
            t!("update.behind_title", n = behind),
            t!("update.behind_body", version = r.current),
        )
    } else {
        (
            t!("update.current_kicker"),
            t!("update.current_title", version = r.current),
            t!("update.current_body"),
        )
    };
    let version = |label: String, v: String, red: bool| {
        view()
            .gap(px(6.0))
            .child(if red { red_cap(label) } else { cap(label) })
            .child(mono(v, 26.0).text_color(if red { TX } else { TX2 }))
    };
    view()
        .flex_row()
        .flex_wrap()
        .items_end()
        .justify_between()
        .gap(px(28.0))
        .pt(px(10.0))
        .child(
            view()
                .gap(px(10.0))
                .max_w(px(660.0))
                .child(red_cap(kicker))
                .child(
                    text(title)
                        .role(AccessibilityRole::Header)
                        .text_size(px(38.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(LineHeight::Multiple(1.1)),
                )
                .child(
                    text(body)
                        .text_size(px(16.0))
                        .line_height(LineHeight::Multiple(1.55))
                        .text_color(TX2),
                ),
        )
        .child(
            panel()
                .flex_row()
                .items_center()
                .gap(px(18.0))
                .px(px(22.0))
                .py(px(18.0))
                .child(version(t!("update.installed"), r.current.clone(), false))
                .child(text("\u{2192}").text_size(px(20.0)).text_color(TX3))
                .child(version(t!("update.available"), r.latest.clone(), true)),
        )
}

/// What will close while updating.
fn warning(s: State) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Alert)
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(20.0))
        .px(px(20.0))
        .py(px(18.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(ALERT_LN)
        .bg(ALERT_BG)
        .child(text("\u{26a0}").text_size(px(22.0)).text_color(RED_TEXT))
        .child(
            view()
                .flex_grow(1.0)
                .basis(px(380.0))
                .gap(px(6.0))
                .child(
                    text(move || t!("update.warn_title", n = s.processes.get().len()))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text(t!("update.warn_body"))
                        .text_size(px(14.0))
                        .line_height(LineHeight::Multiple(1.55)),
                ),
        )
        .child(
            view()
                .flex_grow(1.0)
                .basis(px(340.0))
                .gap(px(6.0))
                .child(dynamic(move || {
                    let list = s.processes.get();
                    if list.is_empty() {
                        return vec![
                            text(t!("update.no_processes"))
                                .text_size(px(13.0))
                                .text_color(TX2)
                                .into_element(),
                        ];
                    }
                    list.into_iter()
                        .map(|p| {
                            let who = if p.own {
                                t!("update.this_app")
                            } else {
                                format!("{} \u{b7} pid {}", p.image, p.pid)
                            };
                            let state = if p.own {
                                t!("update.reopens")
                            } else {
                                t!("update.will_close")
                            };
                            view()
                                .flex_row()
                                .justify_between()
                                .gap(px(12.0))
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(PN)
                                .child(text(who).text_size(px(13.0)))
                                .child(mono(state, 12.0).text_color(if p.own {
                                    TX2
                                } else {
                                    RED_TEXT
                                }))
                                .into_element()
                        })
                        .collect()
                }))
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .child(button(t!("update.rescan"), move || s.refresh_processes())),
                ),
        )
}

/// The install channel and the command for it, and the release.
fn install(s: State, r: &crate::update::Report) -> View {
    let command = r.install_command.clone();
    let to_copy = command.clone();
    let url = r.release_url.clone();
    panel()
        .p(px(18.0))
        .gap(px(12.0))
        .child(
            text(t!("update.install_title"))
                .role(AccessibilityRole::Header)
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(field(
                    t!("update.channel"),
                    if r.channel.is_empty() {
                        "-".into()
                    } else {
                        r.channel.clone()
                    },
                    true,
                ))
                .child(field(t!("update.installed"), r.current.clone(), true))
                .child(field(t!("update.available"), r.latest.clone(), true)),
        )
        .child(cap(t!("update.command")))
        .child(
            view()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(BG)
                .border_1()
                .border_color(LN)
                .child(
                    mono(
                        if command.is_empty() {
                            "-".to_string()
                        } else {
                            command
                        },
                        12.0,
                    )
                    .select_text(),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .child(button(t!("update.copy"), move || {
                    copy(to_copy.clone());
                }))
                .child(when(!url.is_empty(), move || {
                    let url = url.clone();
                    button(t!("update.release"), move || {
                        open_link(url.clone());
                    })
                })),
        )
        .child(when(r.note.is_some(), {
            let note = r.note.clone().unwrap_or_default();
            move || text(note.clone()).text_size(px(13.0)).text_color(TX2)
        }))
        .child(dynamic(move || outcome(s)))
}

/// What `Update now` is doing, did, or why it stopped.
fn outcome(s: State) -> Option<View> {
    let (title, lines, failed) = if s.updating.get() {
        (t!("update.running"), vec![t!("update.running_body")], false)
    } else {
        match s.applied.get()? {
            Ok(done) => {
                let mut lines = Vec::new();
                if let Some(version) = done.version {
                    lines.push(t!("update.done_version", version = version));
                }
                if done.plugin {
                    lines.push(t!("update.done_plugin"));
                }
                lines.push(t!("update.done_restart"));
                (t!("update.done_cap"), lines, false)
            }
            Err(e) => (
                t!("update.failed_cap"),
                vec![e, t!("update.failed_body")],
                true,
            ),
        }
    };
    Some(
        view()
            .role(AccessibilityRole::Alert)
            .gap(px(6.0))
            .p(px(12.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(if failed { RED } else { LN2 })
            .child(if failed { red_cap(title) } else { cap(title) })
            .children(lines.into_iter().map(|line| {
                text(line)
                    .text_size(px(13.0))
                    .line_height(LineHeight::Multiple(1.5))
            })),
    )
}

/// How the app tells the user about new versions.
fn notices(s: State) -> View {
    let st = s.settings;
    panel()
        .role(AccessibilityRole::Summary)
        .label(t!("update.notices"))
        .px(px(18.0))
        .pt(px(6.0))
        .pb(px(8.0))
        .child(cap(t!("update.notices")).py(px(10.0)))
        .child(check_row(
            t!("update.opt_check"),
            st.check_updates,
            move |v| st.check_updates.set(v),
        ))
        .child(check_row(
            t!("update.opt_login"),
            s.launch_at_login,
            move |v| s.set_login(v),
        ))
        .child(check_row(
            t!("update.opt_notify"),
            st.notify_closed,
            move |v| st.notify_closed.set(v),
        ))
        .child(dynamic(move || {
            s.login_error.get().map(|e| {
                text(t!("update.login_error", error = e))
                    .text_size(px(12.0))
                    .text_color(RED_TEXT)
                    .pb(px(8.0))
            })
        }))
}

fn actions(s: State, r: &crate::update::Report) -> impl IntoElement {
    let latest = r.latest.clone();
    view()
        .flex_row()
        .flex_wrap()
        .justify_end()
        .gap(px(10.0))
        .pt(px(12.0))
        .border_t_1()
        .border_color(LN)
        .child(button(t!("update.later"), move || {
            s.settings.dismissed.set(latest.clone());
            s.screen.set(Screen::Traffic);
        }))
        .child(when(r.needs_update(), move || {
            primary(
                move || {
                    if s.updating.get() {
                        t!("update.running")
                    } else {
                        t!("update.now")
                    }
                },
                move || s.update_now(),
            )
        }))
}

/// Every harness that has svipall, the version it runs and what an update does to it, then the
/// list of exactly what `Update now` changes.
fn harnesses(r: &crate::update::Report) -> View {
    let mut will: Vec<String> = Vec::new();
    if r.update_available {
        will.push(t!("update.executable"));
    }
    will.extend(r.behind().map(|i| i.harness.clone()));
    let summary = if will.is_empty() {
        t!("update.none_behind")
    } else {
        t!("update.will_update", list = will.join(", "))
    };
    let rows: Vec<View> = r
        .installations
        .iter()
        .map(|i| {
            let (state, red) = match i.outdated {
                None => (t!("update.h_unknown"), false),
                Some(false) => (t!("update.h_current"), false),
                Some(true) if i.is_plugin() => (t!("update.h_plugin"), true),
                Some(true) => (t!("update.h_updates"), true),
            };
            let version = i.version.clone().unwrap_or_else(|| t!("update.h_older"));
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(if red { RED } else { LN })
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            text(i.harness.clone())
                                .text_size(px(14.0))
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(mono(i.kind.clone(), 12.0).text_color(TX3)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(14.0))
                        .child(mono(version, 12.0).text_color(TX2))
                        .child(mono(state, 12.0).text_color(if red { RED_TEXT } else { TX2 })),
                )
        })
        .collect();
    let empty = rows.is_empty();
    panel()
        .p(px(18.0))
        .gap(px(10.0))
        .child(
            text(t!("update.harnesses"))
                .role(AccessibilityRole::Header)
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(when(empty, || {
            text(t!("update.no_harness"))
                .text_size(px(13.0))
                .text_color(TX2)
        }))
        .children(rows)
        .child(
            text(summary)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if will.is_empty() { TX2 } else { TX }),
        )
}

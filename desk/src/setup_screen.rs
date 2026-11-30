//! The Set up screen: with no svipall on the machine, the first install and what it is for; then
//! the harnesses on this machine, whether svipall is in each and how, and an install into the ones
//! picked; and the local REST API. Shown once on the first run, then reached from the navigation
//! and the tray.

use nsh_core::Checked;
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use crate::palette::*;
use crate::setup::{self, Bootstrap, Goal, Phase, Progress, Row};
use crate::ui::*;
use crate::{Screen, State, red_cap};

/// Where a person learns the other ways to install svipall.
const INSTALL_DOCS: &str = "https://github.com/illien-dev/svipall/blob/main/docs/install.md";
const REST_DOCS: &str = "https://github.com/illien-dev/svipall/blob/main/docs/rest.md";

pub fn screen(s: State) -> impl IntoElement {
    view()
        .gap(px(20.0))
        .child(hero(s))
        .child(dynamic(move || match s.setup.get().phase {
            Phase::Idle | Phase::Detecting => searching().into_element(),
            Phase::Missing => bootstrap(s).into_element(),
            Phase::Installed(goal) => installed(s, goal).into_element(),
            Phase::Failed(e) => failed(s, e).into_element(),
            Phase::Ready => list(s).into_element(),
        }))
        .child(dynamic(move || {
            matches!(s.setup.get().phase, Phase::Ready | Phase::Failed(_)).then(|| rest_panel(s))
        }))
}

fn hero(s: State) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_end()
        .justify_between()
        .gap(px(20.0))
        .pt(px(10.0))
        .child(
            view()
                .gap(px(10.0))
                .max_w(px(720.0))
                .child(red_cap(t!("setup.kicker")))
                .child(
                    text(move || {
                        if s.setup.get().phase == Phase::Missing {
                            t!("setup.missing_title")
                        } else {
                            t!("setup.title")
                        }
                    })
                    .role(AccessibilityRole::Header)
                    .text_size(px(38.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(LineHeight::Multiple(1.1)),
                )
                .child(
                    text(move || {
                        if s.setup.get().phase == Phase::Missing {
                            t!("setup.missing_body")
                        } else {
                            t!("setup.body")
                        }
                    })
                    .text_size(px(16.0))
                    .line_height(LineHeight::Multiple(1.55))
                    .text_color(TX2),
                )
                .child(dynamic(move || {
                    s.setup.get().cli.map(|path| {
                        mono(t!("setup.using", path = path), 12.0)
                            .text_color(TX3)
                            .select_text()
                    })
                })),
        )
        .child(dynamic(move || {
            let m = s.setup.get();
            let busy = matches!(m.phase, Phase::Detecting)
                || matches!(m.bootstrap, Bootstrap::Installing(_))
                || m.installing();
            (!busy && m.phase != Phase::Missing)
                .then(|| button(t!("setup.detect_again"), move || s.detect_harnesses()))
        }))
}

fn searching() -> impl IntoElement {
    panel().p(px(24.0)).child(
        text(t!("setup.detecting"))
            .text_size(px(15.0))
            .text_color(TX2),
    )
}

/// No svipall anywhere: what to install it for, or not now.
fn bootstrap(s: State) -> impl IntoElement {
    let m = s.setup.get_untracked();
    let mut v = view().gap(px(16.0));
    match &m.bootstrap {
        Bootstrap::Installing(_) => {
            return v.child(
                panel()
                    .role(AccessibilityRole::Summary)
                    .p(px(20.0))
                    .gap(px(12.0))
                    .child(red_cap(t!("setup.installing_cli")))
                    .child(
                        text(t!("setup.installing_cli_body"))
                            .text_size(px(14.0))
                            .text_color(TX2),
                    )
                    .child(log_box(s)),
            );
        }
        Bootstrap::Failed(_, e) => {
            v = v.child(
                panel()
                    .role(AccessibilityRole::Alert)
                    .p(px(20.0))
                    .gap(px(10.0))
                    .border_color(ALERT_LN)
                    .bg(ALERT_BG)
                    .child(red_cap(t!("setup.install_cli_failed")))
                    .child(mono(e.clone(), 12.0).text_color(RED_TEXT).select_text())
                    .child(log_box(s)),
            );
        }
        Bootstrap::Choose => {}
    }
    let option = |title: String, body: String, action: View| {
        panel()
            .flex_grow(1.0)
            .basis(px(260.0))
            .p(px(18.0))
            .gap(px(10.0))
            .child(
                text(title)
                    .role(AccessibilityRole::Header)
                    .text_size(px(17.0))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                text(body)
                    .flex_1()
                    .text_size(px(13.0))
                    .line_height(LineHeight::Multiple(1.5))
                    .text_color(TX2),
            )
            .child(view().flex_row().child(action))
    };
    v.child(
        view()
            .flex_row()
            .flex_wrap()
            .items_stretch()
            .gap(px(16.0))
            .child(
                option(
                    t!("setup.goal_harnesses"),
                    t!("setup.goal_harnesses_body"),
                    primary(t!("setup.goal_harnesses_go"), move || {
                        s.install_cli(Goal::Harnesses)
                    }),
                )
                .border_color(RED),
            )
            .child(option(
                t!("setup.goal_cli"),
                t!("setup.goal_cli_body"),
                button(t!("setup.goal_cli_go"), move || {
                    s.install_cli(Goal::CliOnly)
                }),
            ))
            .child(option(
                t!("setup.goal_rest"),
                t!("setup.goal_rest_body"),
                button(t!("setup.goal_rest_go"), move || s.install_cli(Goal::Rest)),
            )),
    )
    .child(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(LN)
            .child(
                text(t!("setup.installer_says"))
                    .flex_1()
                    .min_w(px(280.0))
                    .text_size(px(13.0))
                    .text_color(TX3),
            )
            .child(
                view()
                    .flex_row()
                    .gap(px(8.0))
                    .child(button(t!("setup.other_ways"), || {
                        open_link(INSTALL_DOCS.into())
                    }))
                    .child(button(t!("setup.not_now"), move || {
                        s.screen.set(Screen::Traffic)
                    })),
            ),
    )
}

/// The installer's own lines, the latest at the bottom.
fn log_box(s: State) -> impl IntoElement {
    view()
        .p(px(12.0))
        .gap(px(2.0))
        .rounded(px(10.0))
        .bg(BG)
        .border_1()
        .border_color(LN)
        .min_h(px(60.0))
        .child(dynamic(move || {
            let log = s.setup.get().log;
            let skip = log.len().saturating_sub(16);
            if log.is_empty() {
                return vec![
                    mono(t!("setup.log_waiting"), 12.0)
                        .text_color(TX3)
                        .into_element(),
                ];
            }
            log.into_iter()
                .skip(skip)
                .map(|l| mono(l, 12.0).text_color(TX2).select_text().into_element())
                .collect()
        }))
}

/// The binaries are in, for the CLI alone or for the REST API.
fn installed(s: State, goal: Goal) -> impl IntoElement {
    let body = if goal == Goal::Rest {
        t!("setup.installed_rest")
    } else {
        t!("setup.installed_cli")
    };
    let mut v = view().gap(px(16.0)).child(
        panel()
            .p(px(20.0))
            .gap(px(10.0))
            .child(red_cap(t!("setup.installed_cap")))
            .child(
                text(body)
                    .text_size(px(14.0))
                    .line_height(LineHeight::Multiple(1.5))
                    .text_color(TX2),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(primary(t!("setup.goal_harnesses_later"), move || {
                        s.detect_harnesses()
                    }))
                    .child(button(t!("setup.other_ways"), || {
                        open_link(INSTALL_DOCS.into())
                    })),
            ),
    );
    if goal == Goal::Rest {
        v = v.child(rest_panel(s));
    }
    v
}

fn failed(s: State, error: String) -> impl IntoElement {
    panel()
        .role(AccessibilityRole::Alert)
        .p(px(24.0))
        .gap(px(10.0))
        .child(red_cap(t!("setup.failed_cap")))
        .child(mono(error, 12.0).text_color(RED_TEXT).select_text())
        .child(
            text(t!("setup.failed_body"))
                .text_size(px(13.0))
                .text_color(TX2),
        )
        .child(
            view()
                .flex_row()
                .child(button(t!("setup.detect_again"), move || {
                    s.detect_harnesses()
                })),
        )
}

fn list(s: State) -> impl IntoElement {
    let m = s.setup.get_untracked();
    if m.rows.is_empty() {
        return panel()
            .p(px(24.0))
            .child(text(t!("setup.none")).text_size(px(15.0)).text_color(TX2));
    }
    let found = m.rows.iter().filter(|r| r.harness.detected).count();
    panel()
        .child(
            view()
                .flex_row()
                .justify_between()
                .items_center()
                .px(px(18.0))
                .py(px(12.0))
                .child(cap(t!("setup.found", n = found)))
                .child(cap(t!("setup.col_state"))),
        )
        .child(dynamic(move || {
            s.setup
                .get()
                .rows
                .into_iter()
                .map(|r| row(s, r).into_element())
                .collect::<Vec<_>>()
        }))
        .child(footer(s))
}

/// A tick box drawn like the settings' check rows.
fn tick(on: bool) -> View {
    view()
        .w(px(18.0))
        .h(px(18.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if on { RED } else { LN2 })
        .bg(if on { RED } else { AdaptiveColor::TRANSPARENT })
        .items_center()
        .justify_center()
        .child(when(on, || {
            text("\u{2713}")
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(INK)
        }))
}

/// A method or a kind as the app names it ("plugin", "mcp + skill"), else as the CLI does.
fn method_name(m: &str) -> String {
    setup::kind_key(m).map_or_else(|| m.to_string(), |key| t!(key))
}

fn kind_name(kind: Option<&str>) -> String {
    kind.map_or_else(|| t!("setup.kind.unknown"), method_name)
}

fn row(s: State, r: Row) -> impl IntoElement {
    let h = r.harness.clone();
    let id = h.id.clone();
    let installable = r.installable();
    let busy = s.setup.get_untracked().installing();
    let name = if h.name.is_empty() {
        h.id.clone()
    } else {
        h.name.clone()
    };

    // Left: the tick (or room for it) and the harness.
    let tick_slot = if installable {
        let id = id.clone();
        let on = r.selected;
        view()
            .role(AccessibilityRole::Checkbox)
            .label(t!("setup.pick", name = name.clone()))
            .accessibility_state(AccessibilityState {
                checked: Some(if on { Checked::True } else { Checked::False }),
                ..AccessibilityState::default()
            })
            .cursor_pointer()
            .mt(px(2.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(AdaptiveColor::TRANSPARENT)
            .focus_visible(|st| st.border_color(TX))
            .on_press(move || s.setup.update(|m| m.toggle(&id)))
            .child(tick(on))
    } else {
        view().w(px(20.0))
    };
    let evidence = if h.detected {
        if h.evidence.is_empty() {
            t!("setup.found_here")
        } else {
            h.evidence.join(" \u{b7} ")
        }
    } else {
        t!("setup.not_found")
    };
    let mut info = view()
        .flex_1()
        .min_w(px(0.0))
        .gap(px(4.0))
        .child(
            text(name)
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(mono(evidence, 12.0).text_color(TX3).truncate());
    if installable && h.install.methods.len() > 1 {
        info = info.child(methods(s, &r, busy));
    }
    if r.switchable() && !busy && matches!(r.progress, Progress::None | Progress::Done(_)) {
        info = info.child(switches(s, &r));
    }
    if let Some(note) = h.install.note.clone().filter(|_| h.detected) {
        info = info.child(
            text(note)
                .text_size(px(12.0))
                .line_height(LineHeight::Multiple(1.45))
                .text_color(TX2),
        );
    }
    if h.svipall.present && !h.svipall.paths.is_empty() && r.progress == Progress::None {
        for p in &h.svipall.paths {
            info = info.child(mono(p.clone(), 11.0).text_color(TX3).select_text());
        }
    }
    info = info.child(progress(&r));
    let who = view()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .flex_grow(1.0)
        .basis(px(360.0))
        .min_w(px(0.0))
        .child(tick_slot)
        .child(info);

    // Right: is svipall there, and how.
    let state = if h.svipall.present {
        mono(
            t!("setup.present", kind = kind_name(h.svipall.kind.as_deref())),
            12.0,
        )
        .text_color(TX)
        .bg(RS)
    } else if !h.detected {
        mono(t!("setup.state_absent"), 12.0).text_color(TX3)
    } else if !h.install.available {
        mono(t!("setup.unavailable"), 12.0).text_color(TX3)
    } else {
        mono(t!("setup.missing_here"), 12.0)
            .text_color(RED_TEXT)
            .bg(RED_SOFT)
    };
    let state = state
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .whitespace_nowrap();

    view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .px(px(18.0))
        .py(px(14.0))
        .border_t_1()
        .border_color(LN)
        .bg(if r.selected {
            RED_ROW
        } else {
            AdaptiveColor::TRANSPARENT
        })
        .opacity(if h.detected { 1.0 } else { 0.5 })
        .child(who)
        .child(state)
}

/// The method picker: one segment per method the CLI offers, the recommended one marked.
fn methods(s: State, r: &Row, busy: bool) -> impl IntoElement {
    let recommended = r.harness.install.preferred().map(str::to_string);
    let mut picker = view()
        .role(AccessibilityRole::Tablist)
        .label(t!("setup.method"))
        .flex_row()
        .flex_wrap()
        .self_start()
        .gap(px(4.0))
        .mt(px(4.0))
        .p(px(3.0))
        .border_1()
        .border_color(LN)
        .rounded(px(10.0))
        .bg(PN);
    for m in r.harness.install.methods.clone() {
        let on = r.method.as_deref() == Some(m.as_str());
        let id = r.harness.id.clone();
        let label = if recommended.as_deref() == Some(m.as_str()) {
            t!("setup.recommended", method = method_name(&m))
        } else {
            method_name(&m)
        };
        picker = picker.child(
            segment(
                label,
                move || on,
                move || {
                    if !busy {
                        s.setup.update(|model| model.set_method(&id, &m));
                    }
                },
            )
            .min_h(px(28.0)),
        );
    }
    picker
}

/// For an installed harness, the CLI's note allowing it: move svipall to another method.
fn switches(s: State, r: &Row) -> impl IntoElement {
    let mut v = view().flex_row().flex_wrap().gap(px(8.0)).mt(px(4.0));
    for m in r.switch_targets() {
        let id = r.harness.id.clone();
        v = v.child(button(
            t!("setup.switch_to", method = method_name(&m)),
            move || s.switch_method(&id, &m),
        ));
    }
    v
}

fn progress(r: &Row) -> View {
    match &r.progress {
        Progress::None => view(),
        Progress::Queued => view().child(mono(t!("setup.queued"), 12.0).text_color(TX3)),
        Progress::Installing => {
            view().child(mono(t!("setup.installing"), 12.0).text_color(RED_TEXT))
        }
        Progress::Failed(e) => view().child(
            mono(t!("setup.install_failed", error = e.clone()), 12.0)
                .text_color(RED_TEXT)
                .select_text(),
        ),
        Progress::Done(o) => {
            let head = if o.already {
                t!("setup.already")
            } else {
                t!("setup.done", method = method_name(&o.method))
            };
            let mut v = view()
                .gap(px(4.0))
                .mt(px(6.0))
                .p(px(10.0))
                .rounded(px(10.0))
                .bg(BG)
                .border_1()
                .border_color(LN)
                .child(
                    text(head)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM),
                );
            if !o.changed.is_empty() {
                v = v.child(cap(t!("setup.changed")));
            }
            for f in &o.changed {
                v = v.child(mono(f.clone(), 12.0).text_color(TX2).select_text());
            }
            if let Some(note) = &o.note {
                v = v.child(text(note.clone()).text_size(px(13.0)).text_color(RED_TEXT));
            }
            v
        }
    }
}

fn footer(s: State) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(12.0))
        .px(px(18.0))
        .py(px(14.0))
        .border_t_1()
        .border_color(LN)
        .child(dynamic(move || {
            let m = s.setup.get();
            let n = m.selected_count();
            if m.installing() {
                mono(t!("setup.working"), 12.0)
                    .text_color(TX3)
                    .into_element()
            } else if n == 0 {
                text(t!("setup.nothing_picked"))
                    .text_size(px(13.0))
                    .text_color(TX3)
                    .into_element()
            } else {
                primary(t!("setup.install", n = n), move || s.install_selected()).into_element()
            }
        }))
}

/// The local REST API: its address, its key, and `svipall serve` started from here.
fn rest_panel(s: State) -> impl IntoElement {
    let st = s.settings;
    panel()
        .p(px(18.0))
        .gap(px(12.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(t!("setup.rest_title"))
                        .role(AccessibilityRole::Header)
                        .text_size(px(19.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(dynamic(move || {
                    let on = s.rest.get().is_some_and(|r| r.listening);
                    mono(
                        if on {
                            t!("setup.rest_on")
                        } else {
                            t!("setup.rest_off")
                        },
                        12.0,
                    )
                    .text_color(if on { TX } else { TX3 })
                    .bg(if on { RS } else { AdaptiveColor::TRANSPARENT })
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                })),
        )
        .child(
            text(t!("setup.rest_body"))
                .text_size(px(13.0))
                .line_height(LineHeight::Multiple(1.5))
                .text_color(TX2),
        )
        .child(dynamic(move || {
            let r = s.rest.get().unwrap_or_default();
            let address = r.address();
            let shown = s.key_shown.get();
            let key = match (&r.key, shown) {
                (None, _) => t!("setup.rest_no_key"),
                (Some(k), true) => k.clone(),
                (Some(_), false) => "\u{2022}".repeat(24),
            };
            let key_copy = r.key.clone();
            let has_key = r.key.is_some();
            view()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(field(t!("setup.rest_address"), address.clone(), true))
                        .child(field(t!("setup.rest_key"), key, true)),
                )
                .child(mono(t!("setup.rest_key_file", path = r.key_path), 11.0).text_color(TX3))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(button(t!("setup.rest_copy_address"), move || {
                            copy(address.clone())
                        }))
                        .child(when(has_key, move || {
                            button(
                                if shown {
                                    t!("setup.rest_hide_key")
                                } else {
                                    t!("setup.rest_show_key")
                                },
                                move || s.key_shown.update(|v| *v = !*v),
                            )
                        }))
                        .child(when(has_key, move || {
                            let k = key_copy.clone().unwrap_or_default();
                            button(t!("setup.rest_copy_key"), move || copy(k.clone()))
                        }))
                        .child(when(!r.listening, move || {
                            primary(t!("setup.rest_start"), move || s.serve(true))
                        }))
                        .child(when(r.ours, move || {
                            button(t!("setup.rest_stop"), move || s.serve(false))
                        }))
                        .child(button(t!("setup.rest_docs"), || {
                            open_link(REST_DOCS.into())
                        })),
                )
        }))
        .child(dynamic(move || {
            s.rest_error
                .get()
                .map(|e| mono(e, 12.0).text_color(RED_TEXT).select_text())
        }))
        .child(
            view()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(BG)
                .border_1()
                .border_color(LN)
                .child(mono("svipall serve", 12.0).select_text()),
        )
        .child(check_row(
            t!("setup.rest_with_desk"),
            st.serve_with_desk,
            move |v| st.serve_with_desk.set(v),
        ))
}

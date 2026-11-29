//! The panel of the call picked: who asked, how far up the ladder it went, the log, what came
//! back and the record as JSON.

use nsh_core::LineHeight;
use nsh_core::element::input;
use nsh_core::prelude::*;
use svipall_journal::Call;

use crate::palette::*;
use crate::store::{self, TIERS};
use crate::ui::*;
use crate::{State, Tab, format, red_cap};

/// The longest content drawn at once; the rest stays one copy away.
const CONTENT_SHOWN: usize = 60_000;

pub fn panel(s: State) -> View {
    crate::ui::panel()
        .role(AccessibilityRole::Summary)
        .label(t!("detail.label"))
        .border_color(LN2)
        .p(px(18.0))
        .gap(px(14.0))
        .child(dynamic(move || match s.detail.get() {
            None => vec![
                text(t!("detail.none"))
                    .text_size(px(14.0))
                    .text_color(TX2)
                    .into_element(),
            ],
            Some(call) => body(s, call.as_ref().clone()),
        }))
}

fn body(s: State, c: Call) -> Vec<AnyElement> {
    let result = if c.ok {
        t!("result.read")
    } else {
        c.blocked_reason
            .clone()
            .unwrap_or_else(|| t!("result.refused"))
    };
    let title = view()
        .gap(px(6.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    cap(format!(
                        "#{} \u{b7} {} \u{b7} {}",
                        c.id,
                        c.tool,
                        format::timestamp(c.at_ms)
                    ))
                    .flex_1()
                    .truncate(),
                )
                .child(
                    text(result)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(if c.ok { LN } else { RED_SOFT })
                        .text_color(if c.ok { TX } else { RED_TEXT }),
                ),
        )
        .child(
            mono(c.target.clone(), 15.0)
                .font_weight(FontWeight::MEDIUM)
                .select_text(),
        );
    let tabs = view()
        .role(AccessibilityRole::Tablist)
        .flex_row()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(LN)
        .child(
            [
                (Tab::Summary, "tab.summary"),
                (Tab::Log, "tab.log"),
                (Tab::Content, "tab.content"),
                (Tab::Json, "tab.json"),
            ]
            .map(|(tab, key)| {
                segment(
                    move || t!(key),
                    move || s.tab.get() == tab,
                    move || s.tab.set(tab),
                )
                .role(AccessibilityRole::Tab)
                .flex_1()
            }),
        );
    let c2 = c.clone();
    let shown = dynamic(move || match s.tab.get() {
        Tab::Summary => summary(&c2).into_element(),
        Tab::Log => log(s, &c2).into_element(),
        Tab::Content => content(s, &c2).into_element(),
        Tab::Json => json(&c2).into_element(),
    });
    vec![title.into_element(), tabs.into_element(), shown]
}

fn summary(c: &Call) -> impl IntoElement {
    let who = match (&c.client, &c.client_version) {
        (Some(name), Some(v)) => format!("{name} {v}"),
        (Some(name), None) => name.clone(),
        _ => t!("who.unknown"),
    };
    let via = match &c.session {
        Some(session) => format!("{} \u{b7} {session}", c.entry.as_str().to_uppercase()),
        None => c.entry.as_str().to_uppercase(),
    };
    let reached = store::reached_tier(c);
    let attempts: Vec<_> = c
        .attempts
        .iter()
        .filter(|a| a.ms.is_some())
        .cloned()
        .collect();
    let tower = view().flex_none().w(px(170.0)).gap(px(6.0)).child(
        TIERS
            .iter()
            .enumerate()
            .rev()
            .map(|(i, tier)| {
                let passed = reached.is_some_and(|r| i <= r);
                let last = reached == Some(i);
                let (fill, top) = match (passed, last) {
                    (false, _) => (RS, LN),
                    (true, true) if c.ok => (STEP_REACHED_OK, RED),
                    (true, true) => (RED_SOFT, RED),
                    (true, false) => (STEP_PASSED, STEP_PASSED_TOP),
                };
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        view()
                            .w(px(54.0))
                            .h(px(26.0))
                            .rounded(px(4.0))
                            .bg(fill)
                            .border_t(px(3.0))
                            .border_color(top),
                    )
                    .child(
                        text(t!(&format!("tier.{tier}")))
                            .text_size(px(12.0))
                            .font_weight(if last {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if passed { TX } else { TX3 }),
                    )
            })
            .collect::<Vec<_>>(),
    );
    let steps = view()
        .flex_1()
        .min_w(px(0.0))
        .gap(px(6.0))
        .child(if attempts.is_empty() {
            vec![
                text(t!("detail.no_attempts"))
                    .text_size(px(13.0))
                    .text_color(TX2)
                    .into_element(),
            ]
        } else {
            attempts
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let outcome = match (&a.reason, a.status) {
                        (Some(r), Some(st)) => format!("{st} \u{b7} {r}"),
                        (Some(r), None) => r.clone(),
                        (None, Some(st)) => st.to_string(),
                        (None, None) => a.text.clone(),
                    };
                    view()
                        .flex_row()
                        .gap(px(8.0))
                        .p(px(8.0))
                        .rounded(px(8.0))
                        .bg(RS)
                        .border_1()
                        .border_color(if a.ok { LN2 } else { WALL_BORDER })
                        .child(mono((i + 1).to_string(), 12.0).text_color(TX3).w(px(16.0)))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(
                                    text(tier_label(&a.tier))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(text(outcome).text_size(px(12.0)).text_color(if a.ok {
                                    TX2
                                } else {
                                    RED_TEXT
                                })),
                        )
                        .child(
                            mono(a.ms.map(format::duration).unwrap_or_default(), 11.0)
                                .text_color(TX3),
                        )
                        .into_element()
                })
                .collect()
        });
    let reach = match (reached, c.ok) {
        (Some(r), true) => t!(
            "reach.ok",
            tier = t!(&format!("tier.{}", TIERS[r])),
            delivered = delivered(c)
        ),
        (Some(r), false) => t!(
            "reach.stopped",
            tier = t!(&format!("tier.{}", TIERS[r])),
            reason = c
                .blocked_reason
                .clone()
                .or(c.error.clone())
                .unwrap_or_default()
        ),
        (None, true) => t!("reach.ok_no_ladder", delivered = delivered(c)),
        (None, false) => t!(
            "reach.failed",
            reason = c
                .blocked_reason
                .clone()
                .or(c.error.clone())
                .unwrap_or_default()
        ),
    };
    view()
        .gap(px(14.0))
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(field(t!("detail.who"), who, false))
                .child(field(t!("detail.via"), via, false))
                .child(field(
                    t!("detail.model"),
                    c.model.clone().unwrap_or_else(|| t!("model.none")),
                    true,
                )),
        )
        .child(red_cap(t!("detail.ladder", n = attempts.len())))
        .child(
            view()
                .flex_row()
                .items_end()
                .gap(px(14.0))
                .child(tower)
                .child(steps),
        )
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(field(
                    t!("detail.exit"),
                    c.exit.clone().unwrap_or_else(|| "home".into()),
                    true,
                ))
                .child(field(
                    t!("detail.port"),
                    format!(
                        ":{} \u{b7} {}",
                        c.port.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
                        c.protocol.clone().unwrap_or_else(|| "-".into())
                    ),
                    true,
                ))
                .child(field(
                    t!("detail.duration"),
                    format::duration(c.duration_ms),
                    true,
                )),
        )
        .child(
            view()
                .gap(px(4.0))
                .p(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_dashed()
                .border_color(LN2)
                .child(cap(t!("detail.reach")))
                .child(
                    text(reach)
                        .text_size(px(13.0))
                        .line_height(LineHeight::Multiple(1.5)),
                ),
        )
        .child(when(c.note.is_some(), {
            let note = c.note.clone().unwrap_or_default();
            move || {
                view().gap(px(4.0)).child(cap(t!("detail.note"))).child(
                    text(note.clone())
                        .text_size(px(13.0))
                        .text_color(TX2)
                        .select_text(),
                )
            }
        }))
}

/// `browser`, or `browser (native)` for a `native:` route.
fn tier_label(tier: &str) -> String {
    match tier.strip_prefix("native:") {
        Some(t) => format!("{t} (native)"),
        None if tier.is_empty() => "-".into(),
        None => tier.to_string(),
    }
}

fn delivered(c: &Call) -> String {
    let mut parts = Vec::new();
    if let Some(n) = c.delivered_chars {
        parts.push(t!("delivered.chars", n = format::count(n)));
    }
    if c.truncated {
        parts.push(t!("delivered.truncated"));
    }
    if c.from_cache {
        parts.push(t!("delivered.cache"));
    }
    if let Some(f) = &c.out_file {
        parts.push(format!("out_file {f}"));
    }
    if parts.is_empty() {
        t!("delivered.unknown")
    } else {
        parts.join(" \u{b7} ")
    }
}

/// One line of the timeline.
struct Line {
    at_ms: u64,
    kind: String,
    msg: String,
    technical: bool,
    wall: bool,
}

fn log(s: State, c: &Call) -> impl IntoElement {
    let mut lines: Vec<Line> = c
        .events
        .iter()
        .map(|e| Line {
            at_ms: e.at_ms,
            kind: e.kind.clone(),
            msg: e.msg.clone(),
            technical: e.level > 0,
            wall: false,
        })
        .collect();
    // The attempts are always in the log, placed by their cumulative time when events do not
    // carry them.
    if !c.events.iter().any(|e| e.kind.starts_with("attempt")) {
        let mut at = 0;
        for (i, a) in c.attempts.iter().enumerate() {
            lines.push(Line {
                at_ms: at,
                kind: if a.ms.is_some() {
                    t!("log.attempt", n = i + 1)
                } else {
                    t!("log.note")
                },
                msg: a.text.clone(),
                technical: false,
                wall: a.ms.is_some() && !a.ok,
            });
            at += a.ms.unwrap_or(0);
        }
    }
    if let Some(r) = &c.blocked_reason {
        lines.push(Line {
            at_ms: c.duration_ms,
            kind: t!("log.blocked"),
            msg: format!("blocked_reason: {r}"),
            technical: false,
            wall: true,
        });
    }
    if let Some(e) = &c.error {
        lines.push(Line {
            at_ms: c.duration_ms,
            kind: t!("log.error"),
            msg: e.clone(),
            technical: false,
            wall: true,
        });
    }
    lines.sort_by_key(|l| l.at_ms);
    let plain: String = lines
        .iter()
        .map(|l| format!("+{} ms\t{}\t{}\n", l.at_ms, l.kind, l.msg))
        .collect();
    let technical_count = lines.iter().filter(|l| l.technical).count();
    let lines = std::rc::Rc::new(lines);
    view()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(dynamic(move || {
                    chip(
                        t!("log.technical"),
                        Some(technical_count as u64),
                        s.technical.get(),
                        move || s.technical.update(|v| *v = !*v),
                    )
                }))
                .child(view().flex_1())
                .child(button(t!("log.copy"), move || {
                    copy(plain.clone());
                })),
        )
        .child(scroll().max_h(px(470.0)).child(dynamic(move || {
            let technical = s.technical.get();
            let rows: Vec<AnyElement> = lines
                .iter()
                .filter(|l| technical || !l.technical)
                .map(|l| {
                    let fg = if l.wall {
                        RED_TEXT
                    } else if l.technical {
                        TX2
                    } else {
                        TX
                    };
                    view()
                        .flex_row()
                        .gap(px(10.0))
                        .py(px(7.0))
                        .border_t_1()
                        .border_color(LN)
                        .child(
                            mono(format!("+{} ms", l.at_ms), 12.0)
                                .text_color(TX3)
                                .w(px(84.0)),
                        )
                        .child(
                            mono(l.kind.clone(), 12.0)
                                .text_color(if l.wall { RED_TEXT } else { TX3 })
                                .w(px(90.0)),
                        )
                        .child(
                            mono(l.msg.clone(), 12.0)
                                .text_color(fg)
                                .flex_1()
                                .select_text(),
                        )
                        .into_element()
                })
                .collect();
            if rows.is_empty() {
                vec![
                    text(t!("log.empty"))
                        .text_size(px(13.0))
                        .text_color(TX2)
                        .into_element(),
                ]
            } else {
                rows
            }
        })))
}

fn content(s: State, c: &Call) -> impl IntoElement {
    let body = std::rc::Rc::new(c.content.clone().unwrap_or_default());
    let has = c.content.is_some();
    let quality = c.quality.clone().unwrap_or_else(|| "-".into());
    let delivered = delivered(c);
    let b = body.clone();
    view()
        .gap(px(10.0))
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(field(t!("content.delivered"), delivered, false))
                .child(field(t!("content.quality"), quality, false)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .min_h(px(40.0))
                .px(px(12.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(LN2)
                .child(
                    input()
                        .flex_1()
                        .label(t!("content.find_label"))
                        .placeholder(t!("content.find"))
                        .value(move || s.find.get())
                        .on_change(move |v: &str| s.find.set(v.to_owned()))
                        .text_size(px(13.0))
                        .text_color(TX),
                )
                .child(
                    mono(
                        move || {
                            let q = s.find.get();
                            if q.trim().is_empty() {
                                String::new()
                            } else {
                                t!("content.matches", n = matches(&b, &q).len())
                            }
                        },
                        11.0,
                    )
                    .text_color(TX3),
                ),
        )
        .child(
            scroll()
                .max_h(px(380.0))
                .rounded(px(10.0))
                .bg(BG)
                .border_1()
                .border_color(LN)
                .child(view().p(px(14.0)).child(dynamic(move || {
                    if !has {
                        return text(t!("content.none")).text_size(px(13.0)).text_color(TX2);
                    }
                    let q = s.find.get();
                    let shown = if q.trim().is_empty() {
                        let mut t: String = body.chars().take(CONTENT_SHOWN).collect();
                        if t.len() < body.len() {
                            t.push_str(&format!(
                                "\n\n[{}]",
                                t!("content.cut", n = format::count(CONTENT_SHOWN as u64))
                            ));
                        }
                        t
                    } else {
                        matches(&body, &q).join("\n")
                    };
                    mono(shown, 12.0)
                        .line_height(LineHeight::Multiple(1.6))
                        .text_color(TX)
                        .select_text()
                }))),
        )
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(button(t!("content.copy"), {
                    let body = c.content.clone().unwrap_or_default();
                    move || {
                        copy(body.clone());
                    }
                }))
                .child(button(t!("content.open"), {
                    let url = c.target.clone();
                    move || {
                        if url.starts_with("http") {
                            open_link(url.clone());
                        }
                    }
                })),
        )
}

/// The lines holding every word of `q`, ignoring case, numbered.
fn matches(body: &str, q: &str) -> Vec<String> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    body.lines()
        .enumerate()
        .filter(|(_, l)| {
            let l = l.to_lowercase();
            words.iter().all(|w| l.contains(w.as_str()))
        })
        .map(|(i, l)| format!("{:>5}  {l}", i + 1))
        .collect()
}

fn json(c: &Call) -> impl IntoElement {
    let mut record = c.clone();
    record.content = None;
    let pretty = serde_json::to_string_pretty(&record).unwrap_or_default();
    let to_copy = pretty.clone();
    view()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .justify_end()
                .child(button(t!("json.copy"), move || {
                    copy(to_copy.clone());
                })),
        )
        .child(
            scroll()
                .max_h(px(520.0))
                .rounded(px(10.0))
                .bg(BG)
                .border_1()
                .border_color(LN)
                .child(
                    view().p(px(14.0)).child(
                        mono(pretty, 12.0)
                            .line_height(LineHeight::Multiple(1.6))
                            .select_text(),
                    ),
                ),
        )
}

#[cfg(test)]
mod tests {
    #[test]
    fn find_keeps_lines_with_every_word() {
        let body = "Odin rides\nSvipall the changing\nodin and svipall";
        assert_eq!(
            super::matches(body, "ODIN svipall"),
            vec!["    3  odin and svipall"]
        );
    }
}

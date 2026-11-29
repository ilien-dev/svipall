//! The Traffic screen: what the agents asked for, filtered, and the call picked.

use nsh_core::element::input;
use nsh_core::prelude::*;
use svipall_journal::{Call, Entry, Facets};

use crate::brand::MONO;
use crate::palette::*;
use crate::store::{self, Chips, Range, Snapshot};
use crate::ui::*;
use crate::{Sort, State, format, red_cap};

pub fn screen(s: State) -> impl IntoElement {
    view()
        .gap(px(16.0))
        .child(kpis(s))
        .child(filters(s))
        .child(dynamic(move || {
            let snap = s.snapshot.get();
            match snap.as_deref() {
                Some(snap) if !snap.exists => empty_journal(snap).into_element(),
                _ => view()
                    .flex_row()
                    .flex_wrap()
                    .items_start()
                    .gap(px(16.0))
                    .child(calls(s).flex_grow(1.0).basis(px(640.0)).min_w(px(0.0)))
                    .child(crate::detail::panel(s).w(px(420.0)))
                    .into_element(),
            }
        }))
}

fn empty_journal(snap: &Snapshot) -> impl IntoElement {
    panel()
        .p(px(28.0))
        .gap(px(10.0))
        .child(red_cap(t!("empty.cap")))
        .child(
            text(t!("empty.title"))
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(text(t!("empty.body")).text_size(px(14.0)).text_color(TX2))
        .child(mono(snap.path.clone(), 12.0).text_color(TX3).select_text())
}

/// The strip of numbers over what the filters keep.
fn kpis(s: State) -> impl IntoElement {
    let cell = |label: String, value: String, sub: String, red: bool| {
        view()
            .flex_1()
            .min_w(px(160.0))
            .gap(px(6.0))
            .px(px(16.0))
            .py(px(14.0))
            .bg(PN)
            .child(cap(label))
            .child(
                text(value)
                    .text_size(px(30.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if red { RED_TEXT } else { TX }),
            )
            .child(mono(sub, 12.0).text_color(TX3).truncate())
    };
    view()
        .role(AccessibilityRole::Summary)
        .flex_row()
        .flex_wrap()
        .gap(px(1.0))
        .bg(LN)
        .border_1()
        .border_color(LN)
        .rounded(px(14.0))
        .overflow_hidden()
        .child(dynamic(move || {
            let snap = s.snapshot.get();
            let totals = snap.as_ref().map(|s| s.totals.clone()).unwrap_or_default();
            let stats = s.stats.get().unwrap_or_default();
            let pct = if totals.total == 0 {
                0.0
            } else {
                totals.ok as f64 * 100.0 / totals.total as f64
            };
            let reasons = totals
                .blocked_reason
                .iter()
                .take(3)
                .map(|(r, n)| format!("{n} {r}"))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            let domains = totals.domain.len();
            let domains = if domains >= store::FACET_CAP {
                format!("{domains}+")
            } else {
                domains.to_string()
            };
            let exits = totals
                .exit
                .iter()
                .take(3)
                .map(|(e, _)| e.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let capped = if stats.capped {
                t!("kpi.capped", n = store::STATS_CAP)
            } else {
                String::new()
            };
            vec![
                cell(
                    t!("kpi.calls"),
                    format::count(totals.total),
                    t!(s.range.get().key()),
                    false,
                ),
                cell(
                    t!("kpi.read"),
                    format::count(totals.ok),
                    format!("{pct:.1} %"),
                    false,
                ),
                cell(
                    t!("kpi.refused"),
                    format::count(totals.refused),
                    reasons,
                    true,
                ),
                cell(
                    t!("kpi.attempts"),
                    format!("{:.1}", stats.median_attempts),
                    format!("{} {capped}", t!("kpi.max", n = stats.max_attempts)),
                    false,
                ),
                cell(
                    t!("kpi.p95"),
                    format::duration(stats.p95_ms),
                    t!("kpi.median", value = format::duration(stats.median_ms)),
                    false,
                ),
                cell(
                    t!("kpi.domains"),
                    domains,
                    if exits.is_empty() {
                        String::new()
                    } else {
                        t!("kpi.exits", list = exits)
                    },
                    false,
                ),
            ]
        }))
}

/// Search, time range, facet chips.
fn filters(s: State) -> impl IntoElement {
    let field = element_ref();
    on_key("mod+k", move |_| field.focus());
    panel()
        .role(AccessibilityRole::Search)
        .px(px(16.0))
        .py(px(14.0))
        .gap(px(12.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_grow(1.0)
                        .basis(px(420.0))
                        .gap(px(10.0))
                        .min_h(px(44.0))
                        .px(px(14.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(LN2)
                        .bg(BG)
                        .child(
                            input()
                                .element_ref(&field)
                                .flex_1()
                                .label(t!("search.label"))
                                .placeholder(t!("search.placeholder"))
                                .value(move || s.text.get())
                                .on_change(move |v: &str| {
                                    s.text.set(v.to_owned());
                                    s.page.set(0);
                                })
                                .font_family(MONO)
                                .text_size(px(14.0))
                                .text_color(TX),
                        )
                        .child(
                            mono("Ctrl K", 11.0)
                                .text_color(TX3)
                                .px(px(6.0))
                                .py(px(3.0))
                                .border_1()
                                .border_color(LN2)
                                .rounded(px(5.0)),
                        ),
                )
                .child(
                    view()
                        .role(AccessibilityRole::Radiogroup)
                        .label(t!("range.label"))
                        .flex_row()
                        .gap(px(2.0))
                        .p(px(3.0))
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(LN2)
                        .child(Range::ALL.map(|r| {
                            segment(
                                move || t!(r.key()),
                                move || s.range.get() == r,
                                move || {
                                    s.range.set(r);
                                    s.page.set(0);
                                },
                            )
                        })),
                ),
        )
        .child(dynamic(move || chips(s)))
}

/// The facet chips, grouped, with their counts over the search and the range alone.
fn chips(s: State) -> impl IntoElement {
    let snap = s.snapshot.get();
    let f: Facets = snap.as_ref().map(|s| s.chips.clone()).unwrap_or_default();
    let shown = snap.as_ref().map(|s| s.totals.total).unwrap_or(0);
    let on = s.chips.get();
    let mut row = view().flex_row().flex_wrap().items_center().gap(px(6.0));

    // Result first: the two outcomes everyone narrows by.
    row = row
        .child(cap(t!("facet.result")).mr(px(2.0)))
        .child(chip(
            t!("result.read"),
            Some(f.ok),
            on.ok == Some(true),
            move || s.narrow(|c| c.ok = if c.ok == Some(true) { None } else { Some(true) }),
        ))
        .child(chip(
            t!("result.refused"),
            Some(f.refused),
            on.ok == Some(false),
            move || {
                s.narrow(|c| {
                    c.ok = if c.ok == Some(false) {
                        None
                    } else {
                        Some(false)
                    }
                })
            },
        ));

    if !f.entry.is_empty() {
        row = row.child(cap(t!("facet.entry")).ml(px(8.0)).mr(px(2.0)));
    }
    for (value, n) in &f.entry {
        let entry = Entry::parse(value);
        let selected = entry.is_some() && on.entry == entry;
        row = row.child(chip(value.to_uppercase(), Some(*n), selected, move || {
            s.narrow(|c| c.entry = if c.entry == entry { None } else { entry })
        }));
    }

    type Pick = fn(&mut Chips) -> &mut Option<String>;
    type Group<'a> = (&'static str, &'a Vec<(String, u64)>, Pick);
    let groups: [Group; 5] = [
        ("facet.client", &f.client, |c| &mut c.client),
        ("facet.tool", &f.tool, |c| &mut c.tool),
        ("facet.reason", &f.blocked_reason, |c| &mut c.blocked_reason),
        ("facet.tier", &f.tier, |c| &mut c.tier),
        ("facet.exit", &f.exit, |c| &mut c.exit),
    ];
    for (key, values, pick) in groups {
        if values.is_empty() {
            continue;
        }
        let mut probe = on.clone();
        let current = pick(&mut probe).clone();
        row = row.child(cap(t!(key)).ml(px(8.0)).mr(px(2.0)));
        for (value, n) in values.iter().take(8) {
            let v = value.clone();
            let selected = current.as_deref() == Some(value.as_str());
            row = row.child(chip(value.clone(), Some(*n), selected, move || {
                let v = v.clone();
                s.narrow(move |c| {
                    let slot = pick(c);
                    *slot = if slot.as_deref() == Some(v.as_str()) {
                        None
                    } else {
                        Some(v)
                    };
                })
            }));
        }
        // A value turned on but no longer among the counted ones stays visible, so it can be turned off.
        if let Some(cur) = current.filter(|c| !values.iter().take(8).any(|(v, _)| v == c)) {
            row = row.child(chip(cur, None, true, move || s.narrow(|c| *pick(c) = None)));
        }
    }

    view().gap(px(8.0)).child(row).child(
        view()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(10.0))
            .child(mono(t!("calls.shown", n = format::count(shown)), 12.0).text_color(TX3))
            .child(button(t!("filters.clear"), move || {
                s.chips.set(Chips::default());
                s.text.set(String::new());
                s.page.set(0);
            })),
    )
}

/// Widths of the table's columns, as the mockup sets them; the target takes the rest.
const COLS: [f32; 7] = [64.0, 150.0, 124.0, 92.0, 32.0, 96.0, 64.0];

fn calls(s: State) -> View {
    panel()
        .overflow_hidden()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .px(px(16.0))
                .py(px(12.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            text(t!("calls.title"))
                                .role(AccessibilityRole::Header)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(mono(move || t!(sort_key(s.sort.get())), 12.0).text_color(TX3)),
                )
                .child(
                    view()
                        .flex_row()
                        .gap(px(6.0))
                        .child(button(t!("calls.refresh"), move || s.refresh(true)))
                        .child(
                            segment(
                                move || t!("calls.follow"),
                                move || s.follow.get(),
                                move || s.follow.update(|f| *f = !*f),
                            )
                            .border_1()
                            .border_color(LN2),
                        ),
                ),
        )
        .child(head_row(s))
        .child(dynamic(move || {
            let snap = s.snapshot.get();
            let Some(snap) = snap else {
                return vec![note_row(t!("calls.loading")).into_element()];
            };
            if let Some(e) = &snap.error {
                return vec![note_row(t!("calls.error", error = e)).into_element()];
            }
            if snap.calls.is_empty() {
                return vec![note_row(t!("calls.none")).into_element()];
            }
            let mut calls = snap.calls.clone();
            match s.sort.get() {
                Sort::Newest => {}
                Sort::Oldest => calls.reverse(),
                Sort::Slowest => calls.sort_by_key(|c| std::cmp::Reverse(c.duration_ms)),
                Sort::MostAttempts => {
                    calls.sort_by_key(|c| std::cmp::Reverse(store::attempt_count(c)))
                }
            }
            let now = format::now_ms();
            calls
                .into_iter()
                .map(|c| call_row(s, c, now).into_element())
                .collect()
        }))
        .child(pager(s))
}

fn sort_key(sort: Sort) -> &'static str {
    match sort {
        Sort::Newest => "sort.newest",
        Sort::Oldest => "sort.oldest",
        Sort::Slowest => "sort.slowest",
        Sort::MostAttempts => "sort.attempts",
    }
}

fn note_row(msg: String) -> impl IntoElement {
    view()
        .px(px(16.0))
        .py(px(32.0))
        .border_t_1()
        .border_color(LN)
        .items_center()
        .child(text(msg).text_size(px(14.0)).text_color(TX2).text_center())
}

fn row_frame() -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(9.0))
        .border_t_1()
        .border_color(LN)
}

fn head_row(s: State) -> impl IntoElement {
    let th = move |key: &'static str, width: Option<f32>, sort: Option<(Sort, Sort)>| {
        let label = text(t!(key))
            .font_family(MONO)
            .text_size(px(11.0))
            .uppercase()
            .letter_spacing(px(1.2))
            .text_color(TX3);
        let cell = match width {
            Some(w) => view().w(px(w)),
            None => view().flex_1().min_w(px(0.0)),
        };
        match sort {
            Some((first, second)) => cell
                .role(AccessibilityRole::Button)
                .cursor_pointer()
                .on_press(move || {
                    s.sort
                        .update(|v| *v = if *v == first { second } else { first })
                })
                .child(label),
            None => cell.child(label),
        }
    };
    row_frame()
        .py(px(8.0))
        .child(th(
            "col.time",
            Some(COLS[0]),
            Some((Sort::Newest, Sort::Oldest)),
        ))
        .child(th("col.who", Some(COLS[1]), None))
        .child(th("col.model", Some(COLS[2]), None))
        .child(th("col.target", None, None))
        .child(th("col.result", Some(COLS[3]), None))
        .child(th(
            "col.attempts",
            Some(COLS[4]),
            Some((Sort::MostAttempts, Sort::Newest)),
        ))
        .child(th("col.exit", Some(COLS[5]), None))
        .child(th(
            "col.duration",
            Some(COLS[6]),
            Some((Sort::Slowest, Sort::Newest)),
        ))
}

fn call_row(s: State, c: Call, now: i64) -> impl IntoElement {
    let id = c.id;
    let selected = move || s.selected.get() == Some(id);
    let result = if c.ok {
        t!("result.read")
    } else {
        c.blocked_reason
            .clone()
            .or_else(|| c.error.as_ref().map(|_| "error".to_string()))
            .unwrap_or_else(|| t!("result.refused"))
    };
    let exit = format!(
        "{}:{}",
        c.exit.as_deref().unwrap_or("home"),
        c.port.map(|p| p.to_string()).unwrap_or_else(|| "-".into())
    );
    let cell = |w: f32| {
        view()
            .w(px(w))
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .overflow_hidden()
    };
    row_frame()
        .role(AccessibilityRole::Button)
        .label(format!("{} {}", format::target(&c.target), result))
        .cursor_pointer()
        .bg(move || {
            if selected() {
                RED_ROW
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|st| st.bg(RS))
        .on_press(move || s.select(id))
        // The red mark of the selected row, on its leading edge.
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .w(px(2.0))
                .bg(move || {
                    if s.selected.get() == Some(id) {
                        RED
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                }),
        )
        .child(cell(COLS[0]).child(mono(format::time(c.at_ms, now), 13.0).text_color(TX2)))
        .child(
            cell(COLS[1])
                .child(
                    mono(c.entry.as_str().to_uppercase(), 11.0)
                        .text_color(TX2)
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(LN2),
                )
                .child(
                    text(c.client.clone().unwrap_or_else(|| t!("who.unknown")))
                        .text_size(px(13.0))
                        .truncate(),
                ),
        )
        .child(
            cell(COLS[2]).child(
                mono(c.model.clone().unwrap_or_else(|| t!("model.none")), 12.0)
                    .text_color(TX2)
                    .truncate(),
            ),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(mono(format::target(&c.target).to_string(), 12.0).truncate()),
        )
        .child(
            cell(COLS[3]).child(
                text(result)
                    .text_size(px(13.0))
                    .text_color(if c.ok { OK } else { RED_TEXT })
                    .truncate(),
            ),
        )
        .child(cell(COLS[4]).child(mono(store::attempt_count(&c).to_string(), 13.0)))
        .child(cell(COLS[5]).child(mono(exit, 12.0).text_color(TX2).truncate()))
        .child(cell(COLS[6]).child(mono(format::duration(c.duration_ms), 12.0).text_color(TX2)))
}

fn pager(s: State) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(LN)
        .child(
            mono(
                move || {
                    let total = s.snapshot.get().map(|s| s.totals.total).unwrap_or(0);
                    let from = u64::from(s.page.get() * store::PAGE);
                    let to = (from + u64::from(store::PAGE)).min(total);
                    t!(
                        "pager.range",
                        from = if total == 0 { 0 } else { from + 1 },
                        to = to,
                        total = format::count(total)
                    )
                },
                12.0,
            )
            .text_color(TX3),
        )
        .child(button(t!("pager.prev"), move || {
            s.page.update(|p| *p = p.saturating_sub(1))
        }))
        .child(button(t!("pager.next"), move || {
            let total = s
                .snapshot
                .get_untracked()
                .map(|s| s.totals.total)
                .unwrap_or(0);
            if u64::from((s.page.get_untracked() + 1) * store::PAGE) < total {
                s.page.update(|p| *p += 1);
            }
        }))
}

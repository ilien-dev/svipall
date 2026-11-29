//! The app's own small component set, drawn on NSH's primitives with the palette: captions,
//! buttons, chips, panels, a check row. Every pressable is a real button for screen readers and a
//! stop of the keyboard focus, with a visible focus ring.

use std::rc::Rc;

use nsh_core::Checked;
use nsh_core::LineHeight;
use nsh_core::prelude::*;

use crate::brand::{MONO, SANS};
use crate::palette::*;

/// The small mono caption in capitals that labels every block.
pub fn cap(label: impl IntoReactive<SharedString>) -> Text {
    text(label)
        .font_family(MONO)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .uppercase()
        .letter_spacing(px(1.2))
        .text_color(TX3)
}

/// Mono text.
pub fn mono(label: impl IntoReactive<SharedString>, size: f32) -> Text {
    text(label).font_family(MONO).text_size(px(size))
}

/// A panel: a bordered surface with round corners.
pub fn panel() -> View {
    view().bg(PN).border_1().border_color(LN).rounded(px(14.0))
}

/// The common shape of a pressable: a row, a minimum target of 32 points, the ring when the
/// keyboard reaches it.
fn pressable(on_press: impl Fn() + 'static) -> View {
    view()
        .role(AccessibilityRole::Button)
        .flex_row()
        .items_center()
        .cursor_pointer()
        .on_press(on_press)
        .focus_visible(|s| s.border_color(TX))
}

/// A bordered button with a text label.
pub fn button(label: impl IntoReactive<SharedString>, on_press: impl Fn() + 'static) -> View {
    pressable(on_press)
        .gap(px(8.0))
        .min_h(px(36.0))
        .px(px(14.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(LN2)
        .bg(RS)
        .hover(|s| s.border_color(TX2))
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TX)
                .whitespace_nowrap(),
        )
}

/// The one red action of a screen: ink text on the brand red.
pub fn primary(label: impl IntoReactive<SharedString>, on_press: impl Fn() + 'static) -> View {
    pressable(on_press)
        .min_h(px(36.0))
        .px(px(16.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(RED)
        .bg(RED)
        .hover(|s| s.opacity(0.9))
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(INK)
                .whitespace_nowrap(),
        )
}

/// A segment of a segmented control or a tab: filled while `on`.
pub fn segment(
    label: impl IntoReactive<SharedString>,
    on: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let on = Rc::new(on);
    let (a, b, c) = (on.clone(), on.clone(), on);
    pressable(on_press)
        .justify_center()
        .min_h(px(34.0))
        .px(px(12.0))
        .rounded(px(8.0))
        .bg(move || if a() { LN } else { AdaptiveColor::TRANSPARENT })
        .accessibility_state(move || AccessibilityState {
            selected: b(),
            ..AccessibilityState::default()
        })
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || if c() { TX } else { TX2 })
                .whitespace_nowrap(),
        )
}

/// A facet chip: its value, its count, filled while it narrows the list.
pub fn chip(label: String, count: Option<u64>, on: bool, on_press: impl Fn() + 'static) -> View {
    let fg = if on { BG } else { TX2 };
    let mut v = pressable(on_press)
        .gap(px(6.0))
        .min_h(px(30.0))
        .px(px(10.0))
        .rounded_full()
        .border_1()
        .border_color(if on { TX } else { LN2 })
        .bg(if on { TX } else { AdaptiveColor::TRANSPARENT })
        .accessibility_state(AccessibilityState {
            selected: on,
            ..AccessibilityState::default()
        })
        .hover(|s| s.border_color(TX2))
        .child(
            text(label)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .whitespace_nowrap(),
        );
    if let Some(n) = count {
        v = v.child(
            mono(crate::format::count(n), 11.0)
                .text_color(fg)
                .opacity(0.8),
        );
    }
    v
}

/// A labelled check row for a setting.
pub fn check_row(
    label: impl IntoReactive<SharedString>,
    value: Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Checkbox)
        .accessibility_state(move || AccessibilityState {
            checked: Some(if value.get() {
                Checked::True
            } else {
                Checked::False
            }),
            ..AccessibilityState::default()
        })
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .min_h(px(44.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(LN)
        .cursor_pointer()
        .on_press(move || on_change(!value.get_untracked()))
        .child(
            view()
                .w(px(18.0))
                .h(px(18.0))
                .mt(px(2.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(move || if value.get() { RED } else { LN2 })
                .bg(move || {
                    if value.get() {
                        RED
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .items_center()
                .justify_center()
                .child(when(
                    move || value.get(),
                    || {
                        text("\u{2713}")
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(INK)
                    },
                )),
        )
        .child(
            text(label)
                .flex_1()
                .text_size(px(14.0))
                .line_height(LineHeight::Multiple(1.45))
                .text_color(TX),
        )
}

/// A cell of a summary grid: a caption above a value.
pub fn field(
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
    mono_value: bool,
) -> View {
    let v = text(value).text_size(px(13.0)).text_color(TX);
    let v = if mono_value {
        v.font_family(MONO)
    } else {
        v.font_family(SANS)
    };
    view()
        .flex_1()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(LN)
        .child(cap(label))
        .child(v.select_text())
}

/// The svipall mark at `size` points.
pub fn logo(size: f32) -> Svg {
    svg(crate::brand::logo)
        .w(px(size))
        .h(px(size))
        .label("Svipall")
}

/// Puts `text` on the clipboard. The request goes out when this is called; what the platform
/// answers is not needed, so the answer is dropped.
pub fn copy(text: String) {
    drop(set_clipboard(text));
}

/// Opens `url` in the default browser, the same way.
pub fn open_link(url: String) {
    drop(open_url(url));
}

//! The colors of proposal A, "night watch": every token has a light and a dark value, so a view
//! bound to one follows the appearance (the system's, or the one the user picked) with nothing
//! running. Red is an accent only; red text uses the darker or lighter red of its appearance.

use nsh_core::prelude::AdaptiveColor;

const fn pair(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(light, dark)
}

/// The window's background.
pub const BG: AdaptiveColor = pair(0xF3F1EF, 0x050506);
/// Panels.
pub const PN: AdaptiveColor = pair(0xFFFFFF, 0x0B0B0D);
/// Raised surfaces inside a panel: buttons, cells.
pub const RS: AdaptiveColor = pair(0xF7F5F3, 0x141417);
/// Dividers.
pub const LN: AdaptiveColor = pair(0xE4E0DC, 0x1F1F24);
/// Borders of controls.
pub const LN2: AdaptiveColor = pair(0xCFCAC4, 0x2A2A2E);
/// Text, then secondary and tertiary text.
pub const TX: AdaptiveColor = pair(0x0D0D0F, 0xEDEBE8);
pub const TX2: AdaptiveColor = pair(0x4A4744, 0xB4B0AC);
pub const TX3: AdaptiveColor = pair(0x6B6865, 0x8A8784);
/// Red as text: #C81E2D on light, #F26B72 on dark.
pub const RED_TEXT: AdaptiveColor = pair(0xC81E2D, 0xF26B72);
/// The brand's alert red, for fills and marks only.
pub const RED: AdaptiveColor = pair(0xE5303A, 0xE5303A);
/// A red wash behind a refusal chip.
pub const RED_SOFT: AdaptiveColor = pair(0xFBE3E4, 0x3A0F2C);
/// The selected row.
pub const RED_ROW: AdaptiveColor = pair(0xFDF1F1, 0x1A0C14);
/// The update warning.
pub const ALERT_BG: AdaptiveColor = pair(0xFDF1F1, 0x1A0C14);
pub const ALERT_LN: AdaptiveColor = pair(0xEE949A, 0x8A1D3A);
/// A call that was read.
pub const OK: AdaptiveColor = pair(0x0D0D0F, 0xDEDBD7);
/// Ink, for text on the red button in both appearances.
pub const INK: AdaptiveColor = pair(0x0D0D0F, 0x0D0D0F);
/// The ladder tower: a step passed, its top edge, and the step reached.
pub const STEP_PASSED: AdaptiveColor = pair(0xF6CDD0, 0x2A1420);
pub const STEP_PASSED_TOP: AdaptiveColor = pair(0xEE949A, 0x3A0F2C);
pub const STEP_REACHED_OK: AdaptiveColor = pair(0xE5303A, 0x8A1D3A);
/// The border of an attempt that hit a wall.
pub const WALL_BORDER: AdaptiveColor = pair(0xF6CDD0, 0x3A0F2C);

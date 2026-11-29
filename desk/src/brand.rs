//! The mark and the type: the logo as SVG data URIs (so it draws the same under `cargo run`,
//! `nsh run` and a package, with no asset lookup), and the brand fonts compiled into the binary
//! and registered when the app starts.

use nsh_core::prelude::*;

const LOGO_ON_LIGHT: &str = include_str!("../assets/brand/svipall-symbol-small-color.svg");
const LOGO_ON_DARK: &str = include_str!("../assets/brand/svipall-symbol-small-on-dark.svg");
/// One ink: Windows draws an SVG tray icon as a template in the taskbar's text color.
const TRAY: &str = include_str!("../assets/brand/tray.svg");

/// The name, set in Oswald 700 caps.
pub const DISPLAY: &str = "Oswald, 'Segoe UI', sans-serif";
/// Body text.
pub const SANS: &str = "'IBM Plex Sans', 'Segoe UI', sans-serif";
/// Code, URLs, numbers.
pub const MONO: &str = "'IBM Plex Mono', Consolas, monospace";

const FONTS: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/Oswald-Bold.woff2"),
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.woff2"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.woff2"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.woff2"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.woff2"),
    include_bytes!("../assets/fonts/IBMPlexMono-Medium.woff2"),
];

/// Registers the bundled fonts. Text laid out before they arrive is laid out again.
pub fn register_fonts() {
    for data in FONTS {
        let answer = register_font(data.to_vec());
        spawn(async move {
            if let Err(error) = answer.await {
                log::warn!("font not registered: {error}");
            }
        });
    }
}

/// The logo for the appearance shown: the hat is ink on light and paper on dark, the eye red.
pub fn logo() -> String {
    if dark() {
        data_uri(LOGO_ON_DARK)
    } else {
        data_uri(LOGO_ON_LIGHT)
    }
}

pub fn tray_icon() -> String {
    data_uri(TRAY)
}

fn data_uri(svg: &str) -> String {
    format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()))
}

/// Standard base64 with padding; small enough not to need a crate.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
    }
}

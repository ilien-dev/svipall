//! How values read on screen.

use chrono::{Local, TimeZone};

/// `14:32:07` today, `28/11 14:32` on another day, in local time.
pub fn time(at_ms: i64, now_ms: i64) -> String {
    let (Some(at), Some(now)) = (local(at_ms), local(now_ms)) else {
        return at_ms.to_string();
    };
    if at.date_naive() == now.date_naive() {
        at.format("%H:%M:%S").to_string()
    } else {
        at.format("%d/%m %H:%M").to_string()
    }
}

/// `2026-11-28 14:32:07.412`, for the detail panel.
pub fn timestamp(at_ms: i64) -> String {
    local(at_ms)
        .map(|t| t.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
        .unwrap_or_default()
}

fn local(ms: i64) -> Option<chrono::DateTime<Local>> {
    Local.timestamp_millis_opt(ms).single()
}

/// `412 ms`, `6.8 s`, `2 m 05 s`.
pub fn duration(ms: u64) -> String {
    match ms {
        0..=999 => format!("{ms} ms"),
        1_000..=59_999 => format!("{:.1} s", ms as f64 / 1000.0),
        _ => format!("{} m {:02} s", ms / 60_000, (ms % 60_000) / 1000),
    }
}

/// A URL without its scheme, which every row would repeat.
pub fn target(t: &str) -> &str {
    t.strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t)
}

/// `3.204` style grouping is locale work; a thin space keeps it neutral.
pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

/// Minutes since, for "last checked".
pub fn ago_minutes(then_ms: i64, now_ms: i64) -> i64 {
    ((now_ms - then_ms).max(0)) / 60_000
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn durations_pick_their_unit() {
        assert_eq!(super::duration(412), "412 ms");
        assert_eq!(super::duration(6_800), "6.8 s");
        assert_eq!(super::duration(125_000), "2 m 05 s");
    }

    #[test]
    fn counts_group_thousands() {
        assert_eq!(super::count(999), "999");
        assert_eq!(super::count(1284), "1\u{2009}284");
    }
}

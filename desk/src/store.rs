//! Reading the journal. Everything here blocks and runs on NSH's blocking threads, never on the
//! engine thread; the UI gets plain values back.
//!
//! The app only reads, but `svipall_journal` has no read-only open: `Journal::open` creates the
//! file and its tables when they are missing. So the file is opened only once it exists, which
//! keeps the "no journal yet" state honest and never creates the server's file from here.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use svipall_journal::{Call, Entry, Facets, Filter, Journal};

/// Calls shown per page of the table.
pub const PAGE: u32 = 50;
/// How many calls the medians and percentiles are computed over. The crate has no aggregate
/// query for them, so they come from a capped listing.
pub const STATS_CAP: u32 = 5_000;
/// Facet lists are cut at this many values by the crate (`LIMIT 50`).
pub const FACET_CAP: usize = 50;

/// `$SVIPALL_HOME`, else `~/.svipall`, as the server resolves it.
pub fn svipall_home() -> PathBuf {
    match std::env::var_os("SVIPALL_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".svipall"),
    }
}

/// `$SVIPALL_HOME/journal.db`, else `~/.svipall/journal.db`.
pub fn journal_path() -> PathBuf {
    svipall_home().join(svipall_journal::FILE_NAME)
}

static OPEN: Mutex<Option<Arc<Journal>>> = Mutex::new(None);

/// The journal, opened once it exists; `None` while there is no file.
fn journal() -> Result<Option<Arc<Journal>>, String> {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(j) = open.as_ref() {
        return Ok(Some(j.clone()));
    }
    let path = journal_path();
    if !path.exists() {
        return Ok(None);
    }
    let j = Arc::new(Journal::open(&path).map_err(|e| e.to_string())?);
    *open = Some(j.clone());
    Ok(Some(j))
}

/// The time window the screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Min15,
    Hour1,
    Day1,
    Week1,
}

impl Range {
    pub const ALL: [Range; 4] = [Range::Min15, Range::Hour1, Range::Day1, Range::Week1];

    pub fn ms(self) -> i64 {
        match self {
            Range::Min15 => 15 * 60_000,
            Range::Hour1 => 3_600_000,
            Range::Day1 => 86_400_000,
            Range::Week1 => 7 * 86_400_000,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Range::Min15 => "range.15m",
            Range::Hour1 => "range.1h",
            Range::Day1 => "range.24h",
            Range::Week1 => "range.7d",
        }
    }
}

/// The facet chips the user turned on. The crate's `Filter` holds one value per field, so a
/// facet narrows to one value at a time (no OR within a facet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chips {
    pub entry: Option<Entry>,
    pub client: Option<String>,
    pub tool: Option<String>,
    pub ok: Option<bool>,
    pub blocked_reason: Option<String>,
    pub tier: Option<String>,
    pub exit: Option<String>,
}

impl Chips {
    pub fn is_empty(&self) -> bool {
        *self == Chips::default()
    }
}

/// What a refresh asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub text: String,
    pub range: Range,
    pub chips: Chips,
    pub page: u32,
    pub now_ms: i64,
    /// Also scan for the medians (the expensive part, kept off most live ticks).
    pub stats: bool,
}

impl Query {
    /// The search line and the time range, without the chips: what chip counts are taken over,
    /// so a chip's siblings keep their counts when it is on.
    fn base(&self) -> Filter {
        let mut f = Filter::from_query(&self.text);
        f.since_ms = Some(self.now_ms - self.range.ms());
        f
    }

    /// Everything the screen narrows by. A chip wins over the same field typed in the search line.
    fn full(&self) -> Filter {
        let mut f = self.base();
        let c = &self.chips;
        if c.entry.is_some() {
            f.entry = c.entry;
        }
        if c.ok.is_some() {
            f.ok = c.ok;
        }
        for (dst, src) in [
            (&mut f.client, &c.client),
            (&mut f.tool, &c.tool),
            (&mut f.blocked_reason, &c.blocked_reason),
            (&mut f.tier, &c.tier),
            (&mut f.exit, &c.exit),
        ] {
            if src.is_some() {
                dst.clone_from(src);
            }
        }
        f
    }
}

/// Medians and percentiles over the calls the filter keeps, at most [`STATS_CAP`] of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub scanned: usize,
    pub capped: bool,
    pub median_attempts: f64,
    pub max_attempts: usize,
    pub median_ms: u64,
    pub p95_ms: u64,
}

/// One refresh's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub path: String,
    /// The journal file is there.
    pub exists: bool,
    pub error: Option<String>,
    /// Counts with every filter on: the KPIs and "N of M".
    pub totals: Facets,
    /// Counts with the chips off: the chips' own numbers.
    pub chips: Facets,
    /// This page of the table, newest first.
    pub calls: Vec<Call>,
    pub stats: Option<Stats>,
}

/// Runs a query. Blocking.
pub fn load(q: &Query) -> Snapshot {
    let mut snap = Snapshot {
        path: journal_path().display().to_string(),
        ..Snapshot::default()
    };
    let journal = match journal() {
        Ok(Some(j)) => j,
        Ok(None) => return snap,
        Err(e) => {
            snap.error = Some(e);
            return snap;
        }
    };
    snap.exists = true;
    let full = q.full();
    let mut run = || -> Result<(), String> {
        snap.totals = journal.facets(&full).map_err(err)?;
        snap.chips = if q.chips.is_empty() {
            snap.totals.clone()
        } else {
            journal.facets(&q.base()).map_err(err)?
        };
        let mut page = full.clone();
        page.limit = Some(PAGE);
        page.offset = Some(q.page * PAGE);
        snap.calls = journal.list(&page).map_err(err)?;
        if q.stats {
            let mut all = full.clone();
            all.limit = Some(STATS_CAP);
            let calls = journal.list(&all).map_err(err)?;
            snap.stats = Some(stats(&calls));
        }
        Ok(())
    };
    if let Err(e) = run() {
        snap.error = Some(e);
    }
    snap
}

/// The call with its content. Blocking.
pub fn get(id: i64) -> Result<Option<Call>, String> {
    match journal()? {
        Some(j) => j.get(id).map_err(|e| e.to_string()),
        None => Ok(None),
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Attempts that went to the network: the crate's `attempt_count` counts those with a time, and
/// leaves out the notes written between attempts.
pub fn attempt_count(call: &Call) -> usize {
    call.attempts.iter().filter(|a| a.ms.is_some()).count()
}

fn stats(calls: &[Call]) -> Stats {
    let mut attempts: Vec<usize> = calls.iter().map(attempt_count).collect();
    let mut ms: Vec<u64> = calls.iter().map(|c| c.duration_ms).collect();
    attempts.sort_unstable();
    ms.sort_unstable();
    let median_attempts = match attempts.len() {
        0 => 0.0,
        n if n % 2 == 1 => attempts[n / 2] as f64,
        n => (attempts[n / 2 - 1] + attempts[n / 2]) as f64 / 2.0,
    };
    let pick = |p: f64| -> u64 {
        if ms.is_empty() {
            0
        } else {
            ms[((ms.len() - 1) as f64 * p).round() as usize]
        }
    };
    Stats {
        scanned: calls.len(),
        capped: calls.len() as u32 >= STATS_CAP,
        median_attempts,
        max_attempts: attempts.last().copied().unwrap_or(0),
        median_ms: pick(0.5),
        p95_ms: pick(0.95),
    }
}

/// The five rungs of the ladder, bottom first.
pub const TIERS: [&str; 5] = ["http", "browser", "stealth", "real", "warm"];

/// Where a tier name sits on the ladder; `native:<tier>` counts as its tier.
pub fn tier_index(tier: &str) -> Option<usize> {
    let tier = tier.strip_prefix("native:").unwrap_or(tier);
    TIERS.iter().position(|t| *t == tier)
}

/// The rung the call got to: the tier it used, else the last attempt that went out.
pub fn reached_tier(call: &Call) -> Option<usize> {
    call.tier_used.as_deref().and_then(tier_index).or_else(|| {
        call.attempts
            .iter()
            .rev()
            .filter(|a| a.ms.is_some())
            .find_map(|a| tier_index(&a.tier))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use svipall_journal::Attempt;

    #[test]
    fn native_tiers_sit_on_their_rung() {
        assert_eq!(tier_index("native:stealth"), Some(2));
        assert_eq!(tier_index("warm"), Some(4));
        assert_eq!(tier_index("search"), None);
    }

    #[test]
    fn the_reached_rung_falls_back_to_the_last_attempt() {
        let call = Call {
            attempts: vec![
                Attempt::parse("http: 403 (120ms) -> fingerprint_wall"),
                Attempt::parse("browser: 200 (900ms) OK"),
            ],
            ..Call::default()
        };
        assert_eq!(reached_tier(&call), Some(1));
    }

    #[test]
    fn chips_win_over_the_search_line() {
        let q = Query {
            text: "tool:web_search wiki".into(),
            range: Range::Day1,
            chips: Chips {
                tool: Some("web_fetch".into()),
                ..Chips::default()
            },
            page: 0,
            now_ms: 1_000_000_000,
            stats: false,
        };
        let f = q.full();
        assert_eq!(f.tool.as_deref(), Some("web_fetch"));
        assert_eq!(f.text.as_deref(), Some("wiki"));
        assert_eq!(f.since_ms, Some(1_000_000_000 - 86_400_000));
        assert_eq!(q.base().tool.as_deref(), Some("web_search"));
    }

    #[test]
    fn medians_of_an_even_count_average_the_middle() {
        let mk = |n: usize, ms: u64| Call {
            duration_ms: ms,
            attempts: (0..n)
                .map(|_| Attempt::parse("http: 200 (10ms) OK"))
                .collect(),
            ..Call::default()
        };
        let s = stats(&[mk(1, 100), mk(2, 200), mk(3, 300), mk(4, 400)]);
        assert_eq!(s.median_attempts, 2.5);
        assert_eq!(s.max_attempts, 4);
        assert_eq!(s.p95_ms, 400);
    }
}

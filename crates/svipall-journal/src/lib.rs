//! The journal: one row for every call svipall served, whoever asked and however it ended.
//!
//! The server appends; the desktop app and `web_status log=calls` read. A row says who asked (the
//! entry point, the client and, when it is known, the model), what was asked, every attempt the
//! ladder made with the tier, status and wall of each, where the call stopped, and what the caller
//! got back. The content is kept compressed and is the first thing retention lets go of: a call's
//! record outlives its page.
//!
//! Nothing secret is written. [`redact`] runs over the arguments before they are stored: a header
//! value that authenticates, a cookie, a password in a proxy URL and a request body never reach
//! the file, while a `${NAME}` reference, which is what the caller wrote, stays.
//!
//! Several processes write the same file (one `svipall-mcp` per harness session, the CLI,
//! `svipall serve`), so the database runs in WAL mode with a busy timeout, and every statement is
//! short.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params_from_iter, Connection, OptionalExtension, ToSql};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The schema this build writes. Every statement is `IF NOT EXISTS`, so an older file is brought
/// up to date by opening it.
pub const SCHEMA_VERSION: i64 = 1;

/// The file's name under `~/.svipall`.
pub const FILE_NAME: &str = "journal.db";

/// Which door the call came in through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Entry {
    #[default]
    Mcp,
    Cli,
    Rest,
}

impl Entry {
    pub fn as_str(self) -> &'static str {
        match self {
            Entry::Mcp => "mcp",
            Entry::Cli => "cli",
            Entry::Rest => "rest",
        }
    }

    pub fn parse(s: &str) -> Option<Entry> {
        match s.to_ascii_lowercase().as_str() {
            "mcp" => Some(Entry::Mcp),
            "cli" => Some(Entry::Cli),
            "rest" => Some(Entry::Rest),
            _ => None,
        }
    }
}

/// One step of the ladder, as the server wrote it, and what can be read out of it.
///
/// `text` is the line exactly as the response carried it under `attempts`; the other fields are
/// read from it and are `None` where the line does not say. A note between attempts ("retrying on
/// a fresh profile") is kept too, with no status and no time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub text: String,
    /// The route the line names: a tier, or `native:<tier>`.
    pub tier: String,
    pub status: Option<u16>,
    pub ms: Option<u64>,
    /// The attempt delivered the page.
    pub ok: bool,
    /// What stopped it, after `->`.
    pub reason: Option<String>,
    /// The exit the attempt went out through, when the server knew it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<String>,
    /// The HTTP version the answer came over, when the tier reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
}

impl Attempt {
    /// Reads a line of the `attempts` list. Never fails: what it cannot read stays in `text`.
    pub fn parse(line: &str) -> Attempt {
        let mut a = Attempt {
            text: line.to_string(),
            ..Attempt::default()
        };
        let Some((route, rest)) = line.split_once(": ") else {
            return a;
        };
        if route.contains(' ') {
            return a;
        }
        a.tier = route.to_string();
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.len() == 3 {
            a.status = digits.parse().ok();
        }
        if let Some(open) = rest.find('(') {
            if let Some(close) = rest[open..].find("ms)") {
                a.ms = rest[open + 1..open + close].parse().ok();
            }
        }
        if let Some((_, why)) = rest.split_once(" -> ") {
            a.reason = Some(why.trim().to_string());
        }
        a.ok = a.status.is_some()
            && (rest.trim_end().ends_with(" OK") || rest.contains("not modified"));
        a
    }
}

/// Something that happened during the call, for the detailed log. `at_ms` counts from the call's
/// start; `level` 0 is what a reader wants by default, 1 the technical detail.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at_ms: u64,
    pub kind: String,
    pub msg: String,
    #[serde(default)]
    pub level: u8,
}

/// One call, as it is written and as it is read back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    /// Assigned by the journal; ignored on append.
    #[serde(default)]
    pub id: i64,
    /// When the call arrived, in milliseconds since the Unix epoch.
    pub at_ms: i64,
    pub entry: Entry,
    /// The client's own name: the MCP `clientInfo.name`, or the harness a CLI call was started from.
    pub client: Option<String>,
    pub client_version: Option<String>,
    /// The model behind the client, only when something reported it. Never guessed.
    pub model: Option<String>,
    /// The process that served the call, so calls group by session.
    pub session: Option<String>,
    /// The id the client gave this tool call (Claude Code's `_meta["claudecode/toolUseId"]`): the
    /// exact key a hook's report of the model is joined on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    /// The tool the caller named (`web_fetch`), not the internal operation.
    pub tool: String,
    /// The URL, the query or whatever the call was about, as one line.
    pub target: String,
    /// The host of `target` when it is a URL. Filled on append when left empty.
    pub domain: Option<String>,
    pub ok: bool,
    pub blocked_reason: Option<String>,
    /// The note the response carried for its reader, if any.
    pub note: Option<String>,
    pub tier_used: Option<String>,
    pub exit: Option<String>,
    pub port: Option<u16>,
    pub protocol: Option<String>,
    pub status: Option<u16>,
    pub quality: Option<String>,
    pub duration_ms: u64,
    /// How many characters of content reached the caller.
    pub delivered_chars: Option<u64>,
    /// The caller got part of it and a cursor for the rest.
    pub truncated: bool,
    pub from_cache: bool,
    pub out_file: Option<String>,
    /// The error, when the call failed before it had a result.
    pub error: Option<String>,
    /// The arguments, after [`redact`].
    pub args: Option<Value>,
    pub attempts: Vec<Attempt>,
    pub events: Vec<Event>,
    /// The response without its content, which is kept apart in `content`.
    pub result: Option<Value>,
    /// What came back, as text. Not read by [`Journal::list`].
    pub content: Option<String>,
    /// Size of the stored content, compressed. 0 when none is kept.
    #[serde(default)]
    pub content_bytes: u64,
}

/// What a listing keeps. Every field narrows; `None` lets everything through.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub entry: Option<Entry>,
    pub client: Option<String>,
    pub model: Option<String>,
    pub tool: Option<String>,
    pub ok: Option<bool>,
    pub blocked_reason: Option<String>,
    pub tier: Option<String>,
    pub exit: Option<String>,
    /// The host, or a parent of it: `example.com` takes `www.example.com` too.
    pub domain: Option<String>,
    /// Words looked for in the URL, the reason, the note, the error, the client and the model.
    pub text: Option<String>,
    pub min_attempts: Option<u32>,
    pub min_duration_ms: Option<u64>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

impl Filter {
    /// Reads a search line: `field:value` pairs narrow, everything else is text to look for.
    ///
    /// Fields: `client`, `model`, `tool`, `reason`, `tier`, `exit`, `domain`, `entry`
    /// (`mcp|cli|rest`), `ok` (`true|false`), `attempts>=N`, `ms>=N`. A value may be quoted.
    /// A colon in anything else (a URL, a time) leaves the word as text.
    pub fn from_query(line: &str) -> Filter {
        let mut f = Filter::default();
        let mut words: Vec<String> = Vec::new();
        for token in tokens(line) {
            if let Some(n) = token
                .strip_prefix("attempts>=")
                .and_then(|n| n.parse().ok())
            {
                f.min_attempts = Some(n);
                continue;
            }
            if let Some(n) = token.strip_prefix("ms>=").and_then(|n| n.parse().ok()) {
                f.min_duration_ms = Some(n);
                continue;
            }
            let Some((key, value)) = token.split_once(':') else {
                words.push(token);
                continue;
            };
            let value = value.trim_matches('"').to_string();
            match key.to_ascii_lowercase().as_str() {
                "client" => f.client = Some(value),
                "model" => f.model = Some(value),
                "tool" => f.tool = Some(value),
                "reason" => f.blocked_reason = Some(value),
                "tier" => f.tier = Some(value),
                "exit" => f.exit = Some(value),
                "domain" => f.domain = Some(value),
                "entry" if Entry::parse(&value).is_some() => f.entry = Entry::parse(&value),
                "ok" if matches!(value.as_str(), "true" | "false") => f.ok = Some(value == "true"),
                _ => words.push(token),
            }
        }
        if !words.is_empty() {
            f.text = Some(words.join(" "));
        }
        f
    }
}

/// Splits on spaces, keeping a quoted value with its key: `client:"claude code"` is one token.
fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                cur.push(ch);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Counts over the calls a filter keeps, for the facets a reader narrows with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facets {
    pub total: u64,
    pub ok: u64,
    pub refused: u64,
    pub entry: Vec<(String, u64)>,
    pub client: Vec<(String, u64)>,
    pub model: Vec<(String, u64)>,
    pub tool: Vec<(String, u64)>,
    pub blocked_reason: Vec<(String, u64)>,
    pub tier: Vec<(String, u64)>,
    pub exit: Vec<(String, u64)>,
    pub domain: Vec<(String, u64)>,
}

/// How much the journal keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Retention {
    /// Calls older than this go, record and content.
    pub max_age_ms: Option<i64>,
    /// The stored content, compressed, is trimmed to this, oldest first. Records stay.
    pub max_content_bytes: Option<u64>,
    pub now_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PruneReport {
    pub calls_removed: u64,
    pub contents_removed: u64,
}

/// The journal file. Cheap to share: one connection behind a lock, statements kept short.
pub struct Journal {
    conn: Mutex<Connection>,
}

const COLUMNS: &str = "id, at_ms, entry, client, client_version, model, session, tool, target, \
    domain, ok, blocked_reason, note, tier_used, exit, port, protocol, status, quality, \
    duration_ms, delivered_chars, truncated, from_cache, out_file, error, args, attempts, events, \
    result, content_bytes, tool_use_id";

impl Journal {
    pub fn open(path: &Path) -> rusqlite::Result<Journal> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Several servers open the file at once when a harness starts its sessions together, and
        // switching to WAL or creating the tables takes a lock the busy handler does not always
        // wait for. A refusal while opening is retried for a few seconds, never surfaced.
        let mut tries = 0;
        loop {
            match Self::open_once(path) {
                Err(rusqlite::Error::SqliteFailure(e, _))
                    if e.code == rusqlite::ErrorCode::DatabaseBusy && tries < 100 =>
                {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                other => return other,
            }
        }
    }

    fn open_once(path: &Path) -> rusqlite::Result<Journal> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS calls (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                at_ms INTEGER NOT NULL,
                entry TEXT NOT NULL,
                client TEXT, client_version TEXT, model TEXT, session TEXT,
                tool TEXT NOT NULL,
                target TEXT NOT NULL,
                domain TEXT,
                ok INTEGER NOT NULL,
                blocked_reason TEXT, note TEXT, tier_used TEXT, exit TEXT,
                port INTEGER, protocol TEXT, status INTEGER, quality TEXT,
                duration_ms INTEGER NOT NULL,
                delivered_chars INTEGER,
                truncated INTEGER NOT NULL DEFAULT 0,
                from_cache INTEGER NOT NULL DEFAULT 0,
                out_file TEXT, error TEXT,
                args TEXT, attempts TEXT, events TEXT, result TEXT, tool_use_id TEXT,
                attempt_count INTEGER NOT NULL DEFAULT 0,
                content BLOB,
                content_bytes INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS hints (
                tool_use_id TEXT PRIMARY KEY,
                model TEXT NOT NULL,
                session_id TEXT,
                at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS calls_at ON calls(at_ms);
            CREATE INDEX IF NOT EXISTS calls_domain ON calls(domain, at_ms);
            CREATE INDEX IF NOT EXISTS calls_ok ON calls(ok, at_ms);",
        )?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Journal {
            conn: Mutex::new(conn),
        })
    }

    /// Records the model a client's hook reported for one tool call, keyed by the call's own id.
    /// The server reads it back when that call arrives; nothing else ever joins on it.
    pub fn hint(
        &self,
        tool_use_id: &str,
        model: &str,
        session_id: Option<&str>,
        at_ms: i64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT OR REPLACE INTO hints (tool_use_id, model, session_id, at_ms) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![tool_use_id, model, session_id, at_ms],
        )?;
        Ok(())
    }

    /// Writes a call and returns its id. The arguments are redacted here, whoever built the call.
    pub fn append(&self, call: &Call) -> rusqlite::Result<i64> {
        let target = scrub_userinfo(&call.target);
        let domain = call.domain.clone().or_else(|| host_of(&target));
        let port = call.port.or_else(|| port_of(&target));
        let args = call.args.as_ref().map(redact).map(|v| v.to_string());
        let attempts = serde_json::to_string(&call.attempts).unwrap_or_default();
        let events = serde_json::to_string(&call.events).unwrap_or_default();
        let result = call.result.as_ref().map(Value::to_string);
        let content = call.content.as_deref().map(deflate);
        let content_bytes = content.as_ref().map_or(0, |c| c.len() as i64);
        let attempt_count = call.attempts.iter().filter(|a| a.ms.is_some()).count() as i64;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let model = match (&call.model, &call.tool_use_id) {
            (Some(m), _) => Some(m.clone()),
            (None, Some(id)) => conn
                .query_row(
                    "SELECT model FROM hints WHERE tool_use_id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?,
            _ => None,
        };
        conn.execute(
            "INSERT INTO calls (at_ms, entry, client, client_version, model, session, tool, target,
                domain, ok, blocked_reason, note, tier_used, exit, port, protocol, status, quality,
                duration_ms, delivered_chars, truncated, from_cache, out_file, error, args, attempts,
                events, result, attempt_count, content, content_bytes, tool_use_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32)",
            rusqlite::params![
                call.at_ms,
                call.entry.as_str(),
                call.client,
                call.client_version,
                model,
                call.session,
                call.tool,
                target,
                domain,
                call.ok,
                call.blocked_reason,
                call.note,
                call.tier_used,
                call.exit,
                port,
                call.protocol,
                call.status,
                call.quality,
                call.duration_ms as i64,
                call.delivered_chars.map(|n| n as i64),
                call.truncated,
                call.from_cache,
                call.out_file,
                call.error,
                args,
                attempts,
                events,
                result,
                attempt_count,
                content,
                content_bytes,
                call.tool_use_id,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// One call with its content.
    pub fn get(&self, id: i64) -> rusqlite::Result<Option<Call>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            &format!("SELECT {COLUMNS}, content FROM calls WHERE id = ?1"),
            [id],
            |r| {
                let mut call = row_to_call(r)?;
                let blob: Option<Vec<u8>> = r.get(31)?;
                call.content = blob.as_deref().and_then(inflate);
                Ok(call)
            },
        )
        .optional()
    }

    /// The calls a filter keeps, newest first, without their content.
    pub fn list(&self, filter: &Filter) -> rusqlite::Result<Vec<Call>> {
        let (clause, params) = where_clause(filter);
        let limit = filter.limit.unwrap_or(200).min(5_000);
        let offset = filter.offset.unwrap_or(0);
        let sql = format!(
            "SELECT {COLUMNS} FROM calls {clause} ORDER BY at_ms DESC, id DESC LIMIT {limit} OFFSET {offset}"
        );
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params_from_iter(params.iter().map(|p| p.as_ref())),
            row_to_call,
        )?;
        rows.collect()
    }

    /// Counts per value of each facet over what the filter keeps.
    pub fn facets(&self, filter: &Filter) -> rusqlite::Result<Facets> {
        let (clause, params) = where_clause(filter);
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let bind = || params_from_iter(params.iter().map(|p| p.as_ref()));
        let (total, ok): (i64, i64) = conn.query_row(
            &format!("SELECT COUNT(*), COALESCE(SUM(ok), 0) FROM calls {clause}"),
            bind(),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let count = |column: &str| -> rusqlite::Result<Vec<(String, u64)>> {
            let sql = format!(
                "SELECT {column}, COUNT(*) AS n FROM calls {clause} {and} {column} IS NOT NULL \
                 GROUP BY {column} ORDER BY n DESC LIMIT 50",
                and = if clause.is_empty() { "WHERE" } else { "AND" }
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(bind(), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
            })?;
            rows.collect()
        };
        Ok(Facets {
            total: total as u64,
            ok: ok as u64,
            refused: (total - ok) as u64,
            entry: count("entry")?,
            client: count("client")?,
            model: count("model")?,
            tool: count("tool")?,
            blocked_reason: count("blocked_reason")?,
            tier: count("tier_used")?,
            exit: count("exit")?,
            domain: count("domain")?,
        })
    }

    /// Applies a retention: old calls go whole, then the content of the oldest goes until what is
    /// stored fits the cap.
    pub fn prune(&self, keep: &Retention) -> rusqlite::Result<PruneReport> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut report = PruneReport::default();
        // A hint is read the moment its call arrives, a second or so after it is written.
        conn.execute(
            "DELETE FROM hints WHERE at_ms < ?1",
            [keep.now_ms - 86_400_000],
        )?;
        if let Some(age) = keep.max_age_ms {
            report.calls_removed =
                conn.execute("DELETE FROM calls WHERE at_ms < ?1", [keep.now_ms - age])? as u64;
        }
        if let Some(cap) = keep.max_content_bytes {
            let mut stored: i64 = conn.query_row(
                "SELECT COALESCE(SUM(content_bytes), 0) FROM calls",
                [],
                |r| r.get(0),
            )?;
            if stored as u64 > cap {
                let mut stmt = conn.prepare(
                    "SELECT id, content_bytes FROM calls WHERE content IS NOT NULL ORDER BY at_ms, id",
                )?;
                let rows: Vec<(i64, i64)> = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                drop(stmt);
                for (id, bytes) in rows {
                    if stored as u64 <= cap {
                        break;
                    }
                    conn.execute(
                        "UPDATE calls SET content = NULL, content_bytes = 0 WHERE id = ?1",
                        [id],
                    )?;
                    stored -= bytes;
                    report.contents_removed += 1;
                }
            }
        }
        Ok(report)
    }
}

fn where_clause(f: &Filter) -> (String, Vec<Box<dyn ToSql>>) {
    let mut parts: Vec<String> = Vec::new();
    let mut params: Vec<Box<dyn ToSql>> = Vec::new();
    fn push(
        parts: &mut Vec<String>,
        params: &mut Vec<Box<dyn ToSql>>,
        sql: &str,
        value: Box<dyn ToSql>,
    ) {
        params.push(value);
        parts.push(sql.replace('?', &format!("?{}", params.len())));
    }
    if let Some(v) = f.since_ms {
        push(&mut parts, &mut params, "at_ms >= ?", Box::new(v));
    }
    if let Some(v) = f.until_ms {
        push(&mut parts, &mut params, "at_ms <= ?", Box::new(v));
    }
    if let Some(v) = f.entry {
        push(&mut parts, &mut params, "entry = ?", Box::new(v.as_str()));
    }
    if let Some(v) = &f.client {
        push(&mut parts, &mut params, "client = ?", Box::new(v.clone()));
    }
    if let Some(v) = &f.model {
        push(&mut parts, &mut params, "model = ?", Box::new(v.clone()));
    }
    if let Some(v) = &f.tool {
        push(&mut parts, &mut params, "tool = ?", Box::new(v.clone()));
    }
    if let Some(v) = f.ok {
        push(&mut parts, &mut params, "ok = ?", Box::new(v));
    }
    if let Some(v) = &f.blocked_reason {
        push(
            &mut parts,
            &mut params,
            "blocked_reason = ?",
            Box::new(v.clone()),
        );
    }
    if let Some(v) = &f.tier {
        push(
            &mut parts,
            &mut params,
            "tier_used = ?",
            Box::new(v.clone()),
        );
    }
    if let Some(v) = &f.exit {
        push(&mut parts, &mut params, "exit = ?", Box::new(v.clone()));
    }
    if let Some(v) = &f.domain {
        let v = v.trim().to_ascii_lowercase();
        params.push(Box::new(v.clone()));
        let a = params.len();
        params.push(Box::new(format!("%.{v}")));
        let b = params.len();
        parts.push(format!("(domain = ?{a} OR domain LIKE ?{b})"));
    }
    if let Some(v) = f.min_attempts {
        push(&mut parts, &mut params, "attempt_count >= ?", Box::new(v));
    }
    if let Some(v) = f.min_duration_ms {
        params.push(Box::new(v as i64));
        parts.push(format!("duration_ms >= ?{}", params.len()));
    }
    if let Some(text) = f.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        for word in text.split_whitespace() {
            params.push(Box::new(format!("%{}%", word.replace(['%', '_'], ""))));
            let n = params.len();
            parts.push(format!(
                "(target LIKE ?{n} OR blocked_reason LIKE ?{n} OR note LIKE ?{n} OR error LIKE ?{n} \
                 OR client LIKE ?{n} OR model LIKE ?{n} OR tool LIKE ?{n})"
            ));
        }
    }
    let clause = if parts.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", parts.join(" AND "))
    };
    (clause, params)
}

fn row_to_call(r: &rusqlite::Row<'_>) -> rusqlite::Result<Call> {
    let json = |i: usize| -> rusqlite::Result<Option<Value>> {
        Ok(r.get::<_, Option<String>>(i)?
            .and_then(|s| serde_json::from_str(&s).ok()))
    };
    Ok(Call {
        id: r.get(0)?,
        at_ms: r.get(1)?,
        entry: Entry::parse(&r.get::<_, String>(2)?).unwrap_or_default(),
        client: r.get(3)?,
        client_version: r.get(4)?,
        model: r.get(5)?,
        session: r.get(6)?,
        tool: r.get(7)?,
        target: r.get(8)?,
        domain: r.get(9)?,
        ok: r.get(10)?,
        blocked_reason: r.get(11)?,
        note: r.get(12)?,
        tier_used: r.get(13)?,
        exit: r.get(14)?,
        port: r.get(15)?,
        protocol: r.get(16)?,
        status: r.get(17)?,
        quality: r.get(18)?,
        duration_ms: r.get::<_, i64>(19)? as u64,
        delivered_chars: r.get::<_, Option<i64>>(20)?.map(|n| n as u64),
        truncated: r.get(21)?,
        from_cache: r.get(22)?,
        out_file: r.get(23)?,
        error: r.get(24)?,
        args: json(25)?,
        attempts: json(26)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default(),
        events: json(27)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default(),
        result: json(28)?,
        content: None,
        content_bytes: r.get::<_, i64>(29)? as u64,
        tool_use_id: r.get(30)?,
    })
}

fn deflate(text: &str) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = enc.write_all(text.as_bytes());
    enc.finish().unwrap_or_default()
}

fn inflate(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    flate2::read::DeflateDecoder::new(bytes)
        .read_to_string(&mut out)
        .ok()?;
    Some(out)
}

/// The host of a URL, lower-cased, or `None` when the text is not one.
pub fn host_of(target: &str) -> Option<String> {
    let (_, rest) = target.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]"))?
    } else {
        authority.split(':').next()?.to_string()
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn port_of(target: &str) -> Option<u16> {
    let (scheme, rest) = target.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let after_host = authority.rsplit(']').next()?;
    if let Some((_, port)) = after_host.rsplit_once(':') {
        if let Ok(p) = port.parse() {
            return Some(p);
        }
    }
    match scheme.to_ascii_lowercase().as_str() {
        "https" | "wss" => Some(443),
        "http" | "ws" => Some(80),
        _ => None,
    }
}

/// Keys whose value authenticates someone. Matched without case.
const SECRET_KEYS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "api-key",
    "apikey",
    "api_key",
    "x-auth-token",
    "x-csrf-token",
    "token",
    "access_token",
    "password",
    "passwd",
    "secret",
    "client_secret",
];

/// The arguments with every secret taken out, ready to be stored or shown.
///
/// A value under a key that authenticates is replaced, unless it is only a `${NAME}` reference; a
/// request body is replaced by its size; a password inside a URL is cut out wherever it appears.
pub fn redact(args: &Value) -> Value {
    fn walk(key: Option<&str>, v: &Value) -> Value {
        let secret_key = key.is_some_and(|k| SECRET_KEYS.iter().any(|s| s.eq_ignore_ascii_case(k)));
        match v {
            Value::String(s) if key == Some("body") => {
                if is_reference(s) {
                    v.clone()
                } else {
                    Value::String(format!("[body, {} bytes]", s.len()))
                }
            }
            Value::String(s) if secret_key && !is_reference(s) => {
                Value::String("[redacted]".into())
            }
            Value::String(s) => Value::String(scrub_userinfo(s)),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), walk(Some(k), v)))
                    .collect(),
            ),
            Value::Array(items) => Value::Array(items.iter().map(|v| walk(key, v)).collect()),
            Value::Number(_) | Value::Bool(_) | Value::Null if secret_key => {
                Value::String("[redacted]".into())
            }
            _ => v.clone(),
        }
    }
    walk(None, args)
}

fn is_reference(s: &str) -> bool {
    let t = s.trim();
    t.starts_with("${") && t.ends_with('}') && !t[2..t.len() - 1].contains(['$', '{', '}'])
}

/// `scheme://user:password@host` becomes `scheme://user:[redacted]@host`, wherever it appears.
fn scrub_userinfo(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        out.push_str(&rest[..i + 3]);
        rest = &rest[i + 3..];
        let end = rest.find(['/', '?', '#', ' ', '"']).unwrap_or(rest.len());
        let authority = &rest[..end];
        match authority.rfind('@') {
            Some(at) => {
                let userinfo = &authority[..at];
                match userinfo.split_once(':') {
                    Some((user, pass)) if !is_reference(pass) => {
                        out.push_str(user);
                        out.push_str(":[redacted]");
                    }
                    _ => out.push_str(userinfo),
                }
                out.push_str(&authority[at..]);
            }
            None => out.push_str(authority),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

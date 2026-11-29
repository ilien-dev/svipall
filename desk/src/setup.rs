//! Installing svipall into the harnesses on this machine: `svipall setup --detect` lists them,
//! `svipall setup --harness <id> [--method <m>]` installs into one. The CLI knows where each
//! harness keeps its plugins, MCP servers and skills, so the app asks it and only shows the answer.
//!
//! The CLI calls block and run on NSH's blocking threads. [`Model`] is the screen's state, kept
//! free of NSH so the tests drive it directly.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use crate::update::quiet;

/// What `svipall setup --detect` prints.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Detection {
    #[serde(default)]
    pub harnesses: Vec<Harness>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Harness {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub detected: bool,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub svipall: Presence,
    #[serde(default)]
    pub install: Install,
}

/// Whether svipall is already in the harness, and how.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Presence {
    #[serde(default)]
    pub present: bool,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Install {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub methods: Vec<String>,
    #[serde(default)]
    pub default: Option<String>,
    /// The method the CLI recommends; the same as `default` in the contract, read first.
    #[serde(default)]
    pub recommended: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

impl Install {
    /// The recommended method, else the default, if it is one of the methods offered.
    pub fn preferred(&self) -> Option<&str> {
        self.recommended
            .iter()
            .chain(&self.default)
            .find(|m| self.methods.contains(m))
            .map(String::as_str)
    }
}

/// What `svipall setup --harness <id>` prints.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Outcome {
    #[serde(default)]
    pub harness: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub changed: Vec<String>,
    #[serde(default)]
    pub already: bool,
    #[serde(default)]
    pub note: Option<String>,
}

/// How svipall sits in a harness (a `kind`) or would (a method), as the app names it: `plugin`,
/// `mcp + skill`, `mcp`, `cli + skill`. The CLI may join the parts with `+`, `_`, `-`, `,` or
/// spaces.
pub fn kind_key(kind: &str) -> Option<&'static str> {
    let mut parts: Vec<String> = kind
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    parts.sort();
    parts.dedup();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    match parts.as_slice() {
        ["plugin"] => Some("setup.kind.plugin"),
        ["mcp", "skill"] => Some("setup.kind.mcp_skill"),
        ["mcp"] => Some("setup.kind.mcp"),
        ["cli", "skill"] => Some("setup.kind.cli_skill"),
        ["cli"] => Some("setup.kind.cli"),
        ["skill"] => Some("setup.kind.skill"),
        _ => None,
    }
}

/// One method under two spellings (`mcp+skill` and `skill_mcp`).
pub fn same_method(a: &str, b: &str) -> bool {
    match (kind_key(a), kind_key(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// The keys [`kind_key`] can answer, for the translation test.
#[cfg(test)]
pub const KIND_KEYS: [&str; 6] = [
    "setup.kind.plugin",
    "setup.kind.mcp_skill",
    "setup.kind.mcp",
    "setup.kind.cli_skill",
    "setup.kind.cli",
    "setup.kind.skill",
];

/// Why a CLI call gave nothing to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// No `svipall` next to this app nor on PATH.
    NotFound,
    /// It ran and said something else than the contract: the first line it printed.
    Failed(String),
}

pub fn install(harness: &str, method: Option<&str>) -> Result<Outcome, Failure> {
    let cli = crate::update::find_cli().ok_or(Failure::NotFound)?;
    install_with(&cli, harness, method)
}

pub fn detect_with(cli: &Path) -> Result<Detection, Failure> {
    run(cli, &["setup", "--detect"])
}

pub fn install_with(cli: &Path, harness: &str, method: Option<&str>) -> Result<Outcome, Failure> {
    let mut args = vec!["setup", "--harness", harness];
    if let Some(m) = method {
        args.extend(["--method", m]);
    }
    run(cli, &args)
}

fn run<T: serde::de::DeserializeOwned>(cli: &Path, args: &[&str]) -> Result<T, Failure> {
    let out = quiet(Command::new(cli).args(args))
        .output()
        .map_err(|e| Failure::Failed(format!("{}: {e}", cli.display())))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed = out.status.success().then(|| parse(&text)).flatten();
    parsed.ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err
            .lines()
            .chain(text.lines())
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no output");
        Failure::Failed(format!("svipall {}: {first}", args.join(" ")))
    })
}

/// The JSON object in the output; anything printed around it is ignored.
pub fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Option<T> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(&text[start..=end]).ok()
}

/// Where the screen is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// Nothing asked yet.
    #[default]
    Idle,
    Detecting,
    /// No svipall to ask: the first install is offered ([`Bootstrap`]).
    Missing,
    /// The binaries were just installed for a goal other than the harnesses.
    Installed(Goal),
    Failed(String),
    Ready,
}

/// What the person wants svipall for, when it is not installed at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// The binaries, then the harnesses found.
    Harnesses,
    /// The binaries only; the person wires them up.
    CliOnly,
    /// The binaries and the local REST API.
    Rest,
}

/// The first install, while [`Phase::Missing`].
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Bootstrap {
    #[default]
    Choose,
    Installing(Goal),
    Failed(Goal, String),
}

/// Where one harness's install is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    None,
    /// Picked, waiting for the one before it.
    Queued,
    Installing,
    Done(Outcome),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub harness: Harness,
    /// Ticked for the next install. Only an installable row can be.
    pub selected: bool,
    /// The method the next install uses.
    pub method: Option<String>,
    pub progress: Progress,
}

impl Row {
    /// Detected, without svipall, and the CLI can install into it.
    pub fn installable(&self) -> bool {
        let h = &self.harness;
        h.detected && !h.svipall.present && h.install.available
    }

    /// The methods svipall could move to: not the one it is in now.
    pub fn switch_targets(&self) -> Vec<String> {
        let now = self.harness.svipall.kind.as_deref().unwrap_or("");
        self.harness
            .install
            .methods
            .iter()
            .filter(|m| !same_method(m, now))
            .cloned()
            .collect()
    }

    /// svipall is there and the CLI explains, in its note, how to move it to another method:
    /// only then is a switch offered, never a second method beside the first.
    pub fn switchable(&self) -> bool {
        let h = &self.harness;
        h.detected
            && h.svipall.present
            && h.install.available
            && h.install
                .note
                .as_deref()
                .is_some_and(|n| !n.trim().is_empty())
            && !self.switch_targets().is_empty()
    }

    fn busy(&self) -> bool {
        matches!(self.progress, Progress::Queued | Progress::Installing)
    }
}

/// The Set up screen's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub phase: Phase,
    /// Detected first, in the CLI's order, then the ones not detected.
    pub rows: Vec<Row>,
    /// The `svipall` the screen talks to, as found.
    pub cli: Option<String>,
    pub bootstrap: Bootstrap,
    /// What the release installer printed, line by line.
    pub log: Vec<String>,
}

impl Model {
    /// Nothing of svipall to use yet: no CLI, or a CLI in no harness. The navigation says so.
    pub fn needs_setup(&self) -> bool {
        match self.phase {
            Phase::Missing => true,
            Phase::Ready => !self.rows.iter().any(|r| r.harness.svipall.present),
            _ => false,
        }
    }

    /// Starts the release installer for `goal`; false when it cannot start now.
    pub fn choose(&mut self, goal: Goal) -> bool {
        let free = matches!(self.bootstrap, Bootstrap::Choose | Bootstrap::Failed(..));
        if self.phase != Phase::Missing || !free {
            return false;
        }
        self.bootstrap = Bootstrap::Installing(goal);
        self.log.clear();
        true
    }

    pub fn log_lines(&mut self, lines: impl IntoIterator<Item = String>) {
        self.log.extend(lines);
    }

    /// The installer finished: with the `svipall` it installed, or why it failed. For the
    /// harnesses the next step is a detection, which the caller starts.
    pub fn installed(&mut self, result: Result<String, String>) {
        let Bootstrap::Installing(goal) = self.bootstrap else {
            return;
        };
        match result {
            Ok(cli) => {
                self.cli = Some(cli);
                self.bootstrap = Bootstrap::Choose;
                self.phase = match goal {
                    Goal::Harnesses => Phase::Detecting,
                    other => Phase::Installed(other),
                };
            }
            Err(e) => self.bootstrap = Bootstrap::Failed(goal, e),
        }
    }

    /// Queues a move of an installed harness to another method.
    pub fn switch(&mut self, id: &str, method: &str) {
        if self.installing() {
            return;
        }
        if let Some(r) = self
            .row_mut(id)
            .filter(|r| r.switchable() && r.switch_targets().iter().any(|m| m == method))
        {
            r.method = Some(method.to_string());
            r.progress = Progress::Queued;
        }
    }

    pub fn start_detect(&mut self) {
        self.phase = Phase::Detecting;
    }

    /// Takes a detection. A result shown on a row stays, so a fresh detection after an install
    /// still says which files changed.
    pub fn detected(&mut self, result: Result<Detection, Failure>) {
        let d = match result {
            Ok(d) => d,
            Err(Failure::NotFound) => {
                self.phase = Phase::Missing;
                return;
            }
            Err(Failure::Failed(e)) => {
                self.phase = Phase::Failed(e);
                return;
            }
        };
        let old = std::mem::take(&mut self.rows);
        let (mut found, absent): (Vec<_>, Vec<_>) =
            d.harnesses.into_iter().partition(|h| h.detected);
        found.extend(absent);
        self.rows = found
            .into_iter()
            .map(|harness| {
                let before = old.iter().find(|r| r.harness.id == harness.id);
                let method = before
                    .and_then(|r| r.method.clone())
                    .filter(|m| harness.install.methods.contains(m))
                    .or_else(|| harness.install.preferred().map(str::to_string))
                    .or_else(|| harness.install.methods.first().cloned());
                let progress = before
                    .map(|r| r.progress.clone())
                    .filter(|p| matches!(p, Progress::Done(_) | Progress::Failed(_)))
                    .unwrap_or_default();
                let mut row = Row {
                    harness,
                    selected: false,
                    method,
                    progress,
                };
                row.selected =
                    row.installable() && before.is_none_or(|r| r.selected || !r.installable());
                row
            })
            .collect();
        self.phase = Phase::Ready;
    }

    pub fn toggle(&mut self, id: &str) {
        if self.installing() {
            return;
        }
        if let Some(r) = self.row_mut(id).filter(|r| r.installable()) {
            r.selected = !r.selected;
        }
    }

    pub fn set_method(&mut self, id: &str, method: &str) {
        if self.installing() {
            return;
        }
        if let Some(r) = self
            .row_mut(id)
            .filter(|r| r.harness.install.methods.iter().any(|m| m == method))
        {
            r.method = Some(method.to_string());
        }
    }

    pub fn selected_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| r.selected && r.installable())
            .count()
    }

    pub fn installing(&self) -> bool {
        self.rows.iter().any(Row::busy)
    }

    /// Queues every ticked row; the first install to run comes back from [`Model::next`].
    pub fn queue_selected(&mut self) {
        if self.installing() {
            return;
        }
        for r in &mut self.rows {
            if r.selected && r.installable() {
                r.progress = Progress::Queued;
            }
        }
    }

    /// The next queued install, now marked as running: one at a time, since two harnesses can
    /// share a file. `None` when the queue is empty or one is still running.
    pub fn next(&mut self) -> Option<(String, Option<String>)> {
        if self.rows.iter().any(|r| r.progress == Progress::Installing) {
            return None;
        }
        let r = self
            .rows
            .iter_mut()
            .find(|r| r.progress == Progress::Queued)?;
        r.progress = Progress::Installing;
        Some((r.harness.id.clone(), r.method.clone()))
    }

    /// Takes the answer of an install. A success marks svipall present with the method used and
    /// unticks the row.
    pub fn finished(&mut self, id: &str, result: Result<Outcome, Failure>) {
        let Some(r) = self.row_mut(id) else { return };
        match result {
            Ok(o) => {
                r.harness.svipall.present = true;
                let method = if o.method.is_empty() {
                    r.method.clone()
                } else {
                    Some(o.method.clone())
                };
                r.harness.svipall.kind = method;
                r.selected = false;
                r.progress = Progress::Done(o);
            }
            Err(Failure::NotFound) => {
                r.progress =
                    Progress::Failed("svipall not found next to this app or on PATH".into())
            }
            Err(Failure::Failed(e)) => r.progress = Progress::Failed(e),
        }
    }

    fn row_mut(&mut self, id: &str) -> Option<&mut Row> {
        self.rows.iter_mut().find(|r| r.harness.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DETECT: &str = r#"{"harnesses":[
      {"id":"cursor","name":"Cursor","detected":false,"evidence":[],
       "svipall":{"present":false,"kind":null,"paths":[]},
       "install":{"available":true,"methods":["mcp"],"default":"mcp","note":null}},
      {"id":"claude-code","name":"Claude Code","detected":true,"evidence":["~/.claude","claude on PATH"],
       "svipall":{"present":true,"kind":"plugin","paths":["C:/Users/x/.claude/plugins/svipall"]},
       "install":{"available":true,"methods":["plugin","skill"],"default":"plugin","recommended":"plugin","note":null}},
      {"id":"codex","name":"Codex","detected":true,"evidence":["~/.codex"],
       "svipall":{"present":false,"kind":null,"paths":[]},
       "install":{"available":true,"methods":["skill","mcp","mcp+skill"],"default":"skill","recommended":"skill","note":null}},
      {"id":"gemini","name":"Gemini CLI","detected":true,"evidence":["gemini on PATH"],
       "svipall":{"present":false,"kind":null,"paths":[]},
       "install":{"available":false,"methods":[],"default":null,"note":"Not supported yet."}}
    ]}"#;

    fn ready() -> Model {
        let mut m = Model::default();
        m.start_detect();
        m.detected(Ok(parse(DETECT).unwrap()));
        m
    }

    fn outcome(id: &str, method: &str) -> Outcome {
        Outcome {
            harness: id.into(),
            method: method.into(),
            changed: vec!["~/.codex/config.toml".into()],
            already: false,
            note: Some("Restart Codex so it reads the new skill.".into()),
        }
    }

    #[test]
    fn the_detection_is_read_from_the_cli_output() {
        let d: Detection = parse(&format!("warming up\n{DETECT}\n")).unwrap();
        assert_eq!(d.harnesses.len(), 4);
        let cc = &d.harnesses[1];
        assert_eq!(cc.name, "Claude Code");
        assert_eq!(cc.evidence, ["~/.claude", "claude on PATH"]);
        assert!(cc.svipall.present);
        assert_eq!(cc.svipall.kind.as_deref(), Some("plugin"));
        assert_eq!(cc.install.methods, ["plugin", "skill"]);
        assert_eq!(cc.install.recommended.as_deref(), Some("plugin"));
        assert_eq!(cc.install.default.as_deref(), Some("plugin"));
        assert_eq!(
            d.harnesses[3].install.note.as_deref(),
            Some("Not supported yet.")
        );
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let d: Detection = parse(r#"{"harnesses":[{"id":"x"}]}"#).unwrap();
        assert_eq!(d.harnesses[0].name, "");
        assert!(!d.harnesses[0].detected && !d.harnesses[0].install.available);
    }

    #[test]
    fn the_outcome_is_read_from_the_cli_output() {
        let o: Outcome = parse(
            r#"{"harness":"codex","method":"skill","changed":["a","b"],"already":false,"note":"Restart Codex so it reads the new skill."}"#,
        )
        .unwrap();
        assert_eq!(
            o,
            Outcome {
                changed: vec!["a".into(), "b".into()],
                ..outcome("codex", "skill")
            }
        );
    }

    #[test]
    fn kinds_are_named_however_the_parts_are_joined() {
        assert_eq!(kind_key("plugin"), Some("setup.kind.plugin"));
        assert_eq!(kind_key("mcp+skill"), Some("setup.kind.mcp_skill"));
        assert_eq!(kind_key("skill_mcp"), Some("setup.kind.mcp_skill"));
        assert_eq!(kind_key("CLI + skill"), Some("setup.kind.cli_skill"));
        assert_eq!(kind_key("mcp"), Some("setup.kind.mcp"));
        assert_eq!(kind_key("extension"), None);
    }

    #[test]
    fn detected_rows_come_first_and_only_installable_ones_are_ticked() {
        let m = ready();
        assert_eq!(m.phase, Phase::Ready);
        let ids: Vec<_> = m.rows.iter().map(|r| r.harness.id.as_str()).collect();
        assert_eq!(ids, ["claude-code", "codex", "gemini", "cursor"]);
        let ticked: Vec<_> = m.rows.iter().map(|r| r.selected).collect();
        assert_eq!(ticked, [false, true, false, false]);
        assert_eq!(m.selected_count(), 1);
        assert_eq!(
            m.rows[1].method.as_deref(),
            Some("skill"),
            "the default method"
        );
    }

    #[test]
    fn a_missing_cli_and_a_failed_one_are_told_apart() {
        let mut m = Model::default();
        m.detected(Err(Failure::NotFound));
        assert_eq!(m.phase, Phase::Missing);
        m.detected(Err(Failure::Failed("boom".into())));
        assert_eq!(m.phase, Phase::Failed("boom".into()));
    }

    #[test]
    fn toggling_and_methods_only_touch_installable_rows() {
        let mut m = ready();
        m.toggle("claude-code");
        m.toggle("gemini");
        m.toggle("cursor");
        assert_eq!(m.selected_count(), 1);
        m.toggle("codex");
        assert_eq!(m.selected_count(), 0);
        m.set_method("codex", "mcp");
        assert_eq!(m.rows[1].method.as_deref(), Some("mcp"));
        m.set_method("codex", "plugin");
        assert_eq!(
            m.rows[1].method.as_deref(),
            Some("mcp"),
            "not one of its methods"
        );
    }

    #[test]
    fn installs_run_one_at_a_time_and_keep_their_result() {
        let mut m = ready();
        m.rows[3].harness.detected = true; // cursor too
        m.rows[3].selected = true;
        assert_eq!(m.selected_count(), 2);
        assert_eq!(m.next(), None, "nothing queued yet");
        m.queue_selected();
        assert!(m.installing());
        assert_eq!(m.next(), Some(("codex".into(), Some("skill".into()))));
        assert_eq!(m.next(), None, "codex is still running");
        m.toggle("codex");
        assert!(m.rows[1].selected, "no change while installing");
        m.finished("codex", Ok(outcome("codex", "skill")));
        assert_eq!(m.next(), Some(("cursor".into(), Some("mcp".into()))));
        m.finished("cursor", Err(Failure::Failed("permission denied".into())));
        assert_eq!(m.next(), None);
        assert!(!m.installing());

        let codex = &m.rows[1];
        assert!(codex.harness.svipall.present && !codex.selected);
        assert_eq!(codex.harness.svipall.kind.as_deref(), Some("skill"));
        assert!(matches!(&codex.progress, Progress::Done(o) if o.note.is_some()));
        assert_eq!(
            m.rows[3].progress,
            Progress::Failed("permission denied".into())
        );
        assert!(m.rows[3].selected, "a failed row stays ticked to try again");
    }

    #[test]
    fn a_new_detection_keeps_results_and_choices() {
        let mut m = ready();
        m.set_method("codex", "mcp");
        m.queue_selected();
        let (id, _) = m.next().unwrap();
        m.finished(&id, Ok(outcome("codex", "mcp")));
        m.start_detect();
        // The CLI now reports codex with svipall present.
        let mut d: Detection = parse(DETECT).unwrap();
        d.harnesses[2].svipall.present = true;
        d.harnesses[2].svipall.kind = Some("mcp".into());
        m.detected(Ok(d));
        let codex = &m.rows[1];
        assert!(matches!(codex.progress, Progress::Done(_)));
        assert_eq!(codex.method.as_deref(), Some("mcp"));
        assert!(!codex.selected);
    }

    #[test]
    fn the_recommended_method_is_picked_first() {
        let i = Install {
            available: true,
            methods: vec!["mcp".into(), "skill".into(), "mcp+skill".into()],
            default: Some("mcp".into()),
            recommended: Some("skill".into()),
            note: None,
        };
        assert_eq!(i.preferred(), Some("skill"));
        let i = Install {
            recommended: Some("plugin".into()),
            ..i
        };
        assert_eq!(i.preferred(), Some("mcp"), "not offered: the default");
    }

    #[test]
    fn an_installed_harness_switches_only_when_the_cli_explains_how() {
        let mut m = ready();
        assert!(!m.rows[0].switchable(), "claude-code: no note");
        assert_eq!(m.rows[0].switch_targets(), ["skill"]);
        m.switch("claude-code", "skill");
        assert_eq!(m.rows[0].progress, Progress::None);

        m.rows[0].harness.install.note = Some("Switching to skill removes the plugin.".into());
        assert!(m.rows[0].switchable());
        m.switch("claude-code", "plugin");
        assert_eq!(m.rows[0].progress, Progress::None, "already its method");
        m.switch("claude-code", "skill");
        assert_eq!(m.next(), Some(("claude-code".into(), Some("skill".into()))));
        m.finished("claude-code", Ok(outcome("claude-code", "skill")));
        assert_eq!(m.rows[0].harness.svipall.kind.as_deref(), Some("skill"));
        assert_eq!(m.rows[0].switch_targets(), ["plugin"]);
    }

    #[test]
    fn without_svipall_the_first_install_leads_to_the_goal() {
        let mut m = Model::default();
        assert!(
            !m.choose(Goal::CliOnly),
            "only once svipall is known missing"
        );
        m.detected(Err(Failure::NotFound));
        assert!(m.needs_setup());
        assert!(m.choose(Goal::Harnesses));
        assert!(!m.choose(Goal::Rest), "one install at a time");
        m.log_lines(["latest release: v2.7.0".to_string()]);
        m.installed(Err("could not read the latest release".into()));
        assert_eq!(
            m.bootstrap,
            Bootstrap::Failed(Goal::Harnesses, "could not read the latest release".into())
        );
        assert_eq!(m.log, ["latest release: v2.7.0"]);

        assert!(
            m.choose(Goal::Harnesses),
            "a failed install can be tried again"
        );
        assert!(m.log.is_empty());
        m.installed(Ok("C:/p/svipall.exe".into()));
        assert_eq!(m.phase, Phase::Detecting);
        assert_eq!(m.cli.as_deref(), Some("C:/p/svipall.exe"));
        m.detected(Ok(parse(DETECT).unwrap()));
        assert_eq!(m.phase, Phase::Ready);
        assert!(!m.needs_setup(), "claude-code has svipall");

        let mut m = Model::default();
        m.detected(Err(Failure::NotFound));
        m.choose(Goal::Rest);
        m.installed(Ok("svipall".into()));
        assert_eq!(m.phase, Phase::Installed(Goal::Rest));
        assert!(!m.needs_setup());
    }

    #[test]
    fn a_cli_in_no_harness_still_needs_setup() {
        let mut d: Detection = parse(DETECT).unwrap();
        d.harnesses[1].svipall.present = false;
        let mut m = Model::default();
        m.detected(Ok(d));
        assert!(m.needs_setup());
    }

    /// A stand-in `svipall` that answers the contract, run as a real child process.
    #[test]
    fn the_cli_is_run_with_the_contract_arguments() {
        let dir = std::env::temp_dir().join(format!("desk-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(windows)]
        let cli = {
            let p = dir.join("svipall.cmd");
            std::fs::write(
                &p,
                "@echo off\r\nif \"%2\"==\"--detect\" (echo {\"harnesses\":[{\"id\":\"codex\",\"detected\":true}]}& exit /b 0)\r\nif \"%2\"==\"--harness\" (echo {\"harness\":\"%3\",\"method\":\"%5\",\"changed\":[\"f\"]}& exit /b 0)\r\necho bad arguments 1>&2\r\nexit /b 2\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(windows))]
        let cli = {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.join("svipall");
            std::fs::write(
                &p,
                "#!/bin/sh\nif [ \"$2\" = --detect ]; then echo '{\"harnesses\":[{\"id\":\"codex\",\"detected\":true}]}'; exit 0; fi\nif [ \"$2\" = --harness ]; then echo \"{\\\"harness\\\":\\\"$3\\\",\\\"method\\\":\\\"$5\\\",\\\"changed\\\":[\\\"f\\\"]}\"; exit 0; fi\necho bad arguments >&2; exit 2\n",
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let d = detect_with(&cli).unwrap();
        assert_eq!(d.harnesses[0].id, "codex");
        let o = install_with(&cli, "codex", Some("skill")).unwrap();
        assert_eq!((o.harness.as_str(), o.method.as_str()), ("codex", "skill"));
        assert_eq!(o.changed, ["f"]);
        let err = run::<Outcome>(&cli, &["setup", "--bogus"]).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(e) if e.contains("bad arguments")),
            "{err:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

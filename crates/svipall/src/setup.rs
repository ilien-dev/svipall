//! `svipall setup`: find the agent harnesses on this machine and wire svipall into one of them.
//!
//! Detection reads the harness's own home and looks for its command on PATH. What is already
//! installed comes from `update::installations`, so `setup` and `update` can never disagree about
//! it. An install never copies a binary: it points the harness at the `svipall-mcp` next to the
//! running `svipall`, and the skill files it writes are the ones compiled into this build, so they
//! match its commands and need no network.
//!
//! Where each harness keeps things is borrowed, not guessed:
//! - vercel-labs/skills `src/agents.ts` (MIT): `CODEX_HOME` or `~/.codex` for Codex with its
//!   skills in `~/.agents/skills`; `$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`, on
//!   every OS including Windows (xdg-basedir, never `%APPDATA%` or `~/Library`); `~/.cursor`.
//! - OpenCode's config schema (`McpLocal` in `packages/opencode/src/config/config.ts`): an entry
//!   under `mcp` is `{type: "local", command: [..], enabled}`.
//! - Codex `config.toml`: `[mcp_servers.<name>]` with `command` and `args`, which is what
//!   `codex mcp add` writes; edited here with toml_edit, as Codex does, so comments survive.
//! - nozomio-labs/nia-wizard and easysoft/zentao-cli `add-mcp`: an existing `[mcp_servers.x]`
//!   section is replaced in place, never appended a second time.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The canonical skill, the updater skill and OpenCode's `/svipall-update` command, as this
/// build ships them. Copies inside the crate, because a published crate cannot reach the
/// repository root; `scripts/sync-plugin` refreshes them and a test holds them equal.
pub const SKILL: &str = include_str!("../assets/skill/SKILL.md");
pub const UPDATE_SKILL: &str = include_str!("../assets/svipall-update/SKILL.md");
pub const OPENCODE_COMMAND: &str = include_str!("../assets/opencode/svipall-update.md");

const MARKETPLACE: &str = "ilien-dev/svipall";
const PLUGIN: &str = "svipall@svipall";
const OPENCODE_SCHEMA: &str = "https://opencode.ai/config.json";

/// `name` with this platform's executable suffix.
pub fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// A path as the JSON shows it: forward slashes on every OS.
pub fn shown(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Everything detection and installation read from the machine, passed in so tests can supply
/// a home of their own.
#[derive(Clone, Debug)]
pub struct Machine {
    pub home: PathBuf,
    /// The working directory, for project-level entries `update::installations` also finds.
    pub project: PathBuf,
    /// The directories of PATH, in order.
    pub path: Vec<PathBuf>,
    /// `CODEX_HOME`, else `~/.codex`.
    pub codex_home: PathBuf,
    /// `XDG_CONFIG_HOME`, else `~/.config`.
    pub config_home: PathBuf,
    /// Where `svipall` and `svipall-mcp` are.
    pub bin_dir: PathBuf,
}

impl Machine {
    pub fn for_home(home: &Path, project: &Path, bin_dir: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            project: project.to_path_buf(),
            path: Vec::new(),
            codex_home: home.join(".codex"),
            config_home: home.join(".config"),
            bin_dir: bin_dir.to_path_buf(),
        }
    }

    pub fn current() -> Result<Self> {
        let home = dirs::home_dir().context("this machine has no home directory")?;
        let exe = std::env::current_exe().context("locating the running svipall")?;
        let bin = exe
            .parent()
            .context("the running svipall has no directory")?;
        let mut m = Self::for_home(&home, &std::env::current_dir().unwrap_or_default(), bin);
        let set = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        if let Some(dir) = set("CODEX_HOME") {
            m.codex_home = dir;
        }
        if let Some(dir) = set("XDG_CONFIG_HOME") {
            m.config_home = dir;
        }
        m.path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Ok(m)
    }

    fn mcp(&self) -> PathBuf {
        self.bin_dir.join(exe("svipall-mcp"))
    }

    /// The command on PATH. On Windows an npm shim is `claude.cmd`, which spawning `claude` would
    /// not find, so every PATHEXT extension is tried and the full path is what runs.
    fn which(&self, name: &str) -> Option<PathBuf> {
        let names: Vec<String> = if cfg!(windows) {
            let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
            exts.split(';')
                .filter(|e| !e.is_empty())
                .map(|e| format!("{name}{}", e.to_lowercase()))
                .collect()
        } else {
            vec![name.to_string()]
        };
        self.path
            .iter()
            .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
            .find(|p| p.is_file())
    }

    fn tilde(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", shown(rest)),
            Err(_) => shown(path),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Id {
    Claude,
    Codex,
    OpenCode,
    Cursor,
}

struct Harness {
    id: Id,
    key: &'static str,
    name: &'static str,
    command: &'static str,
}

const HARNESSES: [Harness; 4] = [
    Harness {
        id: Id::Claude,
        key: "claude-code",
        name: "Claude Code",
        command: "claude",
    },
    Harness {
        id: Id::Codex,
        key: "codex",
        name: "Codex",
        command: "codex",
    },
    Harness {
        id: Id::OpenCode,
        key: "opencode",
        name: "OpenCode",
        command: "opencode",
    },
    Harness {
        id: Id::Cursor,
        key: "cursor",
        name: "Cursor",
        command: "cursor",
    },
];

impl Harness {
    fn homes(&self, m: &Machine) -> Vec<PathBuf> {
        match self.id {
            Id::Claude => vec![m.home.join(".claude")],
            Id::Codex => vec![m.codex_home.clone()],
            Id::OpenCode => vec![m.config_home.join("opencode"), m.home.join(".opencode")],
            Id::Cursor => vec![m.home.join(".cursor")],
        }
    }

    /// Every method, the recommended one first.
    fn methods(&self) -> &'static [&'static str] {
        match self.id {
            Id::Claude => &["plugin", "skill", "mcp"],
            _ => &["skill", "mcp", "mcp+skill"],
        }
    }

    fn skills_dir(&self, m: &Machine) -> PathBuf {
        match self.id {
            Id::Claude => m.home.join(".claude/skills"),
            Id::Codex => m.home.join(".agents/skills"),
            Id::OpenCode => m.config_home.join("opencode/skills"),
            Id::Cursor => m.home.join(".cursor/skills"),
        }
    }

    fn mcp_config(&self, m: &Machine) -> PathBuf {
        match self.id {
            Id::Claude => m.home.join(".claude.json"),
            Id::Codex => m.codex_home.join("config.toml"),
            Id::OpenCode => {
                let dir = m.config_home.join("opencode");
                let jsonc = dir.join("opencode.jsonc");
                if !dir.join("opencode.json").is_file() && jsonc.is_file() {
                    jsonc
                } else {
                    dir.join("opencode.json")
                }
            }
            Id::Cursor => m.home.join(".cursor/mcp.json"),
        }
    }

    fn installation(&self, m: &Machine) -> Option<crate::update::Installation> {
        crate::update::installations_at(&m.home, &m.project, &m.codex_home, &m.config_home)
            .into_iter()
            .find(|i| i.harness == self.name)
    }
}

fn harness(id: &str) -> Result<&'static Harness> {
    HARNESSES.iter().find(|h| h.key == id).with_context(|| {
        let known: Vec<&str> = HARNESSES.iter().map(|h| h.key).collect();
        format!("unknown harness {id:?}; setup knows {}", known.join(", "))
    })
}

#[derive(Serialize)]
struct Present {
    present: bool,
    kind: Option<&'static str>,
    paths: Vec<String>,
}

#[derive(Serialize)]
struct Install {
    available: bool,
    methods: Vec<&'static str>,
    default: &'static str,
    /// The same as `default`, named for the reader who asks which one to pick.
    recommended: &'static str,
    note: Option<String>,
}

#[derive(Serialize)]
struct Detected {
    id: &'static str,
    name: &'static str,
    detected: bool,
    evidence: Vec<String>,
    svipall: Present,
    install: Install,
}

/// Every supported harness, whether it is on this machine and by what evidence, whether it
/// already has svipall and how, and how it would be installed.
pub fn detect(m: &Machine) -> Value {
    let has_mcp = m.mcp().is_file();
    let harnesses: Vec<Detected> = HARNESSES
        .iter()
        .map(|h| {
            let mut evidence: Vec<String> = h
                .homes(m)
                .iter()
                .filter(|d| d.is_dir())
                .map(|d| m.tilde(d))
                .collect();
            let cli = m.which(h.command);
            if cli.is_some() {
                evidence.push(format!("{} on PATH", h.command));
            }
            let found = h.installation(m);
            let methods: Vec<&'static str> = h
                .methods()
                .iter()
                .copied()
                .filter(|method| has_mcp || !method.contains("mcp"))
                .collect();
            let mut notes = Vec::new();
            if h.id == Id::Claude && cli.is_none() {
                notes.push(
                    "The plugin is installed with Claude Code's `claude` command, which is not on \
                     PATH; the skill method works without it."
                        .to_string(),
                );
            }
            if !has_mcp {
                notes.push(format!(
                    "svipall-mcp is not next to this svipall in {}, so no MCP entry can point at it.",
                    shown(&m.bin_dir)
                ));
            }
            let default = methods[0];
            Detected {
                id: h.key,
                name: h.name,
                detected: !evidence.is_empty(),
                svipall: Present {
                    present: found.is_some(),
                    kind: found.as_ref().map(|i| i.kind),
                    paths: found
                        .map(|i| i.paths.iter().map(|p| shown(p)).collect())
                        .unwrap_or_default(),
                },
                install: Install {
                    available: !evidence.is_empty(),
                    methods,
                    default,
                    recommended: default,
                    note: (!notes.is_empty()).then(|| notes.join(" ")),
                },
                evidence,
            }
        })
        .collect();
    json!({ "harnesses": harnesses })
}

/// What an install did, or with `dry_run` would do.
#[derive(Debug, Serialize)]
pub struct Outcome {
    pub harness: String,
    pub method: String,
    /// Files written.
    pub changed: Vec<String>,
    /// Nothing needed changing.
    pub already: bool,
    pub note: Option<String>,
    /// Commands run, the program by its full path.
    pub ran: Vec<String>,
    /// Copies of configs taken before editing them.
    pub backups: Vec<String>,
    pub dry_run: bool,
    /// Declined because svipall already reaches this harness another way; `note` says how.
    pub refused: bool,
}

/// Runs a program with arguments and returns its stdout. Injected so tests never spawn one.
pub type Runner<'a> = dyn FnMut(&Path, &[String]) -> Result<String> + 'a;

enum Step {
    Write {
        path: PathBuf,
        text: String,
        backup: bool,
    },
    Run {
        program: PathBuf,
        args: Vec<String>,
    },
}

/// Install svipall into `harness` by `method` (its default when `None`). Idempotent: what is
/// already in place is left alone, so a second run reports `already` and changes nothing.
pub fn install(
    m: &Machine,
    harness_id: &str,
    method: Option<&str>,
    dry_run: bool,
    run: &mut Runner<'_>,
) -> Result<Outcome> {
    let h = harness(harness_id)?;
    let method = method.unwrap_or(h.methods()[0]);
    if !h.methods().contains(&method) {
        bail!(
            "{} does not install with {method:?}; its methods are {}",
            h.name,
            h.methods().join(", ")
        );
    }
    let wants_mcp = method.contains("mcp");
    if wants_mcp && !m.mcp().is_file() {
        bail!(
            "{} is not next to this svipall, and an MCP entry must point at it; use --method skill",
            shown(&m.mcp())
        );
    }
    let existing = h.installation(m);
    let mut out = Outcome {
        harness: h.key.into(),
        method: method.into(),
        changed: Vec::new(),
        already: false,
        note: None,
        ran: Vec::new(),
        backups: Vec::new(),
        dry_run,
        refused: false,
    };

    // The plugin brings its own skill and MCP entry: beside a hand-made one, svipall would load
    // twice. Refused in both directions rather than removing something the user put there.
    if h.id == Id::Claude {
        if let Some(found) = &existing {
            let conflict = match (found.kind, method) {
                ("plugin", "plugin") => None,
                ("plugin", _) => Some(format!(
                    "Claude Code already has svipall through its plugin, which carries the skill \
                     and the MCP server, so nothing was installed. To use the {method} method \
                     instead, remove the plugin first: claude plugin uninstall {PLUGIN}"
                )),
                (kind, "plugin") => Some(format!(
                    "Claude Code already reaches svipall through {kind} ({}); the plugin beside \
                     it would load svipall twice, so nothing was installed. Remove those first \
                     (the svipall and svipall-update folders in ~/.claude/skills, and \
                     `claude mcp remove --scope user svipall`), then run this again.",
                    found
                        .paths
                        .iter()
                        .map(|p| shown(p))
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
                _ => None,
            };
            if let Some(note) = conflict {
                out.refused = true;
                out.note = Some(note);
                return Ok(out);
            }
        }
    }

    // A skill copied somewhere else this harness reads (a project folder, OpenCode's older
    // `~/.opencode`) would be a second svipall skill beside the one written here.
    if method.contains("skill") {
        let target = h.skills_dir(m).join("svipall/SKILL.md");
        let elsewhere: Vec<String> = existing
            .iter()
            .flat_map(|i| i.paths.iter())
            .filter(|p| p.ends_with("svipall/SKILL.md") && **p != target)
            .map(|p| shown(p))
            .collect();
        if !elsewhere.is_empty() {
            out.refused = true;
            out.note = Some(format!(
                "{} already reads a svipall skill from {}; a second copy in {} would compete \
                 with it, so nothing was installed. Remove that one first, or keep it.",
                h.name,
                elsewhere.join(", "),
                shown(&h.skills_dir(m))
            ));
            return Ok(out);
        }
    }

    let mut steps = Vec::new();
    if method == "plugin" {
        let claude = m.which("claude").context(
            "claude is not on PATH, so the plugin cannot be installed from here; install Claude \
             Code's CLI, or use --method skill",
        )?;
        if existing.as_ref().map(|i| i.kind) != Some("plugin") {
            if !knows_marketplace(m) {
                steps.push(Step::Run {
                    program: claude.clone(),
                    args: words(&["plugin", "marketplace", "add", MARKETPLACE]),
                });
            }
            steps.push(Step::Run {
                program: claude,
                args: words(&["plugin", "install", PLUGIN, "--scope", "user"]),
            });
        }
    }
    if method.contains("skill") {
        let dir = h.skills_dir(m);
        let mut files = vec![
            (dir.join("svipall/SKILL.md"), SKILL),
            (dir.join("svipall-update/SKILL.md"), UPDATE_SKILL),
        ];
        if h.id == Id::OpenCode {
            files.push((
                m.config_home.join("opencode/commands/svipall-update.md"),
                OPENCODE_COMMAND,
            ));
        }
        for (path, text) in files {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
                steps.push(Step::Write {
                    path,
                    text: text.into(),
                    backup: false,
                });
            }
        }
    }
    if wants_mcp {
        steps.extend(mcp_step(h, m)?);
    }

    if steps.is_empty() {
        out.already = true;
        let kind = existing.map_or(method, |i| i.kind);
        let mut note = format!(
            "Nothing to change: {} already has svipall ({kind}).",
            h.name
        );
        if method == "skill" && kind.contains("mcp") {
            note.push_str(&format!(
                " Its MCP entry stays in {}; remove it there to run on the skill alone.",
                shown(&h.mcp_config(m))
            ));
        }
        out.note = Some(note);
        return Ok(out);
    }

    for step in steps {
        match step {
            Step::Write { path, text, backup } => {
                if !dry_run {
                    if backup && path.is_file() {
                        let copy = backup_path(&path);
                        std::fs::copy(&path, &copy)
                            .with_context(|| format!("backing up {}", path.display()))?;
                        out.backups.push(shown(&copy));
                    }
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)
                            .with_context(|| format!("creating {}", parent.display()))?;
                    }
                    std::fs::write(&path, text)
                        .with_context(|| format!("writing {}", path.display()))?;
                }
                out.changed.push(shown(&path));
            }
            Step::Run { program, args } => {
                let line = format!("{} {}", shown(&program), args.join(" "));
                if !dry_run {
                    run(&program, &args).with_context(|| format!("running {line}"))?;
                }
                out.ran.push(line);
            }
        }
    }
    out.note = Some(restart_note(h, method, m));
    Ok(out)
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| s.to_string()).collect()
}

fn knows_marketplace(m: &Machine) -> bool {
    std::fs::read_to_string(m.home.join(".claude/plugins/known_marketplaces.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v.get("svipall").is_some())
}

fn backup_path(path: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".bak-{stamp}"));
    path.with_file_name(name)
}

fn restart_note(h: &Harness, method: &str, m: &Machine) -> String {
    let mut note = match method {
        "plugin" => "Restart Claude Code, then run /svipall:setup.".to_string(),
        "skill" => format!("Restart {} so it reads the new skill.", h.name),
        "mcp" => format!("Restart {} so it starts the svipall MCP server.", h.name),
        _ => format!(
            "Restart {} so it reads the new skill and starts the svipall MCP server.",
            h.name
        ),
    };
    if method == "skill" && !m.path.contains(&m.bin_dir) {
        note.push_str(&format!(
            " The skill runs `svipall`, and {} is not on PATH: add it, or the agent will not find it.",
            shown(&m.bin_dir)
        ));
    }
    note
}

/// The steps that register `svipall-mcp`, or none when the entry already points at it.
fn mcp_step(h: &Harness, m: &Machine) -> Result<Vec<Step>> {
    let mcp = m.mcp().display().to_string();
    let config = h.mcp_config(m);
    let write = |text: String| Step::Write {
        path: config.clone(),
        text,
        backup: true,
    };
    if h.id == Id::Claude {
        // Claude Code rewrites ~/.claude.json while it runs, so its own command registers the
        // server when it is there (an entry pointing elsewhere is removed, then added again);
        // the file is edited only when the command is not on PATH.
        let current = read_json(&config)
            .ok()
            .and_then(|v| v.pointer("/mcpServers/svipall/command").cloned());
        if let Some(claude) = m.which("claude") {
            if current.as_ref().and_then(Value::as_str) == Some(mcp.as_str()) {
                return Ok(Vec::new());
            }
            let mut steps = Vec::new();
            if current.is_some() {
                steps.push(Step::Run {
                    program: claude.clone(),
                    args: words(&["mcp", "remove", "--scope", "user", "svipall"]),
                });
            }
            steps.push(Step::Run {
                program: claude,
                args: words(&["mcp", "add", "--scope", "user", "svipall", "--", &mcp]),
            });
            return Ok(steps);
        }
    }
    let step = match h.id {
        Id::Codex => codex_entry(&config, &mcp)?.map(write),
        Id::OpenCode => json_entry(
            &config,
            "mcp",
            json!({"type": "local", "command": [mcp], "enabled": true}),
            Some(OPENCODE_SCHEMA),
            "register it with `opencode mcp add svipall --global -- <path to svipall-mcp>`",
        )?
        .map(write),
        Id::Cursor => json_entry(
            &config,
            "mcpServers",
            json!({"command": mcp}),
            None,
            "add mcpServers.svipall to it by hand",
        )?
        .map(write),
        Id::Claude => json_entry(
            &config,
            "mcpServers",
            json!({"type": "stdio", "command": mcp, "args": [], "env": {}}),
            None,
            "register it with `claude mcp add --scope user svipall -- <path to svipall-mcp>`",
        )?
        .map(write),
    };
    Ok(step.into_iter().collect())
}

fn read_json(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

/// The config with `<table>.svipall` set to `entry`, or None when it already is. A file that is
/// not plain JSON (OpenCode allows comments) is left alone: a strict rewrite would drop them.
fn json_entry(
    path: &Path,
    table: &str,
    entry: Value,
    schema: Option<&str>,
    instead: &str,
) -> Result<Option<String>> {
    let mut root = if path.is_file() {
        let text = std::fs::read_to_string(path)?;
        match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => v,
            _ => bail!(
                "{} is not plain JSON (comments, perhaps), so it was left alone; {instead}",
                shown(path)
            ),
        }
    } else {
        let mut v = json!({});
        if let Some(schema) = schema {
            v["$schema"] = json!(schema);
        }
        v
    };
    if root.get(table).is_some_and(|t| !t.is_object()) {
        bail!("{table} in {} is not an object; {instead}", shown(path));
    }
    if root.get(table).and_then(|t| t.get("svipall")) == Some(&entry) {
        return Ok(None);
    }
    if root.get(table).is_none() {
        root[table] = json!({});
    }
    root[table]["svipall"] = entry;
    Ok(Some(serde_json::to_string_pretty(&root)? + "\n"))
}

/// Codex's config.toml with `[mcp_servers.svipall] command` set, or None when it already is.
/// Every other key, comment and table stays where it was.
fn codex_entry(path: &Path, mcp: &str) -> Result<Option<String>> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .with_context(|| format!("{} is not valid TOML, so it was left alone", shown(path)))?;
    if !doc.contains_key("mcp_servers") {
        let mut t = toml_edit::Table::new();
        t.set_implicit(true);
        doc.insert("mcp_servers", toml_edit::Item::Table(t));
    }
    let servers = doc["mcp_servers"]
        .as_table_like_mut()
        .with_context(|| format!("mcp_servers in {} is not a table", shown(path)))?;
    if servers.get("svipall").is_none() {
        servers.insert("svipall", toml_edit::Item::Table(toml_edit::Table::new()));
    }
    let entry = servers
        .get_mut("svipall")
        .and_then(|i| i.as_table_like_mut())
        .with_context(|| format!("mcp_servers.svipall in {} is not a table", shown(path)))?;
    if entry.get("command").and_then(|c| c.as_str()) == Some(mcp) {
        return Ok(None);
    }
    entry.insert("command", toml_edit::value(mcp));
    Ok(Some(doc.to_string()))
}

/// `svipall setup`: detection without `harness`, an install with it.
pub fn run(harness: Option<&str>, method: Option<&str>, dry_run: bool) -> Result<Value> {
    let m = Machine::current()?;
    let Some(harness) = harness else {
        return Ok(detect(&m));
    };
    let mut spawn = |program: &Path, args: &[String]| -> Result<String> {
        let out = std::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .with_context(|| format!("starting {}", program.display()))?;
        if !out.status.success() {
            bail!(
                "{} exited with {}: {}{}",
                program.display(),
                out.status,
                String::from_utf8_lossy(&out.stdout).trim(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    serde_json::to_value(install(&m, harness, method, dry_run, &mut spawn)?)
        .context("serializing the setup report")
}

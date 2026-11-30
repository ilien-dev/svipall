//! The update check: `svipall update --check` run as a child process, its JSON read back. The CLI
//! already knows the install channel and the command for it, so the app asks it instead of
//! repeating that logic. Also the running svipall processes an update would close.
//!
//! Everything here blocks and runs on NSH's blocking threads.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

/// What `svipall update --check` prints.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Report {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub install_command: String,
    #[serde(default)]
    pub release_url: String,
    #[serde(default)]
    pub note: Option<String>,
    /// Every harness that has svipall, each with the version it runs.
    #[serde(default)]
    pub installations: Vec<Installation>,
}

/// One harness that has svipall, as the CLI found it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Installation {
    pub harness: String,
    /// `plugin`, `mcp + skill`, `mcp` or `cli + skill`.
    #[serde(default)]
    pub kind: String,
    /// None for a skill older than the binary, or from a CLI that does not say.
    #[serde(default)]
    pub version: Option<String>,
    /// None from a CLI that predates the field: unknown, not current.
    #[serde(default)]
    pub outdated: Option<bool>,
}

impl Installation {
    /// Claude Code updates its plugin through the marketplace, not `svipall update`.
    pub fn is_plugin(&self) -> bool {
        self.kind == "plugin"
    }
}

impl Report {
    /// The harnesses behind the latest release.
    pub fn behind(&self) -> impl Iterator<Item = &Installation> {
        self.installations
            .iter()
            .filter(|i| i.outdated == Some(true))
    }

    /// A newer binary, or a harness whose copy is behind.
    pub fn needs_update(&self) -> bool {
        self.update_available || self.behind().next().is_some()
    }
}

/// A running svipall process.
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub image: String,
    pub pid: u32,
    /// This app itself.
    pub own: bool,
}

/// No console window flashes when a GUI app starts a console program (`CREATE_NO_WINDOW`).
pub(crate) fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The CLI's file name on this platform.
pub const CLI_NAME: &str = if cfg!(windows) {
    "svipall.exe"
} else {
    "svipall"
};

/// The svipall CLI: next to this executable first (an install puts them together), else on PATH,
/// else where the release installer puts it (this process's PATH predates an install it ran).
pub fn find_cli() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join(CLI_NAME)));
    if let Some(path) = beside.filter(|p| p.is_file()) {
        return Some(path);
    }
    let on_path = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(CLI_NAME))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        crate::install::prefix()
            .map(|d| d.join(CLI_NAME))
            .filter(|p| p.is_file())
    })
}

/// Runs the check. An error says what went wrong in words a person can act on.
pub fn check() -> Result<Report, String> {
    let cli =
        find_cli().ok_or_else(|| "svipall not found next to this app or on PATH".to_string())?;
    check_with(&cli)
}

fn check_with(cli: &Path) -> Result<Report, String> {
    let out = quiet(Command::new(cli).args(["update", "--check"]))
        .output()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    parse(&text).ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err
            .lines()
            .chain(text.lines())
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no output");
        format!("svipall update --check: {first}")
    })
}

/// What `Update now` runs: the CLI for the binary and the skills copied by hand, Claude Code for
/// its plugin, which it keeps in its own cache.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plan {
    pub cli: bool,
    pub plugin: bool,
}

pub fn plan(r: &Report) -> Plan {
    Plan {
        cli: r.update_available || r.behind().any(|i| !i.is_plugin()),
        plugin: r.behind().any(Installation::is_plugin),
    }
}

/// What `Update now` did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// The version the binary runs now, when the CLI ran.
    pub version: Option<String>,
    pub plugin: bool,
}

/// Runs the plan. Blocks for as long as the release installer takes; nothing has to be closed
/// first, since the installer moves a running executable aside.
pub fn apply(plan: Plan) -> Result<Applied, String> {
    let mut done = Applied::default();
    if plan.cli {
        let cli = find_cli()
            .ok_or_else(|| "svipall not found next to this app or on PATH".to_string())?;
        let out = quiet(Command::new(&cli).arg("update"))
            .output()
            .map_err(|e| format!("{}: {e}", cli.display()))?;
        let text = String::from_utf8_lossy(&out.stdout);
        done.version = Some(read_update(&text).map_err(|e| {
            let err = String::from_utf8_lossy(&out.stderr);
            err.lines()
                .find(|l| !l.trim().is_empty())
                .map_or(e, str::to_string)
        })?);
    }
    if plan.plugin {
        update_plugin()?;
        done.plugin = true;
    }
    Ok(done)
}

/// The version `svipall update` left installed, or why it installed nothing.
fn read_update(text: &str) -> Result<String, String> {
    let start = text.find('{').ok_or("svipall update printed no report")?;
    let end = text.rfind('}').ok_or("svipall update printed no report")?;
    let v: serde_json::Value =
        serde_json::from_str(&text[start..=end]).map_err(|e| format!("svipall update: {e}"))?;
    let refused =
        v["update_available"].as_bool() == Some(true) && v["installed"].as_bool() != Some(true);
    if refused {
        return Err(v["note"]
            .as_str()
            .unwrap_or("svipall update did not install the new version")
            .to_string());
    }
    v["current"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "svipall update printed no version".to_string())
}

/// Claude Code's own `plugin` commands: refresh the marketplace, then the plugin.
fn update_plugin() -> Result<(), String> {
    let claude = find_on_path(if cfg!(windows) { "claude.exe" } else { "claude" })
        .ok_or("Claude Code's claude command is not on PATH: run /plugin update svipall@svipall in Claude Code")?;
    for args in [
        &["plugin", "marketplace", "update", "svipall"][..],
        &["plugin", "update", "svipall@svipall"][..],
    ] {
        let out = quiet(Command::new(&claude).args(args))
            .output()
            .map_err(|e| format!("{}: {e}", claude.display()))?;
        if !out.status.success() {
            let text = String::from_utf8_lossy(&out.stderr).to_string()
                + &String::from_utf8_lossy(&out.stdout);
            let first = text
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("failed");
            return Err(format!("claude {}: {first}", args.join(" ")));
        }
    }
    Ok(())
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The JSON object in the output; anything printed around it is ignored.
fn parse(text: &str) -> Option<Report> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(&text[start..=end]).ok()
}

/// The svipall processes running now. Windows lists them with `tasklist`; elsewhere `ps`.
pub fn processes() -> Vec<Process> {
    let own = std::process::id();
    let mut found = if cfg!(windows) { tasklist() } else { ps() };
    for p in &mut found {
        p.own = p.pid == own;
    }
    found.sort_by(|a, b| (a.own, &a.image, a.pid).cmp(&(b.own, &b.image, b.pid)));
    found
}

fn tasklist() -> Vec<Process> {
    let Ok(out) = quiet(Command::new("tasklist").args(["/FO", "CSV", "/NH"])).output() else {
        return Vec::new();
    };
    parse_tasklist(&String::from_utf8_lossy(&out.stdout))
}

/// `"image","pid","session","#","mem"` per line; only svipall's images are kept.
fn parse_tasklist(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split("\",\"").map(|f| f.trim_matches('"'));
            let image = fields.next()?.to_string();
            let pid = fields.next()?.parse().ok()?;
            image
                .to_ascii_lowercase()
                .starts_with("svipall")
                .then_some(Process {
                    image,
                    pid,
                    own: false,
                })
        })
        .collect()
}

fn ps() -> Vec<Process> {
    let Ok(out) = Command::new("ps").args(["-eo", "pid=,comm="]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, comm) = line.trim().split_once(' ')?;
            let image = comm.trim().rsplit('/').next()?.to_string();
            image.starts_with("svipall").then_some(Process {
                image,
                pid: pid.parse().ok()?,
                own: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_is_read_from_the_cli_output() {
        let text = r#"{
  "affects_all_harnesses": true,
  "channel": "installer",
  "current": "2.4.0",
  "install_command": "irm x | iex",
  "latest": "2.6.0",
  "release_url": "https://example.test/v2.6.0",
  "update_available": true
}"#;
        let r = parse(text).unwrap();
        assert!(r.update_available);
        assert_eq!(
            (r.current.as_str(), r.latest.as_str(), r.channel.as_str()),
            ("2.4.0", "2.6.0", "installer")
        );
        assert_eq!(r.note, None);
    }

    #[test]
    fn the_harnesses_behind_are_the_ones_an_update_changes() {
        let text = r#"{"current":"2.9.0","latest":"2.9.0","update_available":false,
          "installations":[
            {"harness":"Claude Code","kind":"plugin","version":"2.9.0","outdated":false},
            {"harness":"Codex","kind":"cli + skill","version":null,"outdated":true},
            {"harness":"Cursor","kind":"mcp","version":"2.9.0","outdated":false}]}"#;
        let r = parse(text).unwrap();
        let behind: Vec<&str> = r.behind().map(|i| i.harness.as_str()).collect();
        assert_eq!(behind, ["Codex"]);
        assert!(r.needs_update());
        // An older CLI says nothing per harness: that is not "all current".
        let old = parse(
            r#"{"current":"2.8.0","latest":"2.8.0","update_available":false,
          "installations":[{"harness":"Codex","kind":"cli + skill"}]}"#,
        )
        .unwrap();
        assert_eq!(old.installations[0].outdated, None);
        assert!(!old.needs_update());
    }

    fn report(text: &str) -> Report {
        parse(text).unwrap()
    }

    #[test]
    fn update_now_runs_the_cli_for_the_binary_and_for_skills_copied_by_hand() {
        let newer = report(
            r#"{"current":"2.9.0","latest":"2.11.0","update_available":true,
              "installations":[{"harness":"Claude Code","kind":"plugin","version":"2.9.0","outdated":true}]}"#,
        );
        assert_eq!(
            plan(&newer),
            Plan {
                cli: true,
                plugin: true
            }
        );
        let skills = report(
            r#"{"current":"2.11.0","latest":"2.11.0","update_available":false,
              "installations":[{"harness":"Codex","kind":"cli + skill","outdated":true},
                               {"harness":"Claude Code","kind":"plugin","version":"2.11.0","outdated":false}]}"#,
        );
        assert_eq!(
            plan(&skills),
            Plan {
                cli: true,
                plugin: false
            }
        );
        let plugin = report(
            r#"{"current":"2.11.0","latest":"2.11.0","update_available":false,
              "installations":[{"harness":"Claude Code","kind":"plugin","version":"2.9.0","outdated":true}]}"#,
        );
        assert_eq!(
            plan(&plugin),
            Plan {
                cli: false,
                plugin: true
            }
        );
    }

    #[test]
    fn the_cli_update_is_read_as_installed_or_as_the_reason_it_was_not() {
        let done = r#"{"current":"2.11.0","latest":"2.11.0","update_available":false,"installed":true,
            "note":"Close every session that uses Svipall and open it again."}"#;
        assert_eq!(read_update(done), Ok("2.11.0".to_string()));
        let skills_only = r#"{"current":"2.11.0","latest":"2.11.0","update_available":false,"skills_refreshed":["~/.codex/skills/svipall"]}"#;
        assert_eq!(read_update(skills_only), Ok("2.11.0".to_string()));
        let refused = r#"{"current":"2.9.0","latest":"2.11.0","update_available":true,"installed":false,
            "note":"This installation belongs to the Npm channel. Run install_command."}"#;
        assert_eq!(
            read_update(refused),
            Err("This installation belongs to the Npm channel. Run install_command.".to_string())
        );
        assert!(read_update("svipall: error: offline").is_err());
    }

    #[test]
    fn tasklist_keeps_only_svipall_images() {
        let text = "\"svchost.exe\",\"1200\",\"Services\",\"0\",\"9,000 K\"\r\n\"svipall-mcp.exe\",\"21104\",\"Console\",\"1\",\"21,504 K\"\r\n";
        assert_eq!(
            parse_tasklist(text),
            vec![Process {
                image: "svipall-mcp.exe".into(),
                pid: 21104,
                own: false
            }]
        );
    }
}

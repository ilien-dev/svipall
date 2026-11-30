//! `svipall setup`: find the agent harnesses on a machine and wire svipall into one of them.
//!
//! Every test builds a home of its own and hands it to the pure functions, so nothing here reads
//! or writes the developer's real `~/.claude`, `~/.codex` or `~/.config/opencode`, and nothing
//! spawns a real `claude`.

use std::path::{Path, PathBuf};
use svipall::setup::{self, Machine};

fn home(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "svipall-setup-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A machine whose home is `home`, with the two binaries in `home/bin` and nothing on PATH.
fn machine(home: &Path) -> Machine {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join(setup::exe("svipall-mcp")), b"").unwrap();
    std::fs::write(bin.join(setup::exe("svipall")), b"").unwrap();
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();
    Machine::for_home(home, &project, &bin)
}

/// A fake command on the machine's PATH.
fn on_path(m: &mut Machine, name: &str) {
    let dir = m.home.join("path");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(setup::exe(name)), b"").unwrap();
    m.path = vec![dir];
}

fn entry<'a>(report: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    report["harnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == id)
        .unwrap_or_else(|| panic!("{id} is listed: {report}"))
}

fn never_run(_: &Path, args: &[String]) -> anyhow::Result<String> {
    panic!("nothing should run: {args:?}")
}

#[test]
fn every_supported_harness_is_listed_and_none_is_detected_on_an_empty_home() {
    let h = home("empty");
    let report = setup::detect(&machine(&h));
    for id in ["claude-code", "codex", "opencode", "cursor"] {
        let e = entry(&report, id);
        assert_eq!(e["detected"], false, "{id}: {e}");
        assert_eq!(e["svipall"]["present"], false, "{id}: {e}");
        assert!(
            e["name"].is_string() && e["install"]["methods"].is_array(),
            "{e}"
        );
    }
}

#[test]
fn each_harness_is_detected_by_its_home_directory() {
    let h = home("dirs");
    for dir in [".claude", ".codex", ".config/opencode", ".cursor"] {
        std::fs::create_dir_all(h.join(dir)).unwrap();
    }
    let report = setup::detect(&machine(&h));
    for (id, evidence) in [
        ("claude-code", "~/.claude"),
        ("codex", "~/.codex"),
        ("opencode", "~/.config/opencode"),
        ("cursor", "~/.cursor"),
    ] {
        let e = entry(&report, id);
        assert_eq!(e["detected"], true, "{id}: {e}");
        assert_eq!(e["evidence"][0], evidence, "{id}: {e}");
        assert_eq!(e["install"]["available"], true, "{id}: {e}");
    }
}

#[test]
fn opencode_is_also_found_by_its_older_home_and_codex_by_codex_home() {
    let h = home("alt");
    std::fs::create_dir_all(h.join(".opencode")).unwrap();
    let mut m = machine(&h);
    m.codex_home = h.join("elsewhere/codex");
    std::fs::create_dir_all(&m.codex_home).unwrap();
    let report = setup::detect(&m);
    assert_eq!(entry(&report, "opencode")["evidence"][0], "~/.opencode");
    assert_eq!(entry(&report, "codex")["detected"], true);
}

#[test]
fn a_command_on_path_is_evidence() {
    let h = home("path");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    let report = setup::detect(&m);
    let claude = entry(&report, "claude-code");
    assert_eq!(claude["detected"], true, "{claude}");
    assert_eq!(claude["evidence"][0], "claude on PATH", "{claude}");
    assert!(claude["install"]["note"].is_null(), "{claude}");
}

#[test]
fn claude_code_offers_the_plugin_first_and_the_skill_always() {
    let h = home("methods");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    let report = setup::detect(&m);
    let claude = &entry(&report, "claude-code")["install"];
    assert_eq!(
        claude["methods"],
        serde_json::json!(["plugin", "skill", "mcp"])
    );
    assert_eq!(claude["default"], "plugin");
    assert_eq!(claude["recommended"], "plugin");
    for id in ["codex", "opencode", "cursor"] {
        let install = &entry(&report, id)["install"];
        assert_eq!(
            install["methods"],
            serde_json::json!(["skill", "mcp", "mcp+skill"]),
            "{id}"
        );
        assert_eq!(install["default"], "skill", "{id}");
        assert_eq!(install["recommended"], "skill", "{id}");
    }

    // Without `claude` on PATH the plugin is still the recommendation, and the note says what
    // it needs; installing it is refused with the alternative named.
    let m = machine(&home("methods-nocli"));
    let report = setup::detect(&m);
    let claude = &entry(&report, "claude-code")["install"];
    assert_eq!(claude["default"], "plugin");
    assert!(
        claude["note"].as_str().unwrap().contains("claude"),
        "{claude}"
    );
}

#[test]
fn the_claude_skill_method_copies_both_skills_under_claude() {
    let h = home("claude-skill");
    let m = machine(&h);
    let out = setup::install(&m, "claude-code", Some("skill"), false, &mut never_run).unwrap();
    assert_eq!(out.method, "skill");
    assert_eq!(
        std::fs::read_to_string(h.join(".claude/skills/svipall/SKILL.md")).unwrap(),
        setup::SKILL
    );
    assert!(h.join(".claude/skills/svipall-update/SKILL.md").is_file());
    assert_eq!(out.changed.len(), 2, "{out:?}");
    assert_eq!(
        entry(&setup::detect(&m), "claude-code")["svipall"]["kind"],
        "cli + skill"
    );
}

/// Claude Code with the svipall plugin recorded at user scope, and `claude` on PATH.
fn with_plugin(tag: &str) -> (PathBuf, Machine) {
    let h = home(tag);
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    std::fs::create_dir_all(h.join(".claude/plugins")).unwrap();
    std::fs::write(
        h.join(".claude/plugins/installed_plugins.json"),
        r#"{"version":2,"plugins":{"svipall@svipall":[{"scope":"user"}]}}"#,
    )
    .unwrap();
    (h, m)
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn claude_switches_from_the_plugin_to_the_skill_installing_first() {
    let (h, m) = with_plugin("plugin-to-skill");
    let skill = h.join(".claude/skills/svipall/SKILL.md");
    let mut ran: Vec<Vec<String>> = Vec::new();
    let out = setup::install(
        &m,
        "claude-code",
        Some("skill"),
        false,
        &mut |_: &Path, a: &[String]| {
            assert!(
                skill.is_file(),
                "the skill is in place before the plugin goes"
            );
            ran.push(a.to_vec());
            Ok(String::new())
        },
    )
    .unwrap();
    assert_eq!(
        ran,
        vec![strings(&[
            "plugin",
            "uninstall",
            "svipall@svipall",
            "--scope",
            "user"
        ])],
        "only the plugin goes; the marketplace stays"
    );
    assert_eq!(out.switch_from, ["plugin"], "{out:?}");
    assert!(!out.refused && !out.already, "{out:?}");
    assert_eq!(std::fs::read_to_string(&skill).unwrap(), setup::SKILL);
    assert!(out.ran[0].ends_with("plugin uninstall svipall@svipall --scope user"));
}

#[test]
fn claude_switches_from_the_skill_to_the_plugin_and_keeps_everything_else() {
    let h = home("skill-to-plugin");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    setup::install(&m, "claude-code", Some("skill"), false, &mut never_run).unwrap();
    let skills = h.join(".claude/skills");
    std::fs::create_dir_all(skills.join("other")).unwrap();
    std::fs::write(skills.join("other/SKILL.md"), "mine").unwrap();
    std::fs::write(skills.join("svipall-update/notes.txt"), "mine").unwrap();

    let mut ran: Vec<Vec<String>> = Vec::new();
    let out = setup::install(
        &m,
        "claude-code",
        Some("plugin"),
        false,
        &mut |_: &Path, a: &[String]| {
            assert!(
                skills.join("svipall/SKILL.md").is_file(),
                "the skill stays until the plugin is in"
            );
            ran.push(a.to_vec());
            Ok(String::new())
        },
    )
    .unwrap();
    assert_eq!(
        ran,
        vec![
            strings(&["plugin", "marketplace", "add", "illien-dev/svipall"]),
            strings(&["plugin", "install", "svipall@svipall", "--scope", "user"]),
        ]
    );
    assert_eq!(out.switch_from, ["skill"], "{out:?}");
    assert!(!skills.join("svipall").exists(), "the emptied folder goes");
    assert!(!skills.join("svipall-update/SKILL.md").exists());
    assert_eq!(
        std::fs::read_to_string(skills.join("svipall-update/notes.txt")).unwrap(),
        "mine"
    );
    assert_eq!(
        std::fs::read_to_string(skills.join("other/SKILL.md")).unwrap(),
        "mine"
    );
    assert_eq!(out.removed.len(), 2, "{out:?}");
    assert_eq!(out.backups.len(), 2, "{out:?}");
    for backup in &out.backups {
        let text = std::fs::read_to_string(backup).unwrap();
        assert!(
            text == setup::SKILL || text == setup::UPDATE_SKILL,
            "{backup}"
        );
        assert!(
            !Path::new(backup).starts_with(&skills),
            "a backup inside the skills folder would load as a second skill: {backup}"
        );
    }
}

#[test]
fn codex_switches_from_the_skill_to_mcp_and_back() {
    let h = home("codex-switch");
    let m = machine(&h);
    std::fs::create_dir_all(&m.codex_home).unwrap();
    let config = m.codex_home.join("config.toml");
    std::fs::write(
        &config,
        "# mine\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
    )
    .unwrap();
    setup::install(&m, "codex", Some("skill"), false, &mut never_run).unwrap();

    let out = setup::install(&m, "codex", Some("mcp"), false, &mut never_run).unwrap();
    assert_eq!(out.switch_from, ["skill"], "{out:?}");
    assert!(!h.join(".agents/skills/svipall").exists(), "{out:?}");
    let report = setup::detect(&m);
    assert_eq!(entry(&report, "codex")["svipall"]["kind"], "mcp");
    assert_eq!(entry(&report, "codex")["install"]["current"], "mcp");

    let out = setup::install(&m, "codex", Some("skill"), false, &mut never_run).unwrap();
    assert_eq!(out.switch_from, ["mcp"], "{out:?}");
    let after = std::fs::read_to_string(&config).unwrap();
    assert!(after.starts_with("# mine\nmodel = \"o3\""), "{after}");
    let parsed: toml::Value = toml::from_str(&after).unwrap();
    assert!(parsed["mcp_servers"].get("svipall").is_none(), "{after}");
    assert_eq!(
        parsed["mcp_servers"]["other"]["command"].as_str(),
        Some("x")
    );
    assert!(
        out.backups.iter().any(|b| b.contains("config.toml.bak-")),
        "{out:?}"
    );
    assert_eq!(
        entry(&setup::detect(&m), "codex")["install"]["current"],
        "skill"
    );
}

#[test]
fn opencode_mcp_plus_skill_to_skill_drops_only_the_mcp_entry() {
    let h = home("opencode-switch");
    let m = machine(&h);
    let dir = m.config_home.join("opencode");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("opencode.json"),
        r#"{"theme":"x","mcp":{"other":{"type":"remote"}}}"#,
    )
    .unwrap();
    setup::install(&m, "opencode", Some("mcp+skill"), false, &mut never_run).unwrap();
    let out = setup::install(&m, "opencode", Some("skill"), false, &mut never_run).unwrap();
    assert_eq!(out.switch_from, ["mcp"], "{out:?}");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("opencode.json")).unwrap()).unwrap();
    assert_eq!(v["theme"], "x");
    assert_eq!(v["mcp"]["other"]["type"], "remote");
    assert!(v["mcp"].get("svipall").is_none(), "{v}");
    assert!(dir.join("skills/svipall/SKILL.md").is_file());
    assert!(dir.join("commands/svipall-update.md").is_file());
}

#[test]
fn choosing_the_method_already_installed_changes_nothing() {
    let (_, m) = with_plugin("same");
    let out = setup::install(&m, "claude-code", Some("plugin"), false, &mut never_run).unwrap();
    assert!(out.already && out.switch_from.is_empty(), "{out:?}");
    let h = home("same-codex");
    let m = machine(&h);
    setup::install(&m, "codex", Some("mcp+skill"), false, &mut never_run).unwrap();
    let out = setup::install(&m, "codex", Some("mcp+skill"), false, &mut never_run).unwrap();
    assert!(
        out.already && out.switch_from.is_empty() && out.changed.is_empty(),
        "{out:?}"
    );
}

#[test]
fn a_failed_install_removes_nothing() {
    let h = home("failed");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    setup::install(&m, "claude-code", Some("skill"), false, &mut never_run).unwrap();
    let err = setup::install(
        &m,
        "claude-code",
        Some("plugin"),
        false,
        &mut |_: &Path, a: &[String]| {
            if a[1] == "install" {
                anyhow::bail!("no network")
            }
            Ok(String::new())
        },
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("no network"), "{err:#}");
    assert_eq!(
        std::fs::read_to_string(h.join(".claude/skills/svipall/SKILL.md")).unwrap(),
        setup::SKILL
    );
    assert!(h.join(".claude/skills/svipall-update/SKILL.md").is_file());
}

#[test]
fn a_switch_that_could_not_remove_the_old_method_installs_nothing() {
    // The plugin is removed with `claude`; without it on PATH, nothing starts.
    let (h, mut m) = with_plugin("no-cli");
    m.path.clear();
    let err = setup::install(&m, "claude-code", Some("skill"), false, &mut never_run).unwrap_err();
    assert!(format!("{err:#}").contains("claude"), "{err:#}");
    assert!(!h.join(".claude/skills/svipall").exists());
}

#[test]
fn a_dry_run_of_a_switch_lists_both_sides_and_touches_nothing() {
    let (h, m) = with_plugin("dry-switch");
    let out = setup::install(&m, "claude-code", Some("skill"), true, &mut never_run).unwrap();
    assert!(out.dry_run, "{out:?}");
    assert_eq!(out.switch_from, ["plugin"]);
    assert_eq!(out.changed.len(), 2, "{out:?}");
    assert!(
        out.ran.iter().any(|r| r.contains("plugin uninstall")),
        "{out:?}"
    );
    assert!(!h.join(".claude/skills").exists());

    let h = home("dry-switch-codex");
    let m = machine(&h);
    setup::install(&m, "codex", Some("skill"), false, &mut never_run).unwrap();
    let out = setup::install(&m, "codex", Some("mcp"), true, &mut never_run).unwrap();
    assert_eq!(out.removed.len(), 2, "{out:?}");
    assert!(h.join(".agents/skills/svipall/SKILL.md").is_file());
    assert!(!m.codex_home.join("config.toml").exists());
    let value = serde_json::to_value(&out).unwrap();
    for key in ["switch_from", "removed", "refused", "backups"] {
        assert!(value.get(key).is_some(), "{key} in {value}");
    }
}

#[test]
fn detection_says_which_method_is_selected() {
    let (h, m) = with_plugin("current");
    std::fs::create_dir_all(h.join(".agents/skills/svipall")).unwrap();
    std::fs::write(h.join(".agents/skills/svipall/SKILL.md"), "x").unwrap();
    let report = setup::detect(&m);
    assert_eq!(
        entry(&report, "claude-code")["install"]["current"],
        "plugin"
    );
    assert_eq!(entry(&report, "codex")["install"]["current"], "skill");
    assert!(entry(&report, "cursor")["install"]["current"].is_null());
    setup::install(&m, "opencode", Some("mcp+skill"), false, &mut never_run).unwrap();
    assert_eq!(
        entry(&setup::detect(&m), "opencode")["install"]["current"],
        "mcp+skill"
    );
}

#[test]
fn detection_says_how_svipall_is_already_there() {
    let h = home("present");
    std::fs::create_dir_all(h.join(".claude/plugins")).unwrap();
    std::fs::write(
        h.join(".claude/plugins/installed_plugins.json"),
        r#"{"plugins":{"svipall@svipall":[{"scope":"user"}]}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(h.join(".agents/skills/svipall")).unwrap();
    std::fs::write(h.join(".agents/skills/svipall/SKILL.md"), "x").unwrap();
    std::fs::create_dir_all(h.join(".codex")).unwrap();
    std::fs::write(
        h.join(".codex/config.toml"),
        "[mcp_servers.svipall]\ncommand = \"/x/svipall-mcp\"\n",
    )
    .unwrap();

    let report = setup::detect(&machine(&h));
    let claude = entry(&report, "claude-code");
    assert_eq!(claude["svipall"]["present"], true, "{claude}");
    assert_eq!(claude["svipall"]["kind"], "plugin", "{claude}");
    assert!(claude["svipall"]["paths"][0]
        .as_str()
        .unwrap()
        .ends_with("installed_plugins.json"));
    let codex = entry(&report, "codex");
    assert_eq!(codex["svipall"]["kind"], "mcp + skill", "{codex}");
    let opencode = entry(&report, "opencode");
    assert_eq!(opencode["svipall"]["present"], false, "{opencode}");
    assert!(opencode["svipall"]["kind"].is_null(), "{opencode}");
}

#[test]
fn codex_mcp_keeps_every_other_key_and_the_second_run_changes_nothing() {
    let h = home("codex-mcp");
    let m = machine(&h);
    std::fs::create_dir_all(&m.codex_home).unwrap();
    let config = m.codex_home.join("config.toml");
    let before = "# my settings\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"other\"\nargs = [\"-y\"]\n\n[projects.\"/w\"]\ntrust_level = \"trusted\"\n";
    std::fs::write(&config, before).unwrap();

    let first = setup::install(&m, "codex", Some("mcp"), false, &mut never_run).unwrap();
    assert_eq!(first.harness, "codex");
    assert_eq!(first.method, "mcp");
    assert!(!first.already);
    assert_eq!(first.changed, vec![setup::shown(&config)]);
    assert_eq!(
        first.backups.len(),
        1,
        "an edited config is backed up first"
    );

    let after = std::fs::read_to_string(&config).unwrap();
    assert!(
        after.starts_with("# my settings\nmodel = \"o3\""),
        "{after}"
    );
    let parsed: toml::Value = toml::from_str(&after).unwrap();
    assert_eq!(parsed["model"].as_str(), Some("o3"));
    assert_eq!(
        parsed["mcp_servers"]["other"]["args"][0].as_str(),
        Some("-y")
    );
    assert_eq!(
        parsed["projects"]["/w"]["trust_level"].as_str(),
        Some("trusted")
    );
    let command = parsed["mcp_servers"]["svipall"]["command"]
        .as_str()
        .unwrap();
    assert_eq!(
        Path::new(command),
        m.bin_dir.join(setup::exe("svipall-mcp"))
    );

    let second = setup::install(&m, "codex", Some("mcp"), false, &mut never_run).unwrap();
    assert!(second.already, "{second:?}");
    assert!(second.changed.is_empty());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), after);

    // And the result is what `update::installations` recognises as an MCP entry.
    let report = setup::detect(&m);
    assert_eq!(entry(&report, "codex")["svipall"]["kind"], "mcp");
}

#[test]
fn codex_mcp_creates_the_config_when_there_is_none() {
    let h = home("codex-new");
    let m = machine(&h);
    let out = setup::install(&m, "codex", Some("mcp"), false, &mut never_run).unwrap();
    assert!(out.backups.is_empty(), "nothing existed to back up");
    let parsed: toml::Value =
        toml::from_str(&std::fs::read_to_string(m.codex_home.join("config.toml")).unwrap())
            .unwrap();
    assert!(parsed["mcp_servers"]["svipall"]["command"].is_str());
}

#[test]
fn opencode_mcp_keeps_every_other_key_and_the_second_run_changes_nothing() {
    let h = home("opencode-mcp");
    let m = machine(&h);
    let dir = m.config_home.join("opencode");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("opencode.json");
    std::fs::write(
        &config,
        r#"{"$schema":"https://opencode.ai/config.json","theme":"opencode","mcp":{"other":{"type":"remote","url":"https://x.test/mcp"}}}"#,
    )
    .unwrap();

    let first = setup::install(&m, "opencode", Some("mcp"), false, &mut never_run).unwrap();
    assert!(!first.already);
    assert_eq!(first.changed, vec![setup::shown(&config)]);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(v["theme"], "opencode");
    assert_eq!(v["mcp"]["other"]["url"], "https://x.test/mcp");
    let svipall = &v["mcp"]["svipall"];
    assert_eq!(svipall["type"], "local");
    assert_eq!(svipall["enabled"], true);
    assert_eq!(
        Path::new(svipall["command"][0].as_str().unwrap()),
        m.bin_dir.join(setup::exe("svipall-mcp"))
    );

    let written = std::fs::read_to_string(&config).unwrap();
    let second = setup::install(&m, "opencode", Some("mcp"), false, &mut never_run).unwrap();
    assert!(second.already && second.changed.is_empty(), "{second:?}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), written);
}

#[test]
fn an_opencode_config_that_is_not_plain_json_is_left_alone() {
    // OpenCode accepts comments; rewriting such a file through a strict parser would drop them.
    let h = home("opencode-jsonc");
    let m = machine(&h);
    let dir = m.config_home.join("opencode");
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("opencode.json");
    let text = "{\n  // mine\n  \"theme\": \"x\"\n}\n";
    std::fs::write(&config, text).unwrap();
    let err = setup::install(&m, "opencode", Some("mcp"), false, &mut never_run).unwrap_err();
    assert!(format!("{err:#}").contains("opencode mcp add"), "{err:#}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), text);
}

#[test]
fn the_skill_method_writes_the_embedded_files_for_codex_and_opencode() {
    let h = home("skills");
    let m = machine(&h);
    let codex = setup::install(&m, "codex", None, false, &mut never_run).unwrap();
    assert_eq!(codex.method, "skill", "skill is the codex default");
    let skill = h.join(".agents/skills/svipall/SKILL.md");
    let updater = h.join(".agents/skills/svipall-update/SKILL.md");
    assert_eq!(
        std::fs::read_to_string(&skill).unwrap(),
        include_str!("../../../skill/SKILL.md")
    );
    assert_eq!(
        std::fs::read_to_string(&updater).unwrap(),
        include_str!("../../../skills/svipall-update/SKILL.md")
    );
    assert_eq!(codex.changed.len(), 2, "{codex:?}");
    assert!(codex.note.as_deref().unwrap_or_default().contains("Codex"));

    let opencode = setup::install(&m, "opencode", Some("skill"), false, &mut never_run).unwrap();
    let command = m.config_home.join("opencode/commands/svipall-update.md");
    assert_eq!(
        std::fs::read_to_string(&command).unwrap(),
        include_str!("../../../integrations/opencode/commands/svipall-update.md")
    );
    assert!(m
        .config_home
        .join("opencode/skills/svipall/SKILL.md")
        .is_file());
    assert_eq!(opencode.changed.len(), 3, "{opencode:?}");

    // `update` refreshes exactly these copies later.
    let copies = svipall::update::skill_copies(&m.home, &m.project);
    assert_eq!(copies.len(), 5, "{copies:?}");

    let again = setup::install(&m, "codex", Some("skill"), false, &mut never_run).unwrap();
    assert!(again.already && again.changed.is_empty(), "{again:?}");
}

#[test]
fn mcp_plus_skill_does_both() {
    let h = home("both");
    let m = machine(&h);
    let out = setup::install(&m, "codex", Some("mcp+skill"), false, &mut never_run).unwrap();
    assert_eq!(out.changed.len(), 3, "{out:?}");
    let report = setup::detect(&m);
    assert_eq!(entry(&report, "codex")["svipall"]["kind"], "mcp + skill");
}

#[test]
fn a_dry_run_writes_nothing_and_says_what_it_would_change() {
    let h = home("dry");
    let m = machine(&h);
    let out = setup::install(&m, "opencode", Some("mcp+skill"), true, &mut never_run).unwrap();
    assert!(out.dry_run);
    assert_eq!(out.changed.len(), 4, "{out:?}");
    assert!(
        !m.config_home.join("opencode").exists(),
        "nothing was written"
    );
    let value = serde_json::to_value(&out).unwrap();
    for key in ["harness", "method", "changed", "already", "note"] {
        assert!(value.get(key).is_some(), "{key} in {value}");
    }
}

#[test]
fn an_unknown_harness_or_method_is_refused_by_name() {
    let h = home("bad");
    let m = machine(&h);
    let e = setup::install(&m, "vim", None, true, &mut never_run).unwrap_err();
    assert!(format!("{e}").contains("claude-code"), "{e}");
    let e = setup::install(&m, "codex", Some("plugin"), true, &mut never_run).unwrap_err();
    assert!(format!("{e}").contains("mcp+skill"), "{e}");
}

#[test]
fn the_claude_plugin_runs_the_two_documented_commands_and_then_nothing() {
    let h = home("plugin");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    let mut ran: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let out = setup::install(
        &m,
        "claude-code",
        None,
        false,
        &mut |p: &Path, a: &[String]| {
            ran.push((p.to_path_buf(), a.to_vec()));
            Ok(String::new())
        },
    )
    .unwrap();
    assert_eq!(out.method, "plugin");
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert_eq!(ran[0].0, m.path[0].join(setup::exe("claude")));
    assert_eq!(
        ran[0].1,
        ["plugin", "marketplace", "add", "illien-dev/svipall"]
    );
    assert_eq!(
        ran[1].1,
        ["plugin", "install", "svipall@svipall", "--scope", "user"]
    );
    assert_eq!(out.ran.len(), 2);
    assert!(out
        .note
        .as_deref()
        .unwrap_or_default()
        .contains("Claude Code"));

    // A marketplace already known is not added again.
    std::fs::create_dir_all(h.join(".claude/plugins")).unwrap();
    std::fs::write(
        h.join(".claude/plugins/known_marketplaces.json"),
        r#"{"svipall":{"source":{"source":"github","repo":"illien-dev/svipall"}}}"#,
    )
    .unwrap();
    let mut ran = Vec::new();
    setup::install(
        &m,
        "claude-code",
        Some("plugin"),
        false,
        &mut |_: &Path, a: &[String]| {
            ran.push(a.to_vec());
            Ok(String::new())
        },
    )
    .unwrap();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert_eq!(ran[0][1], "install");

    // Installed: nothing runs at all.
    std::fs::write(
        h.join(".claude/plugins/installed_plugins.json"),
        r#"{"plugins":{"svipall@svipall":[{"scope":"user"}]}}"#,
    )
    .unwrap();
    let out = setup::install(&m, "claude-code", None, false, &mut never_run).unwrap();
    assert!(out.already, "{out:?}");
}

#[test]
fn the_claude_plugin_dry_run_lists_the_commands_without_running_them() {
    let h = home("plugin-dry");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    let out = setup::install(&m, "claude-code", Some("plugin"), true, &mut never_run).unwrap();
    assert_eq!(out.ran.len(), 2, "{out:?}");
    assert!(out.ran[1].ends_with("plugin install svipall@svipall --scope user"));
}

#[test]
fn the_claude_plugin_needs_claude_on_path() {
    let h = home("plugin-missing");
    let m = machine(&h);
    let e = setup::install(&m, "claude-code", Some("plugin"), false, &mut never_run).unwrap_err();
    assert!(format!("{e}").contains("--method skill"), "{e}");
}

#[test]
fn claude_mcp_without_the_cli_writes_the_user_entry_and_keeps_the_rest() {
    let h = home("claude-mcp");
    let m = machine(&h);
    std::fs::write(
        h.join(".claude.json"),
        r#"{"numStartups":3,"mcpServers":{"other":{"type":"stdio","command":"x"}}}"#,
    )
    .unwrap();
    let out = setup::install(&m, "claude-code", Some("mcp"), false, &mut never_run).unwrap();
    assert_eq!(out.method, "mcp");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(h.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(v["numStartups"], 3);
    assert_eq!(v["mcpServers"]["other"]["command"], "x");
    assert_eq!(v["mcpServers"]["svipall"]["type"], "stdio");
    let again = setup::install(&m, "claude-code", Some("mcp"), false, &mut never_run).unwrap();
    assert!(again.already, "{again:?}");
    assert_eq!(
        entry(&setup::detect(&m), "claude-code")["svipall"]["kind"],
        "mcp"
    );
}

#[test]
fn claude_mcp_with_the_cli_uses_its_own_registration_command() {
    let h = home("claude-mcp-cli");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    let mut ran = Vec::new();
    setup::install(
        &m,
        "claude-code",
        Some("mcp"),
        false,
        &mut |_: &Path, a: &[String]| {
            ran.push(a.to_vec());
            Ok(String::new())
        },
    )
    .unwrap();
    let mcp = m.bin_dir.join(setup::exe("svipall-mcp"));
    assert_eq!(
        ran,
        vec![vec![
            "mcp".to_string(),
            "add".into(),
            "--scope".into(),
            "user".into(),
            "svipall".into(),
            "--".into(),
            mcp.display().to_string(),
        ]]
    );
}

#[test]
fn mcp_is_unavailable_when_svipall_mcp_is_not_next_to_svipall() {
    let h = home("no-mcp");
    let m = machine(&h);
    std::fs::remove_file(m.bin_dir.join(setup::exe("svipall-mcp"))).unwrap();
    let e = setup::install(&m, "codex", Some("mcp"), true, &mut never_run).unwrap_err();
    assert!(format!("{e}").contains("svipall-mcp"), "{e}");
    let report = setup::detect(&m);
    let codex = entry(&report, "codex");
    assert_eq!(codex["install"]["methods"], serde_json::json!(["skill"]));
    assert!(codex["install"]["note"].is_string(), "{codex}");
    let claude = entry(&report, "claude-code");
    assert_eq!(
        claude["install"]["methods"],
        serde_json::json!(["plugin", "skill"])
    );
}

#[test]
fn the_embedded_files_are_the_repository_files() {
    // The crate is published, so the copies it embeds live inside it; `scripts/sync-plugin`
    // refreshes them and this keeps them from drifting.
    assert_eq!(setup::SKILL, include_str!("../../../skill/SKILL.md"));
    assert_eq!(
        setup::UPDATE_SKILL,
        include_str!("../../../skills/svipall-update/SKILL.md")
    );
    assert_eq!(
        setup::OPENCODE_COMMAND,
        include_str!("../../../integrations/opencode/commands/svipall-update.md")
    );
}

#[test]
fn a_skill_already_read_from_another_folder_is_not_copied_a_second_time() {
    // OpenCode still reads ~/.opencode/skills; a copy under ~/.config/opencode beside it would
    // be a second svipall skill.
    let h = home("elsewhere");
    let m = machine(&h);
    std::fs::create_dir_all(h.join(".opencode/skills/svipall")).unwrap();
    std::fs::write(h.join(".opencode/skills/svipall/SKILL.md"), "old").unwrap();
    let out = setup::install(&m, "opencode", Some("skill"), false, &mut never_run).unwrap();
    assert!(out.refused && out.changed.is_empty(), "{out:?}");
    assert!(out
        .note
        .unwrap()
        .contains(".opencode/skills/svipall/SKILL.md"));
    assert!(!m.config_home.join("opencode/skills/svipall").exists());

    // The same for a project-level copy Codex reads.
    let h = home("elsewhere-project");
    let m = machine(&h);
    std::fs::create_dir_all(m.project.join(".agents/skills/svipall")).unwrap();
    std::fs::write(m.project.join(".agents/skills/svipall/SKILL.md"), "x").unwrap();
    let out = setup::install(&m, "codex", Some("mcp+skill"), false, &mut never_run).unwrap();
    assert!(out.refused, "{out:?}");
    assert!(!h.join(".agents/skills/svipall").exists());
}

#[test]
fn detection_finds_what_install_wrote_under_codex_home_and_xdg_config_home() {
    let h = home("moved");
    let mut m = machine(&h);
    m.codex_home = h.join("custom/codex");
    m.config_home = h.join("custom/xdg");
    setup::install(&m, "codex", Some("mcp"), false, &mut never_run).unwrap();
    setup::install(&m, "opencode", Some("mcp+skill"), false, &mut never_run).unwrap();
    assert!(m.codex_home.join("config.toml").is_file());
    let report = setup::detect(&m);
    assert_eq!(entry(&report, "codex")["svipall"]["kind"], "mcp");
    assert_eq!(entry(&report, "opencode")["svipall"]["kind"], "mcp + skill");
}

#[test]
fn claude_mcp_pointing_elsewhere_is_removed_then_added_through_the_cli() {
    let h = home("claude-moved");
    let mut m = machine(&h);
    on_path(&mut m, "claude");
    std::fs::write(
        h.join(".claude.json"),
        r#"{"mcpServers":{"svipall":{"type":"stdio","command":"/old/svipall-mcp"}}}"#,
    )
    .unwrap();
    let mut ran = Vec::new();
    setup::install(
        &m,
        "claude-code",
        Some("mcp"),
        false,
        &mut |_: &Path, a: &[String]| {
            ran.push(a[..2].join(" "));
            Ok(String::new())
        },
    )
    .unwrap();
    assert_eq!(ran, ["mcp remove", "mcp add"]);
    assert!(
        std::fs::read_to_string(h.join(".claude.json"))
            .unwrap()
            .contains("/old/"),
        "the file itself is left to Claude Code"
    );
}

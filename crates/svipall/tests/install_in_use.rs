//! An update on Windows must not ask anyone to close their harnesses first. A running
//! `svipall-mcp.exe` keeps its image, and the DLLs it loaded, locked against writing but not
//! against renaming, so `install.ps1` moves the old file aside and writes the new one in its place.
#![cfg(windows)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("svipall-install-in-use-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn archive(dir: &Path) -> PathBuf {
    let path = dir.join("svipall-test.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, exe) in [
        ("svipall.exe", env!("CARGO_BIN_EXE_svipall")),
        ("svipall-mcp.exe", env!("CARGO_BIN_EXE_svipall-mcp")),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&std::fs::read(exe).unwrap()).unwrap();
    }
    zip.finish().unwrap();
    path
}

fn install(archive: &Path, prefix: &Path, home: &Path) -> std::process::Output {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.ps1");
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-FromFile")
        .arg(archive)
        .arg("-Prefix")
        .arg(prefix)
        .args(["-NoPath", "-NoBrowser"])
        .env("SVIPALL_HOME", home)
        .output()
        .unwrap()
}

#[test]
fn an_update_replaces_a_running_svipall_mcp_without_closing_it() {
    let dir = scratch();
    let (prefix, home) = (dir.join("prefix"), dir.join("home"));
    let zip = archive(&dir);
    let first = install(&zip, &prefix, &home);
    assert!(first.status.success(), "first install: {first:?}");

    // A harness session: the MCP server waits on stdin for as long as the harness is open.
    let mut running = Command::new(prefix.join("svipall-mcp.exe"))
        .env("SVIPALL_HOME", &home)
        .env("SVIPALL_DASHBOARD_PORT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let second = install(&zip, &prefix, &home);
    let still_running = running.try_wait().unwrap().is_none();
    let _ = running.kill();
    let _ = running.wait();

    assert!(still_running, "the update must not stop the running server");
    assert!(
        second.status.success(),
        "updating over a running svipall-mcp.exe failed: {}{}",
        String::from_utf8_lossy(&second.stdout),
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(
        std::fs::read(prefix.join("svipall-mcp.exe")).unwrap(),
        std::fs::read(env!("CARGO_BIN_EXE_svipall-mcp")).unwrap()
    );

    // The next install removes what the previous one moved aside, now that nothing holds it.
    let third = install(&zip, &prefix, &home);
    assert!(third.status.success(), "third install: {third:?}");
    let leftovers: Vec<_> = std::fs::read_dir(&prefix)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".old"))
        .collect();
    assert!(leftovers.is_empty(), "files left aside: {leftovers:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

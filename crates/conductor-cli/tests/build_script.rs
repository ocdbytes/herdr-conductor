//! Runs `scripts/build.sh`, the build command of the plugin, against a
//! release in a local folder.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use conductor_fixtures::temp::TempDir;

const MANIFEST: &str = include_str!("../../../herdr-plugin.toml");
const SCRIPT: &str = include_str!("../../../scripts/build.sh");

/// A version that has no release on GitHub.
const VERSION: &str = "9.9.9";

/// Returns the target whose programs the script must take on this machine.
fn target() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("linux", "x86_64") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        other => panic!("no released programs for {other:?}"),
    }
}

/// Writes the shell script `text` to `path` as a program.
fn write_program(path: &Path, text: &str) {
    fs::write(path, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Runs `program` with `arguments` and returns what it printed.
fn run(program: &str, arguments: &[&str]) -> String {
    let output = Command::new(program).args(arguments).output().unwrap();
    assert!(
        output.status.success(),
        "{program} {arguments:?}: {output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

/// Makes a plugin folder and a release of [`VERSION`] in `dir`, then runs
/// the build script of the plugin. `Some(checksum)` is published in place
/// of the checksum of the archive. A `cargo` that only leaves the file
/// `cargo-ran` is first on the `PATH`.
fn run_build(dir: &Path, checksum: Option<&str>) {
    let plugin = dir.join("plugin");
    fs::create_dir_all(plugin.join("scripts")).unwrap();
    fs::write(
        plugin.join("herdr-plugin.toml"),
        format!("version = \"{VERSION}\"\n"),
    )
    .unwrap();
    fs::write(plugin.join("scripts/build.sh"), SCRIPT).unwrap();

    let stage = dir.join("stage");
    fs::create_dir_all(&stage).unwrap();
    write_program(
        &stage.join("herdr-conductor"),
        &format!("echo 'herdr-conductor {VERSION}'"),
    );
    write_program(&stage.join("herdr-conductor-tui"), "true");

    let release = dir.join("releases").join(format!("v{VERSION}"));
    fs::create_dir_all(&release).unwrap();
    let archive = release.join(format!("herdr-conductor-{VERSION}-{}.tar.gz", target()));
    let (archive, stage) = (archive.to_str().unwrap(), stage.to_str().unwrap());
    let programs = ["herdr-conductor", "herdr-conductor-tui"];
    run(
        "tar",
        &["-czf", archive, "-C", stage, programs[0], programs[1]],
    );
    let published = checksum.map_or_else(
        || {
            let sum = r#"if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi"#;
            run("sh", &["-c", sum, "sh", archive])
        },
        str::to_owned,
    );
    fs::write(format!("{archive}.sha256"), published).unwrap();

    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let marker = dir.join("cargo-ran");
    write_program(&bin.join("cargo"), &format!(": > '{}'", marker.display()));

    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let releases = format!("file://{}", dir.join("releases").display());
    let output = Command::new("sh")
        .arg("scripts/build.sh")
        .current_dir(&plugin)
        .env("PATH", path)
        .env("HERDR_CONDUCTOR_RELEASES", releases)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn script_takes_the_programs_of_the_release() {
    let dir = TempDir::new().unwrap();

    run_build(dir.path(), None);

    let programs = dir.path().join("plugin/target/release");
    assert!(programs.join("herdr-conductor").is_file());
    assert!(programs.join("herdr-conductor-tui").is_file());
    assert!(!dir.path().join("cargo-ran").exists());
}

#[test]
fn script_builds_from_source_if_the_download_has_another_checksum() {
    let dir = TempDir::new().unwrap();
    let other = format!("{}  archive\n", "0".repeat(64));

    run_build(dir.path(), Some(&other));

    assert!(dir.path().join("cargo-ran").exists());
    assert!(!dir.path().join("plugin/target/release").exists());
}

#[test]
fn manifest_runs_the_script_and_names_the_version_of_the_programs() {
    // The script asks for the release of the manifest's version, and takes a
    // program only if it reports that version.
    let version = format!("version = \"{}\"\n", env!("CARGO_PKG_VERSION"));

    assert!(MANIFEST.contains("[[build]]\ncommand = [\"sh\", \"scripts/build.sh\"]\n"));
    assert!(MANIFEST.contains(&version), "{version}");
}

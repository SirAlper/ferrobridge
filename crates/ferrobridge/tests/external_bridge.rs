//! `include_external_bridge!` needs no `build.rs`: rustc records the included file and the
//! `FERROBRIDGE_DIR` variable in its dep-info, and Cargo rebuilds when either changes (ADR-0013).
//!
//! The temporary crate is set up under `target/ferrobridge-external-it/`. No network is used
//! (`--offline`): the workspace's `Cargo.lock` is copied.

// This file is test code only; the test exception in `clippy.toml` does not cover helper
// functions, so it is allowed explicitly here.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MAIN_RS: &str = r#"
#[allow(unsafe_code)]
mod geo {
    ferrobridge::include_external_bridge!("geo");
}

fn main() {
    println!("VALUE={}", geo::VALUE);
}
"#;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn it_dir() -> PathBuf {
    root().join("target/ferrobridge-external-it")
}

/// Writes a crate that includes the bridge `geo`. Package names are unique because the crates
/// share a target directory.
fn write_crate(name: &str, features: &str) -> PathBuf {
    let dir = it_dir().join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    let manifest = format!(
        r#"[package]
name = "fb_external_it_{name}"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
ferrobridge = {{ path = "{}", features = [{features}] }}
"#,
        root().join("crates/ferrobridge").display(),
    );
    fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    fs::copy(root().join("Cargo.lock"), dir.join("Cargo.lock")).unwrap();
    fs::write(dir.join("src/main.rs"), MAIN_RS).unwrap();
    dir
}

/// Writes `<bridges>/geo/bridge.rs` and `link.stamp`, as the build system would.
fn write_bridge(bridges: &Path, value: i32) {
    fs::create_dir_all(bridges.join("geo")).unwrap();
    fs::write(
        bridges.join("geo/bridge.rs"),
        format!("pub const VALUE: i32 = {value};\n"),
    )
    .unwrap();
    fs::write(bridges.join("geo/link.stamp"), "").unwrap();
}

fn cargo_run(dir: &Path, bridges: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO"));
    command
        .args(["run", "--offline", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", it_dir().join("target"))
        // The settings of the outer `cargo test` must not leak into the inner build.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("FERROBRIDGE_DIR");
    if let Some(bridges) = bridges {
        command.env("FERROBRIDGE_DIR", bridges);
    }
    command.output().unwrap()
}

fn assert_prints(output: &Output, expected: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains(expected), "{stdout}\n{stderr}");
}

#[test]
fn a_changed_bridge_or_directory_rebuilds_the_crate() {
    let dir = write_crate("rebuild", "\"external-bridge\"");
    let first = dir.join("first");
    let second = dir.join("second");

    write_bridge(&first, 1);
    assert_prints(&cargo_run(&dir, Some(&first)), "VALUE=1");

    let unchanged = cargo_run(&dir, Some(&first));
    assert_prints(&unchanged, "VALUE=1");
    let stderr = String::from_utf8_lossy(&unchanged.stderr);
    assert!(!stderr.contains("Compiling"), "{stderr}");

    write_bridge(&first, 2);
    assert_prints(&cargo_run(&dir, Some(&first)), "VALUE=2");

    // The C++ libraries changed: the crate is linked again.
    fs::write(first.join("geo/link.stamp"), "abc  libgeo.a\n").unwrap();
    let linked = cargo_run(&dir, Some(&first));
    assert_prints(&linked, "VALUE=2");
    let stderr = String::from_utf8_lossy(&linked.stderr);
    assert!(stderr.contains("Compiling"), "{stderr}");

    write_bridge(&second, 3);
    assert_prints(&cargo_run(&dir, Some(&second)), "VALUE=3");
}

#[test]
fn a_missing_variable_is_explained() {
    let dir = write_crate("missing", "\"external-bridge\"");
    let output = cargo_run(&dir, None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("FERROBRIDGE_DIR is not set"), "{stderr}");
    assert!(stderr.contains("ferrobridge_add_bridge"), "{stderr}");
}

#[test]
fn the_feature_is_required() {
    let dir = write_crate("no_feature", "");
    let bridges = dir.join("bridges");
    write_bridge(&bridges, 1);
    let output = cargo_run(&dir, Some(&bridges));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(
        stderr.contains("needs the feature `external-bridge`"),
        "{stderr}"
    );
}

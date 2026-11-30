//! The CMake integration end to end (ADR-0013): `examples/cmake` is copied, built with CMake and
//! Corrosion, run, edited and rebuilt.
//!
//! The tests that run CMake are `#[ignore]`d: they need CMake ≥ 3.22, a C++ compiler, libclang and
//! the network (Corrosion and crates.io). Run them with
//!
//! ```text
//! cargo test -p ferrobridge-e2e --test cmake -- --ignored
//! ```
//!
//! `CMAKE` chooses the CMake command. `FETCHCONTENT_SOURCE_DIR_CORROSION` (a Corrosion checkout)
//! avoids the clone.

// This file is test code only; the test exception in `clippy.toml` does not cover helper
// functions, so it is allowed explicitly here.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::Duration;

/// Printed by `ferrobridge generate`; shows whether a build regenerated the bridge.
const GENERATED: &str = "✓ bound";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn sample() -> PathBuf {
    root().join("examples/cmake")
}

/// The `ferrobridge` command of this checkout, built once.
fn cli() -> &'static Path {
    static CLI: OnceLock<PathBuf> = OnceLock::new();
    CLI.get_or_init(|| {
        let status = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "ferrobridge-cli", "--manifest-path"])
            .arg(root().join("Cargo.toml"))
            .status()
            .unwrap();
        assert!(status.success());
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| root().join("target"), PathBuf::from);
        target.join("debug/ferrobridge").canonicalize().unwrap()
    })
}

/// An empty directory for one test.
fn case_dir(case: &str) -> PathBuf {
    let dir = root().join("target/ferrobridge-cmake-it").join(case);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap();
        // What a build of the sample in place would leave behind.
        if name == "build" || name == "target" || name == "Cargo.lock" {
            continue;
        }
        if path.is_dir() {
            copy_dir(&path, &to.join(name));
        } else {
            fs::copy(&path, to.join(name)).unwrap();
        }
    }
}

/// A CMake project in its own directory.
struct Project {
    dir: PathBuf,
    generator: &'static str,
}

impl Project {
    /// The sample, copied. Its relative path to the runtime crate is made absolute.
    fn sample(case: &str, generator: &'static str) -> Self {
        let dir = case_dir(case);
        copy_dir(&sample(), &dir);
        let project = Self { dir, generator };
        project.edit(
            "rust/Cargo.toml",
            "../../../crates/ferrobridge",
            &root().join("crates/ferrobridge").display().to_string(),
        );
        project
    }

    /// Replaces `from` (which must be there) with `to` in a file. Waits first, so that the change is
    /// visible to build tools that compare modification times in whole seconds.
    fn edit(&self, file: &str, from: &str, to: &str) {
        sleep(Duration::from_millis(1100));
        let path = self.dir.join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file} has no `{from}`");
        fs::write(&path, text.replace(from, to)).unwrap();
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn cmake(&self) -> Command {
        let mut command = Command::new(std::env::var_os("CMAKE").unwrap_or_else(|| "cmake".into()));
        // The settings of the outer `cargo test` must not leak into the build.
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("CARGO") && name != "CARGO_HOME"
                || name == "RUSTFLAGS"
                || name == "RUSTUP_TOOLCHAIN"
            {
                command.env_remove(key);
            }
        }
        command.current_dir(&self.dir);
        command
    }

    fn configure(&self, options: &[String]) -> Output {
        let mut command = self.cmake();
        command
            .args(["-S", ".", "-B", "build", "-G", self.generator])
            .arg(format!(
                "-DFETCHCONTENT_SOURCE_DIR_FERROBRIDGE={}",
                root().display()
            ));
        if let Some(corrosion) = std::env::var_os("FETCHCONTENT_SOURCE_DIR_CORROSION") {
            command.arg(format!(
                "-DFETCHCONTENT_SOURCE_DIR_CORROSION={}",
                corrosion.to_string_lossy()
            ));
        }
        command.args(options).output().unwrap()
    }

    fn configure_ok(&self) {
        let output = self.configure(&[format!("-DFERROBRIDGE_EXECUTABLE={}", cli().display())]);
        assert!(output.status.success(), "{}", text(&output));
    }

    fn build(&self) -> Output {
        // libclang comes from `FERROBRIDGE_LIBCLANG_PATH`, as in an IDE's build.
        self.cmake()
            .args(["--build", "build"])
            .env_remove("LIBCLANG_PATH")
            .output()
            .unwrap()
    }

    /// Builds and returns the build log.
    fn build_ok(&self) -> String {
        let output = self.build();
        let log = text(&output);
        assert!(output.status.success(), "{log}");
        log
    }

    /// Runs a built program and returns what it printed.
    fn run(&self, program: &str) -> String {
        let output = Command::new(self.dir.join("build").join(program))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output));
        text(&output)
    }

    /// Builds after an edit, which must regenerate the bridge, and returns the program's output.
    fn regenerates(&self, program: &str) -> String {
        let log = self.build_ok();
        assert!(log.contains(GENERATED), "{log}");
        self.run(program)
    }
}

/// Both output streams. CMake wraps error messages, so whitespace is collapsed within lines.
fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The output as one line: CMake wraps its error messages.
fn unwrapped(output: &Output) -> String {
    text(output)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn assert_has(output: &str, expected: &str) {
    assert!(output.contains(expected), "no `{expected}` in:\n{output}");
}

/// Builds, runs and edits a copy of the sample.
fn check_sample(case: &str, generator: &'static str) {
    let project = Project::sample(case, generator);
    project.configure_ok();
    let log = project.build_ok();
    assert_has(&log, GENERATED);
    // Nothing the parser needs was dropped from the target's flags.
    assert!(!log.contains("⚠"), "{log}");

    let output = project.run("sample");
    assert_has(&output, "api version: 1\n");
    assert_has(&output, "max sides: 12\n");
    assert_has(&output, "meters per unit: 0.5\n");
    assert_has(&output, "tolerance percent: 5\n");
    assert_has(&output, "6-gon: 6 m\n");
    assert_has(&output, "total: 6.5\n");
    // A C++ exception arrives as `Err`.
    assert_has(
        &output,
        "error: geometry::Polygon::Polygon: a polygon needs 3 to 12 sides\n",
    );

    // The crate asks for `cxx 1.0` and has no lockfile; `external-bridge` chose the glue's version.
    let lock = fs::read_to_string(project.dir.join("rust/Cargo.lock")).unwrap();
    assert_has(&lock, "name = \"cxx\"\nversion = \"1.0.198\"");

    // Nothing changed: no generation and no Rust build.
    let log = project.build_ok();
    assert!(!log.contains(GENERATED), "{log}");
    assert!(!log.contains("Compiling"), "{log}");

    // A bridge header.
    project.edit(
        "cpp/include/geometry/geometry.h",
        "API_VERSION = 1;",
        "API_VERSION = 2;",
    );
    assert_has(&project.regenerates("sample"), "api version: 2\n");

    // A header that is only included by the bridge header (found through the depfile).
    project.edit("cpp/include/geometry/limits.h", "SIDES 12", "SIDES 10");
    let output = project.regenerates("sample");
    assert_has(&output, "max sides: 10\n");
    assert_has(&output, "a polygon needs 3 to 10 sides\n");

    // The input of a header that is written during the build.
    project.edit("cpp/units.txt", "0.5", "0.25");
    let output = project.regenerates("sample");
    assert_has(&output, "meters per unit: 0.25\n");
    assert_has(&output, "6-gon: 3 m\n");

    // A define of the target.
    project.edit("CMakeLists.txt", "PERCENT=(2 + 3)", "PERCENT=(3 + 4)");
    assert_has(&project.regenerates("sample"), "tolerance percent: 7\n");

    // `ferrobridge.toml`: without the annotation the function is not bound, so Rust cannot call it.
    project.edit("ferrobridge.toml", "lengths = {", "# lengths = {");
    let output = project.build();
    let log = text(&output);
    assert!(!output.status.success(), "{log}");
    assert_has(&log, GENERATED);
    assert_has(&log, "cannot find function `total_length`");
    project.edit("ferrobridge.toml", "# lengths = {", "lengths = {");
    assert_has(&project.regenerates("sample"), "total: 6.5\n");

    // A C++ source: the program changes, the bridge does not.
    project.edit("cpp/geometry.cc", "\"-gon\"", "\"-sided\"");
    let log = project.build_ok();
    assert!(!log.contains(GENERATED), "{log}");
    assert_has(&project.run("sample"), "6-sided: 3 m\n");
}

#[test]
#[ignore = "needs CMake, Ninja and the network"]
fn sample_with_ninja() {
    check_sample("ninja", "Ninja");
}

#[test]
#[ignore = "needs CMake, make and the network"]
fn sample_with_makefiles() {
    check_sample("makefiles", "Unix Makefiles");
}

/// The bridge section of the sample, with an executable crate and two bridges.
const BIN_CMAKE: &str = r#"
include(FetchContent)
FetchContent_Declare(Corrosion GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git GIT_TAG v0.5.2)
FetchContent_Declare(ferrobridge SOURCE_DIR "/not/used")
FetchContent_MakeAvailable(Corrosion ferrobridge)
corrosion_import_crate(MANIFEST_PATH rust/Cargo.toml)
ferrobridge_add_bridge(geometry
    TARGET geometry
    HEADERS cpp/include/geometry/geometry.h
    INCLUDE_AS geometry/geometry.h
    CONFIG ferrobridge.toml
    DEPENDS geometry_units
    CRATE sample-bin)

# A header-only library, without INCLUDE_AS.
add_library(numbers INTERFACE)
target_include_directories(numbers INTERFACE cpp/numbers)
target_compile_definitions(numbers INTERFACE NUMBERS_STEP=3)
ferrobridge_add_bridge(numbers
    TARGET numbers
    HEADERS cpp/numbers/numbers.h
    STD c++20
    CLANG_ARGS -DNUMBERS_HIDE=1
    CRATE sample-bin)
"#;

const NUMBERS_H: &str = r#"#pragma once
#include <cstdint>
#if __cplusplus < 202002L
#error "C++20 expected"
#endif
namespace numbers {
constexpr int32_t STEP = NUMBERS_STEP;
inline int32_t next(int32_t x) { return x + NUMBERS_STEP; }
#ifndef NUMBERS_HIDE
inline int32_t hidden() { return 0; }
#endif
} // namespace numbers
"#;

const BIN_MAIN: &str = r#"mod geometry {
    ferrobridge::include_external_bridge!("geometry");
}
mod numbers {
    ferrobridge::include_external_bridge!("numbers");
}

fn main() -> ferrobridge::Result<()> {
    let square = geometry::Polygon::new(4, 1.0)?;
    println!("{}: {} m", square.name()?, square.perimeter()?);
    println!("next: {}", numbers::next(numbers::STEP)?);
    match geometry::Polygon::new(1, 1.0) {
        Ok(_) => println!("accepted"),
        Err(error) => println!("error: {error}"),
    }
    Ok(())
}
"#;

/// A Rust executable (rustc links), with two bridges in one crate.
#[test]
#[ignore = "needs CMake, make and the network"]
fn bin_crate_with_two_bridges() {
    let project = Project::sample("bin", "Unix Makefiles");
    let cmake = fs::read_to_string(project.dir.join("CMakeLists.txt")).unwrap();
    let (existing, _) = cmake.split_once("add_executable(sample").unwrap();
    // The bridge is compiled with the target's own flags, not only its interface.
    let existing = existing.replace(
        "target_compile_definitions(geometry PUBLIC",
        "target_compile_definitions(geometry PRIVATE",
    );
    assert!(existing.contains("geometry PRIVATE\n"), "{existing}");
    project.write("CMakeLists.txt", &format!("{existing}{BIN_CMAKE}"));
    project.write("cpp/numbers/numbers.h", NUMBERS_H);
    let manifest = fs::read_to_string(project.dir.join("rust/Cargo.toml")).unwrap();
    let (manifest, _lints) = manifest.split_once("[lints.rust]").unwrap();
    project.write(
        "rust/Cargo.toml",
        &manifest
            .replace("[lib]\ncrate-type = [\"staticlib\"]\n", "")
            .replace("sample_rust", "sample-bin"),
    );
    fs::remove_file(project.dir.join("rust/src/lib.rs")).unwrap();
    project.write("rust/src/main.rs", BIN_MAIN);

    project.configure_ok();
    assert_has(&project.build_ok(), GENERATED);
    let output = project.run("sample-bin");
    assert_has(&output, "4-gon: 2 m\n");
    assert_has(&output, "next: 6\n");
    assert_has(&output, "a polygon needs 3 to 12 sides\n");
    // `CLANG_ARGS` reach libclang.
    let bridge = project.dir.join("build/ferrobridge/numbers/bridge.rs");
    let bridge = fs::read_to_string(bridge).unwrap();
    assert_has(&bridge, "fn next(");
    assert!(!bridge.contains("fn hidden("), "{bridge}");

    project.edit(
        "cpp/numbers/numbers.h",
        "x + NUMBERS_STEP",
        "x - NUMBERS_STEP",
    );
    assert_has(&project.regenerates("sample-bin"), "next: 0\n");

    // A C++ source only: the executable is linked again.
    project.edit("cpp/geometry.cc", "\"-gon\"", "\"-sided\"");
    let log = project.build_ok();
    assert!(!log.contains(GENERATED), "{log}");
    assert_has(&project.run("sample-bin"), "4-sided: 2 m\n");
}

/// A project that calls `ferrobridge_add_bridge` without Corrosion; enough for the errors.
fn error_project(case: &str, call: &str) -> Project {
    let project = Project {
        dir: case_dir(case),
        generator: "Unix Makefiles",
    };
    project.write(
        "CMakeLists.txt",
        &format!(
            "cmake_minimum_required(VERSION 3.22...4.0)\nproject(errors LANGUAGES CXX)\n\
             add_library(lib STATIC lib.cc)\ninclude({}/cmake/FerroBridge.cmake)\n{call}\n",
            root().display()
        ),
    );
    project.write("lib.cc", "int lib() { return 1; }\n");
    project
}

fn configure_error(project: &Project, executable: &Path) -> String {
    let output = project.configure(&[format!("-DFERROBRIDGE_EXECUTABLE={}", executable.display())]);
    let log = unwrapped(&output);
    assert!(!output.status.success(), "{log}");
    log
}

#[test]
#[ignore = "needs CMake"]
fn wrong_calls_stop_configure_and_name_the_option() {
    let good = "TARGET lib HEADERS lib.h CRATE rust";
    for (case, call, expected) in [
        (
            "bad-name",
            format!("ferrobridge_add_bridge(my-bridge {good})"),
            "the bridge name 'my-bridge' is not a C identifier",
        ),
        (
            "no-target",
            "ferrobridge_add_bridge(b HEADERS lib.h CRATE rust)".to_owned(),
            "ferrobridge_add_bridge(b): TARGET is missing",
        ),
        (
            "no-headers",
            "ferrobridge_add_bridge(b TARGET lib CRATE rust)".to_owned(),
            "ferrobridge_add_bridge(b): HEADERS is missing",
        ),
        (
            "unknown",
            format!("ferrobridge_add_bridge(b FOO {good})"),
            "unknown arguments: FOO",
        ),
        (
            "include-as",
            format!("ferrobridge_add_bridge(b {good} INCLUDE_AS a.h b.h)"),
            "1 HEADERS but 2 INCLUDE_AS",
        ),
        (
            "not-a-target",
            "ferrobridge_add_bridge(b TARGET nope HEADERS lib.h CRATE rust)".to_owned(),
            "TARGET nope is not a CMake target",
        ),
        (
            "no-corrosion",
            format!("ferrobridge_add_bridge(b {good})"),
            "Corrosion is not available",
        ),
    ] {
        let project = error_project(&format!("error-{case}"), &call);
        assert_has(&configure_error(&project, cli()), expected);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "needs CMake"]
fn a_wrong_executable_stops_configure() {
    use std::os::unix::fs::PermissionsExt;

    let version = env!("CARGO_PKG_VERSION");
    let call = "ferrobridge_add_bridge(b TARGET lib HEADERS lib.h CRATE rust)";

    let project = error_project("error-version", call);
    let fake = project.dir.join("fake-ferrobridge");
    fs::write(&fake, "#!/bin/sh\necho 'ferrobridge 9.9.9'\n").unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let log = configure_error(&project, &fake);
    assert_has(&log, "is version 9.9.9");
    assert_has(&log, &format!("the CMake module is {version};"));
    assert_has(
        &log,
        &format!("cargo install ferrobridge-cli --version {version}"),
    );

    let project = error_project("error-missing", call);
    let log = configure_error(&project, Path::new("/nonexistent/ferrobridge"));
    assert_has(&log, "/nonexistent/ferrobridge");
    assert_has(&log, "does not run");
}

/// The part of the sample's `CMakeLists.txt` a user adds (PRD: at most 10 lines, no repeated flags).
fn added_commands() -> Vec<String> {
    let cmake = fs::read_to_string(sample().join("CMakeLists.txt")).unwrap();
    let (_, added) = cmake.split_once("# Rust: everything").unwrap();
    let mut commands: Vec<String> = Vec::new();
    for line in added.lines().skip(1).filter(|line| !line.starts_with('#')) {
        if line.starts_with(' ') {
            let command = commands.last_mut().unwrap();
            command.push('\n');
            command.push_str(line);
        } else if !line.is_empty() {
            commands.push(line.to_owned());
        }
    }
    commands
}

#[test]
fn the_sample_adds_at_most_ten_commands_and_repeats_no_flag() {
    let commands = added_commands();
    assert!(commands.len() <= 10, "{commands:#?}");
    assert!(
        commands
            .iter()
            .any(|command| command.starts_with("ferrobridge_add_bridge("))
    );
    for command in &commands {
        assert!(
            !command.contains("-I") && !command.contains("-D"),
            "{command}"
        );
    }
}

/// The README shows the sample's commands; only where ferrobridge comes from differs.
#[test]
fn the_readme_shows_the_commands_of_the_sample() {
    let readme = fs::read_to_string(root().join("README.md")).unwrap();
    for command in added_commands() {
        if !command.starts_with("FetchContent_Declare(ferrobridge") {
            assert_has(&readme, &command);
        }
    }
}

# Plan: Milestone 10: CMake integration

**Source PRD**: `.claude/prds/ferrobridge.prd.md`
**Selected Milestone**: 10: CMake integration
**Inputs**:
- `docs/adr/0013-cmake-integration.md` (decisions 1, 2, 5, 6, 7 and 9 are implemented here; M9 already did 3, 4 and 8)
- `.claude/plans/m8-px4-measurement.md` (the throwaway CMake spike, shapes A and B)
- `.claude/plans/m9-flags-as-data.plan.md` (`--flags-file`, `--depfile`, `--cxx-glue`)
**Complexity**: Large (a new CMake module, a new top-level sample project, a new CI job; the risky part is linking, not Rust code)
**Status**: Approved 2026-11-30; implemented and checked locally on macOS. Open: the CI job (Linux, CMake 3.22, GNU ld)
**Branch**: `m10/cmake-integration`, from `main` after M8 and M9 were merged (PR #3)

## Summary
M9 gave the `ferrobridge` command everything a build system needs: flags as data, a depfile and the cxx C++ glue. M10 writes the CMake side. A CMake function `ferrobridge_add_bridge()` takes a C++ target, writes that target's flags into a response file, runs `ferrobridge generate` at build time, and compiles the shim and the glue with the project's own toolchain. It then links them into a Rust crate built by Corrosion.

A sample CMake project in the repo shows the whole flow. A test builds it, edits it and checks that it regenerates. CI runs that test on Linux and macOS.

**Measurable goal (PRD):** "With `ferrobridge_add_bridge()` and Corrosion, a sample CMake project adds a Rust target that calls a C++ library through a generated bridge, including a header generated during the build. It needs ≤ 10 CMake lines, builds in CI on Linux and macOS, and regenerates when a header (also an indirectly included one), a flag or `ferrobridge.toml` changes."

**Metric definitions (for the acceptance check):**
- **CMake lines:** the commands a user adds to an existing C++ CMake project to get one Rust target with one bridge:
  - `FetchContent` for Corrosion and ferrobridge;
  - `corrosion_import_crate`;
  - `ferrobridge_add_bridge`;
  - the link into the final target.

  One command is one line even if it is wrapped. The project's own `add_library`/`add_executable` lines and `ferrobridge.toml` are not counted. Expected: 6–7.
- **Flags repeated by hand:** 0 `-I`/`-D` in the sample's ferrobridge calls.

## Findings while grounding the plan
- **Nothing CMake exists yet.** There is no `CMakeLists.txt` and no `cmake/` directory in the repo. The spike's files were in a scratchpad and are gone. The only record is M8's description (`m8-px4-measurement.md:134-162`).
- **`FetchContent_MakeAvailable(ferrobridge)` runs `add_subdirectory` on the repo root.** The root therefore needs a `CMakeLists.txt`, otherwise users would need `SOURCE_SUBDIR`. CMake functions are global, so a root file that only `include()`s `cmake/FerroBridge.cmake` is enough. The module finds its own directory with `CMAKE_CURRENT_FUNCTION_LIST_DIR` (CMake ≥ 3.17).
- **The ferrobridge version lives in one place:** `[workspace.package] version` in the root `Cargo.toml:6`. A FetchContent checkout contains that file, so the module can read the version from it instead of keeping a second copy that could drift.
- **`ferrobridge --version` prints `ferrobridge 0.1.0`** (clap `version`, `crates/ferrobridge-cli/src/main.rs:18`). The module can parse that.
- **The Rust side:**
  - `include_bridge!` reads `$OUT_DIR/ferrobridge/<name>/bridge.rs` (`crates/ferrobridge/src/lib.rs:81`).
  - `env!(concat!("FB_", $name))` inside a `macro_rules!` works on stable; I checked it with rustc.
  - rustc's dep-info records every file pulled in with `include!` and every variable read with `env!`. Cargo therefore rebuilds the crate when `bridge.rs` or the variable changes, **without a `build.rs`**. To be confirmed in Task 1, see decision 3.
- **CLI defaults that matter for CMake:**
  - `--shim-namespace` defaults to `ferrobridge::<header name>` (`main.rs:52`). The module passes `ferrobridge::<bridge name>` so two bridges in one binary cannot collide.
  - `--include-as` defaults to the header's file name. The module passes absolute paths unless `INCLUDE_AS` is given.
  - The CLI always rewrites its outputs. That is right for an `add_custom_command`: an output older than its inputs would rerun on every build.
- **`LIBCLANG_PATH` is needed at build time, not only at configure time.** On macOS, Apple's libclang is loaded without it (CLAUDE.md). A variable exported in the configure shell is not in the environment when the IDE or CI runs the build later.
- **cxx versions:**
  - `cxx-gen` is pinned at `=0.7.198` in the CLI (M9).
  - The runtime crate asks for `cxx = "1.0.198"`, a caret range (`crates/ferrobridge/Cargo.toml`).
  - The newest `cxx` on crates.io is `1.0.205`. A user crate with no lockfile resolves `1.0.205`, so the "mismatched patch" case from ADR-0013's risk list happens by default.
- **Linking order (risk):**
  - The glue (`bridge.rs.cc`) calls cxx's Rust-side runtime, which lives inside the Rust `staticlib`. The Rust `staticlib` in turn calls the shim, which lives in the C++ bridge library.
  - That is a cycle between two static libraries. macOS's linker does not care about order, and the spike ran only on macOS. GNU ld on Linux does care.
  - CMake repeats static libraries in a dependency cycle when it knows about the cycle (`LINK_INTERFACE_MULTIPLICITY`). The module must declare both directions.
- **Ninja and depfiles:** the depfile's target must match the output path as Ninja knows it. With policy `CMP0116` NEW, the default from `cmake_minimum_required(VERSION 3.20)` on, CMake rewrites absolute depfile paths for Ninja. The sample sets 3.22, and both generators are tested.
- **Test patterns:**
  - `ferrobridge-build` builds throwaway crates under `target/ferrobridge-build-it` (`crates/ferrobridge-build/tests/generate_mode.rs:23`).
  - Build output is read back with a helper (`:225`).
  - The CLI binary is found through `env!("CARGO_BIN_EXE_ferrobridge")` (`crates/ferrobridge-cli/tests/flags.rs`).

## Decisions (need your approval)
1. **Where the files go:**
   - **`cmake/FerroBridge.cmake`:** the module.
   - **A root `CMakeLists.txt`** of about 5 lines: `cmake_minimum_required(3.22)`, `project(ferrobridge LANGUAGES NONE)` and `include(cmake/FerroBridge.cmake)`. It is only there so `FetchContent_MakeAvailable` works.
   - **`examples/cmake/`:** the sample project, with its own `[workspace]` like `demo/ap_math`, `MIT OR Apache-2.0`.

   `examples/` is a new top-level directory. `demo/` stays for demos against external code (ArduPilot, later PX4).
2. **The function's interface is ADR-0013 decision 1, plus three options:**
   ```cmake
   ferrobridge_add_bridge(<name>
     TARGET <cpp-target>
     HEADERS <header>...
     CRATE <corrosion-crate>
     [INCLUDE_AS <path>...] [CONFIG <ferrobridge.toml>] [PRELUDE <header>...]
     [DEPENDS <target>...]
     [STD <c++17>]              # new: overrides the standard taken from the target
     [CLANG_ARGS <arg>...])     # new: passed after `--`, never filtered (ADR-0013 risk mitigation)
   ```
   - `<name>` must be a C identifier, because it becomes the shim namespace and the `include_external_bridge!` argument.
   - The third new piece is not an option but a cache variable: **`FERROBRIDGE_LIBCLANG_PATH`**, which defaults to `$ENV{LIBCLANG_PATH}` at configure time. The build-time command runs under `cmake -E env LIBCLANG_PATH=…`.
3. **Rust side: `ferrobridge::include_external_bridge!("<name>")`.**
   - It reads `$FERROBRIDGE_DIR/<name>/bridge.rs`. The module sets `FERROBRIDGE_DIR=${CMAKE_BINARY_DIR}/ferrobridge` on the crate with `corrosion_set_env_vars`.
   - That is one variable per crate, however many bridges the crate includes, and it mirrors `include_bridge!`.
   - **No `build.rs` is needed** if Task 1 confirms that rustc's dep-info is enough. ADR-0013 decision 5 planned a one-line `build.rs` helper in `ferrobridge-build`; it is then dropped and the ADR gets an amendment.
   - Fallback if dep-info is not enough: the helper as planned in the ADR.
4. **Flags from the target, as data.** `file(GENERATE)` writes `${CMAKE_BINARY_DIR}/ferrobridge/<name>/flags.txt`, one argument per line (M9's format):
   - `-I` for each entry of `$<TARGET_PROPERTY:tgt,INCLUDE_DIRECTORIES>`;
   - `-D` for each entry of `COMPILE_DEFINITIONS`;
   - `COMPILE_OPTIONS` as they are;
   - the words of `CMAKE_CXX_FLAGS`, split at configure time;
   - `-std=` built from `CXX_STANDARD` and `CXX_EXTENSIONS`, when `CXX_STANDARD` is set.

   These generator expressions include the usage requirements of linked libraries. M9's filter drops warnings and optimization flags with its `ℹ` lines. Documented limit: a standard requested only through `target_compile_features(cxx_std_20)` is not seen, so use `STD` or `CXX_STANDARD`.
5. **The bridge library `<name>_bridge` (`STATIC`):**
   - It contains `shim.cc` and `bridge.rs.cc`.
   - It is compiled with the target's **own** `INCLUDE_DIRECTORIES`, `COMPILE_DEFINITIONS` and `COMPILE_OPTIONS` (`PRIVATE`), not only the target's interface. The shim is thus compiled with the flags it was read with, as in M9's PX4 check. PX4 sets most flags per directory, not as interface.
   - Its include directory is the bridge's output directory (`shim.h`, `bridge.rs.h`, `rust/cxx.h`), and it is linked `PUBLIC` to `TARGET`.
6. **Linking into the crate supports both crate types:**
   - **`staticlib`** (a Rust module inside a C++ executable, the PX4 shape): `target_link_libraries(<crate> INTERFACE <name>_bridge)`. The `staticlib` → bridge → `staticlib` cycle is declared so CMake repeats the libraries for GNU ld.
   - **`bin`** (a Rust executable): `corrosion_link_libraries(<crate> <name>_bridge)`.

   The module tells the two apart through Corrosion's imported targets. The sample uses a `staticlib` with a C++ `main`, because that is v0.2's target (PX4). The test also builds a small `bin` crate so both paths are covered.
7. **The C++ → Rust entry point in the sample.**
   - A C++ `main` calling a Rust `staticlib` needs one exported function: `#[unsafe(no_mangle)] pub extern "C" fn sample_run() -> i32`. That is the C++ → Rust direction, which is out of ferrobridge's scope (Zngur).
   - The sample keeps it to one function and says so in a comment.
   - The "0 `unsafe` in user code" metric is measured on the code that calls C++, and the exported entry point is reported separately. PX4 (M11) needs the same entry point for its module `main`.
   - Alternative: make the sample a Rust executable, with no `unsafe` at all. Its linking is not PX4's, so M11 would meet the linking problems first.
8. **The ferrobridge executable and the version check:**
   - **Executable:** `FERROBRIDGE_EXECUTABLE` (cache), otherwise `find_program(ferrobridge)`.
   - **Version check:** at configure time the module runs `--version` and stops with `FATAL_ERROR` unless the version equals the one in the root `Cargo.toml`. The message names both versions and the `cargo install ferrobridge-cli --version …` command.
   - **Corrosion:** the module does not fetch Corrosion itself. If `corrosion_import_crate` is not defined, it stops with an error that shows the `FetchContent` lines.
9. **The test is a Rust integration test in `ferrobridge-e2e/tests/cmake.rs`**, marked `#[ignore]` because it needs CMake and the network (Corrosion through `FetchContent`). A new CI job runs it with `--ignored`. `FETCHCONTENT_SOURCE_DIR_CORROSION` makes it work offline when set. It:
   1. copies `examples/cmake/` to `target/ferrobridge-cmake-it/<case>`;
   2. configures with `FERROBRIDGE_EXECUTABLE` set to the built CLI and `FETCHCONTENT_SOURCE_DIR_FERROBRIDGE` set to the repo;
   3. builds and runs the program, then checks its output (including a C++ exception arriving as `Err`);
   4. checks that a no-op rebuild runs no `ferrobridge generate`;
   5. edits a bridge header, then a header included only indirectly, then the generated header's input, then a define in `CMakeLists.txt`, then `ferrobridge.toml`, and after each edit checks that generation reran and the program's output changed as expected.

   It runs with both Ninja and Unix Makefiles.
10. **cxx version skew:**
    - The sample commits **no** `Cargo.lock`, so CI always resolves the newest `cxx 1.0.x` against glue from `cxx-gen 0.7.198`. That is the mismatched-patch test from ADR-0013, and it keeps running as cxx releases.
    - If it fails, the fix is decided then, with an ADR amendment: either the runtime crate pins `cxx` to the CLI's version, or `cxx-gen` moves to the newest version.
11. **CI: a new `cmake` job on Linux and macOS:**
    - **Linux:** CMake **3.22** installed with `pip` (the documented minimum) and Unix Makefiles.
    - **macOS:** the runner's CMake with Ninja.
    - Plus the `bin` variant on one of them.
12. **Out of M10:**
    - PX4 (M11);
    - Windows/MSVC (the filter does not know `/I`, `/D`);
    - installing or exporting the bridge library (`install(EXPORT)`);
    - merging several crates into one `staticlib`, which is documented instead (ADR-0013 decision 9);
    - `find_package(ferrobridge)`;
    - write-if-changed for the CLI.

## Patterns to Mirror
| Category | Source | Pattern |
|---|---|---|
| Rust macro | `crates/ferrobridge/src/lib.rs:62-90` | `include_bridge!`: `#[macro_export]`, a doc comment with a usage example, and the note about `#[allow(unsafe_code)]` |
| User messages | `crates/ferrobridge-cli/src/main.rs` (`⚠`/`ℹ`/`✗`) | CMake: `message(FATAL_ERROR "ferrobridge: …")` names the option and the fix, like `✗ … (hint: …)` |
| Errors | `crates/ferrobridge-build/src/lib.rs` (`Error`) | Every failure names the file or option involved |
| Tests | `crates/ferrobridge-build/tests/generate_mode.rs:16-136` | A throwaway project under `target/…-it/<case>`, run with `Command`, asserting on stdout/stderr; `#![allow(clippy::unwrap_used)]` |
| Tests | `crates/ferrobridge-cli/tests/flags.rs` | `env!("CARGO_BIN_EXE_ferrobridge")` for the CLI |
| Out-of-workspace project | `demo/ap_math/Cargo.toml` | Its own `[workspace]`, path dependencies on `crates/ferrobridge*`, a README that explains how to run it |
| CI | `.github/workflows/ci.yml:88-140` (`demo`) | An OS matrix, the libclang install steps, `Swatinem/rust-cache` with `workspaces:` |

No CMake code exists in the repo to mirror. The CMake style follows CMake's own conventions: `cmake_parse_arguments`, lowercase commands and upper-case keywords.

## Files to Change
| File | Action | Why |
|---|---|---|
| `crates/ferrobridge/src/lib.rs` | UPDATE | `include_external_bridge!` |
| `cmake/FerroBridge.cmake` | CREATE | `ferrobridge_add_bridge()`, version check, `FERROBRIDGE_EXECUTABLE`, `FERROBRIDGE_LIBCLANG_PATH` |
| `CMakeLists.txt` (root) | CREATE | Makes the repo usable with `FetchContent_MakeAvailable` |
| `examples/cmake/` (`CMakeLists.txt`, `cpp/`, `rust/`, `ferrobridge.toml`, `README.md`) | CREATE | The sample: a C++ library with a define in parentheses, a header generated at build time, an indirectly included header, a class that throws; a Rust `staticlib`; a C++ `main` |
| `crates/ferrobridge-e2e/tests/cmake.rs` | CREATE | The ignored end-to-end CMake test (build, run, regeneration, both crate types) |
| `crates/ferrobridge-e2e/Cargo.toml` | UPDATE | Dev-dependency on `ferrobridge-cli` only if `CARGO_BIN_EXE_ferrobridge` needs it (otherwise the test builds the CLI with `cargo build -p`) |
| `.github/workflows/ci.yml` | UPDATE | `cmake` job (Linux: CMake 3.22 + Makefiles; macOS: Ninja) |
| `docs/adr/0013-cmake-integration.md` | UPDATE | Amendment (M10): the final interface, `FERROBRIDGE_DIR`, no `build.rs`, the link cycle, the result of the cxx skew test |
| `README.md`, `crates/ferrobridge/README.md`, `CHANGELOG.md` | UPDATE | A "Using ferrobridge from CMake" section; `[Unreleased]` entries |
| `.claude/prds/ferrobridge.prd.md` + Obsidian `06 PRD` | UPDATE | M10 row → in-progress (now), complete at the end |
| `CLAUDE.md`, Obsidian `02`/`03`/`04` | UPDATE | Status line, CMake commands, phase table, log |

## Tasks
Order: each task starts with the failing check, then the change. Rust tasks end with fmt, clippy and the crate's tests. CMake tasks end with a configure, build and run of the sample.

### Task 1: `include_external_bridge!` and the no-`build.rs` check
- **Action:**
  - Add the macro, documented like `include_bridge!`.
  - Check by hand in a scratch crate that changing the included file, or the variable, rebuilds without a `build.rs`.
  - If it does not, add `ferrobridge_build::external_bridge()` (the ADR's helper) instead.
- **Mirror:** `crates/ferrobridge/src/lib.rs:62-90`.
- **Validate:** `cargo test -p ferrobridge` (doc test compiles with `no_run`), plus the scratch-crate check, written down in the implementation notes.

### Task 2: the sample project without the module
- **Action:**
  - Write `examples/cmake/`: the C++ library `geometry`, its generated header (`add_custom_command` → `geometry_config.h`), `ferrobridge.toml`, the Rust `staticlib` crate and the C++ `main`.
  - First wire the bridge with plain CMake commands in the sample itself.
  - This is the spike's shape B, rebuilt with M9's options, and it proves linking (also on Linux, in a container if needed) before any of it is abstracted.
- **Mirror:** M8 spike description; `demo/ap_math` layout.
- **Validate:** configure, build and run on macOS. On Linux the `cmake` CI job (Task 6) or a local container (`docker run … ubuntu:24.04`) if available.

### Task 3: `cmake/FerroBridge.cmake` and the root `CMakeLists.txt`
- **Action:**
  - Move the wiring from Task 2 into `ferrobridge_add_bridge()`: arguments (`cmake_parse_arguments`, errors for missing `TARGET`/`HEADERS`/`CRATE`, `<name>` checked as an identifier), the version check, finding the executable, `FERROBRIDGE_LIBCLANG_PATH`, `flags.txt` with `file(GENERATE)`, the `add_custom_command` (outputs, `DEPFILE`, `DEPENDS` on headers, config and targets, `VERBATIM`, `COMMAND_EXPAND_LISTS`), `<name>_bridge`, linking for `staticlib` and `bin`, `corrosion_set_env_vars`, and `add_dependencies` on `cargo-build_<crate>`.
  - The sample then uses the module: ≤ 10 counted lines.
- **Mirror:** decisions 2, 4, 5, 6, 8.
- **Validate:** the sample builds and runs; a wrong `FERROBRIDGE_EXECUTABLE` and a version mismatch (a fake script printing `ferrobridge 9.9.9`) stop configure with the documented message.

### Task 4: the end-to-end CMake test
- **Action:** `ferrobridge-e2e/tests/cmake.rs`, `#[ignore]`, with the cases of decision 9 and the `bin` variant. Helpers copy the sample, run CMake, and read whether `ferrobridge generate` ran from the build log (the command prints `✓ … generated`).
- **Mirror:** `generate_mode.rs` (throwaway project, `Command`, output assertions).
- **Validate:** `cargo test -p ferrobridge-e2e --test cmake -- --ignored` locally with Ninja and with Makefiles.

### Task 5: cxx skew and the `staticlib` link cycle
- **Action:**
  - Confirm that the sample with no lockfile (cxx `1.0.205`) builds and runs against `cxx-gen 0.7.198` glue. If not, decide per decision 10.
  - Confirm the Linux link (GNU ld) with the declared cycle.
- **Validate:** Task 4's test on macOS locally and on Linux in CI. The result is written in the ADR amendment.

### Task 6: CI
- **Action:** a `cmake` job: libclang as in the other jobs, build the CLI, the test with `--ignored`. Linux with `pip install cmake==3.22.*` and Makefiles; macOS with Ninja.
- **Mirror:** `.github/workflows/ci.yml:88-140`.
- **Validate:** the job passes on the PR.

### Task 7: documents
- **Action:**
  - README "Using ferrobridge from CMake" (the ≤ 10 lines, `FERROBRIDGE_EXECUTABLE`, `FERROBRIDGE_LIBCLANG_PATH`, one `staticlib` per executable, limits) and `examples/cmake/README.md`.
  - The runtime crate's README, the CHANGELOG, and the ADR-0013 amendment.
  - PRD row → complete (both copies), `CLAUDE.md` status and commands, Obsidian `02`/`03`/`04`, and the plan's implementation notes.
- **Validate:** `cargo doc --workspace --no-deps` with `-D warnings`; the README's CMake snippet is the sample's (checked by the test, which reads the line count).

## Validation
```bash
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build -p ferrobridge-cli
cargo test -p ferrobridge-e2e --test cmake -- --ignored          # Ninja and Makefiles
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo +1.85 check --workspace --all-targets --all-features
cargo deny check
ARDUPILOT_DIR=~/ardupilot cargo test --manifest-path demo/ap_math/Cargo.toml   # no regression
```

## Risks
| Risk | Likelihood | Mitigation |
|---|---|---|
| The `staticlib` ↔ bridge library cycle fails with GNU ld on Linux | Medium | Declare both directions so CMake repeats them; Task 2 proves linking before the module abstracts it; fall back to `$<LINK_GROUP:RESCAN,…>` (CMake 3.24) only if needed, with the minimum raised and an ADR note |
| Glue from `cxx-gen 0.7.198` does not match `cxx 1.0.205` in the user's lockfile | Medium | It is tested by default (no lockfile in the sample); decision 10 chooses the fix with an amendment |
| Depfile paths are not matched by Ninja or Makefiles in CMake 3.22 | Low–Medium | `CMP0116` NEW; both generators in the test; CMake 3.22 in CI |
| rustc's dep-info does not rebuild on a changed `bridge.rs` | Low | Checked in Task 1; fallback is the ADR's `build.rs` helper |
| `LIBCLANG_PATH` missing at build time (IDE builds) | Medium | `FERROBRIDGE_LIBCLANG_PATH` cached at configure and passed with `cmake -E env` |
| The CMake test is slow or flaky in CI (FetchContent, cold Cargo cache) | Medium | One job, `rust-cache` for the sample's target directory, Corrosion pinned to `v0.5.2` |

## Acceptance
- [ ] The sample builds and runs on Linux (CMake 3.22, Makefiles) and macOS (Ninja) in CI
- [x] The sample needs ≤ 10 counted CMake lines and repeats no `-I`/`-D` by hand
- [x] It regenerates on a header change, an indirect header change, a generated header change, a define change and a `ferrobridge.toml` change; a no-op rebuild does not regenerate
- [x] A C++ exception reaches Rust as `Err`; the calls into C++ need no `unsafe`
- [x] The cxx skew case (no lockfile) is tested and its result is recorded
- [x] Existing tests, the `AP_Math` demo and the Cargo flow pass unchanged
- [x] ADR-0013 amendment, README, CHANGELOG and notes updated (PRD row → complete after CI)

## Implementation notes (2026-11-30)
**Checked locally** (macOS, CMake 4.5.1, Ninja and Unix Makefiles, Apple clang, Homebrew LLVM): the five CMake tests, 241 workspace tests with all features, 14 `AP_Math` demo tests, clippy in both modes, `cargo doc --all-features`, Rust 1.85, `cargo deny`, `cargo package`. By hand: paths with spaces (both generators), an `IMPORTED` static library as `TARGET`, the error for multi-configuration generators, and the link line without CMake's de-duplication (`libsample_rust.a libgeometry_bridge.a libsample_rust.a libgeometry_bridge.a`, what GNU ld needs).

**Not checked locally:** CMake 3.22 (macOS kills the old signed binary from PyPI) and Linux (no container runtime here). The CI job covers both.

**Numbers:** 7 counted CMake commands (limit 10), 0 repeated `-I`/`-D`. Calls into C++ need no `unsafe`; the one exported entry point (`sample_run`) is `#[unsafe(no_mangle)]`.

**Deviations from the plan:**
1. **Tasks 2 and 3 were one step.** After reading Corrosion's source, the wiring went straight into the module; the sample was its first user.
2. **`cargo-prebuild_<crate>` instead of `cargo-build_<crate>`** (Task 3): the latter depends on the Cargo build, so it cannot order something before it.
3. **The no-`build.rs` check is a test** (`crates/ferrobridge/tests/external_bridge.rs`), not only a manual check.
4. **The skew test failed, so decision 10 applied.** The plan expected the newest `cxx` by default; Cargo's resolver chose 1.0.198 as long as the sample had `rust-version = "1.85"` (cxx 1.0.205 needs 1.88). The sample therefore has no `rust-version`. The fix is the feature `external-bridge` (ADR-0013 amendment), which pins `cxx` for CMake users only.
5. **`link.stamp`** (new): the `bin` test found that Cargo does not link again when only a C++ library changes.
6. **`cdylib` crates and multi-configuration generators are errors**, not untested paths.
7. `libclang` is taken from `FERROBRIDGE_LIBCLANG_PATH` in the test: `LIBCLANG_PATH` is removed for the build step.
8. The version-mismatch, missing-executable and wrong-argument errors are tests too.

**Findings:**
- cxx symbols contain the patch version, so glue and crate must match exactly.
- A define passed only with `CLANG_ARGS` that changes a constant is caught by the generated `static_assert` when the shim is compiled.
- `file(GENERATE)` with `$<COMPILE_LANGUAGE:…>` in the options needs the language in the file name.
- `cmake -E env … -- <command>` needs CMake 3.24; the module does without `--`.
- `Error::NullPointer` still had a Turkish message (fixed).
- `cargo doc` without `--all-features` and with `-D warnings` fails since M9 (links to feature-gated methods in `ferrobridge-build`); CI documents with all features. Not changed here.
- CI (Linux, CMake 3.22): the `staticlib` sample passed at once, including GNU ld. The `bin` test failed because `STD` was passed as a `-std=` option: CMake 3.22 writes its own `-std=` after the options and won. `STD` now sets `CXX_STANDARD` (or, for names CMake does not know, removes it).

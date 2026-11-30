# Plan: Milestone 11: PX4 demo

**Source PRD**: `.claude/prds/ferrobridge.prd.md`
**Selected Milestone**: 11: PX4 demo
**Inputs**:
- `.claude/plans/m8-px4-measurement.md` (target library, denominator, PX4 build notes)
- `docs/adr/0013-cmake-integration.md` (decision 10 and the M10 amendment)
- `cmake/FerroBridge.cmake`, `examples/cmake/` (M10)
- A throwaway spike in the session scratchpad (2026-11-30), described below; nothing from it is in the repo
**Complexity**: Large (a soundness fix, two small generator features, a demo against an external code base, a heavy CI job)
**Status**: Complete (2026-11-30). All 10 CI jobs pass on PR #5; the `px4 demo` job (PX4 `v1.18.0`, Linux, g++, libclang 18) takes about 4 minutes
**Branch**: `m11/px4-demo`, from `main` (`f3ad2ac`, M10 merged)

## Summary
`demo/px4/` becomes an out-of-tree PX4 SITL module whose Rust code calls `geo` and `mathlib` through one bridge made by `ferrobridge_add_bridge()`. The spike shows that the M10 module already carries this: PX4 SITL links the Rust crate and the command runs inside `px4`.

The spike also found three gaps in the generator. One of them is a soundness bug that is in the released 0.1.0. The demo cannot be called finished without fixing them, so they come first.

**Measurable goal (PRD):** "An out-of-tree PX4 SITL module (`demo/px4/`) calls `geo` and `mathlib` from Rust through one bridge; ≥ 60% of their 146 public items bound, `geo` fully; no flag is repeated by hand."

**Metric definitions:**
- **Denominator:** M8's 146 items (`geo` 28, `mathlib` 118), unchanged.
- **Bound:** callable from safe Rust in a program that links. Stricter than M8, see finding 4. `matrix::Vector2f/3f` members are not counted, as in M8.
- **Flags repeated by hand:** 0 `-I`/`-D`/`-std`/`-include` in `demo/px4`.

## What the spike showed
PX4 `v1.18.0` (`935addf`), `px4_sitl_default`, macOS, CMake 4.5.1, Ninja, own build directory. The PX4 checkout stayed clean (`git status`).

1. **It works end to end.** `px4 -d -s <script>` with the startup script `ferrobridge_demo; shutdown` printed `distance 111.19492` from Rust and ended with exit code 0. Nothing in `cmake/FerroBridge.cmake` had to change.
2. **`geo` is not a target yet when external modules are added.** PX4 adds them before `src/lib` (`CMakeLists.txt:447` against `:466`), so `ferrobridge_add_bridge(TARGET geo)` stops. A small static library in the demo, linked to `geo` and `mathlib` **by name** (CMake resolves it later), works as `TARGET`: it inherits PX4's directory-scoped flags, including `-include visibility.h`, `noreturn_function=__attribute__((noreturn))` and `-Werror`. No flag is repeated.
3. **Link failure:** PX4 declares `math::LowPassFilter2p<T>::getMagnitudeResponse` (`LowPassFilter2p.hpp:125`) and defines it nowhere. ferrobridge binds it, so `px4` does not link. ferrobridge has no way to leave an item out. (The spike went on with a fake definition.)
4. **M8's number holds, but it is too friendly.** 92 of 146 is reproduced exactly (96 functions/methods − 12 members of `Vector2f/3f` + 5 constants + 3 fields). Of these, 1 cannot link (finding 3), and 6 are methods of `WelfordMean`, which cannot be created from Rust: it has no declared constructor, and ferrobridge binds only declared ones.

   | | Items | Share |
   |---|---|---|
   | M8's count | 92 | 63% |
   | Callable in a program that links, today | 85 | **58%, below the target** |
   | + implicit default constructors (gap 3 below) | 91 | **62%** |
   | Target | 88 | 60% |
5. **Soundness bug (in 0.1.0).** A method that returns a reference is bound without an annotation, and the result is tied to the object. If the method also takes a reference, C++ may return *that*:
   ```cpp
   struct Picker { const double& pick(const double& x) const { return x; } };
   ```
   ferrobridge generates `pub fn pick(&self, x: &f64) -> Result<&f64>` with the lifetime of `self`. Safe Rust can keep the result after `x` is gone. With `const std::string&` it is worse: the shim's temporary string is already destroyed. This breaks safety rule 1 ("ask, don't guess"). Found on `AlphaFilter::update(const T&) -> const T&` (which happens to return a member, so PX4 is not affected).
6. **geo and mathlib contain no `throw`** (nor does `matrix`), so `[library] exceptions = false` is a promise based on the source and gives plain return values (ADR-0011).

## Decisions (need your approval)
1. **Fix the soundness bug first (Task 1).** A method that returns a reference **and** has a reference, `borrowed` or slice parameter is ambiguous. It is not bound until `ferrobridge.toml` says `returns = "borrowed"` ("the result belongs to the object").
   - Not ambiguous: a mutable reference return when every such parameter is `const`; a primitive return when every such parameter is a primitive of another type.
   - It is a breaking change of behavior (some items need one more line), so it goes to the CHANGELOG under `Fixed` and as an amendment to ADR-0006. The existing annotation is reused; there is no new syntax.
   - Alternative: handle it as a separate PR and a 0.1.1 release before M11. I recommend doing it here and deciding about 0.1.1 afterwards. Consequence of waiting for v0.2: 0.1.0 users keep an unsound case until then.
2. **`skip = true` in `ferrobridge.toml` (Task 2):** `[functions."math::LowPassFilter2pf::getMagnitudeResponse"] skip = true`. The item is not bound and is listed with the reason "skipped in `ferrobridge.toml`", so nothing disappears silently. It cannot be combined with other keys. Amendment to ADR-0006.
3. **Implicit default constructors (Task 3):** a class with no declared constructor gets `new()` if C++ says it is default-constructible. The parser asks the compiler (`__is_constructible(T)` in its in-memory translation unit, read with the existing `evaluate`), instead of reproducing C++'s rules. The shim already uses `std::make_unique<T>()`. No ADR; it fills a listed gap of the supported C++.
   - Alternative: leave it out and report 58%; the PRD target is then missed.
4. **Layout** (PX4's convention for external modules):
   ```text
   demo/px4/
     README.md
     src/CMakeLists.txt                      # config_module_list_external
     src/modules/ferrobridge_demo/
       CMakeLists.txt  ferrobridge.toml
       ferrobridge_demo.cpp  px4_math.cpp
       rust/Cargo.toml  rust/src/lib.rs
   ```
   `MIT OR Apache-2.0`, no PX4 code, not in the root workspace. `px4_math` is the helper library of finding 2.
5. **Entry point.** PX4 calls `extern "C" int ferrobridge_demo_main(int argc, char *argv[])`. It stays in C++ (`px4_add_module` needs a source file anyway): it maps the subcommand to a number and calls one Rust function `ferrobridge_demo_run(i32) -> i32`. Rust never sees raw C strings. Hand-written `unsafe` in Rust: the one `#[unsafe(no_mangle)]` attribute. The Rust function catches panics and returns an error code, because a panic that reaches C++ would abort the whole autopilot process.
6. **What the demo does:** `ferrobridge_demo geo` (distance, bearing, waypoint, `MapProjection` round trip, cross-track error), `ferrobridge_demo filter` (`AlphaFilter`, `LowPassFilter2p`, `NotchFilter`, `WelfordMean` on a synthetic signal), and `ferrobridge_demo check`, which compares results with fixed values and returns 1 on a mismatch. No uORB: reading topics needs C++ wrappers and is not in the goal.
7. **How it is built:** PX4's own command, `make px4_sitl_default EXTERNAL_MODULES_LOCATION=<repo>/demo/px4`, with `ferrobridge` in `PATH` or `FERROBRIDGE_EXECUTABLE` in `CMAKE_ARGS`.
8. **Coverage is measured by a script in the repo**, `demo/px4/coverage.py` (libclang's Python bindings, M8's definition), so that the number in the README can be checked. M8's script was lost.
9. **CI: a `px4` job on Linux only.** Shallow clone of `v1.18.0` with the 5 submodules SITL needs, `ccache` in the Actions cache, then build, then run `ferrobridge_demo check` inside `px4`. A cold build takes several minutes; macOS is checked locally. It also proves the link with GNU ld at PX4's size.
10. **Small usability fix in the CMake module:** the error for an unknown `TARGET` mentions targets that are defined later and points to the helper-library pattern (documented in `examples/cmake/README.md`).
11. **Out of M11:** NuttX; function templates (36 of the 55 unbound items); class templates with integer parameters; `T[]` parameters, `auto` returns and nested enums (6 items, not needed for 60%); element access on `Vector2f/3f` (it lives in `matrix`'s base classes); uORB; the v0.2 release.

## Patterns to Mirror
| Category | Source | Pattern |
|---|---|---|
| Rejections | `crates/ferrobridge-analysis/src/rules.rs:268` (`ref_return`) | `Rejection { reason, need: Some(Need::Return(..)) }`, so `suggest` prints a draft line |
| Annotations | `crates/ferrobridge-analysis/src/config.rs:197` (`RawFunction`) | serde with `deny_unknown_fields` and `Spanned` values; errors name file and line |
| Compile-time values | `crates/ferrobridge-parser/src/clang.rs:484` (`evaluate`) | libclang calls only in `clang.rs`, with `// SAFETY:` |
| Fixtures | `tests/fixtures/<topic>/`, `crates/ferrobridge-e2e/README.md` | fixture + snapshots + committed e2e files + a test that runs real C++ |
| External demo | `demo/ap_math/` (`README.md`, `ferrobridge.toml`) | own `[workspace]`, the external checkout from an environment variable, annotations with the C++ source named in a comment |
| CMake | `examples/cmake/CMakeLists.txt` | the four `FetchContent` lines, `corrosion_import_crate`, `ferrobridge_add_bridge` |
| CI | `.github/workflows/ci.yml` (`demo`, `cmake`) | pinned external commit, libclang steps |

## Files to Change
| File | Action | Why |
|---|---|---|
| `crates/ferrobridge-analysis/src/{rules,plan,config}.rs`, `tests.rs` | UPDATE | Ambiguous reference returns; `skip`; implicit constructors |
| `crates/ferrobridge-ir/src/item.rs`, `crates/ferrobridge-parser/src/{clang,lower}.rs` | UPDATE | Default-constructibility of a class (IR version +1) |
| `crates/ferrobridge-codegen/src/*` | UPDATE (if needed) | `new()` for an implicit constructor |
| `tests/fixtures/…`, snapshots, `crates/ferrobridge-e2e/src/generated/` | UPDATE | Fixtures for the three changes |
| `demo/px4/**` | CREATE | The demo |
| `cmake/FerroBridge.cmake`, `examples/cmake/README.md` | UPDATE | Error text and the "library defined later" pattern |
| `.github/workflows/ci.yml` | UPDATE | `px4` job |
| `docs/adr/0006-…md`, `docs/adr/0013-…md` | UPDATE | Amendments: ambiguous returns and `skip`; the PX4 demo's `TARGET` and measured coverage |
| `README.md`, `CHANGELOG.md`, `CLAUDE.md`, PRD (both copies), Obsidian `02`/`03`/`04` | UPDATE | Docs |

## Tasks
Every Rust task starts with a failing test and ends with fmt, clippy, the crate's tests, and a hand review of changed snapshots.

### Task 1: ambiguous reference returns (soundness)
- **Action:** unit tests for each combination (const/mutable return, class/primitive/string/slice parameter, operators, free functions unchanged). Then the rule in `ref_return`'s caller, where the parameters are known; `suggest` prints `returns = "borrowed"`. Re-run the `AP_Math` demo and add a line only after reading the source.
- **Mirror:** `ref_return`, `Need::Return`.
- **Validate:** `cargo test --workspace`; the `Picker` header above is refused without the annotation; `ARDUPILOT_DIR=~/ardupilot cargo test --manifest-path demo/ap_math/Cargo.toml`.

### Task 2: `skip = true`
- **Action:** config tests (unknown item, combination with other keys, class instantiation names), analysis, report line, `suggest` ignores skipped items.
- **Validate:** `cargo test -p ferrobridge-analysis -p ferrobridge-cli`.

### Task 3: implicit default constructors
- **Action:** a fixture with: in-class initializers; a `const` member without one; a deleted default constructor of a member; an abstract class; a class template; a value type (unchanged). Parser, IR, plan, codegen; an e2e test creates the object.
- **Validate:** `cargo test --workspace`, also with libclang 16 (`LIBCLANG_PATH="$(brew --prefix llvm@16)/lib"`, parser and analysis tests), because builtins differ between versions.

### Task 4: the demo module
- **Action:** `demo/px4/` as in decisions 4–7. Annotations only after reading `geo.cpp` (line references in comments, as in M8). `exceptions = false` with the finding-6 reason.
- **Validate:** `make px4_sitl_default EXTERNAL_MODULES_LOCATION=…` in `~/PX4-Autopilot`; `px4 -d -s <script>` runs `ferrobridge_demo check` with exit code 0; touching `geo.h` or `ferrobridge.toml` regenerates, a no-op build does not; `git -C ~/PX4-Autopilot status` stays clean.

### Task 5: coverage
- **Action:** `demo/px4/coverage.py` prints the 146 items with bound or not bound and the reason; the README table comes from it.
- **Validate:** ≥ 88 of 146, `geo` 28 of 28; the script's denominator equals M8's.

### Task 6: CI
- **Action:** the `px4` job (decision 9).
- **Validate:** green on the PR; the run time is recorded in the notes.

### Task 7: documents
- **Action:** `demo/px4/README.md` (run it, what is bound, limits, one Rust crate per `px4`), root README, CHANGELOG, ADR amendments, PRD, `CLAUDE.md`, Obsidian, implementation notes.
- **Validate:** `cargo doc --workspace --no-deps --all-features` with `-D warnings`; a fresh build following only the README.

## Validation
```bash
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo test -p ferrobridge-e2e --test cmake -- --ignored
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
cargo +1.85 check --workspace --all-targets --all-features
cargo deny check
ARDUPILOT_DIR=~/ardupilot cargo test --manifest-path demo/ap_math/Cargo.toml
make -C ~/PX4-Autopilot px4_sitl_default EXTERNAL_MODULES_LOCATION="$PWD/demo/px4"
python3 demo/px4/coverage.py
```

## Risks
| Risk | Likelihood | Mitigation |
|---|---|---|
| The soundness rule refuses many existing items (`AP_Math`, e2e) | Low–Medium | A mutable return with `const` parameters stays bound (compound assignment operators); measured in Task 1 before anything else |
| `__is_constructible` behaves differently in old libclang or for instantiated templates | Low–Medium | libclang 16 in Task 3; if it cannot be evaluated, no constructor is generated (today's behavior) |
| The 60% margin is thin (91 against 88) | Medium | Task 5 right after Task 4; reserve: `T[]` slices (+2), `auto` return (+1), nested enum (+1), each a listed small fix |
| The PX4 CI job is slow or flaky (submodules, Python packages, generation) | Medium | Linux only, pinned tag, `ccache`; if it exceeds ~15 minutes, run it on `main` and on request instead of on every push |
| A panic or a wrong annotation takes down `px4` | Low | `catch_unwind` at the entry point; annotations based on the source; SITL only |
| Other undefined declarations in PX4 appear only with GNU ld | Low | The `px4` job links on Linux; `skip = true` is the tool for it |

## Acceptance
- [x] A method returning a reference while taking one is not bound without `returns = "borrowed"`
- [x] `demo/px4` builds with PX4's own command on macOS and in CI on Linux; `ferrobridge_demo check` passes inside `px4`
- [x] ≥ 60% of the 146 items callable (≥ 88), `geo` 28 of 28, measured by the script in the repo
- [x] 0 flags repeated by hand; no PX4 code in the repo; the PX4 checkout stays unmodified
- [x] Hand-written `unsafe` in the demo: one `#[unsafe(no_mangle)]`
- [x] Existing tests, the CMake sample and the `AP_Math` demo pass
- [x] ADR amendments, READMEs, CHANGELOG, PRD and notes updated

## Implementation notes (2026-11-30)
**Numbers:** `coverage.py` reproduces M8's denominator exactly (28 + 118) and reports 91 of 146 (62%), `geo` 28 of 28. `ferrobridge.toml`: 23 annotation entries (21 promises, 1 `skip`, 1 `exceptions`) and 8 template instantiations. 0 repeated flags. Hand-written `unsafe` in Rust: the `#[unsafe(no_mangle)]` attribute.

**Checked locally** (macOS, CMake 4.5.1, Homebrew LLVM 23): PX4 `v1.18.0` with `make px4_sitl_default EXTERNAL_MODULES_LOCATION=…`; `check.sh` (17 checks, 0 failed); a changed `ferrobridge.toml` regenerates and a no-op build does not; the PX4 checkout stays clean. The workspace tests, the 5 CMake tests and the 14 `AP_Math` demo tests pass; `AP_Math` still has 63 unbound items and needs no new annotation. libclang 16: the probe for implicit constructors works on a header without standard includes (macOS's libc++ cannot be read by libclang 16, a known limit); Linux CI covers the rest.

**Deviations:**
1. The parser reads the headers a second time when a class has no declared constructor (the class names are only known after the first read). If the second read fails, the class has no constructor, as before.
2. An implicit constructor is marked in the IR (`implicit`, additive, so the format version stays 5) and is not bound for value types.
3. The fixture has a deleted constructor instead of a `const` member, which made the compiler warn in every e2e build.
4. Extra: an annotation that one overload needs is no longer reported as unnecessary for another (`AlphaFilter::update`).
5. `check.sh` was added: the CI job and the README need the same steps.
6. `NotchFilter::getMagnitudeResponse` returns NaN at the notch frequency (PX4 takes the root of a tiny negative number), so `check` filters a sine wave instead.
7. The notch, the derivative and the other filter checks are `f32` results with tolerances chosen by hand.

**Findings that are not fixed here:**
- **A `const T&` parameter that C++ keeps** (`Keeper(const double& x) : r(x) {}`) is bound as `Keeper::new(x: &f64)` with no lifetime; safe Rust can let `x` go. It is older than M11 and now documented (README limits, ADR-0006 amendment). It needs a decision of its own before v0.2 (drafted as ADR-0014 in a separate session, not part of this milestone).
- The generated `ffi` module has no `#[allow(clippy::too_many_arguments)]` (the safe layer has), so `clippy -D warnings` fails for functions with more than 7 parameters; the demo allows it on the bridge module.

**CI:** PX4 built, linked with GNU ld and passed `check.sh` on Linux at the first run. `coverage.py` counted no classes with libclang 18's Python bindings (they return `None` for a null cursor, newer ones an object); fixed in `63248e1`. The cold PX4 build is fast enough to run on every push.

# CMake sample

A C++ project built with CMake, with a Rust library that calls its C++ code through a bridge generated during the build (ADR-0013). License: `MIT OR Apache-2.0`, like the project.

| Path | What |
|---|---|
| `CMakeLists.txt` | The existing C++ project (first half) and everything added for Rust (second half, 7 commands) |
| `cpp/` | The C++ library `geometry` and `main.cc`. `geometry/units.h` is written during the build; `geometry/limits.h` is only included indirectly |
| `ferrobridge.toml` | One ownership annotation |
| `rust/` | The Rust `staticlib`. No `build.rs` |

## Running it

Needs CMake ≥ 3.22, a C++17 compiler, Rust, libclang, and the network for Corrosion and crates.io. From the repository root:

```bash
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"   # macOS
cargo build -p ferrobridge-cli
cmake -S examples/cmake -B examples/cmake/build -DFERROBRIDGE_EXECUTABLE="$PWD/target/debug/ferrobridge"
cmake --build examples/cmake/build
examples/cmake/build/sample
```

Change a header, the define in `CMakeLists.txt` or `ferrobridge.toml` and build again: the bridge is regenerated. `cargo test -p ferrobridge-e2e --test cmake -- --ignored` does this automatically.

## Using it in your project

1. Install the command: `cargo install ferrobridge-cli --version <version>` (0.2.0 or later).
2. Copy the second half of `CMakeLists.txt`, with `GIT_REPOSITORY https://github.com/SirAlper/ferrobridge.git GIT_TAG v<version>` for ferrobridge. The module stops if the command and the tag are different versions.
3. In the Rust crate, depend on `cxx = "1.0"` and `ferrobridge` with the feature `external-bridge`, in the same version as the command, and include the bridge with `ferrobridge::include_external_bridge!("<name>")`.

### `ferrobridge_add_bridge(<name> …)`

| Option | Meaning |
|---|---|
| `<name>` | The bridge's name, a C identifier; the bridge library is `<name>_bridge` |
| `TARGET` | The C++ target whose flags are used (include directories, defines, options, standard). The shim is compiled with them too |
| `HEADERS` | The bridge's headers |
| `CRATE` | The Corrosion target: a `staticlib` or a `bin` |
| `INCLUDE_AS` | How the shim includes each header; absolute paths by default |
| `CONFIG` | `ferrobridge.toml` |
| `PRELUDE` | Headers included before the bridge's headers |
| `DEPENDS` | Targets that write headers the bridge reads |
| `STD` | Overrides the target's C++ standard, e.g. `c++20` |
| `CLANG_ARGS` | Passed to libclang as they are, for a flag that ferrobridge drops |

| Cache variable | Meaning |
|---|---|
| `FERROBRIDGE_EXECUTABLE` | The `ferrobridge` command; found in `PATH` by default |
| `FERROBRIDGE_LIBCLANG_PATH` | The directory of libclang, used during the build; the environment variable `LIBCLANG_PATH` while configuring by default |

### A library that is defined later

`TARGET` must exist when `ferrobridge_add_bridge` is called. If the project defines the library later (PX4 does this for external modules, see `demo/px4`), add a small library that is linked to it **by name**, and use that as `TARGET`. CMake resolves the name later, and the small library is compiled with the flags that are set for your directory:

```cmake
add_library(my_math STATIC my_math.cpp) # e.g. only an #include
target_link_libraries(my_math PUBLIC geo) # `geo` may be defined later
ferrobridge_add_bridge(math TARGET my_math HEADERS … CRATE …)
```

### Rules and limits

- **One Rust `staticlib` per executable.** Each one contains the Rust standard library, so put several Rust modules of one program into one crate. A crate can have several bridges.
- **`cxx` is pinned** by `external-bridge` to the version the bridge's C++ side was generated for, because cxx puts its version into every symbol. If `Cargo.lock` already holds another version, Cargo says so; run `cargo update -p cxx --precise <the required version>`. Undefined symbols with `cxxbridge1$<number>$` while linking mean that the `ferrobridge` crate and command are different versions.
- **`bin` crates:** rustc links the program. Libraries that `TARGET` itself links are not passed on; add them with `corrosion_link_libraries(<crate> <library>...)`.
- **Single-configuration generators only** (Ninja, Unix Makefiles). Windows/MSVC is not supported.
- **The C++ standard** is read from `CXX_STANDARD`. One requested only with `target_compile_features(… cxx_std_20)` is not seen; set `CXX_STANDARD` or `STD`.
- **`SHELL:` options** are not split; ferrobridge reports them as unknown flags (`⚠`). Pass what libclang needs with `CLANG_ARGS`.
- **Editors:** outside CMake (rust-analyzer, `cargo check`) the crate needs the variable `FERROBRIDGE_DIR=<build directory>/ferrobridge`, after a first build.
- **C++ → Rust** is outside ferrobridge. The sample exports one `extern "C"` function that the C++ `main` calls; it is the only hand-written `unsafe` attribute, and all calls into C++ are safe.

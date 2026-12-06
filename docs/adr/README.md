# Architecture Decision Records

The record of architecture decisions. For a new ADR, copy `template.md` and increment the number.

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [0001](0001-libclang-via-clang-sys.md) | Use libclang through `clang-sys` to read C++ headers | accepted | 2026-11-26 |
| [0002](0002-build-on-cxx.md) | Build on `cxx` as the backend | accepted | 2026-11-26 |
| [0003](0003-open-source-dual-license.md) | Open source, dual licensed MIT OR Apache-2.0 | accepted | 2026-11-26 |
| [0004](0004-generated-code-is-written-and-committed.md) | Generated code is written to files and committed | accepted | 2026-11-27 |
| [0005](0005-overload-and-collision-naming.md) | Naming rule for overloads and name collisions | accepted | 2026-11-27 |
| [0006](0006-ownership-annotations-in-a-separate-toml-file.md) | Ownership annotations in a separate TOML file | accepted | 2026-11-27 |
| [0007](0007-safe-api-layer-over-cxx.md) | A safe API layer on top of the cxx layer | accepted | 2026-11-27 |
| [0008](0008-build-time-generation-for-gpl-demo.md) | Build-time generation and the GPL demo | accepted | 2026-11-27 |
| [0009](0009-multi-header-bridges-and-template-instantiation.md) | Multi-header bridges and template instantiation | accepted | 2026-11-27 |
| [0010](0010-trivially-copyable-classes-as-rust-value-types.md) | Trivially copyable classes become Rust value types | accepted | 2026-11-27 |
| [0011](0011-libraries-without-exceptions.md) | Libraries without exceptions (`[library] exceptions = false`) | accepted | 2026-11-27 |
| [0012](0012-release-and-versioning.md) | Release and versioning policy | accepted | 2026-11-27 |
| [0013](0013-cmake-integration.md) | CMake integration: build-time generation, C++ compiled by CMake | accepted | 2026-11-28 |
| [0014](0014-references-that-cpp-may-keep.md) | References that C++ may keep | accepted | 2026-11-30 |
| [0015](0015-function-template-instantiation.md) | Function template instantiation | accepted | 2026-12-06 |

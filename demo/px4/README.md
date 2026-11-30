# The PX4 demo

[PX4](https://github.com/PX4/PX4-Autopilot)'s `geo` and `mathlib` libraries used from Rust, inside PX4 SITL. The demo is an out-of-tree PX4 module: PX4's own build generates the bridge with `ferrobridge_add_bridge()` (ADR-0013) and compiles its C++ with PX4's compiler and flags. No bridge is written by hand and no compiler flag is repeated.

```rust
let distance = px4::get_distance_to_next_waypoint(lat, lon, lat + 0.001, lon);

let projection = MapProjection::new_f64_f64_u64(lat, lon, 0)?;      // a C++ object, owned by Rust
let (mut x, mut y) = (0.0, 0.0);
projection.project_f64_f64_mut_f32_mut_f32(lat + 0.001, lon, &mut x, &mut y); // `float&` outputs

let mut low_pass = LowPassFilter2pf::new_f32_f32(1000.0, 30.0)?;    // C++ `LowPassFilter2p<float>`
let filtered = low_pass.apply(&sample);
```

License: `MIT OR Apache-2.0`. It contains no PX4 code; generated files go to PX4's build directory.

## Run it

Needs what PX4 SITL needs, plus Rust and libclang. From the root of this repository:

```bash
git clone --depth 1 --branch v1.18.0 --recurse-submodules --shallow-submodules https://github.com/PX4/PX4-Autopilot.git ~/PX4-Autopilot
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"     # macOS; on Linux, libclang's directory
cargo build -p ferrobridge-cli
PATH="$PWD/target/debug:$PATH" make -C ~/PX4-Autopilot px4_sitl_default EXTERNAL_MODULES_LOCATION="$PWD/demo/px4"
demo/px4/check.sh ~/PX4-Autopilot/build/px4_sitl_default
```

`check.sh` starts `px4` without a simulator and runs `ferrobridge_demo check`, which compares PX4's results with values computed in Rust:

```text
ok   distance                 PX4       111.194923  expected       111.194927
ok   low pass of a constant   PX4         0.999997  expected         1.000000
ferrobridge_demo: 17 checks, 0 failed
```

In a running SITL the commands are `ferrobridge_demo check`, `ferrobridge_demo geo` and `ferrobridge_demo filter`.

Only five submodules are needed (CI uses them): `src/drivers/gps/devices`, `src/lib/events/libevents`, `src/lib/heatshrink/heatshrink`, `src/modules/mavlink/mavlink`, `src/modules/uxrce_dds_client/Micro-XRCE-DDS-Client`.

## What is in it

| Path | What |
|---|---|
| `src/CMakeLists.txt` | PX4's list of external modules |
| `src/modules/ferrobridge_demo/CMakeLists.txt` | The module: Corrosion, the bridge, `px4_add_module` |
| `…/ferrobridge.toml` | The annotations, each with the PX4 source it is based on |
| `…/ferrobridge_demo.cpp` | The PX4 command; passes a number to Rust |
| `…/rust/` | The Rust code. The only `unsafe` is the attribute of the one exported function |
| `check.sh` | Runs the checks inside `px4` |
| `coverage.py` | Counts how much of the two libraries is reachable |

## Coverage

`PX4_DIR=~/PX4-Autopilot python3 demo/px4/coverage.py` counts the public items with libclang and reports which of them safe Rust can call in a program that links (`--list` shows every item):

| Library | Callable | |
|---|---|---|
| `geo` | 28 of 28 | 100% |
| `mathlib` | 63 of 118 | 53% |
| Together | **91 of 146** | **62%** |

Not bound: 36 function templates (`math::constrain`, `math::max`, …), 12 members of class templates with an integer parameter (`MedianFilter<T, N>`, `WelfordMeanVector<T, N>`), 4 methods with array parameters, an `auto` return, a nested enum, and one method that PX4 declares but does not define.

## Limits

- **SITL only.** NuttX targets are not supported.
- **One Rust crate per `px4`.** Each Rust `staticlib` contains the Rust standard library; put several modules into one crate.
- **`matrix` is not bound.** `Vector2f`/`Vector3f` can be passed around, but their elements are in base classes that ferrobridge does not map yet, so use the overloads with `float&` outputs.
- **uORB** is not part of the demo.
- Verified with PX4 `v1.18.0`, on macOS (arm64, CMake 4.5) and in CI on Linux.

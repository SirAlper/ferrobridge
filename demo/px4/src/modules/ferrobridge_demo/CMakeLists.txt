include(FetchContent)
FetchContent_Declare(Corrosion GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git GIT_TAG v0.5.2)
FetchContent_Declare(ferrobridge SOURCE_DIR "${CMAKE_CURRENT_LIST_DIR}/../../../../..")
FetchContent_MakeAvailable(Corrosion ferrobridge)
corrosion_import_crate(MANIFEST_PATH rust/Cargo.toml)

# PX4 adds external modules before `src/lib`, so `geo` is not a target yet when the bridge is added.
# This library stands in for it: it is linked to the PX4 libraries by name (CMake resolves the names
# later) and is compiled with the flags PX4 sets for this directory, which the bridge takes over.
add_library(px4_math STATIC px4_math.cpp)
target_link_libraries(px4_math PUBLIC geo mathlib)
add_dependencies(px4_math prebuild_targets)

set(lib "${PX4_SOURCE_DIR}/src/lib")
set(math_headers Limits Functions SearchMin TrajMath Utilities WelfordMean WelfordMeanVector
    filter/AlphaFilter filter/FilteredDerivative filter/LowPassFilter2p filter/MedianFilter
    filter/NotchFilter filter/second_order_reference_model)
list(TRANSFORM math_headers REPLACE "(.+)" "${lib}/mathlib/math/\\1.hpp")

ferrobridge_add_bridge(px4
    TARGET px4_math
    HEADERS ${math_headers} "${lib}/geo/geo.h"
    PRELUDE matrix/math.hpp # some mathlib headers do not compile on their own
    CONFIG ferrobridge.toml
    DEPENDS prebuild_targets
    CRATE ferrobridge_demo_rust)

px4_add_module(
    MODULE modules__ferrobridge_demo
    MAIN ferrobridge_demo
    SRCS ferrobridge_demo.cpp
    DEPENDS ferrobridge_demo_rust)

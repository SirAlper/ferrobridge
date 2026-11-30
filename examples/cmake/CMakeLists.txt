cmake_minimum_required(VERSION 3.22...4.0)
project(ferrobridge_cmake_sample LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# The existing C++ project: a library with a header written during the build, and an executable.
add_custom_command(
    OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/generated/geometry/units.h"
    COMMAND "${CMAKE_COMMAND}"
            "-DINPUT=${CMAKE_CURRENT_SOURCE_DIR}/cpp/units.txt"
            "-DOUTPUT=${CMAKE_CURRENT_BINARY_DIR}/generated/geometry/units.h"
            -P "${CMAKE_CURRENT_SOURCE_DIR}/cpp/write_units.cmake"
    DEPENDS cpp/units.txt cpp/write_units.cmake
    VERBATIM)
add_custom_target(geometry_units DEPENDS "${CMAKE_CURRENT_BINARY_DIR}/generated/geometry/units.h")

add_library(geometry STATIC cpp/geometry.cc)
add_dependencies(geometry geometry_units)
target_include_directories(geometry PUBLIC cpp/include "${CMAKE_CURRENT_BINARY_DIR}/generated")
target_compile_definitions(geometry PUBLIC
    "GEOMETRY_TOLERANCE_PERCENT=(2 + 3)"
    "GEOMETRY_NODISCARD=__attribute__((warn_unused_result))")
target_compile_options(geometry PRIVATE -Wall -Wextra $<$<COMPILE_LANGUAGE:CXX>:-Woverloaded-virtual>)

add_executable(sample cpp/main.cc)

# Rust: everything that has to be added. In your own project, `ferrobridge` comes from
# `GIT_REPOSITORY https://github.com/SirAlper/ferrobridge.git GIT_TAG v<version>`; the sample uses
# the checkout it is in.
include(FetchContent)
FetchContent_Declare(Corrosion GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git GIT_TAG v0.5.2)
FetchContent_Declare(ferrobridge SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../..")
FetchContent_MakeAvailable(Corrosion ferrobridge)
corrosion_import_crate(MANIFEST_PATH rust/Cargo.toml)
ferrobridge_add_bridge(geometry
    TARGET geometry
    HEADERS cpp/include/geometry/geometry.h
    INCLUDE_AS geometry/geometry.h
    CONFIG ferrobridge.toml
    DEPENDS geometry_units
    CRATE sample_rust)
target_link_libraries(sample PRIVATE sample_rust)

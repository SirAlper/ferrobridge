# Makes `FetchContent_MakeAvailable(ferrobridge)` work (docs: examples/cmake/README.md). It builds
# nothing; it only defines the CMake function `ferrobridge_add_bridge()`.
cmake_minimum_required(VERSION 3.22...4.0)
project(ferrobridge LANGUAGES NONE)
include(cmake/FerroBridge.cmake)

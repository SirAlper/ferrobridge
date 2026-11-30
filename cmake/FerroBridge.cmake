# ferrobridge_add_bridge(): a Rust bridge to a C++ target, generated during the build (ADR-0013).
#
#   ferrobridge_add_bridge(<name>
#     TARGET <cpp-target>            # whose headers are bound and whose flags are used
#     HEADERS <header>...            # the bridge's headers (one bridge)
#     CRATE <corrosion-crate>        # the Rust crate (staticlib or bin) that includes the bridge
#     [INCLUDE_AS <path>...]         # how the shim includes them, one per header (default: absolute paths)
#     [CONFIG <ferrobridge.toml>]    # ownership annotations
#     [PRELUDE <header>...]          # headers included before the bridge's headers
#     [DEPENDS <target>...]          # build steps that write headers the bridge reads
#     [STD <c++17>]                  # overrides the C++ standard taken from TARGET
#     [CLANG_ARGS <arg>...])         # passed to libclang as they are, never filtered
#
# It creates the static library `<name>_bridge` (the shim and the cxx glue, compiled by CMake with
# TARGET's flags), links it into the crate and sets FERROBRIDGE_DIR for it. The crate includes the
# bridge with `ferrobridge::include_external_bridge!("<name>")`.
#
# Cache variables:
#   FERROBRIDGE_EXECUTABLE      the `ferrobridge` command (default: found in PATH)
#   FERROBRIDGE_LIBCLANG_PATH   the directory of libclang, used during the build
#                               (default: the environment variable LIBCLANG_PATH while configuring)
#
# Needs CMake 3.22, Corrosion 0.5 and a single-configuration generator (Ninja, Unix Makefiles).

cmake_policy(VERSION 3.22...4.0)

# Every function below is called from other directories, so paths start from here.
set(_FERROBRIDGE_MANIFEST "${CMAKE_CURRENT_LIST_DIR}/../Cargo.toml"
    CACHE INTERNAL "The manifest that holds the ferrobridge version of this module")
set(_FERROBRIDGE_STAMP_SCRIPT "${CMAKE_CURRENT_LIST_DIR}/FerroBridgeStamp.cmake"
    CACHE INTERNAL "Writes link.stamp")

function(ferrobridge_add_bridge name)
    cmake_parse_arguments(PARSE_ARGV 1 arg
        ""
        "TARGET;CRATE;CONFIG;STD"
        "HEADERS;INCLUDE_AS;PRELUDE;DEPENDS;CLANG_ARGS")
    _ferrobridge_find_executable()
    _ferrobridge_check_arguments()

    set(bridges_dir "${CMAKE_BINARY_DIR}/ferrobridge")
    set(out_dir "${bridges_dir}/${name}")
    set(bridge_lib "${name}_bridge")

    # Paths in the call are relative to the caller's CMakeLists.txt.
    set(headers)
    foreach(header IN LISTS arg_HEADERS)
        get_filename_component(header "${header}" ABSOLUTE)
        list(APPEND headers "${header}")
    endforeach()
    set(include_as "${arg_INCLUDE_AS}")
    if(NOT include_as)
        set(include_as "${headers}")
    endif()

    # The target's flags, as data: one argument per line (`--flags-file`).
    _ferrobridge_write_flags("${out_dir}" flags_file)

    set(command generate ${headers}
        --out-dir "${out_dir}"
        --shim-include shim.h
        --shim-namespace "ferrobridge::${name}"
        --flags-file "${flags_file}"
        --depfile "${out_dir}/bridge.d"
        --cxx-glue)
    foreach(path IN LISTS include_as)
        list(APPEND command --include-as "${path}")
    endforeach()
    foreach(header IN LISTS arg_PRELUDE)
        list(APPEND command --prelude "${header}")
    endforeach()
    set(config)
    if(arg_CONFIG)
        get_filename_component(config "${arg_CONFIG}" ABSOLUTE)
        list(APPEND command --config "${config}")
    endif()
    if(arg_STD)
        list(APPEND command --std "${arg_STD}")
    endif()
    if(arg_CLANG_ARGS)
        list(APPEND command -- ${arg_CLANG_ARGS})
    endif()

    set(environment)
    if(FERROBRIDGE_LIBCLANG_PATH)
        set(environment "LIBCLANG_PATH=${FERROBRIDGE_LIBCLANG_PATH}")
    endif()
    # The include directory must exist before the first build.
    file(MAKE_DIRECTORY "${out_dir}/rust")
    # `bridge.rs` comes first: it is the depfile's target.
    set(outputs
        "${out_dir}/bridge.rs"
        "${out_dir}/shim.h"
        "${out_dir}/shim.cc"
        "${out_dir}/bridge.rs.cc"
        "${out_dir}/bridge.rs.h"
        "${out_dir}/rust/cxx.h")
    add_custom_command(
        OUTPUT ${outputs}
        COMMAND "${CMAKE_COMMAND}" -E env ${environment} "${FERROBRIDGE_EXECUTABLE}" ${command}
        DEPENDS ${headers} ${config} "${flags_file}" "${FERROBRIDGE_EXECUTABLE}" ${arg_DEPENDS}
        DEPFILE "${out_dir}/bridge.d"
        COMMENT "ferrobridge: generating the bridge ${name}"
        VERBATIM)
    add_custom_target(${bridge_lib}_generate DEPENDS ${outputs})

    _ferrobridge_add_library()
    _ferrobridge_link_crate()
endfunction()

# Stops with an error that names the option. Uses the caller's variables (`name`, `arg_…`).
macro(_ferrobridge_check_arguments)
    set(where "ferrobridge_add_bridge(${name}):")
    if(NOT name MATCHES "^[A-Za-z_][A-Za-z0-9_]*$")
        message(FATAL_ERROR "ferrobridge: the bridge name '${name}' is not a C identifier; it becomes a C++ namespace.")
    endif()
    if(arg_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "ferrobridge: ${where} unknown arguments: ${arg_UNPARSED_ARGUMENTS}")
    endif()
    foreach(option IN ITEMS TARGET HEADERS CRATE)
        if(NOT arg_${option})
            message(FATAL_ERROR "ferrobridge: ${where} ${option} is missing.")
        endif()
    endforeach()
    if(arg_INCLUDE_AS)
        list(LENGTH arg_HEADERS header_count)
        list(LENGTH arg_INCLUDE_AS include_count)
        if(NOT header_count EQUAL include_count)
            message(FATAL_ERROR "ferrobridge: ${where} ${header_count} HEADERS but ${include_count} INCLUDE_AS; give one per header, in the same order.")
        endif()
    endif()
    get_property(multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
    if(multi_config)
        message(FATAL_ERROR "ferrobridge: ${where} multi-configuration generators (${CMAKE_GENERATOR}) are not supported; use Ninja or Unix Makefiles.")
    endif()
    if(NOT TARGET "${arg_TARGET}")
        message(FATAL_ERROR "ferrobridge: ${where} TARGET ${arg_TARGET} is not a CMake target here. If it is defined later in the configure step, give a small library of your own that is linked to it by name (see \"A library that is defined later\" in examples/cmake/README.md).")
    endif()
    if(NOT COMMAND corrosion_import_crate)
        message(FATAL_ERROR
            "ferrobridge: ${where} Corrosion is not available. Add it before this call:\n"
            "  include(FetchContent)\n"
            "  FetchContent_Declare(Corrosion\n"
            "    GIT_REPOSITORY https://github.com/corrosion-rs/corrosion.git GIT_TAG v0.5.2)\n"
            "  FetchContent_MakeAvailable(Corrosion)\n"
            "  corrosion_import_crate(MANIFEST_PATH <path to Cargo.toml>)")
    endif()
    if(NOT TARGET "${arg_CRATE}")
        message(FATAL_ERROR "ferrobridge: ${where} CRATE ${arg_CRATE} is not a Corrosion target; call corrosion_import_crate() first (a library's name has '_' instead of '-').")
    endif()
    get_target_property(crate_type "${arg_CRATE}" TYPE)
    if(TARGET "${arg_CRATE}-shared" OR NOT (TARGET "${arg_CRATE}-static" OR crate_type STREQUAL "EXECUTABLE"))
        message(FATAL_ERROR "ferrobridge: ${where} CRATE ${arg_CRATE} must be a `staticlib` or a `bin` (a `cdylib` is not supported).")
    endif()
endmacro()

# Finds the `ferrobridge` command and checks that its version is the module's (ADR-0012).
macro(_ferrobridge_find_executable)
    find_program(FERROBRIDGE_EXECUTABLE ferrobridge DOC "The ferrobridge command")
    set(FERROBRIDGE_LIBCLANG_PATH "$ENV{LIBCLANG_PATH}" CACHE PATH
        "The directory of libclang; passed to ferrobridge during the build")
    file(STRINGS "${_FERROBRIDGE_MANIFEST}" version_line REGEX "^version = " LIMIT_COUNT 1)
    string(REGEX REPLACE "^version = \"(.*)\"$" "\\1" module_version "${version_line}")
    set(install_hint "Install it with: cargo install ferrobridge-cli --version ${module_version}\n  or set FERROBRIDGE_EXECUTABLE to the command.")
    if(NOT FERROBRIDGE_EXECUTABLE)
        message(FATAL_ERROR "ferrobridge: the `ferrobridge` command was not found.\n  ${install_hint}")
    endif()
    execute_process(
        COMMAND "${FERROBRIDGE_EXECUTABLE}" --version
        OUTPUT_VARIABLE version_output
        ERROR_VARIABLE version_error
        RESULT_VARIABLE version_result
        OUTPUT_STRIP_TRAILING_WHITESPACE)
    if(NOT version_result EQUAL 0)
        message(FATAL_ERROR "ferrobridge: FERROBRIDGE_EXECUTABLE (${FERROBRIDGE_EXECUTABLE}) does not run: ${version_result} ${version_error}\n  ${install_hint}")
    endif()
    string(REGEX REPLACE "^ferrobridge " "" executable_version "${version_output}")
    if(NOT executable_version STREQUAL module_version)
        message(FATAL_ERROR "ferrobridge: ${FERROBRIDGE_EXECUTABLE} is version ${executable_version}, but the CMake module is ${module_version}; they must be the same.\n  ${install_hint}")
    endif()
endmacro()

# Writes the target's flags, one argument per line, and returns the file's path.
macro(_ferrobridge_write_flags out_dir out_file)
    # A header-only or imported library has only the INTERFACE_ properties.
    get_target_property(target_type "${arg_TARGET}" TYPE)
    get_target_property(target_imported "${arg_TARGET}" IMPORTED)
    set(prefix "")
    if(target_type STREQUAL "INTERFACE_LIBRARY" OR target_imported)
        set(prefix "INTERFACE_")
    endif()
    set(includes "$<TARGET_PROPERTY:${arg_TARGET},${prefix}INCLUDE_DIRECTORIES>")
    set(definitions "$<TARGET_PROPERTY:${arg_TARGET},${prefix}COMPILE_DEFINITIONS>")
    set(options "$<TARGET_PROPERTY:${arg_TARGET},${prefix}COMPILE_OPTIONS>")

    # The same order as CMake's compile command: global flags, defines, include directories, the
    # standard, the target's options.
    set(lines)
    if(CMAKE_CXX_COMPILER_TARGET)
        list(APPEND lines "--target=${CMAKE_CXX_COMPILER_TARGET}")
    endif()
    if(CMAKE_SYSROOT)
        list(APPEND lines "--sysroot=${CMAKE_SYSROOT}")
    endif()
    if(CMAKE_OSX_SYSROOT)
        list(APPEND lines "-isysroot" "${CMAKE_OSX_SYSROOT}")
    endif()
    set(global_flags "${CMAKE_CXX_FLAGS}")
    if(CMAKE_BUILD_TYPE)
        string(TOUPPER "${CMAKE_BUILD_TYPE}" build_type)
        string(APPEND global_flags " ${CMAKE_CXX_FLAGS_${build_type}}")
    endif()
    separate_arguments(global_flags UNIX_COMMAND "${global_flags}")
    list(APPEND lines ${global_flags})
    list(APPEND lines
        "$<$<BOOL:${definitions}>:-D$<JOIN:${definitions},\n-D>>"
        "$<$<BOOL:${includes}>:-I$<JOIN:${includes},\n-I>>")
    if(NOT prefix)
        set(std "$<TARGET_PROPERTY:${arg_TARGET},CXX_STANDARD>")
        set(extensions "$<TARGET_PROPERTY:${arg_TARGET},CXX_EXTENSIONS>")
        # CXX_EXTENSIONS is on unless it is set to a false value.
        set(gnu "$<OR:$<STREQUAL:${extensions},>,$<BOOL:${extensions}>>")
        list(APPEND lines "$<$<BOOL:${std}>:-std=$<IF:${gnu},gnu++,c++>${std}>")
    endif()
    list(APPEND lines "$<$<BOOL:${options}>:$<JOIN:${options},\n>>")
    string(JOIN "\n" content ${lines})

    # `$<COMPILE_LANGUAGE:…>` in the options is evaluated once per language; only CXX is used.
    file(GENERATE OUTPUT "${out_dir}/flags-$<COMPILE_LANGUAGE>.txt" CONTENT "${content}\n"
         TARGET "${arg_TARGET}")
    set(${out_file} "${out_dir}/flags-CXX.txt")
endmacro()

# The shim and the cxx glue, compiled the way the target is compiled (not only with its interface).
macro(_ferrobridge_add_library)
    add_library(${bridge_lib} STATIC "${out_dir}/shim.cc" "${out_dir}/bridge.rs.cc")
    add_dependencies(${bridge_lib} ${bridge_lib}_generate)
    if(arg_DEPENDS)
        add_dependencies(${bridge_lib} ${arg_DEPENDS})
    endif()
    target_include_directories(${bridge_lib} PRIVATE "${out_dir}" "${includes}")
    target_compile_definitions(${bridge_lib} PRIVATE "${definitions}")
    target_compile_options(${bridge_lib} PRIVATE "${options}")
    target_link_libraries(${bridge_lib} PUBLIC ${arg_TARGET})

    set(std_property)
    if(NOT prefix)
        get_target_property(std_property "${arg_TARGET}" CXX_STANDARD)
    endif()
    if(NOT std_property)
        set(std_property 17) # ferrobridge's default
    endif()
    set_target_properties(${bridge_lib} PROPERTIES CXX_STANDARD ${std_property})
    if(NOT prefix)
        foreach(property IN ITEMS CXX_STANDARD_REQUIRED CXX_EXTENSIONS POSITION_INDEPENDENT_CODE
                CXX_VISIBILITY_PRESET)
            get_target_property(value "${arg_TARGET}" ${property})
            if(NOT value MATCHES "NOTFOUND")
                set_target_properties(${bridge_lib} PROPERTIES ${property} "${value}")
            endif()
        endforeach()
    endif()
    if(arg_STD MATCHES "^(c|gnu)\\+\\+([0-9]+)$")
        # As a property: where CMake puts its own `-std=` depends on the CMake version, so an option
        # could come before it and lose.
        set(extensions OFF)
        if(CMAKE_MATCH_1 STREQUAL "gnu")
            set(extensions ON)
        endif()
        set_target_properties(${bridge_lib} PROPERTIES
            CXX_STANDARD ${CMAKE_MATCH_2} CXX_STANDARD_REQUIRED ON CXX_EXTENSIONS ${extensions})
    elseif(arg_STD)
        # A name CMake does not know (`c++2b`): CMake must not add one of its own.
        set_property(TARGET ${bridge_lib} PROPERTY CXX_STANDARD)
        target_compile_options(${bridge_lib} PRIVATE "-std=${arg_STD}")
    endif()
endmacro()

# Links the bridge into the crate and tells the crate where the bridges are.
macro(_ferrobridge_link_crate)
    # Cargo reads `bridge.rs`, so it must not start before it is written.
    add_dependencies(cargo-prebuild_${arg_CRATE} ${bridge_lib}_generate)
    set(stamp "${out_dir}/link.stamp")
    if(TARGET "${arg_CRATE}-static")
        # The Rust library calls the shim, and the glue calls cxx's runtime in the Rust library. CMake
        # repeats static libraries in a cycle for linkers that read them once (GNU ld), but only if it
        # knows both directions.
        corrosion_link_libraries(${arg_CRATE} ${bridge_lib})
        target_link_libraries(${bridge_lib} INTERFACE ${arg_CRATE}-static)
        # CMake links the program, so the Rust library does not depend on the C++ libraries.
        file(CONFIGURE OUTPUT "${stamp}" CONTENT "")
    else()
        # rustc links the executable. It gets the libraries themselves, not their usage requirements.
        set(libraries ${bridge_lib})
        if(NOT target_type MATCHES "^(INTERFACE|OBJECT)_LIBRARY$")
            list(APPEND libraries ${arg_TARGET})
        endif()
        corrosion_link_libraries(${arg_CRATE} ${libraries})
        # Cargo does not watch libraries given with `-l`: without the stamp, which the bridge reads, a
        # change in a C++ source would leave the old executable in place.
        set(files)
        foreach(library IN LISTS libraries)
            list(APPEND files "$<TARGET_FILE:${library}>")
        endforeach()
        add_custom_command(
            OUTPUT "${stamp}"
            COMMAND "${CMAKE_COMMAND}" "-DSTAMP=${stamp}" -P "${_FERROBRIDGE_STAMP_SCRIPT}" ${files}
            DEPENDS ${libraries} ${files}
            COMMENT "ferrobridge: noting the libraries of ${arg_CRATE}"
            VERBATIM)
        add_custom_target(${bridge_lib}_stamp DEPENDS "${stamp}")
        add_dependencies(cargo-prebuild_${arg_CRATE} ${bridge_lib}_stamp)
    endif()
    # One variable for all bridges of a crate.
    get_target_property(has_directory ${arg_CRATE} FERROBRIDGE_DIR_SET)
    if(NOT has_directory)
        corrosion_set_env_vars(${arg_CRATE} "FERROBRIDGE_DIR=${bridges_dir}")
        set_target_properties(${arg_CRATE} PROPERTIES FERROBRIDGE_DIR_SET TRUE)
    endif()
endmacro()

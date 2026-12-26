cmake_minimum_required(VERSION 3.20)

project(BWRAPIBWAPI LANGUAGES CXX)

include(CTest)
include(FetchContent)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(MSVC)
    # The BWAPI libraries of the C++ zip are compiled as upstream compiles them, with the options of its projects: BWRAPI_UPSTREAM_OPTIONS.
    add_compile_options($<$<NOT:$<BOOL:$<TARGET_PROPERTY:BWRAPI_UPSTREAM_OPTIONS>>>:/utf-8>)
    # BWRAPI's own sources warn at /W4; the upstream sources the same targets compile keep the default /W3.
    file(GLOB_RECURSE BWRAPI_OWN_SOURCES CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/server/*.cpp" "${CMAKE_CURRENT_SOURCE_DIR}/loader/*.cpp"
        "${CMAKE_CURRENT_SOURCE_DIR}/tests/*.cpp")
    set_source_files_properties(${BWRAPI_OWN_SOURCES} PROPERTIES COMPILE_OPTIONS /W4)
endif()

FetchContent_Declare(BWAPI
    GIT_REPOSITORY https://github.com/bwapi/bwapi.git
    GIT_TAG d727fed68558c506163048ea889131d8cbb33915)
FetchContent_MakeAvailable(BWAPI)
set(BWRAPI_BWAPI_SOURCE "${bwapi_SOURCE_DIR}/bwapi")
add_compile_definitions(NOMINMAX)
set(BWRAPI_BWAPI44_INCLUDE_DIR
    "${BWRAPI_BWAPI_SOURCE}/include")
if(NOT EXISTS "${BWRAPI_BWAPI44_INCLUDE_DIR}/BWAPI.h")
    message(FATAL_ERROR
        "Pinned BWAPI 4.4 headers were not found under ${BWRAPI_BWAPI44_INCLUDE_DIR}")
endif()

if(WIN32)
    add_library(BWRAPIBwapi44LayoutCheck OBJECT
        server/layout_check.cpp
    )
    target_include_directories(BWRAPIBwapi44LayoutCheck PRIVATE
        "${BWRAPI_BWAPI44_INCLUDE_DIR}"
    )
    add_custom_target(BWRAPIBwapi44LayoutCheckCompile ALL
        DEPENDS BWRAPIBwapi44LayoutCheck
    )
endif()

set(BWRAPI_ABI_INCLUDE_DIR "" CACHE PATH "Directory with the generated bwrapi.h")
set(BWRAPI_X86_BUILD_DIR "" CACHE PATH "The Win32 build folder of this project, whose loaders the loader test of the x64 build runs")
set(BWRAPI_ABI_LIBRARY "" CACHE FILEPATH "Import library of bwrapi.dll")
if(NOT EXISTS "${BWRAPI_ABI_INCLUDE_DIR}/bwrapi.h" OR NOT EXISTS "${BWRAPI_ABI_LIBRARY}")
    message(FATAL_ERROR
        "bwrapi.h or the bwrapi.dll import library was not found; cargo xtask build passes BWRAPI_ABI_INCLUDE_DIR and BWRAPI_ABI_LIBRARY")
endif()
get_filename_component(BWRAPI_ABI_LIBRARY_DIR "${BWRAPI_ABI_LIBRARY}" DIRECTORY)
set(BWRAPI_ABI_DLL "${BWRAPI_ABI_LIBRARY_DIR}/bwrapi.dll")
set(BWRAPI_INJECT_EXE "${BWRAPI_ABI_LIBRARY_DIR}/bwrapi-inject.exe")

if(WIN32)
    # The C examples of the ABI that the C++ bundle ships, compiled as C against the generated header.
    enable_language(C)
    file(GLOB BWRAPI_ABI_EXAMPLES CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/../examples/c/*.c")
    add_library(BWRAPIAbiExamples OBJECT ${BWRAPI_ABI_EXAMPLES})
    target_include_directories(BWRAPIAbiExamples PRIVATE "${BWRAPI_ABI_INCLUDE_DIR}")
    set_target_properties(BWRAPIAbiExamples PROPERTIES C_STANDARD 11 C_STANDARD_REQUIRED ON)
    if(MSVC)
        target_compile_options(BWRAPIAbiExamples PRIVATE /W4 /WX)
    endif()
    add_custom_target(BWRAPIAbiExamplesCompile ALL DEPENDS BWRAPIAbiExamples)
endif()

set(BWRAPI_HOST_PROJECTION_SOURCES
    server/common.cpp
    server/metrics.cpp
    server/projection.cpp
    server/projection_units.cpp
    server/projection_players.cpp
    server/projection_map.cpp
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/UnitType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/TechType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/UpgradeType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/Race.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/WeaponType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/UnitSizeType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/DamageType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/ExplosionType.cpp"
    "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/Order.cpp"
)

file(GLOB BWRAPI_BWAPILIB_SOURCES CONFIGURE_DEPENDS "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/*.cpp")
list(APPEND BWRAPI_BWAPILIB_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/UnitCommand.cpp")

include(cmake/stage_bwapi44_client.cmake)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/cmake/stage_bwapi44_client.cmake"
    "${CMAKE_CURRENT_SOURCE_DIR}/loader/common/bwapi_object_names.h")
set(BWRAPI_BWAPI44_CLIENT_SOURCE "${CMAKE_CURRENT_BINARY_DIR}/bwapi44-client")
bwrapi_patch_bwapi44_client("${BWRAPI_BWAPI_SOURCE}" "${BWRAPI_BWAPI44_CLIENT_SOURCE}")
set(BWRAPI_BWAPI44_PATCHED_INCLUDE "${CMAKE_CURRENT_BINARY_DIR}/bwapi44-include")
bwrapi_patch_bwapi44_command_temp("${BWRAPI_BWAPI_SOURCE}" "${BWRAPI_BWAPI44_PATCHED_INCLUDE}")
set(BWRAPI_BWAPI44_OPTIMIZER_SOURCE "${CMAKE_CURRENT_BINARY_DIR}/bwapi44-optimizer")
bwrapi_patch_bwapi44_command_optimizer("${BWRAPI_BWAPI_SOURCE}" "${BWRAPI_BWAPI44_OPTIMIZER_SOURCE}")
set(BWRAPI_BWAPI44_CLIENT_INCLUDES
    "${BWRAPI_BWAPI44_PATCHED_INCLUDE}"
    "${BWRAPI_BWAPI44_OPTIMIZER_SOURCE}"
    "${BWRAPI_BWAPI_SOURCE}/include"
    "${BWRAPI_BWAPI_SOURCE}/include/BWAPI/Client"
    "${BWRAPI_BWAPI_SOURCE}/BWAPIClient/Source"
    "${BWRAPI_BWAPI_SOURCE}/Shared")

# BWAPIClient as the module host runs it: its changed files, and the rest of it as it is.
set(BWRAPI_BWAPI44_CLIENT_SOURCES)
foreach(_file IN LISTS BWRAPI_PATCHED_CLIENT_FILES)
    get_filename_component(_name "${_file}" NAME)
    list(APPEND BWRAPI_BWAPI44_CLIENT_SOURCES "${BWRAPI_BWAPI44_CLIENT_SOURCE}/${_name}")
endforeach()
foreach(_source IN ITEMS BulletImpl ForceImpl RegionImpl)
    list(APPEND BWRAPI_BWAPI44_CLIENT_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPIClient/Source/${_source}.cpp")
endforeach()
foreach(_source IN ITEMS Bullet Force Game Region Unit)
    list(APPEND BWRAPI_BWAPI44_CLIENT_SOURCES "${BWRAPI_BWAPI_SOURCE}/Shared/${_source}Shared.cpp")
endforeach()

# What the command check of the server needs of BWAPILIB.
set(BWRAPI_COMMAND_CHECK_SOURCES ${BWRAPI_BWAPI44_CLIENT_SOURCES})
foreach(_source IN ITEMS AIModule BWAPI BroodwarOutputDevice BulletType Error Event Filters Forceset Game GameType Player
        PlayerType Playerset Position Region Regionset Streams Unit UnitCommandType Unitset)
    list(APPEND BWRAPI_COMMAND_CHECK_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/${_source}.cpp")
endforeach()
list(APPEND BWRAPI_COMMAND_CHECK_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/UnitCommand.cpp")

set(BWRAPI_MODULE_HOST_SOURCES
    loader/common/module_host.cpp
    loader/common/tournament_policy.cpp
)

set(BWRAPI_HOST_COMMAND_SOURCES
    server/chat.cpp
    server/command.cpp
    "${BWRAPI_BWAPI44_OPTIMIZER_SOURCE}/CommandOptimizer.cpp"
    server/command_check.cpp
    server/latcom.cpp
)

set(BWRAPI_HOST_SERVER_SOURCES
        server/server.cpp
        server/module_session.cpp
        server/console.cpp
        server/transport.cpp
        server/referee.cpp
        server/events.cpp
        server/apm.cpp
        ${BWRAPI_HOST_COMMAND_SOURCES}
        ${BWRAPI_MODULE_HOST_SOURCES}
        ${BWRAPI_HOST_PROJECTION_SOURCES}
        "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/Color.cpp"
        ${BWRAPI_COMMAND_CHECK_SOURCES}
)

if(WIN32)
    # Links no import library: resolves the ABI from the bwrapi.dll the game already loaded; the static CRT keeps the game free of a C++ runtime dependency.
    add_library(BWRAPIBwapi44Server SHARED
        server/game_server.cpp
        server/draw.cpp
        ${BWRAPI_HOST_SERVER_SOURCES}
        # Undecorated hook entry on x86 too (a stdcall dllexport would be _bwrapi_bwapi_callwndproc@12).
        server/game_server.def
    )
    set_target_properties(BWRAPIBwapi44Server PROPERTIES
        OUTPUT_NAME bwrapi_bwapi
        MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>"
    )
    target_include_directories(BWRAPIBwapi44Server PRIVATE
        "${BWRAPI_ABI_INCLUDE_DIR}"
        ${BWRAPI_BWAPI44_CLIENT_INCLUDES}
    )
    add_custom_command(TARGET BWRAPIBwapi44Server POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "${BWRAPI_ABI_DLL}" "${BWRAPI_INJECT_EXE}"
            "$<TARGET_FILE_DIR:BWRAPIBwapi44Server>"
        VERBATIM
    )

endif()

if(WIN32 AND CMAKE_SIZEOF_VOID_P EQUAL 4)
    # The x86 loaders run an AIModule or a TournamentModule against a game of either width; they and the libraries of the C++ zip are built
    # by this configure only. The loaders use the static runtime, so they need no Visual C++ Redistributable.

    # NAME_TAG: the object names the program opens begin with it. EXCLUDE_FROM_ALL: not built with every build.
    function(bwrapi_loader target folder output main)
        cmake_parse_arguments(PARSE_ARGV 4 LOADER "EXCLUDE_FROM_ALL" "NAME_TAG" "SOURCES")
        set(_all)
        if(LOADER_EXCLUDE_FROM_ALL)
            set(_all EXCLUDE_FROM_ALL)
        endif()
        add_executable(${target} ${_all}
            "${main}"
            ${LOADER_SOURCES}
            loader/common/loader_loop.cpp
            ${BWRAPI_MODULE_HOST_SOURCES}
            ${BWRAPI_BWAPI44_CLIENT_SOURCES}
            ${BWRAPI_BWAPILIB_SOURCES})
        target_include_directories(${target} PRIVATE ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
        target_compile_definitions(${target} PRIVATE _CONSOLE)
        target_compile_options(${target} PRIVATE /U_WINDOWS)
        if(LOADER_NAME_TAG)
            target_compile_definitions(${target} PRIVATE "BWRAPI_OBJECT_NAME_TAG=\"${LOADER_NAME_TAG}\"")
        endif()
        set_target_properties(${target} PROPERTIES
            OUTPUT_NAME "${output}"
            MSVC_RUNTIME_LIBRARY MultiThreaded
            INTERPROCEDURAL_OPTIMIZATION TRUE
            RUNTIME_OUTPUT_DIRECTORY "$<1:${CMAKE_CURRENT_BINARY_DIR}/${folder}>")
    endfunction()
    set(BWRAPI_AIMODULE_LOADER_MAIN loader/aimodule/main.cpp)
    set(BWRAPI_TOURNAMENT_LOADER_MAIN loader/tournament/main.cpp)
    set(BWRAPI_TOURNAMENT_LOADER_SOURCES loader/common/referee_loop.cpp)
    bwrapi_loader(BWRAPIBwapi44AIModuleLoader bwapi44-aimodule-loader bwrapi-aimodule-loader
        "${BWRAPI_AIMODULE_LOADER_MAIN}")
    bwrapi_loader(BWRAPIBwapi44TournamentLoader bwapi44-tournament-loader bwrapi-tournament-loader
        "${BWRAPI_TOURNAMENT_LOADER_MAIN}" SOURCES ${BWRAPI_TOURNAMENT_LOADER_SOURCES})

    # The libraries of the C++ zip are BWAPI 4.4's own sources, built for the dynamic runtime with the compile options of the upstream
    # projects and without whole program optimization, so a bot with any Visual Studio from the one that built them on links them.
    # BWAPIClient asks the Vista API level, as the Windows SDK headers no longer support the XP one upstream asks for.
    function(bwrapi_sdk_library target output)
        cmake_parse_arguments(PARSE_ARGV 2 SDK "" "WINNT;NTDDI;STANDARD" "SOURCES;INCLUDES;OPTIONS;DEFINITIONS")
        add_library(${target} STATIC ${SDK_SOURCES})
        target_include_directories(${target} PRIVATE ${SDK_INCLUDES})
        target_compile_definitions(${target} PRIVATE _WIN32_WINNT=${SDK_WINNT} NTDDI_VERSION=${SDK_NTDDI} ${SDK_DEFINITIONS})
        target_compile_options(${target} PRIVATE /U_WINDOWS /U_MBCS /W4 /Zi /Oi /Ot /Oy /GT /GF /Gy /Zc:wchar_t /Zc:forScope /Zc:inline /Zc:threadSafeInit- ${SDK_OPTIONS})
        set_target_properties(${target} PROPERTIES
            OUTPUT_NAME "${output}"
            BWRAPI_UPSTREAM_OPTIONS TRUE
            CXX_STANDARD ${SDK_STANDARD}
            MSVC_RUNTIME_LIBRARY MultiThreadedDLL
            INTERPROCEDURAL_OPTIMIZATION FALSE
            ARCHIVE_OUTPUT_DIRECTORY "$<1:${CMAKE_CURRENT_BINARY_DIR}/bwapi-sdk/lib>")
    endfunction()
    bwrapi_sdk_library(BWRAPIBwapi44SdkLib BWAPILIB
        WINNT 0x0501 NTDDI 0x05010300 STANDARD 14
        SOURCES ${BWRAPI_BWAPILIB_SOURCES}
        INCLUDES "${BWRAPI_BWAPI_SOURCE}/include"
        OPTIONS /Ox /GS- /Za /Zc:rvalueCast /GR-)
    set(BWRAPI_SDK_CLIENT_SOURCES)
    list(APPEND BWRAPI_SDK_CLIENT_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPIClient/Source/Client.cpp")
    foreach(_source IN ITEMS Bullet Force Game Player Region Unit)
        list(APPEND BWRAPI_SDK_CLIENT_SOURCES "${BWRAPI_BWAPI_SOURCE}/BWAPIClient/Source/${_source}Impl.cpp")
    endforeach()
    foreach(_source IN ITEMS Bullet Force Game Player Region Unit)
        list(APPEND BWRAPI_SDK_CLIENT_SOURCES "${BWRAPI_BWAPI_SOURCE}/Shared/${_source}Shared.cpp")
    endforeach()
    bwrapi_sdk_library(BWRAPIBwapi44SdkClient BWAPIClient
        WINNT 0x0600 NTDDI 0x06000000 STANDARD 17
        SOURCES ${BWRAPI_SDK_CLIENT_SOURCES}
        INCLUDES "${BWRAPI_BWAPI_SOURCE}/include" "${BWRAPI_BWAPI_SOURCE}/Shared" "${BWRAPI_BWAPI_SOURCE}/include/BWAPI/Client"
        OPTIONS /O2 /wd4100
        DEFINITIONS _LIB)
endif()

if(BUILD_TESTING)
    find_package(Python3 REQUIRED COMPONENTS Interpreter)
    set(BWRAPI_FRAME_FIXTURE_DIR "${CMAKE_CURRENT_BINARY_DIR}/frame-fixture")
    add_custom_command(
        OUTPUT "${BWRAPI_FRAME_FIXTURE_DIR}/bwapi44_frame_fixture.h"
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${BWRAPI_FRAME_FIXTURE_DIR}"
        COMMAND Python3::Interpreter "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame/gen_frame_fixture.py"
            "${BWRAPI_ABI_INCLUDE_DIR}/bwrapi.h" "${BWRAPI_FRAME_FIXTURE_DIR}/bwapi44_frame_fixture.h"
        DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame/gen_frame_fixture.py" "${BWRAPI_ABI_INCLUDE_DIR}/bwrapi.h"
        VERBATIM
    )
    add_custom_target(BWRAPIBWAPIFrameFixture DEPENDS "${BWRAPI_FRAME_FIXTURE_DIR}/bwapi44_frame_fixture.h")

    # The names the servers and clients of the tests open begin with this, so a running game's are left alone.
    set(BWRAPI_TEST_NAME_TAG "bwrapi_test_")
    set(BWRAPI_TEST_TIMEOUT_SECONDS 120)

    function(bwrapi_host_projection_test name)
        cmake_parse_arguments(PARSE_ARGV 1 TEST "" "" "ARGS")
        add_executable(${name} EXCLUDE_FROM_ALL ${TEST_UNPARSED_ARGUMENTS})
        add_dependencies(${name} BWRAPIBWAPIFrameFixture)
        target_compile_definitions(${name} PRIVATE "BWRAPI_OBJECT_NAME_TAG=\"${BWRAPI_TEST_NAME_TAG}\"")
        target_include_directories(${name} PRIVATE
            "${BWRAPI_ABI_INCLUDE_DIR}"
            "${BWRAPI_BWAPI44_INCLUDE_DIR}"
            "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame"
            "${BWRAPI_FRAME_FIXTURE_DIR}"
        )
        add_test(NAME ${name} COMMAND ${name} ${TEST_ARGS})
        set_tests_properties(${name} PROPERTIES TIMEOUT ${BWRAPI_TEST_TIMEOUT_SECONDS})
    endfunction()

    if(WIN32)
        bwrapi_host_projection_test(BWRAPIBwapi44ProjectionUnitsTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/projection_units_test.cpp)
        bwrapi_host_projection_test(BWRAPIBwapi44ProjectionPlayersTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/projection_players_test.cpp)
        bwrapi_host_projection_test(BWRAPIBwapi44ProjectionMapTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/projection_map_test.cpp)
        bwrapi_host_projection_test(BWRAPIBwapi44UnitEventsTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/events.cpp
            server/unit_events_test.cpp)
        bwrapi_host_projection_test(BWRAPIBwapi44CommandTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            ${BWRAPI_HOST_COMMAND_SOURCES}
            ${BWRAPI_MODULE_HOST_SOURCES}
            server/command_test.cpp
            ${BWRAPI_COMMAND_CHECK_SOURCES})
        target_include_directories(BWRAPIBwapi44CommandTest BEFORE PRIVATE ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
        bwrapi_host_projection_test(BWRAPIBwapi44CommandCheckTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/command_check.cpp
            server/latcom.cpp
            ${BWRAPI_MODULE_HOST_SOURCES}
            server/command_check_test.cpp
            ${BWRAPI_COMMAND_CHECK_SOURCES})
        target_include_directories(BWRAPIBwapi44CommandCheckTest BEFORE PRIVATE
            ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
        bwrapi_host_projection_test(BWRAPIBwapi44DrawTest
            server/common.cpp
            server/draw.cpp
            server/draw_test.cpp
            "${BWRAPI_BWAPI_SOURCE}/BWAPILIB/Source/Color.cpp")
        bwrapi_host_projection_test(BWRAPIBwapi44LatcomTest
            ${BWRAPI_HOST_PROJECTION_SOURCES}
            server/latcom.cpp
            server/command_check.cpp
            server/latcom_test.cpp
            tests/frame/bwapi44_latcom_vectors.cpp
            ${BWRAPI_MODULE_HOST_SOURCES}
            ${BWRAPI_COMMAND_CHECK_SOURCES})
        target_include_directories(BWRAPIBwapi44LatcomTest BEFORE PRIVATE ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
        bwrapi_host_projection_test(BWRAPIBwapi44TransportTest
            server/common.cpp
            server/transport.cpp
            server/transport_test.cpp)
        add_executable(BWRAPIBwapi44ModuleCheckTest EXCLUDE_FROM_ALL server/module_check_test.cpp)
        target_include_directories(BWRAPIBwapi44ModuleCheckTest PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame")
        add_test(NAME BWRAPIBwapi44ModuleCheckTest COMMAND BWRAPIBwapi44ModuleCheckTest)
        set_tests_properties(BWRAPIBwapi44ModuleCheckTest PROPERTIES TIMEOUT ${BWRAPI_TEST_TIMEOUT_SECONDS})
        add_executable(BWRAPIBwapi44TextTest EXCLUDE_FROM_ALL server/text_test.cpp)
        target_include_directories(BWRAPIBwapi44TextTest PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame")
        add_test(NAME BWRAPIBwapi44TextTest COMMAND BWRAPIBwapi44TextTest)
        set_tests_properties(BWRAPIBwapi44TextTest PROPERTIES TIMEOUT ${BWRAPI_TEST_TIMEOUT_SECONDS})
        add_executable(BWRAPIBwapi44ObjectNamesTest EXCLUDE_FROM_ALL server/object_names_test.cpp)
        target_include_directories(BWRAPIBwapi44ObjectNamesTest PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame")
        add_test(NAME BWRAPIBwapi44ObjectNamesTest COMMAND BWRAPIBwapi44ObjectNamesTest
            "${BWRAPI_BWAPI_SOURCE}/BWAPIClient/Source/Client.cpp")
        set_tests_properties(BWRAPIBwapi44ObjectNamesTest PROPERTIES TIMEOUT ${BWRAPI_TEST_TIMEOUT_SECONDS})

        # The modules are built like a bot (the shared C++ runtime) and the test like the server (the static one), as in the game.
        function(bwrapi_test_module name source)
            add_library(${name} SHARED EXCLUDE_FROM_ALL "tests/module/${source}" ${ARGN})
            target_include_directories(${name} PRIVATE "${BWRAPI_BWAPI44_INCLUDE_DIR}")
            set_target_properties(${name} PROPERTIES
                MSVC_RUNTIME_LIBRARY MultiThreadedDLL
                RUNTIME_OUTPUT_DIRECTORY "$<1:${CMAKE_CURRENT_BINARY_DIR}/test-modules>")
        endfunction()
        bwrapi_test_module(bwapi44_test_module test_module.cpp ${BWRAPI_BWAPILIB_SOURCES})
        bwrapi_test_module(bwapi44_test_tournament test_tournament.cpp ${BWRAPI_BWAPILIB_SOURCES})
        bwrapi_test_module(bwapi44_test_noexports test_noexports.cpp)
        bwrapi_host_projection_test(BWRAPIBwapi44ModuleTest
            server/module_test.cpp
            ${BWRAPI_HOST_SERVER_SOURCES}
            ARGS "$<TARGET_FILE:bwapi44_test_module>" "$<TARGET_FILE:bwapi44_test_noexports>"
                 "$<TARGET_FILE:bwapi44_test_tournament>")
        target_include_directories(BWRAPIBwapi44ModuleTest BEFORE PRIVATE
            ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
        set_target_properties(BWRAPIBwapi44ModuleTest PROPERTIES MSVC_RUNTIME_LIBRARY MultiThreaded)
        add_dependencies(BWRAPIBwapi44ModuleTest bwapi44_test_module bwapi44_test_tournament bwapi44_test_noexports)

        # The loader test runs the x86 loaders and test modules of the Win32 build beside the server of this one: a loader is x86 whatever
        # the width of the game. Its loaders are copies that open the test object names, built with `BWRAPIBwapi44LoaderTestPrograms`.
        if(CMAKE_SIZEOF_VOID_P EQUAL 4)
            bwrapi_loader(BWRAPIBwapi44AIModuleLoaderTest bwapi44-aimodule-loader-test bwrapi-aimodule-loader
                "${BWRAPI_AIMODULE_LOADER_MAIN}" EXCLUDE_FROM_ALL NAME_TAG "${BWRAPI_TEST_NAME_TAG}")
            bwrapi_loader(BWRAPIBwapi44TournamentLoaderTest bwapi44-tournament-loader-test bwrapi-tournament-loader
                "${BWRAPI_TOURNAMENT_LOADER_MAIN}" EXCLUDE_FROM_ALL NAME_TAG "${BWRAPI_TEST_NAME_TAG}"
                SOURCES ${BWRAPI_TOURNAMENT_LOADER_SOURCES})
            add_custom_target(BWRAPIBwapi44LoaderTestPrograms DEPENDS BWRAPIBwapi44AIModuleLoaderTest
                BWRAPIBwapi44TournamentLoaderTest bwapi44_test_module bwapi44_test_tournament)
        elseif(NOT BWRAPI_X86_BUILD_DIR STREQUAL "")
            bwrapi_host_projection_test(BWRAPIBwapi44LoaderTest
                server/loader_test.cpp
                ${BWRAPI_HOST_SERVER_SOURCES}
                ARGS "${BWRAPI_X86_BUILD_DIR}/bwapi44-aimodule-loader-test/bwrapi-aimodule-loader.exe"
                     "${BWRAPI_X86_BUILD_DIR}/test-modules/bwapi44_test_module.dll"
                     "${BWRAPI_X86_BUILD_DIR}/bwapi44-tournament-loader-test/bwrapi-tournament-loader.exe"
                     "${BWRAPI_X86_BUILD_DIR}/test-modules/bwapi44_test_tournament.dll")
            target_include_directories(BWRAPIBwapi44LoaderTest BEFORE PRIVATE
                ${BWRAPI_BWAPI44_CLIENT_INCLUDES})
            set_target_properties(BWRAPIBwapi44LoaderTest PROPERTIES MSVC_RUNTIME_LIBRARY MultiThreaded)
        endif()
    endif()
    add_executable(BWRAPIBwapi44MetricsTest EXCLUDE_FROM_ALL
        server/metrics.cpp
        server/metrics_test.cpp
    )
    target_include_directories(BWRAPIBwapi44MetricsTest PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame")
    add_executable(BWRAPIBwapi44ApmTest EXCLUDE_FROM_ALL
        server/apm.cpp
        server/apm_test.cpp
    )
    target_include_directories(BWRAPIBwapi44ApmTest PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/tests/frame")
    add_test(NAME BWRAPIBwapi44ApmTest COMMAND BWRAPIBwapi44ApmTest)
    add_test(NAME BWRAPIBwapi44MetricsTest
        COMMAND BWRAPIBwapi44MetricsTest)
    set_tests_properties(BWRAPIBwapi44ApmTest BWRAPIBwapi44MetricsTest PROPERTIES TIMEOUT ${BWRAPI_TEST_TIMEOUT_SECONDS})
endif()

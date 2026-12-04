cmake_minimum_required(VERSION 3.21)

project(OIconForge VERSION 1.0.0 LANGUAGES CXX)

if(DEFINED ENV{COMMONLIB_SSE_FOLDER} AND NOT "$ENV{COMMONLIB_SSE_FOLDER}" STREQUAL "")
    set(CommonLibPath "$ENV{COMMONLIB_SSE_FOLDER}")
elseif(IS_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/extern/CommonLibSSE-NG")
    set(CommonLibPath "${CMAKE_CURRENT_SOURCE_DIR}/extern/CommonLibSSE-NG")
else()
    message(FATAL_ERROR "CommonLibSSE-NG (MIT) not found at ${CMAKE_CURRENT_SOURCE_DIR}/extern/CommonLibSSE-NG and COMMONLIB_SSE_FOLDER is not set.")
endif()

if(EXISTS "${CommonLibPath}/COPYING.txt" OR EXISTS "${CommonLibPath}/COPYING")
    message(FATAL_ERROR "Refusing to link GPL-licensed CommonLibSSE-NG at '${CommonLibPath}'. OIconForge requires MIT-licensed CommonLibSSE-NG (e.g. v4.14.0 bundled in extern/CommonLibSSE-NG).")
endif()

set(CommonLibName "CommonLibSSE")
set(BUILD_TESTS OFF CACHE BOOL "" FORCE)

# Force static linking for all vcpkg dependencies & CRT to match Rust +crt-static
set(VCPKG_TARGET_TRIPLET "x64-windows-static" CACHE STRING "")
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>" CACHE STRING "" FORCE)

add_subdirectory("${CommonLibPath}" ${CMAKE_CURRENT_BINARY_DIR}/_deps/clib-build EXCLUDE_FROM_ALL)
get_target_property(COMMONLIB_SRC_DIR CommonLibSSE SOURCE_DIR)
include("${COMMONLIB_SRC_DIR}/cmake/CommonLibSSE.cmake")

set(SOURCES
    "src/plugin.cpp"
    "src/Config.cpp"
    "src/ResourceLoader.cpp"
    "src/EngineManager.cpp"
    "src/ScaleformHook.cpp"
    "src/OStimApiHook.cpp"
    "version.rc"
)

add_commonlibsse_plugin(${PROJECT_NAME} AUTHOR "tetherball88" SOURCES ${SOURCES})
target_compile_features(${PROJECT_NAME} PRIVATE cxx_std_23)
target_include_directories(${PROJECT_NAME} PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}
    ${CMAKE_CURRENT_SOURCE_DIR}/include
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)
target_precompile_headers(${PROJECT_NAME} PRIVATE PCH.h)

target_compile_definitions(${PROJECT_NAME} PRIVATE
    _SILENCE_STDEXT_ARR_ITERS_DEPRECATION_WARNING
    OICONFORGE_BUILDING
)

# Link prebuilt Rust staticlib (always release for fast icon rendering & /MT static CRT)
set(OICONFORGE_RUST_LIB "${CMAKE_CURRENT_SOURCE_DIR}/rust-core/target/release/oiconforge_skse_core.lib"
    CACHE FILEPATH "Path to compiled oiconforge_skse_core.lib")

if(NOT EXISTS "${OICONFORGE_RUST_LIB}")
    message(FATAL_ERROR "Rust staticlib not found at ${OICONFORGE_RUST_LIB}. Run 'cargo build --release' in rust-core first.")
endif()

target_link_libraries(${PROJECT_NAME} PRIVATE
    "${OICONFORGE_RUST_LIB}"
    ws2_32
    userenv
    ntdll
    bcrypt
    advapi32
    synchronization
)

if(MSVC)
    # Workaround for MSBuild 17.14 ATL_KeyFile bug
    set(PROPS_FILE "${CMAKE_CURRENT_BINARY_DIR}/${PROJECT_NAME}.props")
    file(WRITE "${PROPS_FILE}" "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n")
    file(APPEND "${PROPS_FILE}" "<Project xmlns=\"http://schemas.microsoft.com/developer/msbuild/2003\">\n")
    file(APPEND "${PROPS_FILE}" "  <PropertyGroup>\n")
    file(APPEND "${PROPS_FILE}" "    <ATL_KeyFile></ATL_KeyFile>\n")
    file(APPEND "${PROPS_FILE}" "  </PropertyGroup>\n")
    file(APPEND "${PROPS_FILE}" "</Project>\n")
    set_target_properties(${PROJECT_NAME} PROPERTIES VS_USER_PROPS "${PROJECT_NAME}.props")

    set_property(TARGET ${PROJECT_NAME} PROPERTY MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
    if(TARGET ${CommonLibName})
        set_property(TARGET ${CommonLibName} PROPERTY MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
    endif()

    target_link_options(${PROJECT_NAME} PRIVATE
        /INCREMENTAL:NO
        /OPT:REF
        /OPT:ICF
    )
endif()

# Stage packaged mod output inside skse-plugin/dist/SKSE/Plugins/
set(DIST_PLUGINS_DIR "${CMAKE_CURRENT_SOURCE_DIR}/dist/SKSE/Plugins")
add_custom_command(
    TARGET ${PROJECT_NAME}
    POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${DIST_PLUGINS_DIR}"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "$<TARGET_FILE:${PROJECT_NAME}>" "${DIST_PLUGINS_DIR}/$<TARGET_FILE_NAME:${PROJECT_NAME}>"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${CMAKE_CURRENT_SOURCE_DIR}/config/OIconForge.ini" "${DIST_PLUGINS_DIR}/OIconForge.ini"
    VERBATIM
)

# Optional MO2 / Skyrim dev folder deployment via OICONFORGE_DEPLOY_DIR env var
if(DEFINED ENV{OICONFORGE_DEPLOY_DIR} AND NOT "$ENV{OICONFORGE_DEPLOY_DIR}" STREQUAL "")
    set(DEPLOY_PLUGINS_DIR "$ENV{OICONFORGE_DEPLOY_DIR}/SKSE/Plugins")
    add_custom_command(
        TARGET ${PROJECT_NAME}
        POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${DEPLOY_PLUGINS_DIR}"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "$<TARGET_FILE:${PROJECT_NAME}>" "${DEPLOY_PLUGINS_DIR}/$<TARGET_FILE_NAME:${PROJECT_NAME}>"
        COMMAND "${CMAKE_COMMAND}" "-DSRC=${CMAKE_CURRENT_SOURCE_DIR}/config/OIconForge.ini" "-DDST=${DEPLOY_PLUGINS_DIR}/OIconForge.ini" -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/copy_if_missing.cmake"
        VERBATIM
    )
endif()

cmake_minimum_required(VERSION 3.20)
project(CommonsafeWindows LANGUAGES CXX RC)

# Require warning-free C++ builds without changing CMake's normal exception flags.
if(MSVC)
    add_compile_options("$<$<COMPILE_LANGUAGE:CXX>:/W4>" "$<$<COMPILE_LANGUAGE:CXX>:/WX>")
endif()

# Optional during the lint-debt qualification; no existing gates are changed.
option(COMMONSAFE_STRICT_CPP_LINT "Require the qualified clang-tidy rules" OFF)
if(COMMONSAFE_STRICT_CPP_LINT)
    if(NOT CMAKE_GENERATOR MATCHES "^Ninja")
        message(FATAL_ERROR "Strict C++ lint requires the Ninja generator")
    endif()
    find_program(COMMONSAFE_CLANG_TIDY clang-tidy REQUIRED)
    execute_process(COMMAND "${COMMONSAFE_CLANG_TIDY}" --version
        RESULT_VARIABLE clang_tidy_result OUTPUT_VARIABLE clang_tidy_version)
    if(NOT clang_tidy_result EQUAL 0 OR
        NOT clang_tidy_version MATCHES "LLVM version 19[.]1[.]5[ \t]*(\r?\n|$)")
        message(FATAL_ERROR "Strict C++ lint requires clang-tidy 19.1.5")
    endif()
    if(CMAKE_VERSION VERSION_LESS 3.25)
        message(FATAL_ERROR "Strict C++ lint requires CMake 3.25 or newer")
    endif()
    execute_process(COMMAND "${COMMONSAFE_CLANG_TIDY}" --verify-config
        "--config-file=${CMAKE_CURRENT_SOURCE_DIR}/.clang-tidy"
        COMMAND_ERROR_IS_FATAL ANY)
    set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
    # Pass the header filter explicitly so clang-tidy 19 checks included project headers.
    set(CMAKE_CXX_CLANG_TIDY
        "${COMMONSAFE_CLANG_TIDY}" --warnings-as-errors=*
        "--header-filter=(^|[/\\\\])windows[/\\\\]"
        -p "${CMAKE_BINARY_DIR}")
endif()

set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
find_program(RUSTUP rustup REQUIRED)
set(rust_target x86_64-pc-windows-msvc)
option(COMMONSAFE_EXPERIMENTAL_DRAFT "Enable in-memory synthetic vaults in Debug builds" OFF)
set(draft_enabled "$<AND:$<BOOL:${COMMONSAFE_EXPERIMENTAL_DRAFT}>,$<CONFIG:Debug>>")
option(COMMONSAFE_EXPERIMENTAL_PERSISTENCE "Enable app-owned synthetic NTFS drafts in Debug" OFF)
if(COMMONSAFE_EXPERIMENTAL_PERSISTENCE AND NOT COMMONSAFE_EXPERIMENTAL_DRAFT)
    message(FATAL_ERROR "Synthetic persistence requires COMMONSAFE_EXPERIMENTAL_DRAFT")
endif()
set(persistence_enabled "$<AND:$<BOOL:${COMMONSAFE_EXPERIMENTAL_PERSISTENCE}>,${draft_enabled}>")
set(memory_draft_enabled "$<AND:${draft_enabled},$<NOT:${persistence_enabled}>>")
set(cargo_out
    "${CMAKE_CURRENT_BINARY_DIR}/cargo/$<IF:${persistence_enabled},persistent,$<IF:${draft_enabled},draft,ordinary>>")
set(core_dir "${cargo_out}/${rust_target}/release")
add_custom_target(core
    COMMENT "Building the CommonSafe Rust core for Windows"
    COMMAND "${RUSTUP}" run 1.100.0 cargo build --locked -p commonsafe-core --lib --release
            --target "${rust_target}" --target-dir "${cargo_out}"
            "$<${memory_draft_enabled}:--features=windows-created-draft>"
            "$<${persistence_enabled}:--features=windows-ntfs-fixture>"
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/.."
    BYPRODUCTS "${core_dir}/commonsafe_core.dll" "${core_dir}/commonsafe_core.dll.lib"
    COMMAND_EXPAND_LISTS
    VERBATIM)

add_library(vault STATIC vault.cpp)
target_compile_features(vault PUBLIC cxx_std_17)
target_compile_definitions(vault PUBLIC
    "$<${draft_enabled}:COMMONSAFE_EXPERIMENTAL_DRAFT>"
    "$<${persistence_enabled}:COMMONSAFE_PERSISTENT_DRAFT>")
target_compile_definitions(vault PRIVATE "$<${persistence_enabled}:NOMINMAX;_WIN32_WINNT=0x0A00>")
target_sources(vault PRIVATE
    "$<${persistence_enabled}:${CMAKE_CURRENT_SOURCE_DIR}/ntfs-fixture-store.cpp>"
    "$<${persistence_enabled}:${CMAKE_CURRENT_SOURCE_DIR}/ntfs-fixture-record.cpp>")
target_link_libraries(vault PUBLIC "$<${persistence_enabled}:advapi32;ole32;shell32;uuid>")
add_dependencies(vault core)
target_link_libraries(vault PUBLIC "${core_dir}/commonsafe_core.dll.lib")

add_library(vault-registration STATIC
    vault-registration.cpp vault-registration-dialog.cpp vault-file-creation.cpp vault-creation-dialog.cpp)
target_compile_features(vault-registration PUBLIC cxx_std_17 PRIVATE cxx_std_20)
target_compile_definitions(vault-registration PRIVATE UNICODE _UNICODE NOMINMAX)
target_link_libraries(vault-registration PUBLIC vault ole32 shell32 uuid)
add_executable(Commonsafe WIN32 client.cpp client.rc)
target_compile_features(Commonsafe PRIVATE cxx_std_20)
target_sources(Commonsafe PRIVATE "$<$<NOT:${draft_enabled}>:desktop-appearance-win32.cpp>")
target_link_libraries(Commonsafe PRIVATE "$<$<NOT:${draft_enabled}>:windowsapp;dwmapi>")
target_compile_definitions(Commonsafe PRIVATE UNICODE _UNICODE)
target_link_libraries(Commonsafe PRIVATE
    vault vault-registration comdlg32 comctl32 wtsapi32 "$<${draft_enabled}:ole32>")
add_executable(check-fixture check-fixture.cpp)
target_link_libraries(check-fixture PRIVATE vault)

# Both executables run from the same configuration-specific directory.
add_custom_target(runtime ALL
    COMMENT "Copying the CommonSafe core DLL to the executable directory"
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${core_dir}/commonsafe_core.dll"
            "$<TARGET_FILE_DIR:Commonsafe>"
    VERBATIM)
add_dependencies(runtime Commonsafe check-fixture)

enable_testing()
add_executable(check-desktop-layout check-desktop-layout.cpp)
# The standalone ordinary geometry test uses C++20 ranges and enum imports.
target_compile_features(check-desktop-layout PRIVATE cxx_std_20)
add_test(NAME desktop-layout COMMAND check-desktop-layout)
add_executable(check-desktop-layout-win32 check-desktop-layout-win32.cpp check-desktop-layout-win32.rc
    desktop-appearance-win32.cpp)
target_compile_features(check-desktop-layout-win32 PRIVATE cxx_std_20)
target_compile_definitions(check-desktop-layout-win32 PRIVATE UNICODE _UNICODE)
target_link_libraries(check-desktop-layout-win32 PRIVATE user32 comctl32 windowsapp dwmapi)
add_test(NAME desktop-layout-win32 COMMAND check-desktop-layout-win32)
add_test(NAME fixture COMMAND check-fixture
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/interop.kdbx"
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/totp.kdbx")
add_test(NAME duplicate-fixture COMMAND check-fixture
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/duplicates.kdbx" --duplicates)

# Exercise the ordinary wrapper with deterministic callback-then-error stubs.
# This target does not load the Rust DLL or start a window.
add_executable(check-details check-details.cpp vault.cpp)
target_compile_features(check-details PRIVATE cxx_std_17)
add_test(NAME provisional-details COMMAND check-details
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/interop.kdbx")

add_executable(check-vault-registration check-vault-registration.cpp)
target_link_libraries(check-vault-registration PRIVATE vault vault-registration)
add_dependencies(check-vault-registration runtime)
add_test(NAME ordinary-vault-registration COMMAND check-vault-registration
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/compatibility-v1/4.1-aes-argon2id.kdbx"
    "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/interop.kdbx")

add_executable(check-password check-password.cpp)
target_link_libraries(check-password PRIVATE ole32 oleaut32 uiautomationcore uuid)

if(COMMONSAFE_EXPERIMENTAL_DRAFT)
    add_executable(check-draft EXCLUDE_FROM_ALL check-draft.cpp)
    target_link_libraries(check-draft PRIVATE vault)
    add_test(NAME temporary-draft COMMAND check-draft
        "${CMAKE_CURRENT_SOURCE_DIR}/../fixtures/compatibility-rich/commonsafe-authored-icons.kdbx"
        CONFIGURATIONS Debug)
endif()

if(COMMONSAFE_EXPERIMENTAL_PERSISTENCE)
    add_executable(check-draft-close EXCLUDE_FROM_ALL check-draft-close.cpp)
    target_compile_features(check-draft-close PRIVATE cxx_std_17)
    add_dependencies(check-draft check-draft-close)
    add_test(NAME persistent-draft-close COMMAND check-draft-close CONFIGURATIONS Debug)
endif()

option(COMMONSAFE_TEST_NTFS "Build the separate synthetic NTFS storage fixture" OFF)
if(COMMONSAFE_TEST_NTFS)
    set(ntfs_cargo "${CMAKE_CURRENT_BINARY_DIR}/cargo/ntfs-fixture")
    set(ntfs_dir "${ntfs_cargo}/${rust_target}/release")
    add_custom_target(ntfs-fixture-core
        COMMENT "Building the Rust core for the NTFS fixture"
        COMMAND "${RUSTUP}" run 1.100.0 cargo build --locked --offline -p commonsafe-core
            --lib --release --features windows-ntfs-fixture --target "${rust_target}"
            --target-dir "${ntfs_cargo}"
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/.."
        BYPRODUCTS "${ntfs_dir}/commonsafe_core.dll" "${ntfs_dir}/commonsafe_core.dll.lib"
        VERBATIM)
    add_executable(check-ntfs-fixture EXCLUDE_FROM_ALL check-ntfs-fixture.cpp
        ntfs-fixture-store.cpp ntfs-fixture-record.cpp)
    target_compile_features(check-ntfs-fixture PRIVATE cxx_std_17)
    target_compile_definitions(check-ntfs-fixture PRIVATE UNICODE _UNICODE NOMINMAX _WIN32_WINNT=0x0A00)
    set_target_properties(check-ntfs-fixture PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/ntfs-fixture/$<CONFIG>")
    add_dependencies(check-ntfs-fixture ntfs-fixture-core)
    target_link_libraries(check-ntfs-fixture PRIVATE "${ntfs_dir}/commonsafe_core.dll.lib"
        advapi32 ole32 shell32 uuid)
    add_custom_command(TARGET check-ntfs-fixture POST_BUILD
        COMMENT "Copying the core DLL to the NTFS fixture directory"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${ntfs_dir}/commonsafe_core.dll"
            "$<TARGET_FILE_DIR:check-ntfs-fixture>"
        VERBATIM)
endif()

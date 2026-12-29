cmake_minimum_required(VERSION 3.16)
project(polyglot_cpp_binding VERSION 0.1.0 LANGUAGES CXX)

include(GNUInstallDirs)
include(CMakePackageConfigHelpers)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

file(GLOB CORE_LIBS
    "${CMAKE_CURRENT_SOURCE_DIR}/../../.polyorch/build/rust_core/*/cargo/*/libpolyglot_core.so"
    "${CMAKE_CURRENT_SOURCE_DIR}/../../.polyorch/build/rust_core/*/cargo/*/libpolyglot_core.dylib"
    "${CMAKE_CURRENT_SOURCE_DIR}/../../.polyorch/build/rust_core/*/cargo/*/libpolyglot_core.dll"
)
list(LENGTH CORE_LIBS CORE_LIB_COUNT)
if(CORE_LIB_COUNT EQUAL 0)
    message(FATAL_ERROR "polyglot_core shared library not found; run `polyorch build target:rust_core` first")
endif()
if(CORE_LIB_COUNT GREATER 1)
    message(FATAL_ERROR "multiple polyglot_core shared libraries found: ${CORE_LIBS}")
endif()
list(GET CORE_LIBS 0 CORE_LIB)
get_filename_component(CORE_LIB_DIR "${CORE_LIB}" DIRECTORY)
if(UNIX AND NOT APPLE)
  if(NOT EXISTS "${CORE_LIB_DIR}/libpolyglot_core.so.1")
    file(CREATE_LINK "libpolyglot_core.so" "${CORE_LIB_DIR}/libpolyglot_core.so.1" SYMBOLIC)
  endif()
endif()

add_library(polyglot_cpp_binding INTERFACE)
target_include_directories(polyglot_cpp_binding INTERFACE
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/../../rust-core/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)

add_executable(polyglot_cpp_example example.cpp)
target_link_libraries(polyglot_cpp_example PRIVATE polyglot_cpp_binding "${CORE_LIB}")
set_target_properties(polyglot_cpp_example PROPERTIES BUILD_RPATH "${CORE_LIB_DIR}")

enable_testing()
add_test(NAME polyglot_cpp_example COMMAND polyglot_cpp_example)

install(TARGETS polyglot_cpp_binding EXPORT polyglotCppBindingTargets)
install(FILES include/polyglot_core.hpp DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES ../../rust-core/include/polyglot_core.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES polyglot_cpp.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES ../../LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(FILES ../../cpp-util/LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses RENAME cpp-util.LICENSE)
install(FILES ../../rust-core/LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses RENAME rust-core.LICENSE)
install(EXPORT polyglotCppBindingTargets FILE polyglot_cpp_bindingTargets.cmake NAMESPACE polyglot_cpp_binding:: DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot_cpp_binding)
configure_package_config_file(
    polyglot_cpp_bindingConfig.cmake.in
    "${CMAKE_CURRENT_BINARY_DIR}/polyglot_cpp_bindingConfig.cmake"
    INSTALL_DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot_cpp_binding
)
write_basic_package_version_file(
    "${CMAKE_CURRENT_BINARY_DIR}/polyglot_cpp_bindingConfigVersion.cmake"
    VERSION ${PROJECT_VERSION}
    COMPATIBILITY SameMajorVersion
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/polyglot_cpp_bindingConfig.cmake" "${CMAKE_CURRENT_BINARY_DIR}/polyglot_cpp_bindingConfigVersion.cmake"
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot_cpp_binding
)
install(FILES "${CORE_LIB}" DESTINATION ${CMAKE_INSTALL_LIBDIR})
if(UNIX AND NOT APPLE)
  install(FILES "${CORE_LIB}" DESTINATION ${CMAKE_INSTALL_LIBDIR} RENAME libpolyglot_core.so.1)
endif()
install(FILES ../../packaging/polyglot_core.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES ../../packaging/polyglot_bindingsConfig.cmake DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot_bindings)
write_basic_package_version_file(
    "${CMAKE_CURRENT_BINARY_DIR}/polyglot_bindingsConfigVersion.cmake"
    VERSION ${PROJECT_VERSION}
    COMPATIBILITY SameMajorVersion
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/polyglot_bindingsConfigVersion.cmake"
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot_bindings
)
if(UNIX AND NOT APPLE)
  find_program(POLYORCH_PYTHON3 python3 REQUIRED)
  install(CODE "execute_process(COMMAND \"${POLYORCH_PYTHON3}\" \"${CMAKE_CURRENT_SOURCE_DIR}/../../packaging/elf_rpath.py\"
      \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_LIBDIR}/libpolyglot_core.so\" \"$ORIGIN\"
      \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_LIBDIR}/libpolyglot_core.so.1\" \"$ORIGIN\"
      RESULT_VARIABLE _polyorch_patch_rc)
    if(NOT _polyorch_patch_rc EQUAL 0)
      message(FATAL_ERROR \"failed to patch installed libpolyglot_core.so RPATH\")
    endif()
  ")
endif()

install(CODE [=[
if(CMAKE_INSTALL_PREFIX MATCHES "dist/install/bindings/[^/]+$")
  get_filename_component(_polyorch_base "${CMAKE_INSTALL_PREFIX}" DIRECTORY)
  foreach(_polyorch_legacy bindings cpp-util include lib share metadata)
    if(EXISTS "${_polyorch_base}/${_polyorch_legacy}")
      message(FATAL_ERROR "legacy staging layout detected at ${_polyorch_base}/${_polyorch_legacy}; run `polyorch clean-staging-root --dry-run` then `--clear-stale-dist` or confirm interactively before installing")
    endif()
  endforeach()
endif()
]=])

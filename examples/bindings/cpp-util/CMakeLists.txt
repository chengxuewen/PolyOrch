cmake_minimum_required(VERSION 3.16)
project(cpp_util VERSION 0.1.0 LANGUAGES CXX)

include(GNUInstallDirs)
include(CMakePackageConfigHelpers)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

add_library(cpp_util STATIC src/cpp_util.cpp src/cpp_util_c.cpp)
target_include_directories(cpp_util PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)

add_executable(cpp_util_demo src/cpp_util_demo.cpp)
target_link_libraries(cpp_util_demo PRIVATE cpp_util)

enable_testing()
add_test(NAME cpp_util_demo COMMAND cpp_util_demo)

install(
    TARGETS cpp_util
    EXPORT cpp_utilTargets
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
)
install(
    FILES include/cpp_util/cpp_util.hpp include/cpp_util/cpp_util_c.h
    DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/cpp_util
)
install(FILES cpp_util.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES ../LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(FILES LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses RENAME cpp-util.LICENSE)
install(
    EXPORT cpp_utilTargets
    FILE cpp_utilConfig.cmake
    NAMESPACE cpp_util::
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/cpp_util
)
write_basic_package_version_file(
    "${CMAKE_CURRENT_BINARY_DIR}/cpp_utilConfigVersion.cmake"
    VERSION ${PROJECT_VERSION}
    COMPATIBILITY SameMajorVersion
)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/cpp_utilConfigVersion.cmake"
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/cpp_util
)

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

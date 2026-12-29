cmake_minimum_required(VERSION 3.16)
project(vcpkg_smoke LANGUAGES CXX)
include(GNUInstallDirs)

find_package(fmt CONFIG REQUIRED)

add_library(vcpkg_smoke_lib STATIC lib.cpp)
set_target_properties(vcpkg_smoke_lib PROPERTIES OUTPUT_NAME vcpkg_smoke)
target_include_directories(vcpkg_smoke_lib PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)
target_link_libraries(vcpkg_smoke_lib PUBLIC fmt::fmt)

add_executable(vcpkg_smoke main.cpp)
target_link_libraries(vcpkg_smoke PRIVATE vcpkg_smoke_lib)

enable_testing()
add_test(NAME vcpkg_smoke_test COMMAND vcpkg_smoke)

install(
    TARGETS vcpkg_smoke_lib
    EXPORT vcpkgSmokeTargets
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(TARGETS vcpkg_smoke RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES include/vcpkg_smoke.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES vcpkg_smoke.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(
    EXPORT vcpkgSmokeTargets
    FILE vcpkg_smokeConfig.cmake
    NAMESPACE vcpkg_smoke::
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/vcpkg_smoke
)

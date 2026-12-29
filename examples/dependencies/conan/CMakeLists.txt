cmake_minimum_required(VERSION 3.16)
project(conan_smoke LANGUAGES C)
include(GNUInstallDirs)

find_package(ZLIB REQUIRED)

add_library(conan_smoke_lib STATIC lib.c)
set_target_properties(conan_smoke_lib PROPERTIES OUTPUT_NAME conan_smoke)
target_include_directories(conan_smoke_lib PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)
target_link_libraries(conan_smoke_lib PUBLIC ZLIB::ZLIB)

add_executable(conan_smoke main.c)
target_link_libraries(conan_smoke PRIVATE conan_smoke_lib)

enable_testing()
add_test(NAME conan_smoke_test COMMAND conan_smoke)

install(
    TARGETS conan_smoke_lib
    EXPORT conanSmokeTargets
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(TARGETS conan_smoke RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES include/conan_smoke.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES conan_smoke.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(
    EXPORT conanSmokeTargets
    FILE conan_smokeConfig.cmake
    NAMESPACE conan_smoke::
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/conan_smoke
)

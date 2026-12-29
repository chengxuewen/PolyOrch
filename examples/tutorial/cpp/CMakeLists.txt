cmake_minimum_required(VERSION 3.16)
project(polyglot_cpp LANGUAGES C CXX)

include(GNUInstallDirs)

add_library(polyglot_c STATIC lib.c)
target_include_directories(polyglot_c PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)

add_executable(polyglot_cpp main.cpp)
target_link_libraries(polyglot_cpp PRIVATE polyglot_c)

enable_testing()
add_test(NAME polyglot_cpp_smoke COMMAND polyglot_cpp)

install(
    TARGETS polyglot_c
    EXPORT polyglotTargets
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(
    TARGETS polyglot_cpp
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(FILES include/polyglot_c.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES polyglot_c.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(
    EXPORT polyglotTargets
    FILE polyglotConfig.cmake
    NAMESPACE polyglot::
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/polyglot
)

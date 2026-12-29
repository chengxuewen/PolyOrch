cmake_minimum_required(VERSION 3.16)
project(acme_native C)
include(GNUInstallDirs)
add_library(engine SHARED main.c)
set_target_properties(engine PROPERTIES OUTPUT_NAME engine VERSION 1 SOVERSION 1)
target_include_directories(engine PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>
)
install(
    TARGETS engine EXPORT acmeTargets
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(FILES include/engine.h DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
install(FILES acme.pc DESTINATION ${CMAKE_INSTALL_LIBDIR}/pkgconfig)
install(FILES LICENSE DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses)
install(
    EXPORT acmeTargets
    FILE acmeConfig.cmake
    NAMESPACE acme::
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/acme
)

cmake_minimum_required(VERSION 3.16)
project(acme_native C)
include(GNUInstallDirs)
add_library(engine SHARED main.c)
set_target_properties(engine PROPERTIES OUTPUT_NAME engine VERSION 1 SOVERSION 1)
install(
    TARGETS engine
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)

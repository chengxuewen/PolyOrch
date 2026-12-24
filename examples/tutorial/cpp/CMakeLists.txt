cmake_minimum_required(VERSION 3.16)
project(polyglot_cpp LANGUAGES C CXX)

include(GNUInstallDirs)

add_library(polyglot_c STATIC lib.c)
target_include_directories(polyglot_c PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})

add_executable(polyglot_cpp main.cpp)
target_link_libraries(polyglot_cpp PRIVATE polyglot_c)

enable_testing()
add_test(NAME polyglot_cpp_smoke COMMAND polyglot_cpp)

install(
    TARGETS polyglot_c polyglot_cpp
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR}
    LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR}
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)

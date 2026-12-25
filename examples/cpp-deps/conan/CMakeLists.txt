cmake_minimum_required(VERSION 3.16)
project(cpp_conan_smoke LANGUAGES C)

find_package(ZLIB REQUIRED)

add_executable(cpp_conan_smoke main.c)
target_link_libraries(cpp_conan_smoke PRIVATE ZLIB::ZLIB)
install(TARGETS cpp_conan_smoke RUNTIME DESTINATION bin)

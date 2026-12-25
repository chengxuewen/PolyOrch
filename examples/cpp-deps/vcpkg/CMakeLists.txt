cmake_minimum_required(VERSION 3.16)
project(cpp_vcpkg_smoke LANGUAGES CXX)

find_package(fmt CONFIG REQUIRED)

add_executable(cpp_vcpkg_smoke main.cpp)
target_link_libraries(cpp_vcpkg_smoke PRIVATE fmt::fmt)
install(TARGETS cpp_vcpkg_smoke RUNTIME DESTINATION bin)

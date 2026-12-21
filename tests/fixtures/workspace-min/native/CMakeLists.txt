cmake_minimum_required(VERSION 3.16)
project(acme_native CXX)
add_library(engine SHARED main.cpp)
set_target_properties(engine PROPERTIES OUTPUT_NAME engine)

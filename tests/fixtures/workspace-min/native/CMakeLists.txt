cmake_minimum_required(VERSION 3.16)
project(acme_native C)
add_library(engine SHARED main.c)
set_target_properties(engine PROPERTIES OUTPUT_NAME engine VERSION 1 SOVERSION 1)

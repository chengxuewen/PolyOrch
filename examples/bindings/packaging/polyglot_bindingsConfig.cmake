# Relocatable CMake package config for the bindings example core runtime and binding umbrella target.
get_filename_component(_POLYGLOT_PREFIX "${CMAKE_CURRENT_LIST_DIR}/../../.." ABSOLUTE)

if(NOT TARGET polyglot_core::polyglot_core)
    add_library(polyglot_core::polyglot_core SHARED IMPORTED)
    set_target_properties(polyglot_core::polyglot_core PROPERTIES
        IMPORTED_LOCATION "${_POLYGLOT_PREFIX}/lib/libpolyglot_core.so"
        INTERFACE_INCLUDE_DIRECTORIES "${_POLYGLOT_PREFIX}/include"
    )
endif()

if(NOT TARGET polyglot_bindings::polyglot_bindings)
    add_library(polyglot_bindings::polyglot_bindings INTERFACE IMPORTED)
    set_target_properties(polyglot_bindings::polyglot_bindings PROPERTIES
        INTERFACE_INCLUDE_DIRECTORIES "${_POLYGLOT_PREFIX}/include"
        INTERFACE_LINK_LIBRARIES polyglot_core::polyglot_core
    )
endif()

unset(_POLYGLOT_PREFIX)

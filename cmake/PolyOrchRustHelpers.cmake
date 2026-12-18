# PolyOrch Rust helpers -- cargo/rustc toolchain selection and build wrappers.
#
# This module drives an existing cargo installation; it never installs Rust.
# Two routes locate the toolchain (polyorch_rust_setup):
#   system : cargo/rustc on PATH (find_program)
#   pixi   : cargo/rustc inside a pixi environment, resolved through
#            polyorch_pixi_env_paths() from PolyOrchPixiHelpers.cmake (the
#            caller must include that module and set up pixi first)
#
# Artifacts are named by the target triple's object family (msvc / gnu /
# macho / elf), never by the host: the same table serves host builds and
# (later) cross builds. Libraries enter the build tree as IMPORTED targets
# backed by the <TARGET>-build mediator custom target; an auto-build
# edge (add_dependencies on the IMPORTED target, propagated to its linkers)
# makes every consumer order the mediator before linking.
# The R3 LIB kind is the exception to that shape: an rlib is not linkable by
# any system linker, so its handle is an INTERFACE IMPORTED target carrying
# the artifact path in POLYORCH_RUST_LIB (ordering + path, never a link input).
# The legacy <TARGET>-cargo name survives as a compatibility shim target.
# Build inputs (profile, features, flags, env) live in POLYORCH_RUST_*
# properties of the mediator and expand in the rule at generate time; the
# polyorch_rust_set_features / set_env_vars / add_cargo_flags / add_rustflags
# setters mutate them after polyorch_rust_build() took effect, keyed by the
# declared TARGET name (set_ functions replace, add_ functions append).
# polyorch_rust_import() batch-imports a whole cargo workspace from
# `cargo metadata` (one build wrapper per importable target, plus the
# IMPORTED_TARGETS registry). Naming: lib handles carry underscores, bin
# handles the suffix "-exe", a staticlib+cdylib target the pair
# "-static"/"-shared" -- rules + gen: citations in the import section below.
# polyorch_rust_install() stages built artifacts (per-kind destination
# overrides, permission/component/configuration gating, PUBLIC_HEADER
# sidecars) and, with EXPORT, emits a <name>-rust.cmake replay stub plus
# a <name>Config.cmake find_package wrapper for second-stage consumers;
# SR5 grew the install face to install(TARGETS) parity for the foreign
# cargo files: SOVERSION/VERSION link chains, NAMESPACE + handle=alias +
# COMPONENTS export partitioning, ConfigVersion emission (SUITE_VERSION/
# COMPATIBILITY), recursive HEADERS_DIRECTORY, GLOB_HEADERS expansion,
# STALE_GLOB destination sweeps and the STRIP install-time legs (the
# --strip flag provably does not reach install(FILES) rows -- measured);
# [PREBUILD <t>] keyword on polyorch_rust_build names an explicit
# user-owned target to run before cargo.
#
# All cargo invocations share one isolated target directory,
# ${CMAKE_BINARY_DIR}/.cargo-target: polyorch_rust_clean()'s whole-face form
# is a plain directory removal that never needs a working cargo, while its
# PACKAGE form is a per-crate `cargo clean -p` (needs the detected cargo,
# rides the same wrapper as the build/test buttons) -- see the function block
# for the split.
#
# Result variables of polyorch_rust_setup are the POLYORCH_RUST_* set
# (documented exception to the brand-casing rule, see decisions.md D11);
# cache knobs are PolyOrch_RUST_* (incl. the executable-injection pair
# PolyOrch_RUST_CARGO_EXECUTABLE / PolyOrch_RUSTC_EXECUTABLE and the
# PolyOrch_RUST_CARGO_TARGET triple selector, see polyorch_rust_setup);
# the WP6 import-time build-face defaults PolyOrch_RUST_ALL_FEATURES /
# PolyOrch_RUST_NO_DEFAULT_FEATURES / PolyOrch_RUST_CARGO_FLAGS /
# PolyOrch_RUST_VERBOSE / PolyOrch_RUST_NO_USES_TERMINAL /
# PolyOrch_RUST_DEFAULT_KINDS apply when the per-target knob is absent
# (corr:690-700 + CORROSION_VERBOSE_OUTPUT corr:21 shape; the inverse
# terminal polarity kept exactly); public functions are polyorch_rust_*.
# Package versions surface via polyorch_rust_package_version as
# POLYORCH_RUST_PKG_<name>_VERSION (closes the deferred-register line).
#
# Cross-target routing (WP5): a consumed PolyOrch_RUST_CARGO_TARGET routes
# every build/test rule through --target=<tup> with the .cargo-target/<tup>/
# artifact namespace, an UNSTAMPED mediator (the hostbuild property flips the
# artifact layer at generate/defer time -- a stamped OUTPUT cannot), cc-rs
# env forwarding (corr:779-833), and the WP5b linker control plane
# (CARGO_TARGET_<TUP>_LINKER/_RUNNER via _polyorch_rust_linker_entries + the
# explicit PolyOrch_RUST_LINKER_<UP> cache knob), polyorch_rust_set_hostbuild
# and polyorch_rust_link_libraries. The HOST layer (empty triple) stays the
# byte-locked pre-WP5 shape.
# Out of scope by design (add a `ponytail:` note at the seam when needed):
# rust-version enforcement, cargo
# bench/fmt/clippy wrappers, and install-time relocations. Multi-config
# generators are supported (WP4): the profile keys on $<CONFIG>, the
# IMPORTED locations are per-CFG, and output-directory properties stage
# copies -- see _polyorch_rust_finalize below.
#
# Include-time contract: zero side effects -- definitions and comments only.
# Requires CMake >= 3.25 (PARSE_ARGV, NO_CACHE find_program, cmake_path).

include_guard(GLOBAL)
include("${CMAKE_CURRENT_LIST_DIR}/PolyOrchOptionHelpers.cmake")  # polyorch_option (T-H7 declaration sugar; guarded, idempotent)
include("${CMAKE_CURRENT_LIST_DIR}/PolyOrchExampleRunHelpers.cmake")  # _polyorch_gui_probe_script (T-H9; guarded, idempotent)

#
# Module organization (2026-09-22 ruling): toolchain discovery, triple
# families, artifact naming, native-libs probing and the cargo command
# wrapper live in PolyOrchFindRust.cmake (included below); this file holds
# the build-graph API (build/import/setters/test/run/clean/install).
# Absolute include (2026-10-10 embed ruling): a bare-name include resolves by the
# HOST's module-path order, so two checkouts in one tree could franken-load a foreign
# copy of this module's own dependency. Measured vector; the idiom below matches the
# three other cross-module includes (RustHelpers vscode / Node / Python faces).
list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_LIST_DIR}")
include("${CMAKE_CURRENT_LIST_DIR}/PolyOrchFindRust.cmake")

# ------------------------------------------------------------------- build ---

# Internal: argv builder for `cargo build` (pure, no side effects).
# _polyorch_rust_cargo_args(PACKAGE <p> [KIND <bin|static|shared|example|lib>] [CRATE <c>]
#                           [PROFILE <debug|release|custom>] [FEATURES a;b]
#                           [LOCKED] [FROZEN] [MANIFEST <path>] ARGO_OUT <var>)
# ARGO_OUT (keyword spelling frozen with the contract) receives:
#   build --package P [--manifest-path M] [--release|--profile X]
#         [--features a,b] [--bin C|--example C] [--locked|--frozen]
# --target-dir is NOT included: it names a build-tree path, so the caller
# appends it; this function stays pure.
function(_polyorch_rust_cargo_args)
    set(_opts LOCKED FROZEN)
    set(_one PACKAGE KIND CRATE PROFILE MANIFEST ARGO_OUT)
    set(_multi FEATURES)
    cmake_parse_arguments(PARSE_ARGV 0 C "${_opts}" "${_one}" "${_multi}")
    if(C_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "_polyorch_rust_cargo_args unknown args: ${C_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(C_PACKAGE C_ARGO_OUT)
    if(C_LOCKED AND C_FROZEN)
        message(FATAL_ERROR
            "_polyorch_rust_cargo_args: LOCKED and FROZEN are mutually exclusive")
    endif()
    if(C_KIND AND NOT C_KIND MATCHES "^(bin|static|shared|example|lib)$")
        message(FATAL_ERROR
            "polyorch_rust: KIND must be bin|static|shared|example|lib, got '${C_KIND}'")
    endif()
    if(C_KIND MATCHES "^(bin|example)$" AND NOT C_CRATE)
        message(FATAL_ERROR
            "_polyorch_rust_cargo_args: KIND bin/example needs CRATE for --bin/--example")
    endif()

    set(_argv build --package "${C_PACKAGE}")
    if(C_MANIFEST)
        list(APPEND _argv --manifest-path "${C_MANIFEST}")
    endif()
    if(C_PROFILE STREQUAL "release")
        list(APPEND _argv --release)
    elseif(C_PROFILE AND NOT C_PROFILE STREQUAL "debug")
        list(APPEND _argv --profile "${C_PROFILE}")
    endif()
    if(C_FEATURES)
        list(JOIN C_FEATURES "," _joined)
        list(APPEND _argv --features "${_joined}")
    endif()
    if(C_KIND STREQUAL "bin")
        list(APPEND _argv --bin "${C_CRATE}")
    elseif(C_KIND STREQUAL "example")
        list(APPEND _argv --example "${C_CRATE}")
    elseif(C_KIND STREQUAL "lib")
        # R3: --lib restricts the build to the package's LIB target even when
        # the crate also carries bins -- the whole point of the kind (proved
        # in t-rust-lib: the fixture's bin stays unbuilt). cargo spells the flag
        # --lib, a bare selector (the lib target is picked by the package).
        list(APPEND _argv --lib)
    endif()
    if(C_LOCKED)
        list(APPEND _argv --locked)
    elseif(C_FROZEN)
        list(APPEND _argv --frozen)
    endif()
    set(${C_ARGO_OUT} "${_argv}" PARENT_SCOPE)
endfunction()

# Internal: guard shared by every build-graph wrapper. Deliberately reads the
# variables (not COMMAND-era state) so a scratch run can inject them with -D.
function(_polyorch_rust_require_setup CALLER)
    if(NOT POLYORCH_RUST_FOUND OR NOT POLYORCH_RUST_CARGO OR
       NOT POLYORCH_RUST_HOST_TARGET)
        message(FATAL_ERROR
            "${CALLER}: call polyorch_rust_setup first (POLYORCH_RUST_FOUND "
            "is not TRUE; nothing is located yet)")
    endif()
endfunction()

# Internal: the USES_TERMINAL choice for cargo-carrying rules (WP6). Inverse
# polarity of the reference kept exactly (corr:696-700, applied at corr:915/
# 948): the default ASKS FOR the console; PolyOrch_RUST_NO_USES_TERMINAL
# removes it. Makefiles carry no textual trace of the option (measured on
# 4.4.3 -- it is a no-op there); a Ninja custom-command edge gains
# "pool = console". t-rust-knobs asserts both generated-text halves.
function(_polyorch_rust_uterm OUT)
    if(PolyOrch_RUST_NO_USES_TERMINAL)
        set(${OUT} "" PARENT_SCOPE)
    else()
        set(${OUT} USES_TERMINAL PARENT_SCOPE)
    endif()
endfunction()

# Internal: the one command line every wrapper shells out to. EVERY cargo
# invocation is prefixed by `cmake -E env` with the host-leak strip below --
# including the plain system route, so the former bare-cargo fast path is
# gone (the strip is the point; a raw invocation inherits the caller's
# compiler environment). With the pixi route PATH=<bin_dir>;<host PATH>
# rides the same prefix so the toolchain resolves its siblings; semicolons
# are escaped because a custom command re-splits list elements on them at
# generate time. ENV entries (KEY=VAL elements; generator-expression strings
# welcome) ride the prefix too.
#
# PIT-14 host-leak isolation. A conda/pixi-activated or gcc-wrapping shell
# leaks compiler-shaping variables into CMAKE's environment, and an
# unwrapped cargo inherits them: RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS reach
# rustc for every crate (the measured -mcet host leak of PIT-14), and
# CFLAGS / CXXFLAGS / CC / CXX reach the cc-rs build scripts of any C
# dependency (ring, openssl-sys style), silently compiling C code with the
# host activation's flags or picking the host's chosen compilers. AR,
# RANLIB and PKG_CONFIG_* are deliberately NOT stripped: no measured leak,
# and an over-wide strip silently drops deliberate host choices -- widen
# only on evidence.
# Every variable in the strip can still be set explicitly: an assignment
# placed AFTER --unset wins (cmake 4.4.3 measured; unsetting an absent
# variable is a no-op), so PATH, the ENV entries and the RUSTFLAGS= entry
# below all trail the strip block.
# _polyorch_rust_apply_target_prefix(OUT NAME)
# WP13: the host-side fusion prefix (PolyOrch_RUST_TARGET_PREFIX, directory
# variable) applied to one handle name. build/import/run all route through
# this so every surface that derives a target name agrees on the prefixed
# form. Empty prefix = NAME unchanged.
function(_polyorch_rust_apply_target_prefix out name)
    # D28 prefix chain: the caller-project knob
    # (<PROJECT>_POLYORCH_TARGET_PREFIX, resolved in the caller's scope
    # where PROJECT_NAME is the consumer's name) wins over the classic
    # directory knob; the fusion loop resolves its own value at the
    # loop entry and never relies on this chain. Empty string (either
    # knob) means "no prefix" -- same contract as before.
    set(_p "")
    if(DEFINED ${PROJECT_NAME}_POLYORCH_TARGET_PREFIX
            AND NOT "${${PROJECT_NAME}_POLYORCH_TARGET_PREFIX}" STREQUAL "")
        set(_p "${${PROJECT_NAME}_POLYORCH_TARGET_PREFIX}")
    elseif(PolyOrch_RUST_TARGET_PREFIX)
        set(_p "${PolyOrch_RUST_TARGET_PREFIX}")
    endif()
    if(_p)
        set(${out} "${_p}-${name}" PARENT_SCOPE)
    else()
        set(${out} "${name}" PARENT_SCOPE)
    endif()
endfunction()

function(polyorch_rust_build)
    set(_opts BINARY STATIC SHARED EXAMPLE LIB LOCKED FROZEN NO_SOURCES)
    set(_one TARGET PACKAGE CRATE PROFILE MANIFEST BASE_DIR FOLDER PREBUILD)
    set(_multi FEATURES DEPENDS)
    cmake_parse_arguments(PARSE_ARGV 0 B "${_opts}" "${_one}" "${_multi}")
    if(B_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_build: unknown args: ${B_UNPARSED_ARGUMENTS}")
    endif()
    # WP13: the fusion prefix renames the whole family (handle, mediator,
    # verbs, aggregate membership all derive from B_TARGET).
    _polyorch_rust_apply_target_prefix(B_TARGET "${B_TARGET}")
    # MANIFEST is required whenever the IDE source mount will run; a
    # NO_SOURCES call opts out of the mount and may omit it (script-mode
    # identity assertions never touch sources).
    if(B_NO_SOURCES)
        _polyorch_rust_must(B_TARGET B_PACKAGE B_CRATE)
    else()
        _polyorch_rust_must(B_TARGET B_PACKAGE B_CRATE B_MANIFEST)
    endif()
    set(_kind "")
    foreach(_k BINARY STATIC SHARED EXAMPLE LIB)
        if(B_${_k})
            if(_kind)
                message(FATAL_ERROR
                    "polyorch_rust_build: BINARY, STATIC, SHARED, EXAMPLE and LIB are mutually exclusive")
            endif()
            set(_kind "")
            if(_k STREQUAL "BINARY")
                set(_kind bin)
            else()
                string(TOLOWER "${_k}" _kind)
            endif()
        endif()
    endforeach()
    if(NOT _kind)
        # --- WP6 default kinds ------------------------------------------
        # No kind keyword: consult PolyOrch_RUST_DEFAULT_KINDS (default
        # STATIC;SHARED) and dispatch through this SAME single-kind
        # machinery -- one full build per kind, handles <TARGET>-static /
        # -shared / -exe (the import dual-kind pairing convention, so
        # mediators, shims, folders and the PIT-13 guard behave per
        # dispatched handle and the collision guard keeps its meaning).
        # A kind-less build therefore yields SUFFIXED handles only: the
        # bare TARGET name is never a target. Reference deviation
        # (ledgered): corrosion has no build-time default-kind surface --
        # its BUILD_SHARED_LIBS gate (corr:539-548) picks which member of
        # an already-built pair the umbrella target links. An EXPLICITLY
        # EMPTY list opts out: the historical FATAL stays the verdict.
        if(DEFINED PolyOrch_RUST_DEFAULT_KINDS AND
           PolyOrch_RUST_DEFAULT_KINDS STREQUAL "")
            message(FATAL_ERROR
                "polyorch_rust_build: pick exactly one of BINARY, STATIC, SHARED, EXAMPLE, LIB")
        endif()
        set(_dk "${PolyOrch_RUST_DEFAULT_KINDS}")
        if(NOT _dk)
            set(_dk STATIC SHARED)
        endif()
        set(_dkw "")
        foreach(_d ${_dk})
            string(TOLOWER "${_d}" _dl)
            if(NOT _dl MATCHES "^(bin|static|shared)$")
                message(FATAL_ERROR
                    "polyorch_rust_build: PolyOrch_RUST_DEFAULT_KINDS entry "
                    "'${_d}' is not one of bin|static|shared")
            endif()
            list(APPEND _dkw "${_dl}")
        endforeach()
        set(_fwd "")
        foreach(_v PROFILE MANIFEST BASE_DIR FOLDER PREBUILD)
            if(B_${_v})
                list(APPEND _fwd ${_v} "${B_${_v}}")
            endif()
        endforeach()
        if(B_FEATURES)
            list(APPEND _fwd FEATURES "${B_FEATURES}")
        endif()
        if(B_DEPENDS)
            list(APPEND _fwd DEPENDS "${B_DEPENDS}")
        endif()
        if(B_LOCKED)
            list(APPEND _fwd LOCKED)
        endif()
        if(B_FROZEN)
            list(APPEND _fwd FROZEN)
        endif()
        if(B_NO_SOURCES)
            list(APPEND _fwd NO_SOURCES)
        endif()
        foreach(_dl ${_dkw})
            if(_dl STREQUAL "bin")
                polyorch_rust_build(TARGET "${B_TARGET}-exe"
                    PACKAGE "${B_PACKAGE}" CRATE "${B_CRATE}" BINARY ${_fwd})
            elseif(_dl STREQUAL "static")
                polyorch_rust_build(TARGET "${B_TARGET}-static"
                    PACKAGE "${B_PACKAGE}" CRATE "${B_CRATE}" STATIC ${_fwd})
            else()
                polyorch_rust_build(TARGET "${B_TARGET}-shared"
                    PACKAGE "${B_PACKAGE}" CRATE "${B_CRATE}" SHARED ${_fwd})
            endif()
        endforeach()
        return()
    endif()
    _polyorch_rust_require_setup(polyorch_rust_build)

    # WP6 global-default contradiction gate: the seeded ALL_FEATURES default
    # and this call's FEATURES would generate the exact argv pair the
    # setter rejects. Per-target override route: polyorch_rust_set_features
    # replaces all three feature properties (write-through).
    if(B_FEATURES AND PolyOrch_RUST_ALL_FEATURES)
        message(FATAL_ERROR
            "polyorch_rust_build: FEATURES and PolyOrch_RUST_ALL_FEATURES are mutually exclusive")
    endif()

    # --- WP5 cross routing ----------------------------------------------------
    # The consumed cross triple (empty = the host layer, byte-locked by
    # t-rust-artifact-paths). When set:
    #  * the rule carries --target=<tup>, suppressed per-invocation by the
    #    mediator's POLYORCH_RUST_HOST_BUILD property (a genex like every
    #    other deferred input, so the setter works after declaration);
    #  * artifacts live one level deeper (.cargo-target/<tup>/<profile>/) --
    #    cargo's own --target nesting -- and the file-name family follows
    #    the cross triple;
    #  * the mediator is an UNSTAMPED custom target (the reference's shape:
    #    its _cargo-build target carries no OUTPUT precisely because the
    #    artifact path depends on the late hostbuild property -- corr:915-920
    #    comment). Re-invocation is cargo-fingerprint-bounded. Deviation
    #    versus the stamped host rule, ledgered.
    set(_xtup "")
    if(POLYORCH_RUST_CARGO_TARGET)
        set(_xtup "${POLYORCH_RUST_CARGO_TARGET}")
    endif()
    set(_name_triple "${POLYORCH_RUST_HOST_TARGET}")
    set(_xseg "")
    if(_xtup)
        set(_name_triple "${_xtup}")
        set(_xseg "${_xtup}/")
    endif()

    # --- profile resolution (corr:762/772 semantics) -------------------------
    # No explicit PROFILE: cargo's debug profile follows Debug, release
    # follows any other value. SINGLE-CONFIG resolves LITERALLY at configure
    # -- flag, artifact directory and rule stamp are all equal strings.
    # The literal pairing is LOCKED behaviour (t-rust-artifact-paths pins the
    # naming-table dir, t-rust-import-ws pins $<TARGET_FILE> against it, and
    # the corr:905-909 stamp/desync argument keeps literal stamping the
    # honest choice for Makefiles/Ninja).
    # MULTI-CONFIG (WP4, port of corr:762 + corr:772): CMAKE_BUILD_TYPE is
    # empty there, so the profile is keyed on $<CONFIG> per build instead --
    # the rule carries the conditional --release flag and the artifact
    # directory carries $<IF:$<CONFIG:Debug>,debug,release>. The cargo
    # target dir stays the SHARED .cargo-target base (deviation from
    # corr:675-686's per-$<CONFIG> target dir, ledgered): cargo's own
    # profile directories already segregate the configs one level deeper,
    # which keeps the single-config layout byte-stable and makes
    # RelWithDebInfo share cargo's release profile exactly like the
    # reference's flag does.
    # R-3 version floors: the resolved debug/release behaviour above is
    # verified on this host's toolchain only -- cmake 4.4.3 and cargo
    # 1.98.1 (pixi env, measured 2026-09-21, the exact binaries the e2e
    # suite drives). Any lower cargo ceiling for --profile/--features
    # equals-form handling is TBD (not probed here; do not cite a number).
    set(_mc FALSE)
    if(CMAKE_CONFIGURATION_TYPES AND NOT B_PROFILE)
        set(_mc TRUE)
    endif()
    if(B_PROFILE)
        set(_prof "${B_PROFILE}")
    elseif(_mc)
        set(_prof "per-config")
    else()
        string(TOLOWER "${CMAKE_BUILD_TYPE}" _bt)
        if(_bt STREQUAL "" OR _bt STREQUAL "debug")
            set(_prof debug)
        else()
            set(_prof release)
        endif()
    endif()
    # WP9: DIRECTORY form of the profile (dev -> debug, the same mapping the
    # naming table applies; the `per-config` sentinel and custom names pass
    # through). The argv flag and the POLYORCH_RUST_PROFILE property keep the
    # profile NAME -- only the artifact directory is normalized.
    set(_pdir "${_prof}")
    if(_pdir STREQUAL "dev")
        set(_pdir debug)
    endif()
    _polyorch_rust_target_dir(_td "${B_BASE_DIR}")
    _polyorch_rust_artifact_names(TRIPLE "${_name_triple}"
        KIND "${_kind}" CRATE "${B_CRATE}" PROFILE "${_prof}" BASE_DIR "${_td}"
        TARGET "${_xtup}"
        FILE_OUT _file IMPLIB_OUT _implib)
    if(_mc)
        set(_dir "${_td}/${_xseg}$<IF:$<OR:$<CONFIG:Debug>,$<CONFIG:>>,debug,release>")
        if(_kind STREQUAL "example")
            string(APPEND _dir "/examples")
        endif()
    else()
        set(_dir "${_td}/${_xseg}${_pdir}")   # == artifact_names DIR_OUT contract
        if(_kind STREQUAL "example")
            string(APPEND _dir "/examples")
        endif()
    endif()
    set(_artifact "${_dir}/${_file}")
    get_filename_component(_base "${_artifact}" NAME_WE)
    if(_base STREQUAL B_TARGET)
        message(FATAL_ERROR
            "polyorch_rust_build: TARGET '${B_TARGET}' collides with the artifact base name '${_base}' -- an IMPORTED target named like its output file makes the Makefile generator silently swallow the producing rule (PIT-13). Give the CMake TARGET a different name.")
    endif()

    set(_flags "")
    if(B_LOCKED)
        list(APPEND _flags LOCKED)
    endif()
    if(B_FROZEN)
        list(APPEND _flags FROZEN)
    endif()

    # --- deferred build inputs (corr:702-735 pattern) ----------------------
    # The variable argv parts ride the mediator's POLYORCH_RUST_* properties
    # and expand at generate time, so a property change made AFTER this call
    # -- by the setter family below or a raw set_property -- still lands in
    # the rule. Everything is initialised from this call's keywords and is
    # empty unless given. FEATURES uses the equals form -- one argument,
    # immune to ';' re-splitting. CARGO_FLAGS and ENV_VARS are bare
    # list-property arguments: under COMMAND_EXPAND_LISTS each element
    # becomes its own argv entry and an EMPTY property emits NOTHING
    # (probed on cmake 4.4.3: no stray '' argument under VERBATIM; the
    # escaped `\;` pixi PATH prefix survives expansion unsplit). RUSTFLAGS
    # keeps the equals form as one KEY=VAL argument, so its property is a
    # plain STRING (a ';' list would split mid-value;
    # polyorch_rust_add_rustflags joins with spaces).
    set(_med "${B_TARGET}-build")
    # WP9 fidelity fix (corr:702-727): the reference wraps every deferred
    # build-input property read in GENEX_EVAL, so a generator expression a
    # user stores INSIDE the property value -- the app_features and
    # INDIRECT_VAR_TEST shapes of test/features / test/envvar -- expands at
    # generate time. A bare $<TARGET_PROPERTY> returns list values raw, and
    # a nested genex then survives LITERALLY into the cargo argv (measured).
    set(_feat_p "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_FEATURES>>")
    set(_allf_p "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_ALL_FEATURES>>")
    set(_nondf_p "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_NO_DEFAULT_FEATURES>>")
    set(_features_gx "$<$<BOOL:${_feat_p}>:--features=$<JOIN:${_feat_p},,>>")
    set(_allf_gx "$<$<BOOL:${_allf_p}>:--all-features>")
    set(_nondf_gx "$<$<BOOL:${_nondf_p}>:--no-default-features>")
    set(_flags_gx "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_CARGO_FLAGS>>")
    set(_env_gx "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_ENV_VARS>>")

    # Optional keywords are passed only when set: an empty quoted value
    # trips policy CMP0174's author warning on every configure.
    set(_mankw "")
    if(B_MANIFEST)
        set(_mankw MANIFEST "${B_MANIFEST}")
    endif()
    set(_argprof "${_prof}")
    if(_mc)
        # MC auto-profile: no literal profile flag -- the conditional
        # --release (corr:762 verbatim) rides the argv instead; "debug" makes
        # the pure builder emit its no-flag default.
        set(_argprof debug)
    endif()
    _polyorch_rust_cargo_args(PACKAGE "${B_PACKAGE}" KIND "${_kind}"
        CRATE "${B_CRATE}" PROFILE "${_argprof}" ${_mankw} ${_flags} ARGO_OUT _argv)
    if(_mc)
        list(APPEND _argv "$<$<NOT:$<OR:$<CONFIG:Debug>,$<CONFIG:>>>:--release>")
    endif()

    # WP6 verbose: the global CORROSION_VERBOSE_OUTPUT analogue
    # (corr:21,588-589,891): --verbose on the cargo BUILD command only --
    # the reference gates no metadata/probe call with it, mirrored exactly.
    if(PolyOrch_RUST_VERBOSE)
        list(APPEND _argv --verbose)
    endif()
    list(APPEND _argv "${_features_gx}" "${_allf_gx}" "${_nondf_gx}" "${_flags_gx}")
    list(APPEND _argv --target-dir "${_td}")
    set(_hb "$<NOT:$<BOOL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_HOST_BUILD>>>")
    if(_xtup)
        # hostbuild gate: with the property TRUE the flag elides (an empty
        # argument vanishes under VERBATIM -- the proven pattern above).
        list(APPEND _argv "$<${_hb}:--target=${_xtup}>")
    endif()

    # --- WP5 cc-rs forwarding + WP5b linker plane (corr:779-833, 852-857) ----
    # Literal ENV material assembled per rule; the command wrapper guarantees
    # the --unset strip runs FIRST and these entries trail it (contract at
    # _polyorch_rust_command; t-rust-crossplan pins the order in generated
    # text). The forwarding trio is keyed to the EFFECTIVE triple, so a
    # hostbuild flip simply leaves the cross names unused (no gating needed).
    set(_sys "")
    if(_xtup AND CMAKE_CROSSCOMPILING AND CMAKE_SYSROOT)
        set(_sys "${CMAKE_SYSROOT}")
    endif()
    set(_osxsys "")
    set(_depver "")
    if(APPLE)
        set(_osxsys "${CMAKE_OSX_SYSROOT}")
        set(_depver "${CMAKE_OSX_DEPLOYMENT_TARGET}")
    endif()
    _polyorch_rust_forward_env(TRIPLE "${_name_triple}" SYSROOT "${_sys}"
        OSX_SYSROOT "${_osxsys}" DEPLOYMENT_TARGET "${_depver}"
        OUT_ENV _fwd_x OUT_LINK_ARGS _la_x)
    if(_xtup)
        # corr:860-867 shape (the honest non-msvc linker ADDITION): a
        # triple-targeted C/C++ toolchain (clang --target=...) must have its
        # target forwarded to the linker rustc invokes. Variable-presence
        # gated, and skipped when the explicit linker knob owns the link
        # (corr's "explicit property unset when this function runs" caveat
        # inverts for us: the cache knob is a static read). msvc is
        # unreachable -- the builder emitted no list.
        _polyorch_rust_triple_env_form("${_xtup}" _xtup_up)
        if((CMAKE_C_COMPILER_TARGET OR CMAKE_CXX_COMPILER_TARGET)
                AND NOT PolyOrch_RUST_LINKER_${_xtup_up})
            set(_ct "${CMAKE_C_COMPILER_TARGET}")
            if(NOT _ct)
                set(_ct "${CMAKE_CXX_COMPILER_TARGET}")
            endif()
            list(APPEND _la_x "--target=${_ct}")
        endif()
    endif()
    # Each link argument becomes its OWN -Clink-arg= token (RUSTFLAGS is
    # whitespace-split by cargo; a joined multi-arg -Clink-args= would
    # fragment -- corr passes theirs through `cargo rustc --` instead, a
    # surface PolyOrch does not have).
    set(_fwd_largs "")
    foreach(_la ${_la_x})
        string(APPEND _fwd_largs " -Clink-arg=${_la}")
    endforeach()
    string(STRIP "${_fwd_largs}" _fwd_largs)
    set(_fwd "${_fwd_x}")
    if(_xtup)
        # The host-keyed trio rides too (corr:809-819 host-target env
        # precedent): a hostbuild flip builds the host triple through the
        # SAME rule, and cc-rs then reads the host-keyed names. Distinct
        # names are guaranteed -- setup normalized host-equal routes to "".
        # No sysroot on the host names: the cross sysroot belongs to the
        # cross key only (and a host --sysroot would be wrong by
        # construction on a non-cross compile).
        _polyorch_rust_forward_env(TRIPLE "${POLYORCH_RUST_HOST_TARGET}"
            SYSROOT "" OSX_SYSROOT "" DEPLOYMENT_TARGET ""
            OUT_ENV _fwd_h)
        set(_fwd "${_fwd_h};${_fwd_x}")
    endif()
    _polyorch_rust_linker_entries("${_med}" _lnk)

    # Composed RUSTFLAGS entry: the user's property FIRST (byte-identical to
    # the pre-WP5 shape when it alone is set -- locked by t-rust-setters),
    # then link_libraries' -L/-l terms, then the hostbuild-gated sysroot
    # link-args. ONE assignment: two KEY=VAL entries would let the last
    # silently win. The whole entry elides when every part is empty -- an
    # empty RUSTFLAGS= would override a config.toml rustflags (measured,
    # cmake -E env sets it for real).
    set(_ll_gx "$<JOIN:$<TARGET_GENEX_EVAL:${_med},$<TARGET_PROPERTY:${_med},POLYORCH_RUST_LINK_LIBRARIES>>, >")
    set(_ld_gx "$<TARGET_GENEX_EVAL:${_med},$<TARGET_PROPERTY:${_med},POLYORCH_RUST_LINK_DIRS>>")
    # GENEX_EVAL (string semantics), NOT TARGET_GENEX_EVAL: the property is a
    # configure-time SPACE-JOINED string (polyorch_rust_add_rustflags), and
    # TGE would re-list its quoted elements -- a key="value" flag then
    # mis-parses the genex boundary (measured: stray '>' + argv splits).
    set(_rf_up "$<GENEX_EVAL:$<TARGET_PROPERTY:${_med},POLYORCH_RUST_RUSTFLAGS>>")
    set(_rf_entry "$<$<OR:$<BOOL:${_rf_up}>,$<BOOL:${_ll_gx}>,$<AND:$<BOOL:${_fwd_largs}>,${_hb}>>:RUSTFLAGS=${_rf_up}")
    string(APPEND _rf_entry "$<$<BOOL:${_ll_gx}>: ${_ll_gx}>")
    if(_fwd_largs)
        string(APPEND _rf_entry "$<${_hb}: ${_fwd_largs}>")
    endif()
    string(APPEND _rf_entry ">")
    # LIBRARY_PATH so cc-rs in build scripts finds the link_libraries dirs
    # (corr:748-757 rationale: RUSTFLAGS' -L never reaches build-script
    # linking). ':' join -- a Windows ';' form is deferred until a windows
    # validation leg exists (ledgered).
    set(_lp_entry "$<$<BOOL:${_ld_gx}>:LIBRARY_PATH=$<JOIN:${_ld_gx},:>>")
    _polyorch_rust_command(_cmd SUBCOMMAND ${_argv}
        ENV "${_fwd}" "${_lnk}" "${_lp_entry}" "${_env_gx}" "${_rf_entry}")

    set(_implib_path "")
    if(_implib)
        # gnullvm: cargo emits the import library under deps/, not the
        # profile root (corr:334-337) -- the path follows the real source
        # location. Consumption is the IMPORTED_IMPLIB property below; the
        # old BYPRODUCTS entry is gone with the off-the-books ruling (the
        # host-layer comment above).
        set(_implib_path "${_dir}/${_implib}")
        if(_name_triple MATCHES "gnullvm$")
            set(_implib_path "${_dir}/deps/${_implib}")
        endif()
    endif()
    set(_depfiles "")
    if(B_MANIFEST)
        set(_depfiles DEPENDS "${B_MANIFEST}")
    endif()

    _polyorch_rust_uterm(_uterm)
    # Primary mediator: owns the rule and carries the POLYORCH_RUST_* build
    # inputs. Deliberately NOT ALL -- consumers reach it through the
    # auto-build edge below or the polyorch-rust-all aggregate.
    if(_xtup)
        # Cross layer: NO OUTPUT stamp (the path depends on the late
        # hostbuild property -- the reference reaches the same conclusion
        # and stamps nothing, corr:915-920). The manifest rides as a plain
        # prerequisite; re-invocation is cargo-fingerprint-bounded.
        add_custom_target("${_med}"
            COMMAND ${_cmd}
            WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
            ${_depfiles}
            COMMENT "cargo build ${B_PACKAGE} (${_kind}, target ${_xtup})"
            COMMAND_EXPAND_LISTS
            ${_uterm}
            VERBATIM)
    else()
        # Host layer: build-tree STAMP granularity -- cargo's own fingerprint
        # decides whether an invocation recompiles; source files never enter
        # DEPENDS (artifact PATH contract locked by t-rust-artifact-paths).
        # The rule's OUTPUT is a stamp INSIDE this build tree; the real cargo
        # artifact stays OFF cmake's books entirely -- neither OUTPUT nor
        # BYPRODUCTS. Why (measured 2026-11-05, IDE Clean against a SHARED
        # --target-dir): custom-command OUTPUTs are exactly what `cmake
        # --build --target clean` deletes, and the Makefile generator puts
        # BYPRODUCTS on that same kill list (measured by t-rust-clean-
        # preserves-artifacts' first draft), so either declaration let ONE
        # tree's clean wipe the .so every other tree (and every configure-
        # time SDK gate) relied on. With only a stamp on the books, clean
        # removes the stamp and the next build re-runs cargo (fingerprint
        # no-op) and re-stamps -- the artifact's lifecycle belongs to cargo
        # alone (polyorch_rust_clean / cargo itself own restores; an
        # artifact deleted OUTSIDE cmake while the stamp stands is NOT
        # auto-restored by a plain build -- OUTPUT-granularity used to catch
        # that). Implib rides the same rule: off the books (its old
        # BYPRODUCTS entry only fed the same kill list). Side benefit:
        # OUTPUT forbids generator expressions, so the old artifact-as-
        # OUTPUT shape was unbuildable for multi-config hosts (${_dir}
        # carries a $<CONFIG> mapping there); the stamp is plain.
        set(_stamp "${CMAKE_CURRENT_BINARY_DIR}/.polyorch-rust-stamps/${_med}.stamp")
        file(MAKE_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/.polyorch-rust-stamps")
        add_custom_command(OUTPUT "${_stamp}"
            COMMAND ${_cmd}
            COMMAND "${CMAKE_COMMAND}" -E touch "${_stamp}"
            WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
            ${_depfiles}
            COMMENT "cargo build ${B_PACKAGE} (${_kind})"
            COMMAND_EXPAND_LISTS
            ${_uterm}
            VERBATIM)
        add_custom_target("${_med}" DEPENDS "${_stamp}")
    endif()
    # IDE source mount: list the crate's files under the mediator so IDE
    # project trees show (and open) the rust sources on the target. The list
    # is COSMETIC ONLY -- cargo owns the real build inputs; a glob miss or
    # stray hit never affects correctness (that distinction is why the GLOB
    # caution in the CMake docs does not apply here). CONFIGURE_DEPENDS
    # re-globs on configure so newly added files appear. NO_SOURCES opts out.
    # IDE source mount: the crate's files (metadata src_path + sibling glob,
    # the AUTHORITATIVE list) join the mediator as HEADER_FILE_ONLY sources --
    # cosmetic for IDE trees, never compile inputs. NO_SOURCES opts out.
    if(NOT B_NO_SOURCES)
        _polyorch_rust_mount_sources("${_med}" "${B_MANIFEST}" "${B_CRATE}")
    endif()
    # DEPRECATED: attaches extra prerequisites to the mediator; the
    # auto-build edge below already orders it for every consumer.
    if(B_DEPENDS)
        add_dependencies("${_med}" ${B_DEPENDS})
    endif()
    # Prebuild seam (corr:930-937 convention, explicit form): the named
    # user-owned target is ordered before the mediator, hence before cargo
    # -- code generators hang off it. A plain add_dependencies edge; the
    # target is otherwise unconstrained (it need not produce files).
    # ponytail(convention): corrosion auto-spawns cargo-prebuild_<T> plus a
    # cargo-prebuild aggregate; keeping the hook named is cheaper to decode
    # at 3am than the magic-name convention. The convention may layer on
    # this edge later without an ABI change.
    if(B_PREBUILD)
        add_dependencies("${_med}" "${B_PREBUILD}")
    endif()

    # Property carrier (corr:2313 init convention): every build input the
    # rule reads is a mediator target property, initialised from this call
    # and written by the setter family below.
    # One property per call: set_property's value list is GREEDY (a second
    # name after the values joins the first property's list -- measured on
    # 4.4.3), so multi-pair PROPERTY clauses silently fold everything into
    # the first name.
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_KIND "${_kind}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_CRATE "${B_CRATE}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_PACKAGE "${B_PACKAGE}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_PROFILE "${_prof}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_BASE_DIR "${_td}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_FEATURES "${B_FEATURES}")
    # WP6 import-time global defaults: the PolyOrch_RUST_* cache knobs seed
    # the SAME property carriers the setters write -- defaults, not
    # overrides: a later polyorch_rust_set_features call replaces what
    # build() initialised (its documented write-through), a raw
    # set_property likewise, and add_cargo_flags APPENDS after the seeded
    # global flags. Unset knobs expand to "" = the pre-WP5 byte shape.
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_ALL_FEATURES "${PolyOrch_RUST_ALL_FEATURES}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_NO_DEFAULT_FEATURES "${PolyOrch_RUST_NO_DEFAULT_FEATURES}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_CARGO_FLAGS "${PolyOrch_RUST_CARGO_FLAGS}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_RUSTFLAGS "")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_ENV_VARS "")
    # WP5/WP5b routing carriers (all genex-consumed, all late-settable).
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_HOST_BUILD "")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_LINK_LIBRARIES "")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_LINK_LANGS "")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_LINK_DIRS "")

    if(_kind STREQUAL "bin" OR _kind STREQUAL "example")
        add_executable("${B_TARGET}" IMPORTED GLOBAL)
    elseif(_kind STREQUAL "lib")
        # R3 handle stance (ledgered at decisions.md D42): an rlib is NOT
        # linkable by any system linker -- the handle's job is ORDERING (the
        # auto-build edge below propagates to every linker of every consumer)
        # and PATH (the POLYORCH_RUST_LIB property, read for fingerprinting
        # or by cargo-side consumers). An UNKNOWN IMPORTED would invite a
        # real linker to choke on .rlib bytes; an INTERFACE library links to
        # nothing, so a mistaken link never corrupts a link line. The path
        # is NOT carried in IMPORTED_LOCATION (invalid on INTERFACE): it
        # rides the custom property, genex-intact under multi-config.
        add_library("${B_TARGET}" INTERFACE IMPORTED GLOBAL)
    else()
        add_library("${B_TARGET}" UNKNOWN IMPORTED GLOBAL)
    endif()
    # Eager locations: the in-place cargo paths. The deferred finalize
    # registered at the end of this function REWRITES them from the late
    # property read -- but polyorch_rust_install() reads these at
    # configure time, so eager values must exist. The LIB kind opts out of
    # the whole location cluster (IMPORTED_LOCATION(_<CFG>) / IMPLIB are not
    # INTERFACE properties) -- its artifact path rides POLYORCH_RUST_LIB on
    # the handle AND the mediator, so both name spaces can read it.
    if(_kind STREQUAL "lib")
        set_target_properties("${B_TARGET}" PROPERTIES POLYORCH_RUST_LIB "${_artifact}")
        set_target_properties("${_med}" PROPERTIES POLYORCH_RUST_LIB "${_artifact}")
    else()
        set_target_properties("${B_TARGET}" PROPERTIES IMPORTED_LOCATION "${_artifact}")
        if(_implib)
            set_target_properties("${B_TARGET}" PROPERTIES IMPORTED_IMPLIB "${_implib_path}")
        endif()
    endif()
    # Cachevar leg (port of corr:2313-2321 _corrosion_initialize_properties):
    # an IMPORTED target never consults CMAKE_*_OUTPUT_DIRECTORY on its own
    # (measured 4.4.3) and the finalize reads PROPERTIES, so mirror the
    # variables (and per-config ones) onto the handle at creation.
    # PDB_OUTPUT_DIRECTORY is not ported: the v0 rust face emits no pdb.
    # LIB skips the whole mirror: those are not INTERFACE-imported properties
    # and the finalize that would read them never runs for the kind.
    if(NOT _kind STREQUAL "lib")
        foreach(_ov RUNTIME ARCHIVE LIBRARY)
            if(DEFINED CMAKE_${_ov}_OUTPUT_DIRECTORY)
                set_property(TARGET "${B_TARGET}" PROPERTY
                    "${_ov}_OUTPUT_DIRECTORY" "${CMAKE_${_ov}_OUTPUT_DIRECTORY}")
            endif()
            foreach(_cfg ${CMAKE_CONFIGURATION_TYPES})
                string(TOUPPER "${_cfg}" _cfgu)
                if(DEFINED CMAKE_${_ov}_OUTPUT_DIRECTORY_${_cfgu})
                    set_property(TARGET "${B_TARGET}" PROPERTY
                        "${_ov}_OUTPUT_DIRECTORY_${_cfgu}"
                        "${CMAKE_${_ov}_OUTPUT_DIRECTORY_${_cfgu}}")
                endif()
            endforeach()
        endforeach()
    endif()
    # Registry marker on the consumer-facing handle (mirrors what
    # polyorch_rust_import already set there), so polyorch_rust_install
    # validates handles from both registration paths the same way.
    set_property(TARGET "${B_TARGET}" PROPERTY POLYORCH_RUST_PACKAGE "${B_PACKAGE}")
    # The actual cargo --target-dir of this handle's rule (custom BASE_DIR
    # included). Read back by the debug-config registrar to derive the
    # artifact's profile/segment relative to it.
    set_property(TARGET "${B_TARGET}" PROPERTY POLYORCH_RUST_TARGET_DIR "${_td}")
    # WP7: the manifest path rides the handle too (the reference's
    # INTERFACE_COR_PACKAGE_MANIFEST_PATH role, corr:1808/2116) -- read by
    # polyorch_rust_cxxbridge / polyorch_rust_cbindgen for their auto-mode
    # version derivation, package resolution and WORKING_DIRECTORY.
    if(B_MANIFEST)
        set_property(TARGET "${B_TARGET}" PROPERTY
            POLYORCH_RUST_MANIFEST "${B_MANIFEST}")
    endif()
    # System libraries a Rust staticlib needs at final link, from the setup-time
    # native-static-libs probe (_polyorch_rust_probe_native_libs). STATIC only:
    # a shared cdylib has already resolved these against its own link, and a
    # binary links them directly -- neither needs an interface. When the probe
    # produced nothing (opt-out, no cc, no_std) the properties stay UNSET and a
    # C consumer must supply its own system libs; pure-Rust consumers are
    # unaffected because they never re-enter the system linker.
    if(_kind STREQUAL "static")
        if(POLYORCH_RUST_NATIVE_LIBS)
            set_target_properties("${B_TARGET}" PROPERTIES
                INTERFACE_LINK_LIBRARIES "${POLYORCH_RUST_NATIVE_LIBS}")
        endif()
        if(POLYORCH_RUST_NATIVE_LIB_DIRS)
            set_target_properties("${B_TARGET}" PROPERTIES
                INTERFACE_LINK_DIRECTORIES "${POLYORCH_RUST_NATIVE_LIB_DIRS}")
        endif()
    endif()
    # Auto-build edge: a dependency added to an IMPORTED target propagates
    # to every target that links it (Makefile2 gains the mediator as a
    # prerequisite of the consumer; measured on cmake 4.4.3), replacing
    # per-consumer manual wiring of the mediator.
    add_dependencies("${B_TARGET}" "${_med}")
    # Opt-in aggregate, STRICTLY (T-H10): the aggregate exists only when the
    # host NAMES it (PolyOrch_RUST_AGGREGATE_NAME -- the examples fusion loop
    # sets it per subtree; standalone hosts that want a tree-wide "build all
    # rust artifacts" button set it themselves). The old default name made a
    # polyorch-named button appear in EVERY rust host's IDE tree -- hosts
    # with their own lane aggregates (the common shape) got a redundant
    # fourth one, and worse: see the FOLDER rule below.
    set(_agg "${PolyOrch_RUST_AGGREGATE_NAME}")
    set(_agg_new OFF)
    if(_agg)
        if(NOT TARGET "${_agg}")
            add_custom_target("${_agg}")
            set(_agg_new ON)
        endif()
        add_dependencies("${_agg}" "${_med}")
    endif()
    # IDE folder: explicit FOLDER wins; default = the calling directory
    # relative to the source root ("where you call it is where it lives").
    set(_fold "${B_FOLDER}")
    if(NOT _fold)
        # PolyOrch_RUST_FOLDER_ROOT (directory variable, WP13): a host that
        # fuses several subtrees pins the whole family under one IDE root
        # ("examples/rust/<dir>" in the umbrella), instead of each subtree's
        # CMAKE_SOURCE_DIR-relative path (empty when the subtree IS the
        # source root -- the standalone-examples configure).
        set(_fold "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()
    if(NOT _fold)
        cmake_path(RELATIVE_PATH CMAKE_CURRENT_LIST_DIR
            BASE_DIRECTORY "${CMAKE_SOURCE_DIR}" OUTPUT_VARIABLE _fold)
    endif()
    # all four rust-side targets join the same IDE folder: the imported
    # target consumers link, the mediator that owns the rule, and the
    # aggregate that builds it on demand (WP13: the aggregate used to be
    # created before this block but never joined the FOLDER -- it floated
    # at the tree root, glaring once subtrees were fused).
    # T-H10: the aggregate joins ONLY the creating call's folder (measured
    # defect: every registration rewrote its FOLDER, so the tree-wide button
    # drifted into whichever lane registered last -- the user caught it in
    # the host's examples/rs). Members are pinned per call; the aggregate is
    # pinned once.
    set(_fold_targets "${B_TARGET}" "${_med}")
    if(_agg AND _agg_new)
        list(APPEND _fold_targets "${_agg}")
    endif()
    set_target_properties(${_fold_targets}
        PROPERTIES FOLDER "${_fold}")
    # WP4 deferred finalize: late-read the output-directory properties and
    # re-shape the IMPORTED locations (per-CFG on multi-config), staging a
    # POST_BUILD copy into any expressed output dir. Reference shape
    # corr:251-262; see _polyorch_rust_finalize. The LIB kind never registers:
    # an rlib ships nowhere (no staging, no per-CFG locations) and the
    # INTERFACE handle carries no location property to rewrite -- the
    # POLYORCH_RUST_LIB path literal (genex under MC) is the full surface.
    if(NOT _kind STREQUAL "lib")
        _polyorch_rust_finalize("${B_TARGET}" "${POLYORCH_RUST_HOST_TARGET}"
            "${_xtup}" "${_kind}" "${B_CRATE}" "${_td}" "${_pdir}" "${_mc}")
    endif()
endfunction()

# ---------------------------------------------------------------------------
# WP4 output-directory machinery.
# Adapted from corrosion (MIT, commit c4786e7): cmake/Corrosion.cmake:130-376
# (+ corr:675-686,762-773,905-909 for the rule shape) -- per-config output-
# directory resolution, deferred IMPORTED_LOCATION(_<CFG>) / IMPORTED_IMPLIB
# (_<CFG>) setting and POST_BUILD copy staging. No wholesale copy; the
# mirrored mechanisms and their deviations are ledgered in
# docs/reference/corrosion-port-ledger.md.
# ---------------------------------------------------------------------------
# Internal: registration wrapper for the deferred finalize. The EVAL CODE
# + [[...]] wrapper is the reference's late-expansion shape (corr:251-262,
# 365-376): the ${} references expand NOW, the text re-parses at the end
# of the configure stage, and each [[...]] argument survives the deferral
# as a single semicolon-safe value.
function(_polyorch_rust_finalize target triple xtup kind crate td prof mc)
    cmake_language(EVAL CODE "
        cmake_language(DEFER CALL
            _polyorch_rust_finalize_deferred
            [[${target}]] [[${triple}]] [[${xtup}]] [[${kind}]] [[${crate}]]
            [[${td}]] [[${prof}]] [[${mc}]])")
endfunction()

# Internal: resolve one output-directory property into the staging
# directory for one config -- behaviour-identical to the per-config block
# of corr:176-200: PROP_<CFG> wins when set; else the base PROP, to which
# the config name is APPENDED under a multi-config generator when the
# value is genex-free (CMake's own MC default-path rule, corr:184-191);
# a $<CONFIG>-carrying value is used as-is. Single-config reads the base
# property only (corr:211-223). $<CONFIG> substitution and foreign-genex
# rejection run through _polyorch_rust_sanitized_out_dir (corr:139-147);
# a violation is a FATAL here (corr:196-199). OUT receives "" when the
# user expressed no directory -- PolyOrch then keeps the in-place cargo
# location (deviation from the reference's CMAKE_CURRENT_BINARY_DIR
# default: the locked single-config contract pins $<TARGET_FILE> at the
# cargo path, and MC in-place paths are per-config-correct anyway).
function(_polyorch_rust_role_outdir target prop cfg mc out)
    set(_d "")
    get_target_property(_b "${target}" "${prop}")
    if(_b AND NOT _b STREQUAL "NOTFOUND")
        set(_d "${_b}")
    endif()
    if(mc)
        string(TOUPPER "${cfg}" _cu)
        get_target_property(_pc "${target}" "${prop}_${_cu}")
        if(_pc)
            set(_d "${_pc}")               # already config-specific
        elseif(_d)
            string(GENEX_STRIP "${_d}" _bn)
            if(_d STREQUAL _bn)
                set(_d "${_d}/${cfg}")     # CMake's MC append (corr:187-188)
            endif()
        endif()
    endif()
    if(_d STREQUAL "")
        set(${out} "" PARENT_SCOPE)
        return()
    endif()
    _polyorch_rust_sanitized_out_dir("${_d}" "${cfg}" _ds)
    if(NOT DEFINED _ds)
        message(FATAL_ERROR
            "polyorch_rust: ${prop} of target ${target} contains an "
            "unsupported generator expression (output: '${_d}'); only "
            "\$<CONFIG> is supported in output directories.")
    endif()
    set(${out} "${_ds}" PARENT_SCOPE)
endfunction()

# Internal: one (role, config) pass of the finalizer. OUT_LOC receives the
# location for this config -- the staged file path, or the in-place cargo
# path (copy_plan is the single source of truth for the latter, which is
# what puts a gnullvm importlib under deps/). OUT_SRC/OUT_DIR carry the
# staging pair and are empty when no output directory is expressed.
function(_polyorch_rust_finalize_pass target triple crate td tseg prof oprop f ck cfg mc out_loc out_src out_dir)
    if(NOT "${prof}" STREQUAL "per-config")
        set(_pd "${prof}")
    elseif("${cfg}" STREQUAL "Debug")
        set(_pd debug)
    else()
        set(_pd release)   # corr:762/772: every non-Debug config -> release
    endif()
    # WP5: TARGET carries the cross segment ("" on the host layer); PROFILE
    # makes SRC_DIR the target-dir BASE (single construction site for both
    # layers -- see the copy-plan contract).
    _polyorch_rust_copy_plan(TRIPLE "${triple}" KIND "${ck}" CRATE "${crate}"
        SRC_DIR "${td}" TARGET "${tseg}" PROFILE "${_pd}"
        DEST_DIR "${td}/${_pd}" OUT _pr)
    string(REPLACE "|" ";" _pp "${_pr}")
    list(GET _pp 0 _src)
    _polyorch_rust_role_outdir("${target}" "${oprop}" "${cfg}" "${mc}" _dir)
    if(_dir STREQUAL "")
        set(${out_loc} "${_src}" PARENT_SCOPE)
        set(${out_src} "" PARENT_SCOPE)
        set(${out_dir} "" PARENT_SCOPE)
        return()
    endif()
    set(${out_loc} "${_dir}/${f}" PARENT_SCOPE)
    set(${out_src} "${_src}" PARENT_SCOPE)
    set(${out_dir} "${_dir}" PARENT_SCOPE)
endfunction()

# Internal: the deferred per-handle finalize -- corr:130-376 machinery in
# one pass (the reference's location loop corr:156-235 and copy staging
# corr:264-376 duplicate the same directory resolution, corr:294 comment;
# merging them keeps one truth). For every (role, config): late-read the
# output-directory property, set IMPORTED_LOCATION_<CFG> /
# IMPORTED_IMPLIB_<CFG> on multi-config (base property = last config, the
# reference's "last configuration wins", corr:229-234), and stage a
# POST_BUILD make_directory + copy_if_different into every expressed
# directory -- BYPRODUCTS carry literal file names on config-class genex
# dirs only (corr:905-909: target-specific genex are banned there, and
# the file-name half never carries a genex). WP5: a late read of the
# mediator's POLYORCH_RUST_HOST_BUILD re-selects the triple + the
# .cargo-target/<tup>/ segment, so a post-declaration hostbuild flip is
# honored by the locations (the cross rule is deliberately unstamped, so
# no build-system prerequisite strands).
function(_polyorch_rust_finalize_deferred target triple xtup kind crate td prof mc)
    if(ARGN)
        message(FATAL_ERROR
            "_polyorch_rust_finalize_deferred: unexpected additional arguments: ${ARGN}")
    endif()
    # WP5 late routing read: the hostbuild setter may have run AFTER
    # polyorch_rust_build, and this is the last moment it can still be
    # honored. TRUE falls the whole path resolution back to the host layer
    # (host file-name family, no .cargo-target/<tup>/ segment); the default
    # under a cross triple is the cross layer.
    get_target_property(_hb "${target}-build" POLYORCH_RUST_HOST_BUILD)
    set(_eff "${triple}")
    set(_seg "")
    if(xtup AND NOT _hb)
        set(_eff "${xtup}")
        set(_seg "${xtup}")
    endif()
    # File names from the frozen table (profile-independent; the
    # per-config sentinel and the WP5 triple segment only ever ride the
    # directory).
    _polyorch_rust_artifact_names(TRIPLE "${_eff}" KIND "${kind}"
        CRATE "${crate}" PROFILE "${prof}" FILE_OUT _file IMPLIB_OUT _implib)
    if("${kind}" STREQUAL "bin" OR "${kind}" STREQUAL "example")
        set(_mprop RUNTIME_OUTPUT_DIRECTORY)
    elseif("${kind}" STREQUAL "static")
        set(_mprop ARCHIVE_OUTPUT_DIRECTORY)
    else()
        set(_mprop LIBRARY_OUTPUT_DIRECTORY)
    endif()
    # Roles: <imported-prop>|<output-dir-prop>|<file>|<copy-plan-kind>.
    # The implib row exists only for a Windows-family shared handle (the
    # naming table yields "" elsewhere), staged to ARCHIVE like corr:523-528.
    set(_roles "IMPORTED_LOCATION|${_mprop}|${_file}|${kind}")
    if("${kind}" STREQUAL "shared" AND NOT "${_implib}" STREQUAL "")
        list(APPEND _roles "IMPORTED_IMPLIB|ARCHIVE_OUTPUT_DIRECTORY|${_implib}|implib")
    endif()
    foreach(_role ${_roles})
        string(REPLACE "|" ";" _r "${_role}")
        list(GET _r 0 _iprop)
        list(GET _r 1 _oprop)
        list(GET _r 2 _f)
        list(GET _r 3 _ck)
        set(_srcs "")
        set(_dirs "")
        set(_byps "")
        set(_last "")
        if(mc)
            foreach(_cfg ${CMAKE_CONFIGURATION_TYPES})
                _polyorch_rust_finalize_pass("${target}" "${_eff}" "${crate}"
                    "${td}" "${_seg}" "${prof}" "${_oprop}" "${_f}" "${_ck}"
                    "${_cfg}" TRUE _loc _src _dir)
                if(_src)
                    list(APPEND _srcs "$<$<CONFIG:${_cfg}>:${_src}>")
                    list(APPEND _dirs "$<$<CONFIG:${_cfg}>:${_dir}>")
                    list(APPEND _byps "$<$<CONFIG:${_cfg}>:${_dir}/${_f}>")
                endif()
                string(TOUPPER "${_cfg}" _cu)
                set_property(TARGET "${target}" PROPERTY
                    "${_iprop}_${_cu}" "${_loc}")
                set(_last "${_loc}")
            endforeach()
        else()
            # One pass; CMAKE_BUILD_TYPE only feeds the $<CONFIG> rewrite.
            _polyorch_rust_finalize_pass("${target}" "${_eff}" "${crate}"
                "${td}" "${_seg}" "${prof}" "${_oprop}" "${_f}" "${_ck}"
                "${CMAKE_BUILD_TYPE}" FALSE _loc _src _dir)
            if(_src)
                set(_srcs "${_src}")
                set(_dirs "${_dir}")
                set(_byps "${_dir}/${_f}")
            endif()
            set(_last "${_loc}")
        endif()
        set_property(TARGET "${target}" PROPERTY "${_iprop}" "${_last}")
        if(_srcs)
            add_custom_command(TARGET "${target}-build" POST_BUILD
                COMMAND ${CMAKE_COMMAND} -E make_directory ${_dirs}
                COMMAND ${CMAKE_COMMAND} -E copy_if_different ${_srcs} ${_dirs}
                BYPRODUCTS ${_byps}
                COMMENT "staging ${target} (${_f}) to the output directories"
                COMMAND_EXPAND_LISTS
                VERBATIM)
        endif()
    endforeach()
endfunction()

# ------------------------------------------------------------------ import ---

# Internal: pure parser for `cargo metadata --format-version 1` JSON. Walks
# packages[] x targets[] with string(JSON) (the reference walks the same
# shape, gen:88-119) and emits one record per IMPORTABLE kind --
#   <package>|<cmake_handle>|<cargo_selector>|<kind>   kind in {bin,static,shared}
# -- ready for polyorch_rust_import to replay through polyorch_rust_build.
# staticlib -> static, cdylib -> shared, bin -> bin; every other kind
# (lib, rlib, proc-macro, custom-build, test, ...) yields nothing but a
# STATUS line. A target carrying BOTH staticlib and cdylib emits the pair
# "<h>-static" + "<h>-shared" (the reference registers one sub-target per
# lib kind too, gen:136-190).
#
# Naming rules -- gen:137-142 is the dash->underscore rationale:
#   * lib handles AND selectors: dashes replaced by underscores. Cargo names
#     the lib ARTIFACT after the crate name: explicit lib targets never had
#     dashes; per the reference's own note (gen:139, citing its issue 501)
#     newer Rust normalises inherited dashes too -- normalising
#     the metadata target name gives one version-proof handle + artifact name.
#     The raw metadata name is NEVER trusted for the crate identity (no
#     crate_name dependency); the normalization from target.name IS the
#     contract.
#   * bin handle: "<target>-exe" UNCONDITIONALLY, selector = raw target name
#     (cargo bin artifacts keep dashes). The suffix is not platform-
#     conditional: a bin's artifact base equals its raw target name, so a bare
#     handle would trip the PIT-13 collision guard in polyorch_rust_build on
#     every unix host. Predictable beats clever.
function(_polyorch_rust_metadata_targets JSON OUT_SPECS)
    set(_specs "")
    string(JSON _np LENGTH "${JSON}" "packages")
    if(_np GREATER 0)
        math(EXPR _plast "${_np} - 1")
        foreach(_pi RANGE 0 ${_plast})
            string(JSON _pkg GET "${JSON}" "packages" ${_pi})
            string(JSON _pname GET "${_pkg}" "name")
            string(JSON _tgts GET "${_pkg}" "targets")
            string(JSON _nt LENGTH "${_tgts}")
            if(_nt GREATER 0)
                math(EXPR _tlast "${_nt} - 1")
                foreach(_ti RANGE 0 ${_tlast})
                    string(JSON _tgt GET "${_tgts}" ${_ti})
                    string(JSON _tname GET "${_tgt}" "name")
                    string(JSON _kinds GET "${_tgt}" "kind")
                    string(JSON _nk LENGTH "${_kinds}")
                    set(_static OFF)
                    set(_shared OFF)
                    set(_bin OFF)
                    set(_example OFF)
                    if(_nk GREATER 0)
                        math(EXPR _klast "${_nk} - 1")
                        foreach(_ki RANGE 0 ${_klast})
                            string(JSON _k GET "${_kinds}" ${_ki})
                            if(_k STREQUAL "staticlib")
                                set(_static ON)
                            elseif(_k STREQUAL "cdylib")
                                set(_shared ON)
                            elseif(_k STREQUAL "bin")
                                set(_bin ON)
                            elseif(_k STREQUAL "example")
                                set(_example ON)
                            endif()
                        endforeach()
                    endif()
                    set(_emitted OFF)
                    if(_bin)
                        list(APPEND _specs "${_pname}|${_tname}-exe|${_tname}|bin")
                        set(_emitted ON)
                    endif()
                    if(_example)
                        list(APPEND _specs "${_pname}|${_tname}-example|${_tname}|example")
                        set(_emitted ON)
                    endif()
                    if(_static OR _shared)
                        string(REPLACE "-" "_" _lib "${_tname}")
                        if(_static AND _shared)
                            list(APPEND _specs "${_pname}|${_lib}-static|${_lib}|static")
                            list(APPEND _specs "${_pname}|${_lib}-shared|${_lib}|shared")
                        elseif(_static)
                            list(APPEND _specs "${_pname}|${_lib}|${_lib}|static")
                        else()
                            list(APPEND _specs "${_pname}|${_lib}|${_lib}|shared")
                        endif()
                        set(_emitted ON)
                    endif()
                    if(NOT _emitted)
                        message(STATUS
                            "polyorch_rust_import: skipping target '${_tname}' of package "
                            "'${_pname}' (kind ${_kinds} carries no importable artifact)")
                    endif()
                endforeach()
            endif()
        endforeach()
    endif()
    set(${OUT_SPECS} "${_specs}" PARENT_SCOPE)
endfunction()

# Internal: pure reader of ONE package's version from
# `cargo metadata --format-version 1` JSON -- sibling of
# _polyorch_rust_metadata_targets over the same document. The reference's
# corrosion_parse_package_version (corr:2267-2309) instead file(READ)s the
# manifest and regexes the [package] table; deviation (ledgered): metadata
# is authoritative, needs no following table, and carries prerelease
# suffixes verbatim (the reference's [0-9.]+ regex would truncate them).
# OUT receives the version string and stays UNDEFINED when no package
# matches (the caller raises the error).
function(_polyorch_rust_metadata_package_version JSON PACKAGE OUT)
    string(JSON _np LENGTH "${JSON}" "packages")
    if(NOT _np GREATER 0)
        return()
    endif()
    math(EXPR _plast "${_np} - 1")
    foreach(_pi RANGE 0 ${_plast})
        string(JSON _pn GET "${JSON}" "packages" ${_pi} "name")
        if(_pn STREQUAL "${PACKAGE}")
            string(JSON _pv GET "${JSON}" "packages" ${_pi} "version")
            set(${OUT} "${_pv}" PARENT_SCOPE)
            return()
        endif()
    endforeach()
endfunction()

# polyorch_rust_import(MANIFEST <path> [CRATES a;b] [LOCKED|FROZEN]
#                      [FOLDER <ide>] IMPORTED_TARGETS <var>
#                      [SKIPPED_TARGETS <var>])
# Batch-import every importable target of a cargo workspace (or single
# package): runs `cargo metadata --no-deps --format-version 1` through the
# same isolation wrapper as every build (call shape gen:27-45;
# WORKING_DIRECTORY is the manifest's dir so cargo's upward .cargo/config
# walk applies, gen:39-42), parses the JSON with
# _polyorch_rust_metadata_targets and replays each record through
# polyorch_rust_build -- build stays the single registration point; import is
# sugar plus an exact registry. The cargo rc != 0 case FATALs with the last
# lines of cargo's stderr.
#   IMPORTED_TARGETS <var>  receives the SORTED list of created handles.
#   SKIPPED_TARGETS <var>   receives the sorted handles skipped for name
#                           collision (optional keyword).
#   CRATES <a;b>            restricts the import to these cargo PACKAGE names;
#                           an entry matching no package FATALs naming the
#                           available packages (measured from this same
#                           metadata, no second cargo call).
#   LOCKED / FROZEN         ride both the metadata call and every build rule.
# A handle colliding with an existing CMake target warns and skips
# (gen:121-133 precedent) instead of hard-failing the configure. Each created
# handle carries POLYORCH_RUST_PACKAGE = its cargo package name (gen:190).
function(polyorch_rust_import)
    set(_opts LOCKED FROZEN)
    set(_one MANIFEST FOLDER IMPORTED_TARGETS SKIPPED_TARGETS)
    set(_multi CRATES)
    cmake_parse_arguments(PARSE_ARGV 0 A "${_opts}" "${_one}" "${_multi}")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_import: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_MANIFEST A_IMPORTED_TARGETS)
    if(A_LOCKED AND A_FROZEN)
        message(FATAL_ERROR
            "polyorch_rust_import: LOCKED and FROZEN are mutually exclusive")
    endif()
    _polyorch_rust_require_setup(polyorch_rust_import)

    set(_lock "")
    if(A_LOCKED)
        set(_lock --locked)
    elseif(A_FROZEN)
        set(_lock --frozen)
    endif()
    # WP5 note: cargo metadata takes NO --target (measured: rc=1
    # "unexpected argument" on cargo 1.98.1). The probe is triple-free by
    # design -- with --no-deps the parser reads packages[].targets only,
    # never the platform-keyed dependency graph -- and every build rule the
    # replay creates carries the routing itself (see polyorch_rust_build).
    _polyorch_rust_command(_cmd SUBCOMMAND
        metadata --no-deps --format-version 1
        --manifest-path "${A_MANIFEST}" ${_lock})
    get_filename_component(_mdir "${A_MANIFEST}" DIRECTORY)
    execute_process(COMMAND ${_cmd} WORKING_DIRECTORY "${_mdir}"
        RESULT_VARIABLE _rc OUTPUT_VARIABLE _out ERROR_VARIABLE _err)
    if(NOT _rc EQUAL 0)
        string(REPLACE "\n" ";" _elines "${_err}")
        list(LENGTH _elines _en)
        if(_en GREATER 5)
            math(EXPR _estart "${_en} - 5")
            list(SUBLIST _elines ${_estart} 5 _elines)
        endif()
        string(JOIN "\n" _etail ${_elines})
        message(FATAL_ERROR
            "polyorch_rust_import: cargo metadata failed (rc=${_rc}) for "
            "'${A_MANIFEST}':\n${_etail}")
    endif()

    # CRATES entries are cargo PACKAGE names; availability is checked against
    # this same metadata document (one parse, no second cargo invocation).
    if(A_CRATES)
        string(JSON _np LENGTH "${_out}" "packages")
        set(_avail "")
        if(_np GREATER 0)
            math(EXPR _plast "${_np} - 1")
            foreach(_pi RANGE 0 ${_plast})
                string(JSON _pn GET "${_out}" "packages" ${_pi} "name")
                list(APPEND _avail "${_pn}")
            endforeach()
        endif()
        list(SORT _avail)
        foreach(_c IN LISTS A_CRATES)
            if(NOT _c IN_LIST _avail)
                string(REPLACE ";" ", " _avail_s "${_avail}")
                message(FATAL_ERROR
                    "polyorch_rust_import: no package '${_c}' in the cargo metadata "
                    "(available: ${_avail_s})")
            endif()
        endforeach()
    endif()

    _polyorch_rust_metadata_targets("${_out}" _specs)

    set(_lockb "")
    if(A_LOCKED)
        set(_lockb LOCKED)
    elseif(A_FROZEN)
        set(_lockb FROZEN)
    endif()
    set(_foldkw "")
    if(A_FOLDER)
        set(_foldkw FOLDER "${A_FOLDER}")
    else()
        if(PolyOrch_RUST_FOLDER_ROOT)
            set(_folddef "${PolyOrch_RUST_FOLDER_ROOT}")
        else()
            cmake_path(RELATIVE_PATH CMAKE_CURRENT_LIST_DIR
                BASE_DIRECTORY "${CMAKE_SOURCE_DIR}" OUTPUT_VARIABLE _folddef)
        endif()
        set(_foldkw FOLDER "${_folddef}")
    endif()

    set(_imps "")
    set(_skips "")
    foreach(_spec IN LISTS _specs)
        string(REPLACE "|" ";" _rec "${_spec}")
        list(GET _rec 0 _pkg)
        list(GET _rec 1 _handle)
        list(GET _rec 2 _crate)
        list(GET _rec 3 _kind)
        if(A_CRATES AND NOT _pkg IN_LIST A_CRATES)
            continue()
        endif()
        if(TARGET "${_handle}")
            message(WARNING
                "polyorch_rust_import: target '${_handle}' already exists -- skipping "
                "this cargo target (rename it in Cargo.toml or narrow CRATES)")
            list(APPEND _skips "${_handle}")
            continue()
        endif()
        set(_kws "")
        if(_kind STREQUAL "bin")
            set(_kws BINARY)
        elseif(_kind STREQUAL "static")
            set(_kws STATIC)
        elseif(_kind STREQUAL "example")
            set(_kws EXAMPLE)
        else()
            set(_kws SHARED)
        endif()
        polyorch_rust_build(TARGET "${_handle}" PACKAGE "${_pkg}" CRATE "${_crate}"
            ${_kws} MANIFEST "${A_MANIFEST}" ${_lockb} ${_foldkw})
        # Registry marker on the consumer-facing handle (gen:190 precedent);
        # the mediator already carries POLYORCH_RUST_PACKAGE from the build.
        # WP13: the prefixed name is what build() registered -- apply it here.
        _polyorch_rust_apply_target_prefix(_phandle "${_handle}")
        set_property(TARGET "${_phandle}" PROPERTY POLYORCH_RUST_PACKAGE "${_pkg}")
        list(APPEND _imps "${_phandle}")
    endforeach()
    list(SORT _imps)
    list(SORT _skips)
    set(${A_IMPORTED_TARGETS} "${_imps}" PARENT_SCOPE)
    if(A_SKIPPED_TARGETS)
        set(${A_SKIPPED_TARGETS} "${_skips}" PARENT_SCOPE)
    endif()
    list(LENGTH _imps _ni)
    list(LENGTH _skips _ns)
    message(STATUS
        "polyorch_rust_import: ${_ni} target(s) imported [${_imps}] (${_ns} skipped)")
endfunction()

# polyorch_rust_package_version(PACKAGE <p> [MANIFEST <path>] OUT_VAR <out>)
# Surface one cargo package's [package] version (reference:
# corrosion_parse_package_version, corr:2267-2309 -- naming-map + mechanism
# deviation on the port ledger; the deferred-register line "package-version
# exposure as a variable" closes with this function). A previously-resolved
# POLYORCH_RUST_PKG_<name>_VERSION cache entry (<p> with dashes normalized
# to underscores) answers WITHOUT invoking cargo; giving MANIFEST always
# re-reads that workspace (an explicit input beats the ambient cache).
# Otherwise runs `cargo metadata --no-deps --format-version 1` through the
# standard isolation wrapper -- deliberately NO --target (cargo metadata
# rejects it, measured 1.98.1; --no-deps reads only packages[]), in the
# manifest's directory or CMAKE_CURRENT_SOURCE_DIR without MANIFEST, so
# cargo's upward .cargo/config walk applies exactly like polyorch_rust_import.
# Failing metadata and an unknown package FATAL with polyorch_rust_import's
# own guard identities ("cargo metadata failed" / "no package '<p>' in the
# cargo metadata (available: ...)"), so callers grep one phrase family.
# OUT_VAR receives the version; the cache entry is written before returning
# so repeated calls re-resolve at most once.
function(polyorch_rust_package_version)
    set(_one PACKAGE MANIFEST OUT_VAR)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "${_one}" "")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_package_version: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_PACKAGE A_OUT_VAR)
    string(REPLACE "-" "_" _key "${A_PACKAGE}")
    set(_cvar "POLYORCH_RUST_PKG_${_key}_VERSION")
    if(NOT A_MANIFEST AND DEFINED ${_cvar})
        set(${A_OUT_VAR} "${${_cvar}}" PARENT_SCOPE)
        return()
    endif()
    _polyorch_rust_require_setup(polyorch_rust_package_version)
    set(_mankw "")
    set(_mdir "${CMAKE_CURRENT_SOURCE_DIR}")
    if(A_MANIFEST)
        set(_mankw --manifest-path "${A_MANIFEST}")
        get_filename_component(_mdir "${A_MANIFEST}" DIRECTORY)
    endif()
    _polyorch_rust_command(_cmd SUBCOMMAND
        metadata --no-deps --format-version 1 ${_mankw})
    execute_process(COMMAND ${_cmd} WORKING_DIRECTORY "${_mdir}"
        RESULT_VARIABLE _rc OUTPUT_VARIABLE _out ERROR_VARIABLE _err)
    if(NOT _rc EQUAL 0)
        string(REPLACE "\n" ";" _elines "${_err}")
        list(LENGTH _elines _en)
        if(_en GREATER 5)
            math(EXPR _estart "${_en} - 5")
            list(SUBLIST _elines ${_estart} 5 _elines)
        endif()
        string(JOIN "\n" _etail ${_elines})
        set(_what "'${A_MANIFEST}'")
        if(NOT A_MANIFEST)
            set(_what "the workspace of '${_mdir}'")
        endif()
        message(FATAL_ERROR
            "polyorch_rust_package_version: cargo metadata failed (rc=${_rc}) for "
            "${_what}:\n${_etail}")
    endif()
    _polyorch_rust_metadata_package_version("${_out}" "${A_PACKAGE}" _v)
    if(NOT DEFINED _v)
        string(JSON _np LENGTH "${_out}" "packages")
        set(_avail "")
        if(_np GREATER 0)
            math(EXPR _plast "${_np} - 1")
            foreach(_pi RANGE 0 ${_plast})
                string(JSON _pn GET "${_out}" "packages" ${_pi} "name")
                list(APPEND _avail "${_pn}")
            endforeach()
        endif()
        list(SORT _avail)
        string(REPLACE ";" ", " _avail_s "${_avail}")
        message(FATAL_ERROR
            "polyorch_rust_package_version: no package '${A_PACKAGE}' in the cargo "
            "metadata (available: ${_avail_s})")
    endif()
    set(${_cvar} "${_v}" CACHE INTERNAL
        "PolyOrch rust package version (polyorch_rust_package_version)")
    set(${A_OUT_VAR} "${_v}" PARENT_SCOPE)
endfunction()

# ---------------------------------------------------------------- setters ---

# Internal: resolve the user-facing declared target name to its mediator.
# The setters key on the name given in polyorch_rust_build(TARGET ..); the
# build inputs live on the <TARGET>-build mediator, which is a
# directory-scoped target -- so every setter must be called from the scope
# that declared it (or a child scope), like the build call itself.
# Resolve the IDE-source list for one crate: cargo metadata --no-deps gives
# the AUTHORITATIVE entry files (targets[].src_path); a sibling *.rs glob
# completes the mod files metadata does not list. Cached per absolute
# manifest (metadata runs once per manifest per configure). OUT receives a
# semicolon list of absolute paths.
# _polyorch_rust_mount_verb_targets(HANDLE TGT)
# run/test verb nodes reuse the manifest/CRATE stamps left by build/import
# on the handle (POLYORCH_RUST_MANIFEST, POLYORCH_RUST_PACKAGE) and on the
# mediator (POLYORCH_RUST_CRATE). Silent skip when no manifest stamp is
# readable -- display-only features never fail a configure.
function(_polyorch_rust_mount_verb_targets HANDLE TGT)
    get_target_property(_mf "${HANDLE}" POLYORCH_RUST_MANIFEST)
    if(NOT _mf OR _mf STREQUAL "NOTFOUND")
        return()
    endif()
    get_target_property(_cr "${HANDLE}-build" POLYORCH_RUST_CRATE)
    if(NOT _cr OR _cr STREQUAL "NOTFOUND")
        get_target_property(_cr "${HANDLE}" POLYORCH_RUST_PACKAGE)
    endif()
    if(NOT _cr OR _cr STREQUAL "NOTFOUND")
        return()
    endif()
    _polyorch_rust_mount_sources("${TGT}" "${_mf}" "${_cr}" SOFT)
endfunction()

# _polyorch_rust_mount_sources(TGT MANIFEST CRATE)
# Attach the crate's display files (metadata-authoritative sources, the
# manifest, the lockfile) to TGT's SOURCES so IDE target trees show and
# open them at every verb node (build mediator, -run, -test). COSMETIC
# ONLY: cargo owns the real compile inputs. Shared by build (its
# mediator) and run/test (mounted via the handle's stamps) -- one
# metadata run per manifest per configure thanks to the cache below.
# SOFT = display-only caller (verb nodes): unreadable manifest skips the
# mount instead of failing the configure. build() calls it HARD: a manifest
# it stamped must be readable (a stale stamp is a configuration error).
function(_polyorch_rust_mount_sources TGT MANIFEST CRATE)
    cmake_parse_arguments(PARSE_ARGV 3 MM "SOFT" "" "")
    if(MM_SOFT)
        _polyorch_rust_metadata_sources("${MANIFEST}" "${CRATE}" _rs_files SOFT)
    else()
        _polyorch_rust_metadata_sources("${MANIFEST}" "${CRATE}" _rs_files)
    endif()
    if(NOT _rs_files)
        return()
    endif()
    # metadata lists compile targets only; the manifest itself (and its
    # lockfile, once generated) are where dependency/feature edits live,
    # so they join the display list explicitly.
    list(APPEND _rs_files "${MANIFEST}")
    get_filename_component(_root "${MANIFEST}" DIRECTORY)
    if(EXISTS "${_root}/Cargo.lock")
        list(APPEND _rs_files "${_root}/Cargo.lock")
    endif()
    list(REMOVE_DUPLICATES _rs_files)
    # HEADER_FILE_ONLY marks them "not compiled here" for CMake; some
    # IDE versions fold header-class entries away in target trees, so
    # PolyOrch_RUST_SOURCES_PLAIN=ON serves them as plain sources for
    # experiments. Either way they are display-only: cargo owns the
    # real compile inputs.
    if(PolyOrch_RUST_SOURCES_PLAIN)
        set_source_files_properties(${_rs_files} PROPERTIES
            HEADER_FILE_ONLY OFF)
    else()
        set_source_files_properties(${_rs_files} PROPERTIES
            HEADER_FILE_ONLY ON)   # IDE display, never compile inputs
    endif()
    set_property(TARGET "${TGT}" APPEND PROPERTY SOURCES ${_rs_files})
endfunction()

function(_polyorch_rust_metadata_sources MANIFEST CRATE OUT)
    cmake_parse_arguments(PARSE_ARGV 3 MS "SOFT" "" "")
    if(DEFINED MS_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "_polyorch_rust_metadata_sources: extra args: ${MS_UNPARSED_ARGUMENTS}")
    endif()
    get_filename_component(_abs "${MANIFEST}" ABSOLUTE)
    get_filename_component(_abs "${_abs}" REALPATH)
    # cache key = manifest + crate (WP13: a workspace manifest serves
    # several crates; the manifest-only key made the second crate read the
    # first crate's list -- say-hi mounted dash-ed's lib.rs)
    string(MAKE_C_IDENTIFIER "${CRATE}" _ck)
    if(DEFINED _polyorch_meta_srcs_${_abs}_${_ck})
        # single deref: the cache var's NAME is _polyorch_meta_srcs_<abs>_<ck>;
        # a double deref would read the VALUE as a name and come back empty on
        # warm trees (PIT-26).
        set(${OUT} "${_polyorch_meta_srcs_${_abs}_${_ck}}" PARENT_SCOPE)
        return()
    endif()
    _polyorch_rust_command(_cmd SUBCOMMAND
        metadata --no-deps --format-version=1 --manifest-path "${_abs}")
    execute_process(COMMAND ${_cmd}
        RESULT_VARIABLE _rc OUTPUT_VARIABLE _json ERROR_VARIABLE _err)
    if(NOT _rc EQUAL 0)
        if(MS_SOFT)
            # display-only caller (verb-node mount): a stale or unreadable
            # manifest must never fail the configure -- skip the mount.
            set(${OUT} "" PARENT_SCOPE)
            return()
        endif()
        message(FATAL_ERROR
            "polyorch_rust_build: cargo metadata failed (rc=${_rc}) -- "
            "IDE source list unavailable:\n${_err}")
    endif()
    string(JSON _np LENGTH "${_json}" "packages")
    set(_acc "")
    set(_dirs "")
    if(_np GREATER 0)
        math(EXPR _plast "${_np} - 1")
        foreach(_pi RANGE 0 ${_plast})
            string(JSON _pkg GET "${_json}" "packages" ${_pi} "name")
            # WP13: the import path hands us the crate SELECTOR, whose
            # dash->underscore normalization (gen:137-142) may differ from
            # the raw package name -- compare both spellings, or lib records
            # from dashed packages mount zero sources silently.
            string(REPLACE "-" "_" _pkg_n "${_pkg}")
            if(NOT _pkg STREQUAL "${CRATE}" AND NOT _pkg_n STREQUAL "${CRATE}")
                continue()
            endif()
            string(JSON _nt LENGTH "${_json}" "packages" ${_pi} "targets")
            math(EXPR _tlast "${_nt} - 1")
            foreach(_ti RANGE 0 ${_tlast})
                string(JSON _sp GET "${_json}" "packages" ${_pi} "targets" ${_ti} "src_path")
                list(APPEND _acc "${_sp}")
                get_filename_component(_sd "${_sp}" DIRECTORY)
                list(APPEND _dirs "${_sd}")
            endforeach()
        endforeach()
    endif()
    # The [[example]] bottom (D40's ide-mount debt, measured 2026-10-13):
    # a cargo package's example targets are NOT packages -- the package
    # scan above never matches them (E101_clear lives in
    # packages[i].targets[].name with kind "example"). When the package
    # scan found nothing, scan every package's targets for the name and
    # take ONLY the matching target's src_path -- the shared-[[example]]
    # -home shape (a "cargo examples package" carrying 29 targets) must
    # mount one file per CRATE, not the whole package (the lib branch's
    # mount-all + directory-glob would glue every example to every node).
    if(NOT _acc)
        if(_np GREATER 0)
            math(EXPR _plast "${_np} - 1")
            foreach(_pi RANGE 0 ${_plast})
                string(JSON _nt LENGTH "${_json}" "packages" ${_pi} "targets")
                math(EXPR _tlast "${_nt} - 1")
                foreach(_ti RANGE 0 ${_tlast})
                    string(JSON _tn GET "${_json}" "packages" ${_pi} "targets" ${_ti} "name")
                    if(NOT _tn STREQUAL "${CRATE}")
                        continue()
                    endif()
                    string(JSON _tk GET "${_json}" "packages" ${_pi} "targets" ${_ti} "kind" 0)
                    if(NOT _tk STREQUAL "example")
                        continue()
                    endif()
                    string(JSON _sp GET "${_json}" "packages" ${_pi} "targets" ${_ti} "src_path")
                    list(APPEND _acc "${_sp}")
                endforeach()
            endforeach()
        endif()
    endif()
    foreach(_d IN LISTS _dirs)
        file(GLOB _mod LIST_DIRECTORIES false "${_d}/*.rs")
        list(APPEND _acc ${_mod})
    endforeach()
    if(_acc)
        list(REMOVE_DUPLICATES _acc)
    endif()
    set(_polyorch_meta_srcs_${_abs}_${_ck} "${_acc}" CACHE INTERNAL "rust ide sources per manifest+crate")
    set(${OUT} "${_acc}" PARENT_SCOPE)
endfunction()

function(_polyorch_rust_mediator CALLER T OUT)
    # WP13: setters accept the caller's (possibly unprefixed) handle name;
    # the registered name carries the fusion prefix when one is in scope.
    _polyorch_rust_apply_target_prefix(T "${T}")
    if(NOT TARGET "${T}")
        message(FATAL_ERROR
            "${CALLER}: no target '${T}' (declare it with polyorch_rust_build first)")
    endif()
    set(_med "${T}-build")
    if(NOT TARGET "${_med}")
        message(FATAL_ERROR
            "${CALLER}: target '${T}' was not declared by polyorch_rust_build "
            "(no mediator '${_med}' carries its build inputs; setters take the "
            "declared TARGET name, not the <TARGET>-build mediator)")
    endif()
    set(${OUT} "${_med}" PARENT_SCOPE)
endfunction()

# polyorch_rust_set_features(TARGET <n> [FEATURES a;b] [ALL_FEATURES]
#                            [NO_DEFAULT_FEATURES])
# Write-through replacement of the rule's three feature inputs: each call
# sets FEATURES, ALL_FEATURES and NO_DEFAULT_FEATURES to exactly what this
# call carries -- a call without FEATURES CLEARS the previous list. cargo
# refuses --all-features together with --features, so the pair is rejected
# here too; NO_DEFAULT_FEATURES composes with both. At least one selector
# is required: a bare call is ambiguous between "clear everything" and typo.
# FEATURES without NO_DEFAULT_FEATURES only ADDS to the default set (cargo
# semantics), so clearing defaults needs the explicit selector.
# ponytail(INHERITABLE): corrosion propagates feature choices along the
# link interface; cargo features are not a link-interface property and the
# transitive set is fixed at each cargo invocation -- a propagation half
# belongs with the Task 5 batch-import rework, not here. Not implemented.
function(polyorch_rust_set_features)
    cmake_parse_arguments(PARSE_ARGV 0 A "ALL_FEATURES;NO_DEFAULT_FEATURES"
        "TARGET" "FEATURES")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_set_features: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TARGET)
    if(A_ALL_FEATURES AND A_FEATURES)
        message(FATAL_ERROR
            "polyorch_rust_set_features: FEATURES and ALL_FEATURES are mutually exclusive")
    endif()
    if(NOT A_FEATURES AND NOT A_ALL_FEATURES AND NOT A_NO_DEFAULT_FEATURES)
        message(FATAL_ERROR
            "polyorch_rust_set_features: at least one selector "
            "(FEATURES / ALL_FEATURES / NO_DEFAULT_FEATURES) is required")
    endif()
    _polyorch_rust_mediator("polyorch_rust_set_features" "${A_TARGET}" _med)
    # One property per call (greedy value list, see polyorch_rust_build).
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_FEATURES "${A_FEATURES}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_ALL_FEATURES "${A_ALL_FEATURES}")
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_NO_DEFAULT_FEATURES "${A_NO_DEFAULT_FEATURES}")
endfunction()

# polyorch_rust_set_env_vars(TARGET <n> [VAR=VALUE ...])
# Write-through replacement of the KEY=VAL entries the rule exports through
# `cmake -E env` (see the pitfall note in _polyorch_rust_command): each call
# sets the complete set, a call with no entries clears it. Every entry must
# spell VAR=VALUE with a shell-identifier name -- anything else is a typo
# that would silently mis-shape the command, so it fails the configure.
function(polyorch_rust_set_env_vars)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "TARGET" "")
    _polyorch_rust_must(A_TARGET)
    foreach(_e IN LISTS A_UNPARSED_ARGUMENTS)
        if(NOT _e MATCHES "^[A-Za-z_][A-Za-z0-9_]*=")
            message(FATAL_ERROR
                "polyorch_rust_set_env_vars: entries must be VAR=VALUE, got '${_e}'")
        endif()
    endforeach()
    _polyorch_rust_mediator("polyorch_rust_set_env_vars" "${A_TARGET}" _med)
    set_property(TARGET "${_med}" PROPERTY
        POLYORCH_RUST_ENV_VARS "${A_UNPARSED_ARGUMENTS}")
endfunction()

# polyorch_rust_add_cargo_flags(TARGET <n> [FLAGS <flag>...])
# APPENDS extra arguments to the cargo build argv (e.g. --offline --timings).
# Unlike the set_* functions this is additive: repeated calls accumulate; the
# flags ride the rule as separate argv entries (COMMAND_EXPAND_LISTS).
function(polyorch_rust_add_cargo_flags)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "TARGET" "FLAGS")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_add_cargo_flags: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TARGET)
    _polyorch_rust_mediator("polyorch_rust_add_cargo_flags" "${A_TARGET}" _med)
    get_property(_cur TARGET "${_med}" PROPERTY POLYORCH_RUST_CARGO_FLAGS)
    set_property(TARGET "${_med}" PROPERTY
        POLYORCH_RUST_CARGO_FLAGS ${_cur} ${A_FLAGS})
endfunction()

# polyorch_rust_add_rustflags(TARGET <n> [FLAGS <flag>...])
# APPENDS to the RUSTFLAGS the rule exports. This is the GLOBAL variant: the
# env var reaches every crate cargo compiles for this rule (dependencies
# included), matching cargo's own RUSTFLAGS semantics. The property is a
# plain string joined with spaces -- per-crate local flags would need the
# `cargo rustc` subcommand.
# ponytail(local-rustflags): corrosion's local variant (last crate only) is
# the cargo-rustc rework; it lands with a future crate-scoped design, not
# half-implemented beside the global one.
function(polyorch_rust_add_rustflags)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "TARGET" "FLAGS")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_add_rustflags: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TARGET)
    _polyorch_rust_mediator("polyorch_rust_add_rustflags" "${A_TARGET}" _med)
    get_property(_cur TARGET "${_med}" PROPERTY POLYORCH_RUST_RUSTFLAGS)
    string(REPLACE ";" " " _add "${A_FLAGS}")
    string(STRIP "${_cur} ${_add}" _new)
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_RUSTFLAGS "${_new}")
endfunction()

# polyorch_rust_set_hostbuild(TARGET <n>)
# Mark the declared handle's build HOST-BUILT (port of corr:1166-1172
# corrosion_set_hostbuild). Under an active cross route it (a) suppresses the
# rule's --target at generate time (mediator property genex -- later calls
# still land) and (b) makes the deferred finalize resolve the IMPORTED
# locations (and the file-name family) against the host .cargo-target layer.
# On a non-cross host the setter is observably a NO-OP versus the default --
# nothing targets a foreign triple to begin with; t-rust-crossplan asserts
# exactly that (no fakery) and t-rust-musl proves the distinct-directory
# fall-back under a real musl route. The eager (configure-time) locations set
# by polyorch_rust_build are cross-shaped until the finalize corrects them --
# a polyorch_rust_install of a hostbuild-flipped cross handle reads the
# stale-eager path (deviation, ledgered; polyorch_rust_install stays a
# host-layer surface in v0). Like the reference there is no DISABLED form:
# clear with a raw set_property(POLYORCH_RUST_HOST_BUILD "") if ever needed.
function(polyorch_rust_set_hostbuild)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "TARGET" "")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_set_hostbuild: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TARGET)
    _polyorch_rust_mediator("polyorch_rust_set_hostbuild" "${A_TARGET}" _med)
    set_property(TARGET "${_med}" PROPERTY POLYORCH_RUST_HOST_BUILD TRUE)
endfunction()

# polyorch_rust_link_libraries(TARGET <n> <library|target|abs-path>...)
# Port of corr:1254-1310 corrosion_link_libraries, useful subset (the iOS
# EFFECTIVE_PLATFORM_NAME hack is not ported -- no Apple validation leg).
# STATIC-kind mediator: rust never invokes a linker for a staticlib, so the
# entries forward to the handle's own link interface instead (the reference's
# early-return shape, corr:1255-1264) -- APPEND keeps the probe-attached
# system libs intact. Otherwise each entry joins the rule's RUSTFLAGS entry
# through the POLYORCH_RUST_LINK_LIBRARIES mediator property (generate-time,
# like the other setters):
#   CMake target  -> -L$<TARGET_LINKER_FILE_DIR> + -l$<TARGET_LINKER_FILE_BASE_NAME>
#                    (+ LINKER_LANGUAGE recorded for the cross default-linker
#                    pick + an ordering edge on the mediator);
#   abs path      -> -Clink-arg=<path> (rustc verbatim-link form);
#   bare name     -> -l<name>.
# Limits shared with the reference: RUSTFLAGS is whitespace-split by cargo,
# so a linker-file directory containing a space breaks this path (a
# LIBRARY_PATH twin rides the same property for build-script linking).
function(polyorch_rust_link_libraries)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "TARGET" "")
    _polyorch_rust_must(A_TARGET)
    if(NOT A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_link_libraries: at least one library is required")
    endif()
    _polyorch_rust_mediator("polyorch_rust_link_libraries" "${A_TARGET}" _med)
    get_target_property(_kind "${_med}" POLYORCH_RUST_KIND)
    if(_kind STREQUAL "static")
        set_property(TARGET "${A_TARGET}" APPEND PROPERTY
            INTERFACE_LINK_LIBRARIES "${A_UNPARSED_ARGUMENTS}")
        return()
    endif()
    foreach(_lib IN LISTS A_UNPARSED_ARGUMENTS)
        if(TARGET "${_lib}")
            set_property(TARGET "${_med}" APPEND PROPERTY
                POLYORCH_RUST_LINK_LIBRARIES
                "-L$<TARGET_LINKER_FILE_DIR:${_lib}>"
                "-l$<TARGET_LINKER_FILE_BASE_NAME:${_lib}>")
            set_property(TARGET "${_med}" APPEND PROPERTY
                POLYORCH_RUST_LINK_DIRS
                "$<TARGET_LINKER_FILE_DIR:${_lib}>")
            set_property(TARGET "${_med}" APPEND PROPERTY
                POLYORCH_RUST_LINK_LANGS
                "$<TARGET_PROPERTY:${_lib},LINKER_LANGUAGE>")
            add_dependencies("${_med}" "${_lib}")
        elseif(IS_ABSOLUTE "${_lib}")
            set_property(TARGET "${_med}" APPEND PROPERTY
                POLYORCH_RUST_LINK_LIBRARIES "-Clink-arg=${_lib}")
        else()
            set_property(TARGET "${_med}" APPEND PROPERTY
                POLYORCH_RUST_LINK_LIBRARIES "-l${_lib}")
        endif()
    endforeach()
endfunction()

# Internal: the WP5b linker/runner env entries for one cargo rule. MED is
# the mediator carrying POLYORCH_RUST_LINK_LANGS ("" for property-free rules
# like cargo test). Returns [] on the host layer. Entries ride the command
# wrapper AFTER the --unset strip (contract at _polyorch_rust_command).
function(_polyorch_rust_linker_entries MED OUT)
    set(_xt "${POLYORCH_RUST_CARGO_TARGET}")
    if(NOT _xt)
        set(${OUT} "" PARENT_SCOPE)
        return()
    endif()
    _polyorch_rust_linker_plan(TRIPLE "${_xt}"
        OUT_ENV_NAME _name OUT_VALUE _val OUT_WRAPPER _wrap
        OUT_WRAPPER_CONTENT _wrapc OUT_RUNNER _runner)
    set(_entries "")
    if(_wrap)
        # Configure-time materialization; the generated header carries the
        # never-a-custom-command-OUTPUT discipline (the ported lesson). A
        # later hostbuild flip leaves the file inert -- its env name is
        # triple-scoped.
        get_filename_component(_wd "${_wrap}" DIRECTORY)
        file(MAKE_DIRECTORY "${_wd}")
        file(WRITE "${_wrap}" "${_wrapc}")
        file(CHMOD "${_wrap}" PERMISSIONS
            OWNER_READ OWNER_WRITE OWNER_EXECUTE
            GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
        list(APPEND _entries "${_name}=${_wrap}")
    elseif(_val)
        # Explicit cache override (PolyOrch_RUST_LINKER_<TRIPLE-UP>) or a
        # decision the plan made from the emulator.
        list(APPEND _entries "${_name}=${_val}")
    elseif(_name AND (CMAKE_C_COMPILER OR CMAKE_CXX_COMPILER))
        # Default compiler-as-linker (corr:852-857 shape). Deviation,
        # ledgered: injected on CROSS rules only -- the reference injects on
        # the host too, redundant where rustc's default driver already is
        # the configure compiler. No quoting: file paths ride VERBATIM as
        # one KEY=VAL argument; the CXX-vs-C pick is a genex over the
        # recorded LINKER_LANGUAGEs so link_libraries may run later.
        if(CMAKE_CXX_COMPILER AND MED)
            list(APPEND _entries
                "${_name}=$<IF:$<IN_LIST:CXX,$<TARGET_GENEX_EVAL:${MED},$<TARGET_PROPERTY:${MED},POLYORCH_RUST_LINK_LANGS>>>,${CMAKE_CXX_COMPILER},${CMAKE_C_COMPILER}>")
        elseif(CMAKE_CXX_COMPILER)
            list(APPEND _entries "${_name}=${CMAKE_CXX_COMPILER}")
        else()
            list(APPEND _entries "${_name}=${CMAKE_C_COMPILER}")
        endif()
    endif()
    if(_runner)
        list(APPEND _entries "${_runner}")
    endif()
    set(${OUT} "${_entries}" PARENT_SCOPE)
endfunction()

# ------------------------------------------------------- test / run / clean ---

# Internal: the cargo target directory all wrappers share: the BASE_DIR
# override when given, else .cargo-target under the build directory. One
# definition so clean can never drift from what build/test actually wrote.
function(_polyorch_rust_target_dir OUT BASE_OVERRIDE)
    if(BASE_OVERRIDE)
        set(${OUT} "${BASE_OVERRIDE}" PARENT_SCOPE)
    else()
        set(${OUT} "${CMAKE_BINARY_DIR}/.cargo-target" PARENT_SCOPE)
    endif()
endfunction()

# polyorch_rust_test(PACKAGE <p> [NAME <t>] [MANIFEST <path>] [ALL] [ARGS ...]
#                    [BASE_DIR <td>] [FOLDER <ide>]
#                    [CTEST [CTEST_NAME <n>] [CTEST_LABELS <l>]
#                         [CTEST_WORKING_DIRECTORY <d>] [CTEST_SKIP_RETURN_CODE <c>]])
# Registers a custom target running `cargo test --package P`. NAME defaults to
# `<p>-rusttest`. ALL adds it to the default target set. ARGS are appended
# verbatim (cargo treats them as filter / harness arguments). CTEST also adds a
# ctest entry consuming the SAME built command vector as the button (single
# source -- the divergence this kw exists to prevent is unimplementable by
# construction). Prefixed keywords only: bare NAME would collide with the
# button-name kw in the same cmake_parse_arguments call (overwrite = silent
# button rename, measured review finding). Defaults: CTEST_NAME `<p>-test`,
# CTEST_LABELS `rust`, CTEST_WORKING_DIRECTORY = manifest parent (cargo's
# .cargo/config.toml up-walk from CWD, corr's contract; caller overrides --
# the MediaServo lanes pass their workspace root), CTEST_SKIP_RETURN_CODE only
# when passed (77-on-missing-tool is a consumer posture, not cargo truth).
# add_test has NO VERBATIM form (the keyword lands as a literal test argument,
# measured cmake 4.4.4) -- the raw shared list is the right shape.
# Like build, the
# rule is not written as ALL by default and the target only tests at build
# time, never at configure time.
function(polyorch_rust_test)
    set(_opts ALL CTEST)
    set(_one PACKAGE NAME MANIFEST BASE_DIR FOLDER TARGET
        CTEST_NAME CTEST_LABELS CTEST_WORKING_DIRECTORY CTEST_SKIP_RETURN_CODE)
    set(_multi ARGS)
    cmake_parse_arguments(PARSE_ARGV 0 T "${_opts}" "${_one}" "${_multi}")
    if(T_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_test: unknown args: ${T_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(T_PACKAGE)
    _polyorch_rust_require_setup(polyorch_rust_test)

    set(_name "${T_NAME}")
    if(NOT _name)
        set(_name "${T_PACKAGE}-rusttest")
    endif()
    _polyorch_rust_target_dir(_td "${T_BASE_DIR}")
    set(_argv test --package "${T_PACKAGE}")
    if(T_MANIFEST)
        list(APPEND _argv --manifest-path "${T_MANIFEST}")
    endif()
    list(APPEND _argv --target-dir "${_td}")
    # WP5/WP5b: route cargo test through the consumed cross triple too. No
    # mediator here, so the entries are configure-time literals (the
    # default linker picks C++ over C when the CXX language is enabled).
    # Built test binaries EXECUTE under the forwarded RUNNER automatically.
    # T-G2 probe (2026-10-12): the wasm family breaks this routing -- cargo
    # test --target=wasm32 builds test harnesses as .wasm modules and then
    # EXECUTES them on the host (Exec format error, os error 8, measured);
    # wasm has no RUNNER plane here to save it. Family routing: wasm triples
    # test on the HOST (the crate compiles for host; the web-lane mirror
    # tests are host tests by design), everything else keeps cross routing.
    set(_test_triple "${POLYORCH_RUST_CARGO_TARGET}")
    if(_test_triple)
        _polyorch_rust_triple_family("${_test_triple}" _test_fam)
        if(_test_fam STREQUAL "wasm")
            set(_test_triple "")
        endif()
    endif()
    set(_fwd_env "")
    set(_lnk_env "")
    if(_test_triple)
        list(APPEND _argv "--target=${_test_triple}")
        _polyorch_rust_forward_env(TRIPLE "${_test_triple}"
            OUT_ENV _fwd_env)
        _polyorch_rust_forward_env(TRIPLE "${POLYORCH_RUST_HOST_TARGET}"
            OUT_ENV _fwd_env_host)
        set(_fwd_env "${_fwd_env_host};${_fwd_env}")
        _polyorch_rust_linker_entries("" _lnk_env)
    else()
        _polyorch_rust_forward_env(TRIPLE "${POLYORCH_RUST_HOST_TARGET}"
            OUT_ENV _fwd_env)
    endif()
    if(T_ARGS)
        list(APPEND _argv ${T_ARGS})
    endif()
    _polyorch_rust_command(_cmd SUBCOMMAND ${_argv}
        ENV "${_fwd_env}" "${_lnk_env}")
    set(_all "")
    if(T_ALL)
        set(_all ALL)
    endif()

    _polyorch_rust_uterm(_uterm)
    add_custom_target("${_name}" ${_all} COMMAND ${_cmd}
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
        COMMENT "cargo test ${T_PACKAGE}"
        ${_uterm}
        VERBATIM)
    # IDE parity: with TARGET <handle> the test node mounts the same display
    # files as the build mediator (breakpoint workflow entry symmetry).
    if(T_TARGET)
        _polyorch_rust_apply_target_prefix(_tt "${T_TARGET}")
        _polyorch_rust_mount_verb_targets("${_tt}" "${_name}")
    endif()
    set(_fold "${T_FOLDER}")
    if(NOT _fold)
        set(_fold "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()
    if(NOT _fold)
        cmake_path(RELATIVE_PATH CMAKE_CURRENT_LIST_DIR
            BASE_DIRECTORY "${CMAKE_SOURCE_DIR}" OUTPUT_VARIABLE _fold)
    endif()
    set_target_properties("${_name}" PROPERTIES FOLDER "${_fold}")

    if(T_CTEST)
        set(_tn "${T_CTEST_NAME}")
        if(NOT _tn)
            set(_tn "${T_PACKAGE}-test")
        endif()
        set(_cwd "${T_CTEST_WORKING_DIRECTORY}")
        if(NOT _cwd)
            if(T_MANIFEST)
                get_filename_component(_cwd "${T_MANIFEST}" DIRECTORY)
            else()
                set(_cwd "${CMAKE_CURRENT_SOURCE_DIR}")
            endif()
        endif()
        set(_labs "${T_CTEST_LABELS}")
        if(NOT _labs)
            set(_labs "rust")
        endif()
        # The vector ${_cmd} IS the button's command -- no second assembly.
        add_test(NAME "${_tn}" COMMAND ${_cmd})
        # values QUOTED at the call itself: a list-valued LABELS ("a;b") must
        # stay one argument (flattened via an unquoted variable it breaks the
        # property-pair count -- measured).
        if(DEFINED T_CTEST_SKIP_RETURN_CODE)
            set_tests_properties("${_tn}" PROPERTIES
                WORKING_DIRECTORY "${_cwd}" LABELS "${_labs}"
                SKIP_RETURN_CODE "${T_CTEST_SKIP_RETURN_CODE}")
        else()
            set_tests_properties("${_tn}" PROPERTIES
                WORKING_DIRECTORY "${_cwd}" LABELS "${_labs}")
        endif()
    endif()
endfunction()

# polyorch_rust_run(TARGET <imported> [FOLDER <ide>] [WORKING_DIRECTORY <dir>])
# Registers `run-<TARGET>` that executes the imported artifact directly --
# deliberately not `cargo run`: the artifact path is already known, and one
# less cargo invocation keeps the rule set free of build/cargo overlap
# (ponytail: add cargo-run passthrough flags only when feature-gated runs
# actually need them). If the matching <TARGET>-cargo mediator exists it is
# wired as a dependency, so building run-<TARGET> builds the binary first.
# WORKING_DIRECTORY runs the button in <dir> through the native
# add_custom_target kwarg -- the house idiom of every run face here
# (python :241, example-run :96, this face since the examples-ide round);
# unset = the generator's build-directory default, command byte-unchanged.
function(polyorch_rust_run)
    set(_one TARGET FOLDER WORKING_DIRECTORY)
    cmake_parse_arguments(PARSE_ARGV 0 R "GUI" "${_one}" "")
    if(R_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_run: unknown args: ${R_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(R_TARGET)
    _polyorch_rust_apply_target_prefix(R_TARGET "${R_TARGET}")
    _polyorch_rust_require_setup(polyorch_rust_run)
    if(NOT TARGET "${R_TARGET}")
        message(FATAL_ERROR
            "polyorch_rust_run: no such target '${R_TARGET}' "
            "(register it with polyorch_rust_build first)")
    endif()
    # R3: a LIB handle is an rlib -- there is nothing to execute. The
    # $<TARGET_FILE> the run rule carries would expand empty on an INTERFACE
    # target and die at generate time with a far worse message; fail here.
    if(TARGET "${R_TARGET}-build")
        get_target_property(_rkind "${R_TARGET}-build" POLYORCH_RUST_KIND)
        if(_rkind STREQUAL "lib")
            message(FATAL_ERROR
                "polyorch_rust_run: '${R_TARGET}' is an rlib (LIB) handle -- "
                "libraries do not run; consumers order the '${R_TARGET}-build' "
                "mediator and read its POLYORCH_RUST_LIB property")
        endif()
    endif()
    # WP5b: a cross-routed binary cannot execute natively; prefix the
    # emulator (CMake's own CROSSCOMPILING_EMULATOR convention, the run()
    # counterpart of the CARGO_TARGET_<TUP>_RUNNER the build rule carries).
    set(_emu "")
    if(POLYORCH_RUST_CARGO_TARGET AND CMAKE_CROSSCOMPILING_EMULATOR)
        set(_emu ${CMAKE_CROSSCOMPILING_EMULATOR})
    endif()
    # T-H9 GUI: the display-probe chain the manual run buttons had (the
    # debug preset's dual-state handed the button to run() WITHOUT it --
    # live catch: the vscode-server tree carries no DISPLAY while this
    # host's :0 socket exists, and the direct exec died in winit). The
    # probe rides exec time; the emulator branch keeps its own display
    # semantics (a forced :0 would be wrong inside the emulator).
    # WORKING_DIRECTORY guard, same shape as polyorch_example_run: unset
    # must leave both add_custom_target calls byte-identical to the
    # pre-kwarg shape (leg C discipline).
    set(_wdir "")
    if(R_WORKING_DIRECTORY)
        set(_wdir WORKING_DIRECTORY "${R_WORKING_DIRECTORY}")
    endif()
    if(R_GUI AND NOT _emu)
        _polyorch_gui_probe_script(_probe)
        add_custom_target("${R_TARGET}-run"
            COMMAND ${CMAKE_COMMAND} -E env sh -c "${_probe}" $<TARGET_FILE:${R_TARGET}>
            ${_wdir}
            USES_TERMINAL
            VERBATIM
            COMMENT "run ${R_TARGET} (GUI display-probe chain)")
    else()
        add_custom_target("${R_TARGET}-run"
            COMMAND ${_emu} $<TARGET_FILE:${R_TARGET}>
            ${_wdir}
            COMMENT "run $<TARGET_FILE:${R_TARGET}>")
    endif()
    # IDE parity with the build mediator: the run node carries the same
    # display files (the future debug workflow opens sources right where it
    # launches). Stamps ride the handle (MANIFEST/PACKAGE) and the mediator
    # (CRATE, falling back to PACKAGE when they differ nothing to mount).
    _polyorch_rust_mount_verb_targets("${R_TARGET}" "${R_TARGET}-run")
    # Ordering edge: the run node builds first (latent bug: _med was never
    # defined here, so this edge silently never attached). The mediator is
    # the <handle>-build convention; import-route handles have none, and
    # an import needs no build edge anyway.
    if(TARGET "${R_TARGET}-build")
        add_dependencies("${R_TARGET}-run" "${R_TARGET}-build")
    endif()
    _polyorch_vscode_debug_gate(RUST _dbg_on)
    if(_dbg_on)
        _polyorch_rust_debug_register("${R_TARGET}")
    endif()
    set(_fold "${R_FOLDER}")
    if(NOT _fold)
        set(_fold "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()
    if(NOT _fold)
        cmake_path(RELATIVE_PATH CMAKE_CURRENT_LIST_DIR
            BASE_DIRECTORY "${CMAKE_SOURCE_DIR}" OUTPUT_VARIABLE _fold)
    endif()
    set_target_properties("${R_TARGET}-run" PROPERTIES FOLDER "${_fold}")
endfunction()

# polyorch_rust_clean([NAME <t>] [BASE_DIR <td>] [FOLDER <ide>]
#                     [PACKAGE <crate> MANIFEST <path/Cargo.toml>])
# Two forms, both never-automatic (rule 0: `make all` must never wipe).
# Whole face (no PACKAGE): deletes the isolated cargo target-dir. The
# isolation is the whole point: wiping that directory IS a full cargo clean,
# with no toolchain present and no cargo.toml walked.
# PACKAGE form: `cargo clean --package <crate>` scoped to one crate, run
# through the sanctioned wrapper (_polyorch_rust_command: the same six-var
# strip + route PATH prefix as the build/test buttons -- no env duplication,
# no PATH guessing; `cargo clean` compiles nothing so no ENV forwarding).
# WORKING_DIRECTORY is the manifest's parent so cargo's up-walk finds the
# workspace .cargo/config.toml block (corr: cargo-clean_<target> buttons,
# Corrosion.cmake -- lib+bin buttons of one package deliberately run the
# SAME -p command; `cargo clean -p` covers rlib+exe alike). Requires the
# detected cargo; the isolation story only covers the whole-face form.
function(polyorch_rust_clean)
    set(_one NAME BASE_DIR FOLDER PACKAGE MANIFEST)
    cmake_parse_arguments(PARSE_ARGV 0 C "" "${_one}" "")
    if(C_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_clean: unknown args: ${C_UNPARSED_ARGUMENTS}")
    endif()
    # N3 + symmetric guard: a lone keyword of the pair is always a mistake
    # (name-only cannot locate the member; manifest-only would be silently
    # ignored by the whole-face form).
    if(C_PACKAGE AND NOT C_MANIFEST)
        message(FATAL_ERROR "polyorch_rust_clean: PACKAGE requires MANIFEST (a workspace member cannot be cleaned by name alone; a cwd fallback would duplicate the build/test manifest logic)")
    endif()
    if(C_MANIFEST AND NOT C_PACKAGE)
        message(FATAL_ERROR "polyorch_rust_clean: MANIFEST without PACKAGE is inert (the whole-face form never reads a manifest)")
    endif()
    set(_name "${C_NAME}")
    if(NOT _name)
        set(_name rust-clean)
    endif()
    _polyorch_rust_target_dir(_td "${C_BASE_DIR}")
    if(C_PACKAGE)
        get_filename_component(_mdir "${C_MANIFEST}" DIRECTORY)
        set(_argv clean --package "${C_PACKAGE}"
            --manifest-path "${C_MANIFEST}" --target-dir "${_td}")
        _polyorch_rust_command(_cmd SUBCOMMAND ${_argv})
        _polyorch_rust_uterm(_uterm)
        add_custom_target("${_name}"
            COMMAND ${_cmd}
            WORKING_DIRECTORY "${_mdir}"
            COMMENT "cargo clean -p ${C_PACKAGE} (${_td})"
            ${_uterm}
            VERBATIM)
    else()
        add_custom_target("${_name}"
            COMMAND ${CMAKE_COMMAND} -E rm -rf "${_td}"
            COMMENT "removing cargo target directory ${_td}")
    endif()
    set(_fold "${C_FOLDER}")
    if(NOT _fold)
        set(_fold "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()
    if(NOT _fold)
        cmake_path(RELATIVE_PATH CMAKE_CURRENT_LIST_DIR
            BASE_DIRECTORY "${CMAKE_SOURCE_DIR}" OUTPUT_VARIABLE _fold)
    endif()
    set_target_properties("${_name}" PROPERTIES FOLDER "${_fold}")

endfunction()


# ---------------------------------------------------------------- install ---

# Internal: pure staging plan for ONE rust handle of
# polyorch_rust_install. Inputs: the artifact-kind triplet (KIND + TRIPLE
# family + HANDLE), the PREFIX to fold in front of every destination,
# destination overrides, caller-supplied default permission sets
# (EXEC_PERMS / FILE_PERMS), a flat PERMISSIONS override, per-call
# COMPONENT / CONFIGURATIONS pass-through, the configure-time
# IMPLIB_FILE literal of a windows-family shared handle and the
# PUBLIC_HEADER list (HEADERS + optional DEST_INCLUDE). OUT_ROWS
# receives one row per staged file in emission order (main artifact,
# import library, headers):
#
#   <file-expr>|<destination>|<perms>|<component>|<configs>|<stub>[|<tag>]
#
# Fields are |-joined; multi-value fields are SPACE-joined, so a row may
# never contain ';' or '|' (a path with either is unsupported -- same
# encoding contract as the copy plan). The optional 7th field is an
# install-shape tag the executor dispatches on (SR5): RENAME=<name> |
# LINKCODE=<script> | CODE=<script> | DIR. A tag-free row stays exactly
# 6 fields and today's install(FILES) shape -- the table lock keeps
# every legacy row byte-identical. The stub field carries the '%'-
# joined lines the EXPORT replay file gains for this row ('' for header
# rows); ${_POLYORCH_RUST_ROOT} and $<TARGET_FILE_NAME:...> ride through
# as literal text, resolved later by file(GENERATE) / include. Kind
# defaults mirror the landed shape: bin -> runtime dest (bin), static
# -> archive dest (lib), shared -> runtime dest on the msvc/gnu
# families (the dll is the RUNTIME artifact, corr:1463-1576) else
# library dest (lib), implib -> archive dest, headers -> include dest
# (include/). The INTERFACE_INCLUDE_DIRECTORIES stub line is appended
# to the MAIN row of a static/shared handle when HEADERS are given --
# a bin consumer links nothing to compile against. Unknown KIND or
# unknown TRIPLE FATAL (the triple-family identity).
function(_polyorch_rust_install_plan)
    # CMP0174 NEW: PREFIX is omitted on default-layout installs; the unset
    # vs empty distinction never mattered downstream (if(A_PREFIX) either
    # way), but the author warning fired on every rust-bindings configure.
    if(POLICY CMP0174)
      cmake_policy(SET CMP0174 NEW)
    endif()
    set(_one TRIPLE KIND HANDLE PREFIX RUNTIME_DESTINATION ARCHIVE_DESTINATION
        LIBRARY_DESTINATION DEST_INCLUDE COMPONENT IMPLIB_FILE OUT_ROWS
        SOVERSION VERSION STUB_NAME CRATE STRIP_TOOL)
    set(_multi EXEC_PERMS FILE_PERMS PERMISSIONS CONFIGURATIONS HEADERS)
    cmake_parse_arguments(PARSE_ARGV 0 A "" "${_one}" "${_multi}")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "_polyorch_rust_install_plan unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TRIPLE A_KIND A_HANDLE A_OUT_ROWS)
    if(NOT A_KIND MATCHES "^(bin|static|shared|example)$")
        message(FATAL_ERROR
            "polyorch_rust: install-plan KIND must be bin|static|shared|example, got '${A_KIND}'")
    endif()
    _polyorch_rust_triple_family("${A_TRIPLE}" _fam)

    set(_dr bin)
    if(A_RUNTIME_DESTINATION)
        set(_dr "${A_RUNTIME_DESTINATION}")
    endif()
    set(_da lib)
    if(A_ARCHIVE_DESTINATION)
        set(_da "${A_ARCHIVE_DESTINATION}")
    endif()
    set(_dl lib)
    if(A_LIBRARY_DESTINATION)
        set(_dl "${A_LIBRARY_DESTINATION}")
    endif()
    set(_di include)
    if(A_DEST_INCLUDE)
        set(_di "${A_DEST_INCLUDE}")
    endif()

    # The landed permission defaults (corr:1448/1477) live here so bare
    # calls get them; callers may pass their own sets. A flat
    # PERMISSIONS override replaces BOTH sets on every row (the reference
    # parses per-type PERMISSIONS blocks, corr:1403-1441; the flat form is
    # the documented PolyOrch shape -- ledger deviation).
    string(JOIN " " _pe ${A_EXEC_PERMS})
    if(_pe STREQUAL "")
        set(_pe "OWNER_READ OWNER_WRITE GROUP_READ WORLD_READ OWNER_EXECUTE GROUP_EXECUTE WORLD_EXECUTE")
    endif()
    string(JOIN " " _pf ${A_FILE_PERMS})
    if(_pf STREQUAL "")
        set(_pf "OWNER_READ OWNER_WRITE GROUP_READ WORLD_READ")
    endif()
    if(A_PERMISSIONS)
        string(JOIN " " _pf ${A_PERMISSIONS})
        set(_pe "${_pf}")
    endif()
    string(JOIN " " _cfgs ${A_CONFIGURATIONS})
    set(_comp "${A_COMPONENT}")
    set(_pre "${A_PREFIX}")
    set(_h "${A_HANDLE}")
    # SR5 P2: STUB_NAME is the name the replay stub registers (NAMESPACE /
    # alias shape). It defaults to the handle, which keeps every legacy
    # stub line byte-identical (hard-negative pin: t-rust-install-export).
    set(_sn "${A_HANDLE}")
    if(A_STUB_NAME)
        set(_sn "${A_STUB_NAME}")
    endif()

    if(A_KIND STREQUAL "bin" OR A_KIND STREQUAL "example")
        set(_d "${_dr}")
        set(_perm "${_pe}")
        set(_add "add_executable(${_sn} IMPORTED GLOBAL)")
    elseif(A_KIND STREQUAL "static")
        set(_d "${_da}")
        set(_perm "${_pf}")
        set(_add "add_library(${_sn} STATIC IMPORTED GLOBAL)")
    else()
        if(_fam MATCHES "^(msvc|gnu)$")
            set(_d "${_dr}")      # the dll is the RUNTIME artifact
        else()
            set(_d "${_dl}")      # .so / .dylib
        endif()
        set(_perm "${_pe}")
        set(_add "add_library(${_sn} SHARED IMPORTED GLOBAL)")
    endif()
    set(_fd "${_pre}${_d}")

    # --- SR5 P1: install(TARGETS)-equivalent version triple ------------------
    # cmake's documented semantics (VERSION property help): a missing
    # VERSION/SOVERSION side takes the other's value; the real file is
    # <name>.<VERSION>, an intermediate <name>.<SOVERSION> link exists when
    # the two differ, the dev link <name> always. Names are literal (the
    # frozen artifact-name table via CRATE), so RENAME/link/strip legs need
    # no genex gymnastics. msvc|gnu|wasm families: FATAL (no soname chain
    # to version). ponytail: macOS emits cmake's file/symlink SHAPES only --
    # the dylib's embedded install_name / compat-current version fields are
    # NOT rewritten (mac consumers stay the documented P2 backlog).
    set(_vreal "")
    if(NOT "${A_SOVERSION}" STREQUAL "" OR NOT "${A_VERSION}" STREQUAL "")
        if(NOT A_KIND STREQUAL "shared")
            message(FATAL_ERROR
                "polyorch_rust: install-plan SOVERSION/VERSION requires KIND shared, got '${A_KIND}'")
        endif()
        if(NOT _fam MATCHES "^(elf|macho)$")
            message(FATAL_ERROR
                "polyorch_rust: install-plan SOVERSION/VERSION supports elf|macho only (family '${_fam}' has no soname chain)")
        endif()
        foreach(_vv A_SOVERSION A_VERSION)
            if(NOT "${${_vv}}" STREQUAL "" AND NOT "${${_vv}}" MATCHES "^[0-9]+(\\.[0-9]+)*$")
                message(FATAL_ERROR
                    "polyorch_rust: install-plan version '${${_vv}}' is not digits-and-dots")
            endif()
        endforeach()
        if(NOT A_CRATE)
            message(FATAL_ERROR
                "polyorch_rust: install-plan SOVERSION/VERSION needs CRATE (the literal artifact name the chain is spelled from)")
        endif()
        _polyorch_rust_artifact_names(TRIPLE "${A_TRIPLE}" KIND shared
            CRATE "${A_CRATE}" FILE_OUT _fname)
        set(_vm "${A_SOVERSION}")
        set(_vp "${A_VERSION}")
        if(_vm STREQUAL "")
            set(_vm "${_vp}")
        endif()
        if(_vp STREQUAL "")
            set(_vp "${_vm}")
        endif()
        if(_fam STREQUAL "macho")
            get_filename_component(_vstem "${_fname}" NAME_WE)
            get_filename_component(_vext "${_fname}" LAST_EXT)
            set(_vreal "${_vstem}.${_vp}${_vext}")
            set(_vmid "${_vstem}.${_vm}${_vext}")
        else()
            set(_vreal "${_fname}.${_vp}")
            set(_vmid "${_fname}.${_vm}")
        endif()
    endif()

    set(_vloc "$<TARGET_FILE_NAME:${_h}>")
    if(_vreal)
        set(_vloc "${_vreal}")
    endif()
    set(_stub "${_add}%set_target_properties(${_sn} PROPERTIES IMPORTED_LOCATION     \"\${_POLYORCH_RUST_ROOT}/${_fd}/${_vloc}\")")
    if(A_HEADERS AND NOT A_KIND MATCHES "^(bin|example)$")
        string(APPEND _stub "%set_target_properties(${_sn} PROPERTIES INTERFACE_INCLUDE_DIRECTORIES \"\${_POLYORCH_RUST_ROOT}/${_pre}${_di}\")")
    endif()
    if(_vreal)
        string(JOIN "|" _row "$<TARGET_FILE:${_h}>" "${_fd}" "${_perm}" "${_comp}" "${_cfgs}" "${_stub}" "RENAME=${_vreal}")
    else()
        string(JOIN "|" _row "$<TARGET_FILE:${_h}>" "${_fd}" "${_perm}" "${_comp}" "${_cfgs}" "${_stub}")
    endif()
    set(_rows "${_row}")

    # SR5 P7: --strip does NOT reach install(FILES) rows (measured on cmake
    # 3.31.8 and 4.4.4: debug sections survive a --strip install), so a
    # STRIP_TOOL given by the caller emits an install(CODE) leg after the
    # shared copy row, honoring CMAKE_INSTALL_DO_STRIP at install time.
    # Windows families get no legs (the tool caller documents the posture).
    if(A_STRIP_TOOL AND A_KIND STREQUAL "shared")
        if(_fam STREQUAL "macho")
            set(_sflags "-x")
        else()
            set(_sflags "--strip-unneeded")
        endif()
        string(JOIN "|" _srow "" "${_fd}" "${_perm}" "${_comp}" "${_cfgs}" "" "CODE=if(CMAKE_INSTALL_DO_STRIP)
get_filename_component(_polyorch_strip_dir \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_fd}\" ABSOLUTE)
execute_process(COMMAND \"${A_STRIP_TOOL}\" ${_sflags} \"\${_polyorch_strip_dir}/${_vloc}\")
endif()")
        list(APPEND _rows "${_srow}")
    endif()

    # SR5 P1 symlinks: install(FILES) has NO SYMLINK keyword (measured
    # against the cmake 3.31.8 and 4.4.4 install-command help; the plan
    # sketch assumed it), so each name-link is an install-time
    # file(REMOVE)+file(CREATE_LINK SYMBOLIC) leg -- REMOVE first keeps a
    # re-install idempotent across version bumps.
    if(_vreal)
        if(NOT _vm STREQUAL _vp)
            string(JOIN "|" _lrow "${_vmid}" "${_fd}" "${_perm}" "${_comp}" "${_cfgs}" "" "LINKCODE=get_filename_component(_polyorch_link_dir \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_fd}\" ABSOLUTE)
file(REMOVE \"\${_polyorch_link_dir}/${_vmid}\")
file(CREATE_LINK \"${_vreal}\" \"\${_polyorch_link_dir}/${_vmid}\" SYMBOLIC)")
            list(APPEND _rows "${_lrow}")
            set(_vdevt "${_vmid}")
        else()
            set(_vdevt "${_vreal}")
        endif()
        string(JOIN "|" _lrow "${_fname}" "${_fd}" "${_perm}" "${_comp}" "${_cfgs}" "" "LINKCODE=get_filename_component(_polyorch_link_dir \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_fd}\" ABSOLUTE)
file(REMOVE \"\${_polyorch_link_dir}/${_fname}\")
file(CREATE_LINK \"${_vdevt}\" \"\${_polyorch_link_dir}/${_fname}\" SYMBOLIC)")
        list(APPEND _rows "${_lrow}")
    endif()

    if(A_KIND STREQUAL "shared" AND A_IMPLIB_FILE)
        # The implib path is a configure-time literal written by
        # polyorch_rust_build, so NAME extraction is lexical, not a
        # genex parse (the pre-WP8 function did the same).
        get_filename_component(_ibn "${A_IMPLIB_FILE}" NAME)
        set(_ifd "${_pre}${_da}")
        string(JOIN "|" _irow "${A_IMPLIB_FILE}" "${_ifd}" "${_pf}" "${_comp}" "${_cfgs}" "set_target_properties(${_sn} PROPERTIES IMPORTED_IMPLIB     \"\${_POLYORCH_RUST_ROOT}/${_ifd}/${_ibn}\")")
        list(APPEND _rows "${_irow}")
    endif()

    foreach(_hdr IN LISTS A_HEADERS)
        string(JOIN "|" _hrow "${_hdr}" "${_pre}${_di}" "${_pf}" "${_comp}" "${_cfgs}" "")
        list(APPEND _rows "${_hrow}")
    endforeach()

    set(${A_OUT_ROWS} "${_rows}" PARENT_SCOPE)
endfunction()
# polyorch_rust_install(TARGETS <handle[=alias]>...
#   [EXPORT <name> [NAMESPACE <ns::>] [SUITE_VERSION <v>] [COMPATIBILITY <mode>]
#     [COMPONENTS "name=h1 h2"...]]
#   [PREFIX <dir>]
#   [RUNTIME_DESTINATION <dir>] [ARCHIVE_DESTINATION <dir>] [LIBRARY_DESTINATION <dir>]
#   [PERMISSIONS <perm>...] [COMPONENT <name>] [CONFIGURATIONS <cfg>...]
#   [PUBLIC_HEADER <file>...] [GLOB_HEADERS <dir> [PATTERN <glob>]]
#   [HEADERS_DIRECTORY <dir> [DESTINATION <rel>]]
#   [SOVERSION <major>] [VERSION <major.minor.patch>] [STRIP]
#   [STALE_GLOB <pattern>]
# Installs the cargo artifacts behind previously-registered rust handles
# (binaries to <dir>bin/, archives and unix shared libs to <dir>lib/; a
# Windows-family dll stages to <dir>bin/ as its RUNTIME part with its
# import library beside the archives). macOS note: a dylib installs to
# <dir>lib/ like the ELF .so, but its embedded install_name still points
# into the build tree -- rewriting it (and staging Windows runtime dlls
# next to consumer exes) is the P2 backlog, not this function.
#
# The three <KIND>_DESTINATION keywords override one default each
# (prefix-relative; the stub resolves destinations against its own
# directory, so overrides stay consumer-correct). PERMISSIONS is a FLAT
# override of both default sets -- unlike the reference's per-type
# blocks (corr:1403-1441, ledgered); without it the runtime artifacts
# keep OWNER/EXEC bits and the archives/headers are plain files
# (corr:1448/1477). COMPONENT stamps one component name on every
# install rule of the call (cmake --install --component <name>); it is
# a PolyOrch extension -- the pinned reference has NO component
# mechanism (grep-verified absent from corr:1338-1678). CONFIGURATIONS
# gates every rule the same way install()'s own keyword does; per-
# CONFIGURATION MULTI-CONFIG STAGING of the replay stub remains the
# documented seam (the stub carries one location per handle, the
# pre-WP8 shape -- gate one configuration per install invocation until
# an MC stub is built). PUBLIC_HEADER installs each FILE flat under
# <dir>include/ (no directory tree is preserved -- the reference walks
# INTERFACE_INCLUDE_DIRECTORIES/file-sets, corr:1632-1670, not ported)
# and appends an INTERFACE_INCLUDE_DIRECTORIES line to every
# static/shared replay entry so the header is consumer-visible.
#
# EXPORT <name> additionally writes <name>-rust.cmake through
# file(GENERATE): a replay stub that recreates every handle as an
# IMPORTED GLOBAL target with its location rebuilt at include time
# relative to the stub's own directory, and installs it to
# <dir>lib/cmake/<name>/ together with a generated <name>Config.cmake
# wrapper. The consumer side is a plain include():
#
#   include(<prefix>/lib/cmake/<name>/<name>-rust.cmake)
#   target_link_libraries(my-app PRIVATE dash_ed)
#
# or, as the fixture chain of t-rust-install-export consumes it,
#
#   find_package(<name> CONFIG REQUIRED)   # via CMAKE_PREFIX_PATH
#
# The reference relies on the user's own Config file to define
# PACKAGE_PREFIX_DIR before including <export>Corrosion.cmake
# (corr:1536); PolyOrch emits both files, the wrapper setting
# PACKAGE_PREFIX_DIR (unused by the self-locating stub, kept for the
# convention) and including the stub beside it. The root-package half
# (PolyOrch's own install/export chain) stays blocked-on-host.
# STATIC handles re-attach their probed INTERFACE_LINK_LIBRARIES /
# INTERFACE_LINK_DIRECTORIES into the stub as literal lists -- without
# them a C consumer of the installed .a cannot resolve the system libs
# the native-static-libs probe found (t-rust-install-e2e asserts both
# sides: the consumer links, and the same consumer FAILS to link when
# the stub copy has those lines stripped).
#
# PREFIX <dir> relocates the whole staged layout (bin/, lib/,
# lib/cmake/<name>) under one relative directory beside the install
# prefix; the stub travels with the tree because it resolves paths from
# its own location. One call per EXPORT name: the stub file is written
# whole, not appended (the reference makes the same assumption,
# corr:1389). Single-config only -- the artifact paths are the
# configure-time-resolved profile directories, no per-CONFIG matrix.
#
# Shape source: the reference's install rules (corr:1451-1604) -- the
# per-artifact install(FILES $<TARGET_FILE:t>) staging and the
# generated-imported-file idea of its export block. The install(EXPORT)
# / install(TARGETS EXPORT) machinery around it is NOT ported (the
# reference's own install(EXPORT ...) leg is a FATAL at
# corr:1673-1674); the replay stub remains the single export mechanism
# (port plan G1 ruling).
#
# SR5 install-face primitives (all additive; a call without any of them
# emits byte-identical rules and stub text -- pinned by t-rust-installplan
# row locks and the t-rust-installplan-export snapshot):
#
# P1 SOVERSION/VERSION (shared handles only -- any other kind in TARGETS
#   is FATAL; msvc|gnu|wasm families FATAL): install(TARGETS)-equivalent
#   version triple for the foreign cargo file. cmake semantics: the
#   missing side takes the other's value; the real file lands as
#   <artifact>.<VERSION> (RENAME row), an intermediate <artifact>.<SOVERSION>
#   link when the two differ, and the dev link <artifact> always. Links are
#   install-time file(CREATE_LINK SYMBOLIC) legs -- install(FILES) has no
#   SYMLINK keyword (measured against cmake 3.31.8 + 4.4.4 help). macOS
#   emits cmake's dylib file/symlink SHAPES (libfoo.<V>.dylib + links) but
#   does NOT rewrite the embedded install_name (P2 backlog, same clause as
#   the note above).
# P2 EXPORT extended: NAMESPACE prefixes the imported names registered by
#   the stub; TARGETS entries accept handle=alias pairs (split at the FIRST
#   '='; the handle side keeps the *_POLYORCH_TARGET_PREFIX rules, the
#   alias is domain-free by ruling N1 -- the stub registers ns+alias).
#   COMPONENTS <"name=h1 h2">... partitions the exported handles into
#   per-component replay stubs (<export>-rust-<name>.cmake); the Config
#   dispatches on <export>_FIND_COMPONENTS and sets <export>_<c>_FOUND;
#   plain find_package keeps the single full stub (byte-stable). Every
#   listed handle must be in TARGETS (FATAL), one component per handle
#   (FATAL on duplicates); COMPONENTS/NAMESPACE without EXPORT are FATAL.
#   The singular COMPONENT kw above is untouched (it stamps destinations).
# P3 ConfigVersion: EXPORT additionally requires SUITE_VERSION <v> AND
#   COMPATIBILITY <mode> (both FATAL-mandatory; versions pass IN -- the
#   supplier never reads Cargo.toml). Emitted via the standard
#   CMakePackageConfigHelpers write_basic_package_version_file and
#   installed beside the stub pair.
# P4 HEADERS_DIRECTORY <dir> [DESTINATION <rel>]: one install(DIRECTORY)
#   leg preserving the tree (recursive; default <dir>include). DESTINATION
#   without HEADERS_DIRECTORY is FATAL. Files copied by the tree leg are
#   invisible to P6 sweeps (documented interaction).
# P5 GLOB_HEADERS <dir> [PATTERN <glob=*.h*>]: configure-time file(GLOB)
#   (non-recursive) expanded into the PUBLIC_HEADER row shape. New files
#   need a reconfigure (same staleness posture as the lane buttons).
# P6 STALE_GLOB <pattern> (opt-in, ruling N3): before the copy rows of the
#   call, one install(CODE) sweep leg per destination touched by file-shape
#   rows: removes pattern-matching files NOT staged by THIS invocation
#   (the keep-manifest is this call's landed names, embedded at configure
#   time -- co-located installs sharing a swept destination must not rely
#   on each other). The leg carries the call's COMPONENT stamp, so it runs
#   exactly when that component installs.
# P7 STRIP: cmake --install --strip demonstrably does not touch
#   install(FILES) rows (measured 3.31.8 + 4.4.4: debug sections survive),
#   and every rust row is a FILES-shape row -- so STRIP emits an
#   install(CODE) leg per shared artifact honoring CMAKE_INSTALL_DO_STRIP
#   at install time. Tool resolution: CMAKE_STRIP if defined, else
#   find_program(strip); neither -> one WARNING per call, no legs (loud,
#   never silent). WINDOWS NOTE: msvc|gnu families ship UNSTRIPPED -- the
#   legs do not exist there (a PE has no --strip-unneeded); given STRIP on
#   a windows-family host triple warns. Cross installs strip with the HOST
#   tool (same host-triple simplification the destination layout already
#   makes).
function(polyorch_rust_install)
    set(_one EXPORT PREFIX RUNTIME_DESTINATION ARCHIVE_DESTINATION
        LIBRARY_DESTINATION COMPONENT LANGUAGE_PRODUCT
        SOVERSION VERSION NAMESPACE SUITE_VERSION COMPATIBILITY
        HEADERS_DIRECTORY DESTINATION GLOB_HEADERS PATTERN STALE_GLOB)
    set(_multi TARGETS PERMISSIONS CONFIGURATIONS PUBLIC_HEADER COMPONENTS)
    cmake_parse_arguments(PARSE_ARGV 0 A "STRIP" "${_one}" "${_multi}")
    if(A_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_install: unknown args: ${A_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(A_TARGETS)

    # ---- SR5 argument guards (before the target walk; script-mode
    #      testable, keeps the t-rust-install-args error identities first) --
    foreach(_kw NAMESPACE COMPONENTS SUITE_VERSION COMPATIBILITY)
        if(A_${_kw} AND NOT A_EXPORT)
            message(FATAL_ERROR
                "polyorch_rust_install: ${_kw} requires EXPORT")
        endif()
    endforeach()
    if(A_DESTINATION AND NOT A_HEADERS_DIRECTORY)
        message(FATAL_ERROR
            "polyorch_rust_install: DESTINATION is only meaningful with HEADERS_DIRECTORY")
    endif()
    if(A_PATTERN AND NOT A_GLOB_HEADERS)
        message(FATAL_ERROR
            "polyorch_rust_install: PATTERN is only meaningful with GLOB_HEADERS")
    endif()
    if(A_STALE_GLOB AND A_STALE_GLOB MATCHES "[;|\"]")
        message(FATAL_ERROR
            "polyorch_rust_install: STALE_GLOB pattern must not contain ';', '|' or '\"'")
    endif()
    if(A_HEADERS_DIRECTORY AND NOT IS_DIRECTORY "${A_HEADERS_DIRECTORY}")
        message(FATAL_ERROR
            "polyorch_rust_install: HEADERS_DIRECTORY '${A_HEADERS_DIRECTORY}' does not exist")
    endif()
    if(A_GLOB_HEADERS)
        if(NOT IS_DIRECTORY "${A_GLOB_HEADERS}")
            message(FATAL_ERROR
                "polyorch_rust_install: GLOB_HEADERS '${A_GLOB_HEADERS}' does not exist")
        endif()
        set(_gpat "*.h*")
        if(A_PATTERN)
            set(_gpat "${A_PATTERN}")
        endif()
        file(GLOB _ghfound "${A_GLOB_HEADERS}/${_gpat}")
        if(NOT _ghfound)
            message(WARNING
                "polyorch_rust_install: GLOB_HEADERS '${A_GLOB_HEADERS}' pattern "
                "'${_gpat}' matched no files (headers must be reconfigured into the glob)")
        endif()
    endif()

    # ---- pass 0: TARGETS entry split (SR5 P2 handle=alias pairs) ----------
    # Aliases ride indexed variables, not a parallel list: a list of empty
    # strings collapses to LENGTH 0 in cmake (measured), which would make
    # the pass-2 GET read an empty list.
    set(_hs "")
    foreach(_e IN LISTS A_TARGETS)
        string(FIND "${_e}" "=" _eq)
        list(LENGTH _hs _hi0)
        if(_eq EQUAL -1)
            list(APPEND _hs "${_e}")
            set(_polyorch_alias_${_hi0} "")
        else()
            string(SUBSTRING "${_e}" 0 "${_eq}" _hd)
            math(EXPR _alx "${_eq} + 1")
            string(SUBSTRING "${_e}" "${_alx}" -1 _al)
            if(_hd STREQUAL "" OR _al STREQUAL "")
                message(FATAL_ERROR
                    "polyorch_rust_install: TARGETS entry '${_e}' splits into an empty handle or alias")
            endif()
            list(APPEND _hs "${_hd}")
            set(_polyorch_alias_${_hi0} "${_al}")
        endif()
    endforeach()

    # Pass 1: validate every handle exists + is ours BEFORE install()
    # rules or the triple guard are touched, so a typo'd list never
    # half-registers and the actionable error wins over the setup guard.
    set(_hsn "")
    set(_kinds "")
    foreach(_h IN LISTS _hs)
        _polyorch_rust_mediator("polyorch_rust_install" "${_h}" _med)
        # PIT-29: the mediator gate resolved the (possibly prefixed) name;
        # mirror it onto the loop var so every later read in the pass and
        # in the plan rows uses the REGISTERED spelling.
        _polyorch_rust_apply_target_prefix(_h "${_h}")
        get_target_property(_pkg "${_h}" POLYORCH_RUST_PACKAGE)
        if(NOT _pkg)
            message(FATAL_ERROR
                "polyorch_rust_install: target '${_h}' is not a PolyOrch rust "
                "import (no POLYORCH_RUST_PACKAGE property)")
        endif()
        # R3: rlibs ship nowhere -- fail loudly rather than let the planner
        # emit a nonsense ARCHIVE row for a non-linkable artifact.
        get_target_property(_ikind "${_med}" POLYORCH_RUST_KIND)
        if(_ikind STREQUAL "lib")
            message(FATAL_ERROR
                "polyorch_rust_install: '${_h}' is an rlib (LIB) handle -- "
                "nothing ships; consumers order the mediator and read "
                "POLYORCH_RUST_LIB")
        endif()
        if((NOT "${A_SOVERSION}" STREQUAL "" OR NOT "${A_VERSION}" STREQUAL "")
           AND NOT _ikind STREQUAL "shared")
            message(FATAL_ERROR
                "polyorch_rust_install: SOVERSION/VERSION applies to shared "
                "handles only -- '${_h}' is kind '${_ikind}'")
        endif()
        list(APPEND _hsn "${_h}")
        list(APPEND _kinds "${_ikind}")
    endforeach()
    if(NOT POLYORCH_RUST_HOST_TARGET)
        message(FATAL_ERROR
            "polyorch_rust_install: call polyorch_rust_setup first "
            "(no host triple to classify the artifact layout by)")
    endif()
    if(A_EXPORT)
        # SR5 P3: the version pair is FATAL-mandatory with EXPORT (ruling
        # MINOR-4: an optional pair would be a silent-skip polarity trap).
        _polyorch_rust_must(A_SUITE_VERSION A_COMPATIBILITY)
    endif()

    # ---- COMPONENTS grammar (SR5 P2): "name=h1 h2" per element -----------
    # ';' is cmake's list separator, so a multi-handle component must arrive
    # as ONE quoted entry with SPACE-separated handles (ruling SR5-M2).
    set(_cg_names "")
    set(_cg_handles "")
    if(A_COMPONENTS)
        set(_cg_all "")
        foreach(_ce IN LISTS A_COMPONENTS)
            string(FIND "${_ce}" "=" _ceq)
            if(_ceq EQUAL -1)
                message(FATAL_ERROR
                    "polyorch_rust_install: COMPONENTS entry '${_ce}' must be name=handle1 handle2")
            endif()
            string(SUBSTRING "${_ce}" 0 "${_ceq}" _cn)
            math(EXPR _cmx "${_ceq} + 1")
            string(SUBSTRING "${_ce}" "${_cmx}" -1 _cm)
            if(NOT _cn MATCHES "^[A-Za-z0-9_.+-]+$")
                message(FATAL_ERROR
                    "polyorch_rust_install: component name '${_cn}' must be [A-Za-z0-9_.+-]+ (it seeds a stub file name)")
            endif()
            string(REGEX REPLACE " +" ";" _cml "${_cm}")
            set(_cmembers "")
            foreach(_m IN LISTS _cml)
                if(_m STREQUAL "")
                    continue()
                endif()
                _polyorch_rust_apply_target_prefix(_m "${_m}")
                if(NOT _m IN_LIST _hsn)
                    message(FATAL_ERROR
                        "polyorch_rust_install: COMPONENTS '${_cn}' lists handle '${_m}' that is not in TARGETS")
                endif()
                if(_m IN_LIST _cg_all)
                    message(FATAL_ERROR
                        "polyorch_rust_install: handle '${_m}' listed in two COMPONENTS (one component per handle)")
                endif()
                list(APPEND _cmembers "${_m}")
                list(APPEND _cg_all "${_m}")
            endforeach()
            if(_cmembers STREQUAL "")
                message(FATAL_ERROR
                    "polyorch_rust_install: COMPONENTS '${_cn}' lists no handles")
            endif()
            list(APPEND _cg_names "${_cn}")
            string(REPLACE ";" "," _cjoined "${_cmembers}")
            list(APPEND _cg_handles "${_cjoined}")
        endforeach()
    endif()

    set(_p "${A_PREFIX}")
    if(_p AND NOT _p MATCHES "/$")
        string(APPEND _p "/")
    endif()
    # corr:1448/1477: archives plain, runtime artifacts plus exec bits.
    set(_exec_perms OWNER_READ OWNER_WRITE GROUP_READ WORLD_READ
                    OWNER_EXECUTE GROUP_EXECUTE WORLD_EXECUTE)
    set(_file_perms OWNER_READ OWNER_WRITE GROUP_READ WORLD_READ)

    # SR5 P7: resolve the strip tool once per call (configure-time).
    set(_strip "")
    _polyorch_rust_triple_family("${POLYORCH_RUST_HOST_TARGET}" _xfam)
    if(A_STRIP)
        if(_xfam MATCHES "^(msvc|gnu)$")
            message(WARNING
                "polyorch_rust_install: STRIP given but family '${_xfam}' ships "
                "unstripped (no CODE legs -- a PE has no --strip-unneeded)")
        elseif(DEFINED CMAKE_STRIP AND NOT "${CMAKE_STRIP}" STREQUAL "")
            set(_strip "${CMAKE_STRIP}")
        else()
            find_program(_polyorch_install_strip NAMES strip)
            if(_polyorch_install_strip)
                set(_strip "${_polyorch_install_strip}")
            else()
                message(WARNING
                    "polyorch_rust_install: STRIP given but no strip tool found "
                    "(CMAKE_STRIP unset, strip not on PATH) -- installing unstripped")
            endif()
        endif()
    endif()

    # Per-call planner pass-through (IMPLIB_FILE joins it per handle).
    set(_extra "")
    foreach(_kw RUNTIME_DESTINATION ARCHIVE_DESTINATION LIBRARY_DESTINATION COMPONENT)
        if(A_${_kw})
            list(APPEND _extra "${_kw}" "${A_${_kw}}")
        endif()
    endforeach()
    foreach(_kw PERMISSIONS CONFIGURATIONS)
        if(A_${_kw})
            list(APPEND _extra ${_kw} ${A_${_kw}})
        endif()
    endforeach()
    set(_hdrs "${A_PUBLIC_HEADER}")
    if(A_GLOB_HEADERS)
        list(APPEND _hdrs ${_ghfound})
    endif()
    if(_hdrs)
        list(APPEND _extra HEADERS ${_hdrs})
    endif()
    string(JOIN " " _cfgjoin ${A_CONFIGURATIONS})

    set(_stub "")
    set(_pre "")
    if(A_EXPORT)
        # Append, never set-with-list: a multi-argument set() would join
        # the lines with ';' and the stub would not parse (measured).
        string(APPEND _pre
            "# Generated by polyorch_rust_install() -- DO NOT EDIT.\n"
            "# Consume with include(<install-prefix>/${_p}lib/cmake/${A_EXPORT}/${A_EXPORT}-rust.cmake)\n"
            "# or with find_package(${A_EXPORT} CONFIG) via the sibling Config file.\n"
            "get_filename_component(_POLYORCH_RUST_ROOT\n"
            "    \"\${CMAKE_CURRENT_LIST_DIR}/../../..\" ABSOLUTE)\n")
    endif()

    # Pass 2: plan + stage the rows (emission is deferred so a STALE_GLOB
    # sweep leg can precede every copy row). Every handle was validated in
    # the pre-pass, so only the kind lookup and the implib literal remain.
    list(LENGTH _hsn _hcount)
    math(EXPR _hlast "${_hcount} - 1")
    set(_all_rows "")
    foreach(_hi RANGE 0 ${_hlast})
        list(GET _hsn ${_hi} _h)
        list(GET _kinds ${_hi} _kind)
        set(_al "${_polyorch_alias_${_hi}}")
        set(_med "${_h}-build")
        set(_plext ${_extra})
        if(_kind STREQUAL "shared")
            get_target_property(_implib "${_h}" IMPORTED_IMPLIB)
            if(_implib)
                list(APPEND _plext IMPLIB_FILE "${_implib}")
            endif()
            if(NOT "${A_SOVERSION}" STREQUAL "" OR NOT "${A_VERSION}" STREQUAL "")
                get_target_property(_crate "${_med}" POLYORCH_RUST_CRATE)
                if(NOT _crate)
                    message(FATAL_ERROR
                        "polyorch_rust_install: versioned staging needs the handle's "
                        "POLYORCH_RUST_CRATE stamp (target '${_h}' carries none)")
                endif()
                list(APPEND _plext CRATE "${_crate}")
                if(NOT "${A_SOVERSION}" STREQUAL "")
                    list(APPEND _plext SOVERSION "${A_SOVERSION}")
                endif()
                if(NOT "${A_VERSION}" STREQUAL "")
                    list(APPEND _plext VERSION "${A_VERSION}")
                endif()
            endif()
        endif()
        if(_strip)
            list(APPEND _plext STRIP_TOOL "${_strip}")
        endif()
        # SR5 P2: the stub registers ns+alias (alias absent -> handle).
        set(_reg "${_h}")
        if(NOT _al STREQUAL "")
            set(_reg "${_al}")
        endif()
        if(A_NAMESPACE)
            set(_reg "${A_NAMESPACE}${_reg}")
        endif()
        if(NOT _reg STREQUAL _h)
            list(APPEND _plext STUB_NAME "${_reg}")
        endif()
        _polyorch_rust_install_plan(TRIPLE "${POLYORCH_RUST_HOST_TARGET}"
            KIND "${_kind}" HANDLE "${_h}" PREFIX "${_p}"
            EXEC_PERMS ${_exec_perms} FILE_PERMS ${_file_perms}
            ${_plext} OUT_ROWS _rows)
        # LANGUAGE_PRODUCT (WP16): language-runtime products follow the
        # HOST language's naming, not cargo's -- python imports
        # `spine_py.so` (no lib prefix), node loads `x.node`.
        if(A_LANGUAGE_PRODUCT AND _kind STREQUAL "shared")
            set(_rows2 "")
            foreach(_row IN LISTS _rows)
                string(REPLACE "|" ";" _f "${_row}")
                list(GET _f 0 _art)
                set(_renamed "")
                if(A_LANGUAGE_PRODUCT STREQUAL "python" AND _art MATCHES "/lib[^/]*\\.so$")
                    get_filename_component(_n "${_art}" NAME)
                    string(REGEX REPLACE "^lib" "" _n "${_n}")
                    set(_renamed "${_n}")
                elseif(A_LANGUAGE_PRODUCT STREQUAL "node" AND _art MATCHES "\\.so$")
                    get_filename_component(_n "${_art}" NAME)
                    string(REGEX REPLACE "\\.so$" ".node" _n "${_n}")
                    set(_renamed "${_n}")
                endif()
                if(_renamed)
                    get_filename_component(_d "${_art}" DIRECTORY)
                    list(APPEND _rows2 "${_d}/${_renamed}|${_d}|644")
                else()
                    list(APPEND _rows2 "${_row}")
                endif()
            endforeach()
            set(_rows "${_rows2}")
        endif()

        # SR5: the stub text is collected per handle first (a chunk), so a
        # COMPONENTS grouping can route the same chunk into a second file.
        # Without COMPONENTS the concatenation order is exactly today's.
        set(_chunk "")
        set(_ri 0)
        foreach(_row IN LISTS _rows)
            string(REPLACE "|" ";" _f "${_row}")
            list(GET _f 5 _sb)
            if(A_EXPORT AND NOT _sb STREQUAL "")
                string(REPLACE "%" "\n" _sb "${_sb}")
                string(APPEND _chunk "${_sb}\n")
                # Verbatim copy of the probe-attached interface (literal
                # lists by contract), right after the static main entry.
                # A genex the user grafted onto the handle is replayed as
                # text and may not resolve in the consumer context -- not
                # our composition, documented here.
                if(_ri EQUAL 0 AND _kind STREQUAL "static")
                    get_target_property(_ifl "${_h}" INTERFACE_LINK_LIBRARIES)
                    get_target_property(_ifd "${_h}" INTERFACE_LINK_DIRECTORIES)
                    if(_ifl)
                        string(APPEND _chunk
                            "set_target_properties(${_reg} PROPERTIES INTERFACE_LINK_LIBRARIES \"${_ifl}\")\n")
                    endif()
                    if(_ifd)
                        string(APPEND _chunk
                            "set_target_properties(${_reg} PROPERTIES INTERFACE_LINK_DIRECTORIES \"${_ifd}\")\n")
                    endif()
                endif()
            endif()
            math(EXPR _ri "${_ri} + 1")
        endforeach()
        string(APPEND _stub "${_chunk}")
        if(_cg_names AND NOT _chunk STREQUAL "")
            set(_gi -1)
            set(_ci 0)
            foreach(_ch IN LISTS _cg_handles)
                string(REPLACE "," ";" _chl "${_ch}")
                if(_h IN_LIST _chl)
                    set(_gi "${_ci}")
                    break()
                endif()
                math(EXPR _ci "${_ci} + 1")
            endforeach()
            if(_gi GREATER -1)
                # Indexed variables, not a positional list: cmake collapses
                # an empty leading element into "" and list(GET) would then
                # read an empty list (measured).
                set(_cgtext_${_gi} "${_cgtext_${_gi}}${_chunk}")
            endif()
        endif()
        list(APPEND _all_rows ${_rows})
    endforeach()

    # ---- emission list: sweeps, then the optional DIRECTORY leg, then
    #      the per-handle rows in plan order (legacy order preserved) ----
    set(_emit "")
    if(A_STALE_GLOB)
        # Keep-manifest: every landed name THIS call stages into a
        # destination (RENAME value / link name / TARGET_FILE_NAME genex /
        # literal basename). CODE-strip and DIR legs carry no name.
        set(_odests "")
        set(_pairs "")
        foreach(_row IN LISTS _all_rows)
            string(REPLACE "|" ";" _f "${_row}")
            list(GET _f 0 _art)
            list(GET _f 1 _dest)
            set(_tag "")
            list(LENGTH _f _fn)
            if(_fn GREATER 6)
                list(GET _f 6 _tag)
            endif()
            set(_tok "")
            if(_tag MATCHES "^RENAME=")
                string(SUBSTRING "${_tag}" 7 -1 _tok)
            elseif(_tag MATCHES "^LINKCODE=")
                set(_tok "${_art}")
            elseif(_tag MATCHES "^CODE=" OR _tag STREQUAL "DIR")
                continue()
            elseif(_art MATCHES "^\\$<TARGET_FILE:")
                string(REGEX REPLACE "^\\$<TARGET_FILE:(.*)>$" "$<TARGET_FILE_NAME:\\1>" _tok "${_art}")
            else()
                get_filename_component(_tok "${_art}" NAME)
            endif()
            if(NOT _dest IN_LIST _odests)
                list(APPEND _odests "${_dest}")
            endif()
            list(APPEND _pairs "${_dest}|${_tok}")
        endforeach()
        foreach(_sd IN LISTS _odests)
            set(_toks "")
            foreach(_pair IN LISTS _pairs)
                string(REPLACE "|" ";" _pp "${_pair}")
                list(GET _pp 0 _pd)
                if(_pd STREQUAL _sd)
                    list(GET _pp 1 _pt)
                    string(APPEND _toks " \"${_pt}\"")
                endif()
            endforeach()
            string(JOIN "|" _swrow "" "${_sd}" "" "${A_COMPONENT}" "${_cfgjoin}" "" "CODE=set(_polyorch_base \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_sd}\")
get_filename_component(_polyorch_base \"\${_polyorch_base}\" ABSOLUTE)
set(_polyorch_keep${_toks})
file(GLOB _polyorch_hits LIST_DIRECTORIES false RELATIVE \"\${_polyorch_base}\" \"\${_polyorch_base}/${A_STALE_GLOB}\")
foreach(_polyorch_hit IN LISTS _polyorch_hits)
    list(FIND _polyorch_keep \"\${_polyorch_hit}\" _polyorch_idx)
    if(_polyorch_idx LESS 0)
        file(REMOVE \"\${_polyorch_base}/\${_polyorch_hit}\")
    endif()
endforeach()")
            list(APPEND _emit "${_swrow}")
        endforeach()
    endif()
    if(A_HEADERS_DIRECTORY)
        set(_hrel "include")
        if(A_DESTINATION)
            set(_hrel "${A_DESTINATION}")
        endif()
        string(JOIN "|" _hdrow "${A_HEADERS_DIRECTORY}" "${_p}${_hrel}" "" "${A_COMPONENT}" "${_cfgjoin}" "" "DIR")
        list(APPEND _emit "${_hdrow}")
    endif()
    list(APPEND _emit ${_all_rows})

    foreach(_row IN LISTS _emit)
        string(REPLACE "|" ";" _f "${_row}")
        list(GET _f 0 _art)
        list(GET _f 1 _dest)
        list(GET _f 2 _perms)
        list(GET _f 3 _comp)
        list(GET _f 4 _cfgs)
        set(_tag "")
        list(LENGTH _f _fn)
        if(_fn GREATER 6)
            list(GET _f 6 _tag)
        endif()
        string(REPLACE " " ";" _perms "${_perms}")
        string(REPLACE " " ";" _cfgs "${_cfgs}")
        set(_iargs "")
        if(_comp)
            list(APPEND _iargs COMPONENT "${_comp}")
        endif()
        if(_cfgs)
            list(APPEND _iargs CONFIGURATIONS ${_cfgs})
        endif()
        if(_tag STREQUAL "")
            install(FILES "${_art}" DESTINATION "${_dest}"
                PERMISSIONS ${_perms} ${_iargs})
        elseif(_tag MATCHES "^RENAME=")
            string(SUBSTRING "${_tag}" 7 -1 _rn)
            install(FILES "${_art}" DESTINATION "${_dest}" RENAME "${_rn}"
                PERMISSIONS ${_perms} ${_iargs})
        elseif(_tag MATCHES "^LINKCODE=")
            string(SUBSTRING "${_tag}" 9 -1 _cs)
            install(CODE "${_cs}" ${_iargs})
        elseif(_tag MATCHES "^CODE=")
            string(SUBSTRING "${_tag}" 5 -1 _cs)
            install(CODE "${_cs}" ${_iargs})
        elseif(_tag STREQUAL "DIR")
            # Trailing slash: install(DIRECTORY) without it copies the
            # directory ITSELF into <dest>; the P4 contract is the tree
            # UNDER the destination (contents form).
            install(DIRECTORY "${_art}/" DESTINATION "${_dest}" ${_iargs})
        else()
            message(FATAL_ERROR
                "polyorch_rust_install: internal row tag '${_tag}' (planner/executor drift)")
        endif()
    endforeach()

    if(A_EXPORT)
        set(_stubfile "${CMAKE_CURRENT_BINARY_DIR}/${A_EXPORT}-rust.cmake")
        file(GENERATE OUTPUT "${_stubfile}" CONTENT "${_pre}${_stub}")
        install(FILES "${_stubfile}" DESTINATION "${_p}lib/cmake/${A_EXPORT}")
        if(_cg_names)
            list(LENGTH _cg_names _cgn)
            math(EXPR _cglast "${_cgn} - 1")
            foreach(_ci RANGE 0 ${_cglast})
                list(GET _cg_names ${_ci} _cn)
                set(_ct "${_cgtext_${_ci}}")
                set(_cf "${CMAKE_CURRENT_BINARY_DIR}/${A_EXPORT}-rust-${_cn}.cmake")
                file(GENERATE OUTPUT "${_cf}" CONTENT "${_pre}${_ct}")
                install(FILES "${_cf}" DESTINATION "${_p}lib/cmake/${A_EXPORT}")
            endforeach()
        endif()
        include(CMakePackageConfigHelpers)
        write_basic_package_version_file(
            "${CMAKE_CURRENT_BINARY_DIR}/${A_EXPORT}ConfigVersion.cmake"
            VERSION "${A_SUITE_VERSION}" COMPATIBILITY "${A_COMPATIBILITY}")
        install(FILES "${CMAKE_CURRENT_BINARY_DIR}/${A_EXPORT}ConfigVersion.cmake"
            DESTINATION "${_p}lib/cmake/${A_EXPORT}")
        # The find_package entry point of the pair (the corr:1536
        # PACKAGE_PREFIX_DIR convention, emitted rather than user-written
        # -- deviation registered in the port ledger). Component and
        # configuration gating do not reach these config files: they
        # install unconditionally with CMake's default rules.
        set(_cfgfile "${CMAKE_CURRENT_BINARY_DIR}/${A_EXPORT}Config.cmake")
        if(_cg_names)
            # SR5 P2 dispatch: requested components load their own replay
            # stub and report <export>_<c>_FOUND; unknown components
            # report FALSE (find_package(REQUIRED) turns that into cmake's
            # standard missing-component error). No COMPONENTS requested:
            # the full stub, exactly the legacy behavior.
            set(_kl "")
            foreach(_cn IN LISTS _cg_names)
                string(APPEND _kl " \"${_cn}\"")
            endforeach()
            file(WRITE "${_cfgfile}"
                "# Generated by polyorch_rust_install() -- DO NOT EDIT.\n"
                "# find_package(${A_EXPORT} CONFIG REQUIRED) entry point.\n"
                "get_filename_component(PACKAGE_PREFIX_DIR\n"
                "    \"\${CMAKE_CURRENT_LIST_DIR}/../../..\" ABSOLUTE)\n"
                "set(_polyorch_known_components${_kl})\n"
                "if(NOT ${A_EXPORT}_FIND_COMPONENTS)\n"
                "    include(\"\${CMAKE_CURRENT_LIST_DIR}/${A_EXPORT}-rust.cmake\")\n"
                "else()\n"
                "    foreach(_polyorch_c IN LISTS ${A_EXPORT}_FIND_COMPONENTS)\n"
                "        if(_polyorch_c IN_LIST _polyorch_known_components)\n"
                "            include(\"\${CMAKE_CURRENT_LIST_DIR}/${A_EXPORT}-rust-\${_polyorch_c}.cmake\")\n"
                "            set(${A_EXPORT}_\${_polyorch_c}_FOUND TRUE)\n"
                "        else()\n"
                "            set(${A_EXPORT}_\${_polyorch_c}_FOUND FALSE)\n"
                "            message(FATAL_ERROR \"${A_EXPORT}: component '\${_polyorch_c}' is not installed (known: \${_polyorch_known_components})\")\n"
                "        endif()\n"
                "    endforeach()\n"
                "endif()\n")
        else()
            file(WRITE "${_cfgfile}"
                "# Generated by polyorch_rust_install() -- DO NOT EDIT.\n"
                "# find_package(${A_EXPORT} CONFIG REQUIRED) entry point.\n"
                "get_filename_component(PACKAGE_PREFIX_DIR\n"
                "    \"\${CMAKE_CURRENT_LIST_DIR}/../../..\" ABSOLUTE)\n"
                "include(\"\${CMAKE_CURRENT_LIST_DIR}/${A_EXPORT}-rust.cmake\")\n")
        endif()
        install(FILES "${_cfgfile}" DESTINATION "${_p}lib/cmake/${A_EXPORT}")
    endif()
endfunction()
# ------------------------------------------------------------------- WP7 ---
#
# Adapted from corrosion (MIT, commit c4786e7): cmake/Corrosion.cmake:
# 1786-1981 (corrosion_add_cxxbridge) and 2068-2264
# (corrosion_experimental_cbindgen). The tool-resolution half of both
# regions is factored into polyorch_rust_tool_bootstrap
# (PolyOrchFindRust) -- discovery-or-deferred-install shared by both
# clusters. Deviations (all on the port ledger): the cxx target is named
# <TARGET>-cxx (the reference takes the C++ target name as its first
# positional); the FILE_SET HEADERS attachment (corr:2194-2200) is not
# ported (the reference's pre-3.23 include-dirs shape becomes the only
# shape, the 3.25 floor deletes its branch); the cbindgen manual-mode
# signature gate additionally requires CARGO_PACKAGE (the reference's
# duplicated BINDINGS_TARGET term at corr:2090-2093 reads as a typo).

# Internal: pure argv builder for one cxxbridge invocation. Shapes locked
# against corr:1925 (--header --output), corr:1954 (RUST --header
# --output) and corr:1956-1958 (RUST --output --include, --include AFTER
# --output): <tool> [<rust>] [--header] --output <o> [--include <i>].
# OUT_CMD receives the list; the caller owns VERBATIM.
function(_polyorch_rust_cxxbridge_cmd)
    cmake_parse_arguments(PARSE_ARGV 0 C "HEADER"
        "TOOL;RUST;OUTPUT;INCLUDE;OUT_CMD" "")
    if(C_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "_polyorch_rust_cxxbridge_cmd: unknown args: ${C_UNPARSED_ARGUMENTS}")
    endif()
    foreach(_k C_TOOL C_OUTPUT C_OUT_CMD)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "_polyorch_rust_cxxbridge_cmd: missing required argument '${_k}'")
        endif()
    endforeach()
    if(NOT C_HEADER AND NOT C_RUST)
        message(FATAL_ERROR
            "_polyorch_rust_cxxbridge_cmd: RUST is required for the source invocation (no HEADER)")
    endif()
    if(C_HEADER AND C_INCLUDE)
        message(FATAL_ERROR
            "_polyorch_rust_cxxbridge_cmd: INCLUDE belongs to the source invocation only")
    endif()
    set(_argv "${C_TOOL}")
    if(C_RUST)
        list(APPEND _argv "${C_RUST}")
    endif()
    if(C_HEADER)
        list(APPEND _argv --header)
    endif()
    list(APPEND _argv --output "${C_OUTPUT}")
    if(C_INCLUDE)
        list(APPEND _argv --include "${C_INCLUDE}")
    endif()
    set(${C_OUT_CMD} "${_argv}" PARENT_SCOPE)
endfunction()

# polyorch_rust_cxxbridge(TARGET <rust-handle> FILES <file.rs>...
#                         [REGEN_TARGET <name>] [VERSION <v>] [PREFIX <dir>]
#                         [OUTPUT_DIR <dir>] [ALLOW_INSTALL])
# C++ bindings for a #[cxx::bridge] crate via cxxbridge (port of
# corrosion_add_cxxbridge). Creates the STATIC library <TARGET>-cxx, runs
# the tool as a BUILD-time custom command into
# polyorch_generated/cxxbridge/<TARGET>-cxx/ (OUTPUT_DIR relocates the
# root), and wires the generated sources/headers into it; consumers of
# <TARGET>-cxx get the include dir and the generation ordering through
# the normal link edges. FILES resolve against the crate manifest's src/
# like the reference (corr:1945 -- its "todo: convert absolute paths"
# note is resolved here: absolute FILES pass through); relative FILES
# need a handle carrying POLYORCH_RUST_MANIFEST (stamped by build/import
# with MANIFEST). The tool comes from polyorch_rust_tool_bootstrap:
# discovered (PATH + toolchain/bin + CARGO_HOME/bin + ~/.cargo/bin +
# PREFIX/bin) and, with VERSION absent, pinned by the cargo-tree probe
# against cxxbridge-cmd/cxx (corr:1680-1726). The lock-compare resolution
# and the explicit-permission install branch are the bootstrap's: the
# default surface here is discovery plus a loud FATAL -- corr:1850's
# auto-install shape only rides with ALLOW_INSTALL (crates.io egress).
# REGEN_TARGET names the header-only regeneration target
# (corr:1973-1979). The circular link edges to <TARGET>-static/-shared
# (corr:1912-1919) are ported verbatim; the PUBLIC generated headers
# (corr:1967-1971) are what make CMake order generation before either
# side of that cycle.
function(polyorch_rust_cxxbridge)
    cmake_parse_arguments(PARSE_ARGV 0 CB "ALLOW_INSTALL"
        "TARGET;VERSION;PREFIX;OUTPUT_DIR;REGEN_TARGET" "FILES")
    if(CB_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_cxxbridge: unknown args: ${CB_UNPARSED_ARGUMENTS}")
    endif()
    foreach(_k CB_TARGET CB_FILES)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "polyorch_rust_cxxbridge: missing required parameter `${_k}'")
        endif()
    endforeach()
    _polyorch_rust_require_setup(polyorch_rust_cxxbridge)

    # WP13/PIT-29: the caller passes the bare handle name; the registered
    # handle carries the fusion prefix (fifth name outlet -- found when the
    # flagship example ran fused).
    _polyorch_rust_apply_target_prefix(_h0 "${CB_TARGET}")
    set(CB_TARGET "${_h0}")
    set(_cxx "${CB_TARGET}-cxx")
    if(TARGET "${_cxx}")
        message(FATAL_ERROR
            "polyorch_rust_cxxbridge: target '${_cxx}' already exists")
    endif()
    # WP13/PIT-29 consistency: the generated archive joins the handle's IDE
    # folder (it did not, and floated at the tree root once fused). The
    # handle may not exist yet at this point (some callers cxxbridge before
    # build) -- the folder then stays unset, which is the pre-WP13 look.
    if(TARGET "${CB_TARGET}")
        get_target_property(_cxxfold "${CB_TARGET}" FOLDER)
        if(_cxxfold AND NOT _cxxfold STREQUAL "NOTFOUND")
            set(CB_FOLDER "${_cxxfold}")
        endif()
    endif()
    if(NOT CB_FOLDER AND PolyOrch_RUST_FOLDER_ROOT)
        set(CB_FOLDER "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()

    # Manifest of the crate handle (the reference reads
    # INTERFACE_COR_PACKAGE_MANIFEST_PATH off the imported target,
    # corr:1808); any of the pair spellings answers.
    set(_mdir "")
    foreach(_h "${CB_TARGET}-static" "${CB_TARGET}-shared" "${CB_TARGET}")
        if(TARGET "${_h}")
            get_target_property(_mp "${_h}" POLYORCH_RUST_MANIFEST)
            if(_mp AND NOT _mp MATCHES "-NOTFOUND$" AND EXISTS "${_mp}")
                get_filename_component(_mdir "${_mp}" DIRECTORY)
                break()
            endif()
        endif()
    endforeach()

    set(_pin "${CB_VERSION}")
    if(NOT _pin)
        if(NOT _mdir)
            message(FATAL_ERROR
                "polyorch_rust_cxxbridge: no VERSION given and crate '${CB_TARGET}' carries no readable POLYORCH_RUST_MANIFEST -- cannot derive the pinned cxx version (pass VERSION, or build/import with MANIFEST)")
        endif()
        _polyorch_rust_cxx_version_required("${_mdir}" _pin)
        if(NOT _pin)
            message(FATAL_ERROR
                "polyorch_rust_cxxbridge: failed to find a dependency on `cxxbridge-cmd` / `cxx` for crate ${CB_TARGET} (corr:1820 identity; pass VERSION to skip the cargo-tree probe)")
        endif()
    endif()

    set(_prefkw "")
    if(CB_PREFIX)
        set(_prefkw PREFIX "${CB_PREFIX}")
    endif()
    set(_ailkw "")
    if(CB_ALLOW_INSTALL)
        set(_ailkw ALLOW_INSTALL)
    endif()
    # The cxxbridge install rule is QUIET exactly like corr:1867.
    polyorch_rust_tool_bootstrap(TOOL cxxbridge-cmd BINARY cxxbridge
        VERSION "${_pin}" ${_prefkw} ${_ailkw} QUIET
        OUT_VAR _tok OUT_TARGET _tt)
    if(NOT _tok)
        message(FATAL_ERROR
            "polyorch_rust_cxxbridge: cxxbridge ${_pin} unavailable -- put it on PATH or PREFIX/bin, or re-run with ALLOW_INSTALL (cargo install, crates.io egress)")
    endif()
    set(_tool "${CXXBRIDGE_CMD_TOOL}")
    set(_tdepkw "")
    if(_tt)
        set(_tdepkw DEPENDS "${_tt}")
    endif()

    set(_gen "${CB_OUTPUT_DIR}")
    if(NOT _gen)
        set(_gen "${CMAKE_CURRENT_BINARY_DIR}/polyorch_generated/cxxbridge/${_cxx}")
    endif()
    set(_hdir "${_gen}/include/${_cxx}")
    set(_sdir "${_gen}/src")

    add_library("${_cxx}" STATIC)
    if(CB_FOLDER)
        set_target_properties("${_cxx}" PROPERTIES FOLDER "${CB_FOLDER}")
    endif()
    target_include_directories("${_cxx}" PUBLIC
        $<BUILD_INTERFACE:${_gen}/include>
        $<INSTALL_INTERFACE:include>)
    # cxx headers use C++11 features (corr:1909-1910).
    target_compile_features("${_cxx}" PUBLIC cxx_std_11)
    foreach(_role static shared)
        if(TARGET "${CB_TARGET}-${role}")
            target_link_libraries("${_cxx}" PRIVATE "${CB_TARGET}-${role}")
            target_link_libraries("${CB_TARGET}-${role}" INTERFACE "${_cxx}")
        endif()
    endforeach()

    file(MAKE_DIRECTORY "${_gen}/include/rust")
    set(_cxxh "${_gen}/include/rust/cxx.h")
    _polyorch_rust_cxxbridge_cmd(TOOL "${_tool}" HEADER OUTPUT "${_cxxh}"
        OUT_CMD _cmd)
    add_custom_command(OUTPUT "${_cxxh}"
        COMMAND ${_cmd}
        ${_tdepkw}
        COMMENT "Generating rust/cxx.h header")

    set(_srcs "")
    set(_hdrs "${_cxxh}")
    foreach(_f IN LISTS CB_FILES)
        get_filename_component(_fn "${_f}" NAME_WE)
        get_filename_component(_fd "${_f}" DIRECTORY)
        set(_fdc "")
        if(_fd)
            set(_fdc "${_fd}/")
        endif()
        set(_h "${_fdc}${_fn}.h")
        set(_s "${_fdc}${_fn}.cpp")
        if(IS_ABSOLUTE "${_f}")
            set(_rs "${_f}")
        else()
            if(NOT _mdir)
                message(FATAL_ERROR
                    "polyorch_rust_cxxbridge: '${_f}' is manifest-relative but the crate handle carries no readable POLYORCH_RUST_MANIFEST (pass an absolute path)")
            endif()
            set(_rs "${_mdir}/src/${_f}")
        endif()
        file(MAKE_DIRECTORY "${_hdir}/${_fd}" "${_sdir}/${_fd}")
        _polyorch_rust_cxxbridge_cmd(TOOL "${_tool}" RUST "${_rs}"
            HEADER OUTPUT "${_hdir}/${_h}" OUT_CMD _cmd_h)
        _polyorch_rust_cxxbridge_cmd(TOOL "${_tool}" RUST "${_rs}"
            OUTPUT "${_sdir}/${_s}" INCLUDE "${_cxx}/${_h}" OUT_CMD _cmd_s)
        add_custom_command(
            OUTPUT "${_hdir}/${_h}" "${_sdir}/${_s}"
            COMMAND ${_cmd_h}
            COMMAND ${_cmd_s}
            DEPENDS "${_rs}" ${_tt}
            COMMENT "Generating cxx bindings for crate ${CB_TARGET} and file ${_f}")
        list(APPEND _srcs "${_sdir}/${_s}")
        list(APPEND _hdrs "${_hdir}/${_h}")
    endforeach()
    target_sources("${_cxx}" PRIVATE ${_srcs})
    # PUBLIC for the headers on purpose (corr:1967-1971): every target
    # depending on the cxx library also gets the files as a generation
    # dependency, which is what keeps the circular edge orderable.
    target_sources("${_cxx}" PUBLIC ${_hdrs})
    if(CB_REGEN_TARGET)
        # Headers only -- sources are not needed for a regeneration pass
        # (corr:1974-1975).
        if(TARGET "${CB_REGEN_TARGET}")
            message(FATAL_ERROR
                "polyorch_rust_cxxbridge: REGEN_TARGET '${CB_REGEN_TARGET}' already exists")
        endif()
        add_custom_target("${CB_REGEN_TARGET}"
            DEPENDS ${_hdrs}
            COMMENT "Generated cxx bindings for crate ${CB_TARGET}")
    endif()
endfunction()

# Internal: pure argv builder for one cbindgen run (corr:2224-2233 order:
# `cmake -E env TARGET= CARGO= RUSTC= <tool> --output <h> --crate <p>
# [--depfile=<d>] <flags...>`). TRIPLE may be a generator expression (the
# auto-mode hostbuild switch); the three env entries are ALWAYS emitted,
# empty value included -- byte-for-byte the reference shape.
function(_polyorch_rust_cbindgen_cmd)
    cmake_parse_arguments(PARSE_ARGV 0 C ""
        "TOOL;CRATE;OUTPUT;DEPFILE;TRIPLE;CARGO;RUSTC;OUT_CMD" "FLAGS")
    if(C_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "_polyorch_rust_cbindgen_cmd: unknown args: ${C_UNPARSED_ARGUMENTS}")
    endif()
    foreach(_k C_TOOL C_CRATE C_OUTPUT C_OUT_CMD)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "_polyorch_rust_cbindgen_cmd: missing required argument '${_k}'")
        endif()
    endforeach()
    set(_argv "${CMAKE_COMMAND}" -E env
        "TARGET=${C_TRIPLE}" "CARGO=${C_CARGO}" "RUSTC=${C_RUSTC}"
        "${C_TOOL}"
        --output "${C_OUTPUT}" --crate "${C_CRATE}")
    if(C_DEPFILE)
        list(APPEND _argv "--depfile=${C_DEPFILE}")
    endif()
    if(C_FLAGS)
        list(APPEND _argv ${C_FLAGS})
    endif()
    set(${C_OUT_CMD} "${_argv}" PARENT_SCOPE)
endfunction()

# polyorch_rust_cbindgen(TARGET <rust-handle> HEADER_NAME <h.h>
#                        [CBINDGEN_VERSION <v>] [PREFIX <dir>]
#                        [FLAGS f...] [ALLOW_INSTALL]
#     | MANIFEST_DIRECTORY <dir> CARGO_PACKAGE <p> BINDINGS_TARGET <iface>
#       [TARGET_TRIPLE <tup>] HEADER_NAME <h.h> [FLAGS ...] ...)
# C header generation for a #[no_mangle] extern "C" surface via cbindgen
# (port of corrosion_experimental_cbindgen, corr:2068-2264, both
# signatures). Auto mode attaches the header to the imported rust handle
# itself and derives package name, manifest dir and the generation-time
# TARGET triple from its properties (the hostbuild switch kept as the
# reference genex, corr:2113-2114, normalized through the PolyOrch host-
# layer convention: an empty cross triple IS the host). Manual mode
# attaches to a user-created INTERFACE target and takes the coordinates
# literally; a non-INTERFACE BINDINGS_TARGET gets the reference's
# AUTHOR_WARNING (corr:2141-2145). Regeneration on source changes rides
# the cbindgen DEPFILE (corr:2235); the targets
# <bindings>-cbindgen[.<header-id>] port (D28: follows the handle grammar;
# corr:2248-2260, mediator edge included in auto mode (the cargo build
# waits for fresh headers). CBINDGEN_VERSION is declared unimplemented
# upstream (corr:2052); PolyOrch WIRES it into the bootstrap lock compare
# -- a registered deviation (the strict superset: a pin is honored the
# moment one is given).
function(polyorch_rust_cbindgen)
    cmake_parse_arguments(PARSE_ARGV 0 CN "ALLOW_INSTALL"
        "TARGET;MANIFEST_DIRECTORY;CARGO_PACKAGE;BINDINGS_TARGET;TARGET_TRIPLE;HEADER_NAME;CBINDGEN_VERSION;PREFIX"
        "FLAGS")
    # WP13/PIT-29: prefix-aware like every other name outlet
    if(CN_TARGET)
        _polyorch_rust_apply_target_prefix(_cn_t "${CN_TARGET}")
        set(CN_TARGET "${_cn_t}")
    endif()
    if(CN_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_cbindgen: unknown args: ${CN_UNPARSED_ARGUMENTS}")
    endif()
    if(NOT CN_HEADER_NAME)
        message(FATAL_ERROR
            "polyorch_rust_cbindgen: missing required parameter `HEADER_NAME'")
    endif()
    if(NOT CN_TARGET AND NOT (CN_MANIFEST_DIRECTORY AND CN_CARGO_PACKAGE
                              AND CN_BINDINGS_TARGET))
        message(FATAL_ERROR
            "polyorch_rust_cbindgen: unknown signature -- choose either TARGET, or MANIFEST_DIRECTORY + CARGO_PACKAGE + BINDINGS_TARGET (corr:2095 identity, the reference's duplicated BINDINGS_TARGET gate term corrected here)")
    endif()
    _polyorch_rust_require_setup(polyorch_rust_cbindgen)

    set(_auto FALSE)
    if(CN_TARGET)
        set(_auto TRUE)
        if(NOT TARGET "${CN_TARGET}")
            message(FATAL_ERROR
                "polyorch_rust_cbindgen: TARGET '${CN_TARGET}' is not a known target (import it with polyorch_rust_build / polyorch_rust_import, or use the manual signature)")
        endif()
        set(_bt "${CN_TARGET}")
        # The reference's triple switch (corr:2113-2114): hostbuild flips
        # to HOST; otherwise the routed triple, which in the host layer
        # IS the host (PolyOrch empty-cross convention).
        set(_hb "$<BOOL:$<TARGET_PROPERTY:${CN_TARGET}-build,POLYORCH_RUST_HOST_BUILD>>")
        set(_not_hb "${POLYORCH_RUST_CARGO_TARGET}")
        if(NOT _not_hb)
            set(_not_hb "${POLYORCH_RUST_HOST_TARGET}")
        endif()
        set(_triple "$<IF:${_hb},${POLYORCH_RUST_HOST_TARGET},${_not_hb}>")
        get_target_property(_mpath "${CN_TARGET}" POLYORCH_RUST_MANIFEST)
        if(NOT _mpath OR NOT EXISTS "${_mpath}")
            message(FATAL_ERROR
                "polyorch_rust_cbindgen: no package manifest found for ${CN_TARGET} (the handle carries no POLYORCH_RUST_MANIFEST -- build/import it with MANIFEST)")
        endif()
        get_filename_component(_mdir "${_mpath}" DIRECTORY)
        get_target_property(_pkg "${CN_TARGET}" POLYORCH_RUST_PACKAGE)
        if(NOT _pkg OR _pkg MATCHES "-NOTFOUND$")
            message(FATAL_ERROR
                "polyorch_rust_cbindgen: internal error: could not determine the cargo package name for cbindgen (no POLYORCH_RUST_PACKAGE on ${CN_TARGET})")
        endif()
    else()
        set(_bt "${CN_BINDINGS_TARGET}")
        cmake_path(ABSOLUTE_PATH CN_MANIFEST_DIRECTORY NORMALIZE
            OUTPUT_VARIABLE _mdir)
        if(NOT EXISTS "${_mdir}/Cargo.toml")
            message(FATAL_ERROR
                "polyorch_rust_cbindgen: no package manifest in MANIFEST_DIRECTORY ${_mdir}")
        endif()
        set(_triple "${CN_TARGET_TRIPLE}")
        if(NOT _triple)
            set(_triple "${POLYORCH_RUST_CARGO_TARGET}")
            if(NOT _triple)
                set(_triple "${POLYORCH_RUST_HOST_TARGET}")
            endif()
        endif()
        set(_pkg "${CN_CARGO_PACKAGE}")
        get_target_property(_type "${_bt}" TYPE)
        if(NOT _type STREQUAL "INTERFACE_LIBRARY")
            message(AUTHOR_WARNING
                "polyorch_rust_cbindgen: the BINDINGS_TARGET is expected to be an `INTERFACE` library, but was `${_type}` instead (corr:2142)")
        endif()
    endif()
    message(STATUS "polyorch_rust_cbindgen: using package `${_pkg}` as crate for cbindgen")

    set(_prefkw "")
    if(CN_PREFIX)
        set(_prefkw PREFIX "${CN_PREFIX}")
    endif()
    set(_ailkw "")
    if(CN_ALLOW_INSTALL)
        set(_ailkw ALLOW_INSTALL)
    endif()
    # corr:2177: the cbindgen install rule quiets with the inverse of the
    # verbose output flag.
    set(_qkw "")
    if(NOT PolyOrch_RUST_VERBOSE)
        set(_qkw QUIET)
    endif()
    polyorch_rust_tool_bootstrap(TOOL cbindgen VERSION "${CN_CBINDGEN_VERSION}"
        ${_prefkw} ${_ailkw} ${_qkw}
        OUT_VAR _tok OUT_TARGET _tt)
    if(NOT _tok)
        message(FATAL_ERROR
            "polyorch_rust_cbindgen: cbindgen unavailable -- put it on PATH or PREFIX/bin, or re-run with ALLOW_INSTALL (cargo install, crates.io egress)")
    endif()
    set(_tool "${CBINDGEN_TOOL}")
    set(_tdepkw "")
    if(_tt)
        set(_tdepkw DEPENDS "${_tt}")
    endif()

    set(_gen "${CMAKE_CURRENT_BINARY_DIR}/polyorch_generated/cbindgen/${_bt}")
    set(_hdir "${_gen}/include")
    set(_hdr "${_hdir}/${CN_HEADER_NAME}")
    set(_dfl "${_gen}/depfile/${CN_HEADER_NAME}.d")
    # HEADER_NAME may carry relative directories -- BOTH placement dirs
    # get their full parent chain (corr:2212-2217: header dir and depfile
    # dir are resolved independently).
    get_filename_component(_hdr_parent "${_hdr}" DIRECTORY)
    get_filename_component(_dep_parent "${_dfl}" DIRECTORY)
    file(MAKE_DIRECTORY "${_hdr_parent}" "${_dep_parent}")

    # FILE_SET HEADERS (corr:2194-2200) is NOT ported -- the reference's
    # own pre-3.23 fallback becomes the only shape (ledgered).
    target_include_directories("${_bt}" INTERFACE
        $<BUILD_INTERFACE:${_hdir}>
        $<INSTALL_INTERFACE:include>)

    _polyorch_rust_cbindgen_cmd(TOOL "${_tool}" CRATE "${_pkg}"
        OUTPUT "${_hdr}" DEPFILE "${_dfl}" TRIPLE "${_triple}"
        CARGO "${POLYORCH_RUST_CARGO}" RUSTC "${POLYORCH_RUST_RUSTC}"
        FLAGS "${CN_FLAGS}" OUT_CMD _cmd)
    add_custom_command(
        OUTPUT "${_hdr}"
        COMMAND ${_cmd}
        ${_tdepkw}
        COMMENT "Generate cbindgen bindings for package ${_pkg} and output header ${_hdr}"
        DEPFILE "${_dfl}"
        COMMAND_EXPAND_LISTS
        WORKING_DIRECTORY "${_mdir}")

    # D28: the aggregate follows the handle grammar (<handle>-cbindgen) --
# the old polyorch-cbindgen-<handle>-bindings shape double-prefixed in
# fused trees (handle already carries polyorch-<dir>).
set(_agg "${_bt}-cbindgen")
    if(NOT TARGET "${_agg}")
        add_custom_target("${_agg}"
            COMMENT "Generate cbindgen bindings for package ${_pkg}")
    endif()
    # WP13: the cbindgen aggregates were created without an IDE folder and
    # floated at the tree root; group them (and the per-header regen
    # targets, missed in the first pass) under the handle's own folder.
    get_target_property(_cbfold "${_bt}" FOLDER)
    if((NOT _cbfold OR _cbfold STREQUAL "NOTFOUND") AND PolyOrch_RUST_FOLDER_ROOT)
        set(_cbfold "${PolyOrch_RUST_FOLDER_ROOT}")
    endif()
    if(_cbfold AND NOT _cbfold STREQUAL "NOTFOUND")
        set_target_properties("${_agg}" PROPERTIES FOLDER "${_cbfold}")
    endif()
    string(MAKE_C_IDENTIFIER "${CN_HEADER_NAME}" _hid)
    set(_per "${_agg}.${_hid}")
    if(TARGET "${_per}")
        message(FATAL_ERROR
            "polyorch_rust_cbindgen: regeneration target '${_per}' already exists (same header generated twice for ${_bt})")
    endif()
    add_custom_target("${_per}" DEPENDS "${_hdr}")
    if(_cbfold)
        set_target_properties("${_per}" PROPERTIES FOLDER "${_cbfold}")
    endif()
    add_dependencies("${_agg}" "${_per}")
    add_dependencies("${_bt}" "${_agg}")
    if(_auto)
        # corr:2261-2263: the cargo build of the crate waits for fresh
        # headers (the annotations the generator reads are the source of
        # truth in both directions).
        add_dependencies("${CN_TARGET}-build" "${_agg}")
    endif()
endfunction()

# ===========================================================================
# WP16: language-binding runtime surfaces.
#
# polyorch_rust_pyext(TARGET <cdylib-handle> MODULE <import-name>
#                     [INTERPRETER <python>] [PIXI_ENV <env>] [DESTINATION <dir>])
# Wires a PyO3 extension-module handle for host consumption:
#   - resolves the interpreter (explicit > PIXI_ENV's bin > system python3)
#     and exports PYO3_PYTHON into the handle's cargo rule env (PyO3's
#     abi3 builds do not need libpython, but the interpreter governs
#     ABI/version checks inside pyo3's build).
#   - registers a <MODULE>-demo custom target that runs the consumer
#     script with PYTHONPATH pointed at the module's artifact directory.
function(polyorch_rust_pyext)
    set(_one TARGET MODULE INTERPRETER PIXI_ENV DESTINATION)
    cmake_parse_arguments(PARSE_ARGV 0 P "" "${_one}" "")
    if(P_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_pyext: unknown args: ${P_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(P_TARGET P_MODULE)
    _polyorch_rust_apply_target_prefix(_h "${P_TARGET}")
    if(NOT TARGET "${_h}")
        message(FATAL_ERROR "polyorch_rust_pyext: no such target '${_h}'")
    endif()
    get_target_property(_kind "${_h}-build" POLYORCH_RUST_KIND)
    if(NOT _kind STREQUAL "shared")
        message(FATAL_ERROR
            "polyorch_rust_pyext: '${_h}' is not a cdylib (shared) handle -- "
            "python extension modules are cdylib")
    endif()

    # interpreter: explicit > pixi env > system
    set(_py "${P_INTERPRETER}")
    if(NOT _py AND P_PIXI_ENV)
        polyorch_pixi_env_paths(ENVIRONMENT "${P_PIXI_ENV}" BIN_OUT _pybin)
        if(_pybin)
            set(_py "${_pybin}/python")
        endif()
    endif()
    if(NOT _py OR _py MATCHES "NOTFOUND$")
        find_program(_pyexe python3)
        if(_pyexe)
            set(_py "${_pyexe}")
        endif()
    endif()
    if(NOT _py OR _py MATCHES "NOTFOUND$")
        message(FATAL_ERROR "polyorch_rust_pyext: no interpreter (pass INTERPRETER or PIXI_ENV, or have python3 on PATH)")
    endif()

    # ABI env into the handle's cargo rule (mediator env carrier)
    polyorch_rust_set_env_vars(TARGET "${P_TARGET}" PYO3_PYTHON="${_py}")

    # demo target: run the consumer script against the built module
    get_target_property(_art "${_h}" IMPORTED_LOCATION)
    get_filename_component(_artdir "${_art}" DIRECTORY)
    set(_dest "${P_DESTINATION}")
    if(NOT _dest)
        set(_dest "${CMAKE_CURRENT_SOURCE_DIR}/consumer")
    endif()
    # python's import name has no cargo lib prefix: stage a renamed copy
    # beside the artifact before running the consumer (install renames it
    # permanently via LANGUAGE_PRODUCT python; the demo does it locally).
    _polyorch_rust_apply_target_prefix(_pdemo "${P_MODULE}-demo")
    add_custom_target("${_pdemo}"
        COMMAND "${CMAKE_COMMAND}" -E copy
            "${_art}" "${_artdir}/${P_MODULE}.so"
        COMMAND "${CMAKE_COMMAND}" -E env
            "PYTHONPATH=${_artdir}" "${_py}" "${_dest}/hello.py"
        DEPENDS "${_h}-build"
        COMMENT "python: import ${P_MODULE} (consumer/hello.py)")
    set_target_properties("${_pdemo}" PROPERTIES FOLDER
        "${PolyOrch_RUST_FOLDER_ROOT}")
endfunction()

# ===========================================================================
# WP11: VSCode debug-config generation for rust run targets.
#
# polyorch_rust_run registers a CodeLLDB launch config + matching build task
# into <CMAKE_SOURCE_DIR>/.vscode (or PolyOrch_RUST_VSCODE_DIR), merged as a
# managed region so user content survives reconfigure byte-for-byte. Gated by
# PolyOrch_VSCODE_DEBUG_RUST (default OFF; examples opt in). Test debugging
# is deliberately NOT generated (cargo's fingerprint-hashed test binaries are
# unknowable at configure time -- rust-analyzer's test lens is the ecosystem
# answer; ruled 2026-09-24).
#
# Managed-region contract: the BEGIN/END comment lines sit at column 0 INSIDE
# the JSON array, generated rows live between them (every row comma-terminated
# -- VSCode parses trailing commas fine), user configs live ABOVE the BEGIN
# marker. A pre-existing file without markers is never rewritten: the generated
# document lands beside it as <file>.polyorch-new for manual adoption.
# ===========================================================================

polyorch_option(PolyOrch_VSCODE_DEBUG_RUST
    "Generate .vscode launch/tasks configs for polyorch_rust_run targets" OFF
    OR_CONDITION PolyOrch_VSCODE_DEBUG_ALL)
# legacy knob (T-H7 rename): honored one cycle via _polyorch_vscode_debug_gate
set(PolyOrch_RUST_VSCODE_DIR "" CACHE PATH
    "Directory for the generated .vscode files (empty = <CMAKE_SOURCE_DIR>/.vscode)")

# _polyorch_rust_debug_register(HANDLE)
# Collect one launch spec per run target. Skips (with STATUS) cross-routed
# builds -- remote debug is a deferred surface -- and handles without a
# readable artifact path.
function(_polyorch_rust_debug_register HANDLE)
    if(POLYORCH_RUST_CARGO_TARGET)
        message(STATUS
            "polyorch_rust_run(${HANDLE}): VSCode debug config skipped -- "
            "cross-routed artifact (remote debug is deferred)")
        return()
    endif()
    get_target_property(_art "${HANDLE}" IMPORTED_LOCATION)
    get_target_property(_td "${HANDLE}" POLYORCH_RUST_TARGET_DIR)
    if(NOT _art OR _art STREQUAL "NOTFOUND")
        message(STATUS
            "polyorch_rust_run(${HANDLE}): VSCode debug config skipped -- "
            "no artifact path on the handle")
        return()
    endif()
    # cwd = the crate dir (cargo-run convention); fall back to build root
    get_target_property(_mf "${HANDLE}" POLYORCH_RUST_MANIFEST)
    if(_mf AND NOT _mf STREQUAL "NOTFOUND")
        get_filename_component(_cwd "${_mf}" DIRECTORY)
    else()
        set(_cwd "${CMAKE_BINARY_DIR}")
    endif()
    get_filename_component(_bin "${_art}" NAME)
    if(CMAKE_CONFIGURATION_TYPES AND _td AND NOT _td STREQUAL "NOTFOUND")
        # multi-config: the eager location carries a per-CFG genex that no
        # debug adapter evaluates -- expand the two cargo profiles the
        # staging layout guarantees (corr. WP4 dir naming) explicitly.
        foreach(_seg debug release)
            set_property(GLOBAL APPEND PROPERTY POLYORCH_RUST_DEBUG_SPECS
                "${HANDLE}|${_td}/${_seg}/${_bin}|${_cwd}|${_seg}")
        endforeach()
    else()
        # profile/bin segment = artifact path relative to its cargo target-dir
        set(_rel "${_art}")
        if(_td AND NOT _td STREQUAL "NOTFOUND")
            file(RELATIVE_PATH _rel "${_td}" "${_art}")
        endif()
        get_filename_component(_seg "${_rel}" DIRECTORY)
        set_property(GLOBAL APPEND PROPERTY POLYORCH_RUST_DEBUG_SPECS
            "${HANDLE}|${_art}|${_cwd}|${_seg}")
    endif()
endfunction()

# _polyorch_rust_vscode_rows(SPECS LAUNCH_OUT TASKS_OUT)
# Pure spec-table -> JSONC region text (unit-testable offline).
function(_polyorch_rust_vscode_rows SPECS LAUNCH_OUT TASKS_OUT)
    set(_L "")
    set(_K "")
    _polyorch_vscode_ws_path("${CMAKE_BINARY_DIR}" _bldws)
    foreach(_row ${SPECS})
        string(REPLACE "|" ";" _f "${_row}")
        list(GET _f 0 _h)
        list(GET _f 1 _art)
        list(GET _f 2 _cwd)
        list(GET _f 3 _seg)
        # Workspace-relative inside the source tree, absolute outside it (shared rule:
        # _polyorch_vscode_ws_path in PolyOrchVSCodeDebugHelpers.cmake).
        _polyorch_vscode_ws_path("${_art}" _art)
        _polyorch_vscode_ws_path("${_cwd}" _cwd)
        set(_nm "PolyOrch: ${_h} (${_seg})")
        string(APPEND _L
"        {\n"
"            \"name\": \"${_nm}\",\n"
"            \"type\": \"lldb\",\n"
"            \"request\": \"launch\",\n"
"            \"program\": \"${_art}\",\n"
"            \"cwd\": \"${_cwd}\",\n"
"            \"preLaunchTask\": \"${_nm}\"\n"
"        },\n")
        string(APPEND _K
"        {\n"
"            \"label\": \"${_nm}\",\n"
"            \"type\": \"shell\",\n"
"            \"command\": \"cmake\",\n"
"            \"args\": [\"--build\", \"${_bldws}\", \"--target\", \"${_h}-build\"],\n"
"            \"problemMatcher\": []\n"
"        },\n")
    endforeach()
    set(${LAUNCH_OUT} "${_L}" PARENT_SCOPE)
    set(${TASKS_OUT} "${_K}" PARENT_SCOPE)
endfunction()

# _polyorch_rust_region_write(FILE BEGIN END ROWS SHELL SHELL_KIND)
# SHELL = full document template used when FILE is absent (contains %ROWS%);
# BEGIN/END = column-0 marker comment lines; ROWS = comma-terminated rows.
# Returns via out-var: OK | REPLACED | CREATED | PLACED_NEW.

# The managed-region machinery moved to PolyOrchVSCodeDebugHelpers.cmake
# (D32 T1): rust and python faces share ONE region under a single writer;
# this face contributes _polyorch_rust_vscode_rows and the register above.
include("${CMAKE_CURRENT_LIST_DIR}/PolyOrchVSCodeDebugHelpers.cmake")

# Per-round include hook: register the end-of-configure generator ONCE per
# configure round while the option is ON (GLOBAL properties reset every
# round, so re-registration across configures stays correct; multiple
# includes across directories collapse via the shared flag).
get_property(_polyorch_dbg_hooked GLOBAL PROPERTY POLYORCH_VSCODE_HOOKED)
_polyorch_vscode_debug_gate(RUST _dbg_defer_on)
if(_dbg_defer_on AND NOT _polyorch_dbg_hooked)
    set_property(GLOBAL PROPERTY POLYORCH_VSCODE_HOOKED TRUE)
    # DEFER TO THE TOP-LEVEL DIRECTORY'S END, not the including
    # directory's: faces opted in by LATER sibling subdirs must have
    # registered their specs before the single writer runs (measured
    # defect 2026-10-08: python-first subdirectory fired the generator
    # with "node 0" and the later node rows were orphaned forever).
    cmake_language(DEFER DIRECTORY "${CMAKE_SOURCE_DIR}"
        CALL _polyorch_vscode_debug_generate)
endif()

# ---------------------------------------------------------------- ide mount --
# polyorch_rust_ide_mount(TARGET <ide-target> MANIFEST <Cargo.toml> [CRATE <name>]
#                         [FOLDER <f>] [PLAIN])
#   IDE source mount for crates WITHOUT an artifact handle -- hosts keep
#   workspace-member crates (plain rlibs, glue crates) outside the artifact
#   kinds, yet their sources must still appear in IDE target trees, clickable,
#   under the crate's own folder. Attaches the crate's metadata-authoritative
#   source list (+ manifest + lockfile, the same display set the verb nodes
#   use) to TARGET as HEADER_FILE_ONLY sources -- display only, cargo owns the
#   real compile inputs. PLAIN serves them as plain sources (the
#   PolyOrch_RUST_SOURCES_PLAIN escape, per-target instead of global).
#   CRATE defaults to the manifest package name when the manifest declares a
#   single package; pass it explicitly for multi-package manifests.
#   FOLDER sets the IDE grouping folder. Requires the rust face setup only in
#   that the function lives here; the mount itself needs no cargo.
function(polyorch_rust_ide_mount)
    set(_one TARGET MANIFEST CRATE FOLDER)
    cmake_parse_arguments(PARSE_ARGV 0 M "" "${_one}" "")
    if(M_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR "polyorch_rust_ide_mount: unknown args: ${M_UNPARSED_ARGUMENTS}")
    endif()
    _polyorch_rust_must(M_TARGET M_MANIFEST M_CRATE)
    if(NOT TARGET "${M_TARGET}")
        message(FATAL_ERROR "polyorch_rust_ide_mount: no such target '${M_TARGET}'")
    endif()
    # SOFT mount: display-only; an unreadable manifest skips instead of failing
    # the configure (a bare ide-mount target must never gate the build).
    _polyorch_rust_mount_sources("${M_TARGET}" "${M_MANIFEST}" "${M_CRATE}" SOFT)
    if(M_FOLDER)
        set_target_properties("${M_TARGET}" PROPERTIES FOLDER "${M_FOLDER}")
    endif()
endfunction()

# Internal: pure argv builder for one wasm-bindgen run. Shape mirrors
# _polyorch_rust_cbindgen_cmd (env prelude + tool + positional flags), with
# the wasm-bindgen grammar: `--target <flavor> --out-dir <dir> [--out-name
# <n>] <module.wasm>` plus the typescript/decl pairing flag. FLAVOR is
# caller-validated (web | nodejs | bundler | deno -- the tool's own set).
function(_polyorch_rust_wasm_bindgen_cmd)
    cmake_parse_arguments(PARSE_ARGV 0 W ""
        "TOOL;MODULE;FLAVOR;OUT_DIR;OUT_NAME;OUT_CMD" "FLAGS")
    set(W_TYPESCRIPT "")
    foreach(_a IN LISTS W_UNPARSED_ARGUMENTS)
        if(_a STREQUAL "TYPESCRIPT")
            set(W_TYPESCRIPT 1)
        else()
            list(APPEND _extra "${_a}")
        endif()
    endforeach()
    if(_extra)
        message(FATAL_ERROR "_polyorch_rust_wasm_bindgen_cmd: unknown args: ${_extra}")
    endif()
    foreach(_k W_TOOL W_MODULE W_FLAVOR W_OUT_DIR W_OUT_CMD)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "_polyorch_rust_wasm_bindgen_cmd: missing required argument '${_k}'")
        endif()
    endforeach()
    set(_argv "${CMAKE_COMMAND}" -E env
        "RUSTFLAGS=" "${W_TOOL}"
        --target "${W_FLAVOR}"
        --out-dir "${W_OUT_DIR}")
    if(W_OUT_NAME)
        list(APPEND _argv --out-name "${W_OUT_NAME}")
    endif()
    if(W_TYPESCRIPT)
        list(APPEND _argv --typescript)
    endif()
    list(APPEND _argv "${W_MODULE}")
    if(W_FLAGS)
        list(APPEND _argv ${W_FLAGS})
    endif()
    set(${W_OUT_CMD} "${_argv}" PARENT_SCOPE)
endfunction()

# polyorch_rust_wasm_bindgen(TARGET <rust-handle> FLAVOR <f>...
#     [OUT_DIR <dir>] [OUT_NAME <n>] [TYPESCRIPT]
#     [WASM_OPT <AUTO|path|OFF>] [WASM_OPT_FLAGS f...]
#     [WASM_BINDGEN_VERSION <v>] [PREFIX <dir>] [FLAGS f...] [ALLOW_INSTALL])
#
# JS glue + module processing for a wasm32 cdylib handle via wasm-bindgen
# (the WP7 tool-cluster shape: bootstrap -> pure cmd builder -> custom
# command -> regen target). TARGET must be a rust handle whose effective
# triple is a wasm family triple (the family function is the single source
# of triple truth); the module input resolves AUTO from the handle's
# IMPORTED_LOCATION (the D29 naming table: <crate>.wasm, probe-verified
# 2026-10-12) or takes an explicit path. One out-dir per FLAVOR: default
# <gen>/pkg-<flavor>. WASM_OPT AUTO probes wasm-opt (PATH then PREFIX/bin)
# and degrades to keeping the original module when absent -- the web lane's
# measured semantics (the raw size is what gets accounted, v1.1).
#
# Deliverables per flavor: the glue rule (OUTPUT the flavor's .js; DEPFILE
# rerun via --typescript's .d side-channel semantics are tool-owned -- the
# rule DEPENDS on the module artifact and the bootstrap target instead,
# re-invocation is tool-bounded), the wasm-opt pass when a tool is present
# (in-place on the flavor's *_bg.wasm, original preserved as *.raw.wasm --
# byte-shape identical to the web lane's shell), regen target
# regen targets: NAME_PREFIX <lane> -> <lane>-<flavor> (consumer-facing
# flavor words, e.g. visiaengine-wasm-web), else <handle>-wasm-bindgen[.<flavor>].
# FOLDER <dir> mirrors the position rule onto every created target.
function(polyorch_rust_wasm_bindgen)
    cmake_parse_arguments(PARSE_ARGV 0 WB "ALLOW_INSTALL;TYPESCRIPT"
        "TARGET;NAME_PREFIX;OUT_DIR;OUT_NAME;WASM_OPT;WASM_BINDGEN_VERSION;PREFIX;FOLDER"
        "FLAVOR;WASM_OPT_FLAGS;FLAGS")
    if(WB_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_wasm_bindgen: unknown args: ${WB_UNPARSED_ARGUMENTS}")
    endif()
    foreach(_k WB_TARGET WB_FLAVOR)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "polyorch_rust_wasm_bindgen: missing required argument '${_k}'")
        endif()
    endforeach()
    _polyorch_rust_apply_target_prefix(_wb_t "${WB_TARGET}")
    set(WB_TARGET "${_wb_t}")
    _polyorch_rust_require_setup(polyorch_rust_wasm_bindgen)
    if(NOT TARGET "${WB_TARGET}")
        message(FATAL_ERROR
            "polyorch_rust_wasm_bindgen: no such target '${WB_TARGET}' "
            "(register it with polyorch_rust_build first)")
    endif()

    # triple identity: the handle's recorded effective triple (hostbuild-
    # normalized; an empty cross triple IS the host)
    get_target_property(_xt "${WB_TARGET}" POLYORCH_RUST_EFFECTIVE_TRIPLE)
    if(NOT _xt)
        set(_xt "${POLYORCH_RUST_CARGO_TARGET}")
    endif()
    if(NOT _xt)
        set(_xt "${POLYORCH_RUST_HOST_TARGET}")
    endif()
    _polyorch_rust_triple_family("${_xt}" _fam)
    if(NOT _fam STREQUAL "wasm")
        message(FATAL_ERROR
            "polyorch_rust_wasm_bindgen: target '${WB_TARGET}' carries triple "
            "'${_xt}' (family '${_fam}') -- wasm-bindgen needs a wasm-family handle")
    endif()

    # module input: AUTO from the handle's staged location (the escape
    # hatch for explicit paths stays unimplemented until a caller needs it)
    set(_module "$<TARGET_FILE:${WB_TARGET}>")

    # flavors: validated against the tool's own set, one out-dir each
    set(_flavor_outputs "")
    set(_opt_cmds "")
    set(_flavor_count 0)
    foreach(_f ${WB_FLAVOR})
        if(NOT _f MATCHES "^(web|nodejs|bundler|deno)$")
            message(FATAL_ERROR
                "polyorch_rust_wasm_bindgen: unknown FLAVOR '${_f}' (web|nodejs|bundler|deno)")
        endif()
    endforeach()

    set(_prefkw "")
    if(WB_PREFIX)
        set(_prefkw PREFIX "${WB_PREFIX}")
    endif()
    set(_ailkw "")
    if(WB_ALLOW_INSTALL)
        set(_ailkw ALLOW_INSTALL)
    endif()
    set(_qkw "")
    if(NOT PolyOrch_RUST_VERBOSE)
        set(_qkw QUIET)
    endif()
    polyorch_rust_tool_bootstrap(TOOL wasm-bindgen VERSION "${WB_WASM_BINDGEN_VERSION}"
        ${_prefkw} ${_ailkw} ${_qkw}
        OUT_VAR _tok OUT_TARGET _tt)
    if(NOT _tok)
        message(FATAL_ERROR
            "polyorch_rust_wasm_bindgen: wasm-bindgen unavailable -- put it on "
            "PATH or PREFIX/bin, or re-run with ALLOW_INSTALL (cargo install, "
            "crates.io egress). The CLI patch must match the crate pin (the "
            "schema changes every patch; measured mutual rejection).")
    endif()
    set(_tool "${WASM_BINDGEN_TOOL}")
    set(_tdepkw "")
    if(_tt)
        set(_tdepkw DEPENDS "${_tt}")
    endif()

    set(_genroot "${CMAKE_CURRENT_BINARY_DIR}/polyorch_generated/wasm-bindgen/${WB_TARGET}")
    set(_optkw "")
    set(_opt "")
    if(NOT DEFINED WB_WASM_OPT OR WB_WASM_OPT STREQUAL "AUTO")
        find_program(_opt wasm-opt)
        if(NOT _opt AND WB_PREFIX)
            find_program(_opt wasm-opt HINTS "${WB_PREFIX}/bin" NO_DEFAULT_PATH)
        endif()
    elseif(NOT WB_WASM_OPT STREQUAL "OFF")
        set(_opt "${WB_WASM_OPT}")
        if(NOT EXISTS "${_opt}")
            message(FATAL_ERROR
                "polyorch_rust_wasm_bindgen: WASM_OPT '${_opt}' does not exist")
        endif()
    endif()

    foreach(_f ${WB_FLAVOR})
        set(_od "${_genroot}/pkg-${_f}")
        if(WB_OUT_DIR)
            set(_od "${WB_OUT_DIR}/pkg-${_f}")
        endif()
        file(MAKE_DIRECTORY "${_od}")
        set(_js "${_od}/visiaengine_wasm.js")
        # OUT_NAME semantics: the tool derives <out-name>.js / <out-name>_bg.wasm
        # from the module stem by default; an explicit OUT_NAME reroutes them.
        # The stem comes from the HANDLE NAME's dash-normalization (the same
        # crate-name rule the D29 table applies), NOT a TARGET_FILE genex: an
        # UNKNOWN IMPORTED handle whose location is itself a genex has no
        # configure-time base name (measured: 'No target' from TFB_BASE_NAME).
        set(_onkw "")
        set(_stem "${WB_TARGET}")
        if(_stem MATCHES "-shared$|-static$")
            string(REGEX REPLACE "-(shared|static)$" "" _stem "${_stem}")
        endif()
        string(REPLACE "-" "_" _stem "${_stem}")
        if(WB_OUT_NAME)
            set(_js "${_od}/${WB_OUT_NAME}.js")
            set(_stem "${WB_OUT_NAME}")
            set(_onkw OUT_NAME "${WB_OUT_NAME}")
        endif()

        set(_tskw "")
        if(WB_TYPESCRIPT)
            set(_tskw TYPESCRIPT)
        endif()
        _polyorch_rust_wasm_bindgen_cmd(
            TOOL "${_tool}" MODULE "${_module}" FLAVOR "${_f}"
            OUT_DIR "${_od}" ${_onkw} ${_tskw}
            FLAGS ${WB_FLAGS}
            OUT_CMD _cmd)
        # DEPENDS the MEDIATOR, not the IMPORTED handle: a cross mediator is
        # an UNSTAMPED custom target (no OUTPUT file), so a file-level dep on
        # the handle resolves to nothing in the generator (measured: ninja
        # 'missing and no known rule'); the mediator orders the cargo build
        # and the module path rides inside the genex argv.
        add_custom_command(
            OUTPUT "${_js}"
            COMMAND ${_cmd}
            DEPENDS "${WB_TARGET}-build" ${_tdepkw}
            VERBATIM)
        # NAME_PREFIX mode (the consumer-facing shape): NO per-flavor buttons --
        # the flavors ship together (a module change invalidates every glue;
        # a single-crate lane has no independent per-flavor lifecycle), so one
        # <prefix>-js-build aggregate collects every flavor's OUTPUT and ninja's
        # phony semantics keep per-flavor incrementality. Single-flavor needs
        # degrade naturally: pass one FLAVOR and the aggregate has one member.
        # Without NAME_PREFIX the tool-grammar fallback keeps the handle
        # lineage and per-flavor buttons (the supplier-test surface).
        list(APPEND _flavor_outputs "${_js}")
        math(EXPR _flavor_count "${_flavor_count} + 1")
        if(NOT WB_NAME_PREFIX)
            set(_regen "${WB_TARGET}-wasm-bindgen.${_f}")
            add_custom_target(${_regen} DEPENDS "${_js}")
            if(WB_FOLDER)
                set_target_properties(${_regen} PROPERTIES FOLDER "${WB_FOLDER}")
            endif()
            message(STATUS "polyorch_rust_wasm_bindgen: flavor ${_f} -> ${_od} (button: ${_regen})")
        else()
            message(STATUS "polyorch_rust_wasm_bindgen: flavor ${_f} -> ${_od} (into ${WB_NAME_PREFIX}-build)")
        endif()

        # wasm-opt pass (in-place on the flavor's module, original kept --
        # the web lane's byte shape; absent tool = keep the original, the
        # accounting stays the raw size per the v1.1 ruling)
        if(_opt)
            set(_bg "${_od}/${_stem}_bg.wasm")
            set(_bgraw "${_od}/${_stem}_bg.raw.wasm")
            set(_ocmd "${CMAKE_COMMAND}" -E copy "${_bg}" "${_bgraw}"
                COMMAND "${_opt}" -Oz ${WB_WASM_OPT_FLAGS}
                    -o "${_bg}" "${_bgraw}")
            add_custom_command(
                OUTPUT "${_bg}.opt"
                COMMAND ${_ocmd}
                DEPENDS "${_js}" "${_bgraw}"
                VERBATIM)
            # NAME_PREFIX mode: the opt pass rides the aggregate chain (its
            # custom command joins the same phony); fallback keeps its own
            # per-flavor button. Post-processing, not a product.
            if(NOT WB_NAME_PREFIX)
                add_custom_target(${_regen}-opt
                    COMMAND ${_ocmd}
                    DEPENDS "${_js}"
                    USES_TERMINAL)
                if(WB_FOLDER)
                    set_target_properties(${_regen}-opt PROPERTIES FOLDER "${WB_FOLDER}")
                endif()
            endif()
            list(APPEND _opt_cmds "${_ocmd}")
            message(STATUS "polyorch_rust_wasm_bindgen: wasm-opt pass on ${_f} (${_opt})")
        endif()
    endforeach()

    # the NAME_PREFIX aggregate: ONE phony button for every flavor's outputs.
    # Pure DEPENDS: the flavor .js files are file-level OUTPUTs (their rules
    # order the glue), and the opt pass chains via its own OUTPUT depending
    # on the js -- ninja replays whatever is stale, per-flavor incrementality
    # intact. No COMMAND here: a phony that runs nothing cannot mis-order.
    # the serve surface's anchor: WHERE the pkg-<flavor> dirs landed
    # (stamped on the module handle; polyorch_rust_wasm_serve reads it).
    # OUT_DIR given -> pkg-<flavor> lands under it; default -> the
    # generated tree. One root for both, the per-flavor suffix rides the
    # serve side's pkg-<flavor> join.
    if(WB_OUT_DIR)
        set(_wasm_pkg_root "${WB_OUT_DIR}")
    else()
        set(_wasm_pkg_root "${_genroot}")
    endif()
    set_target_properties("${WB_TARGET}" PROPERTIES
        POLYORCH_WASM_PKG_ROOT "${_wasm_pkg_root}"
        POLYORCH_WASM_JS_OUTPUTS "${_flavor_outputs}")
    if(WB_NAME_PREFIX)
        add_custom_target("${WB_NAME_PREFIX}-js-build"
            COMMENT "${WB_NAME_PREFIX}: the js deliverable (all glue flavors)"
            DEPENDS ${_flavor_outputs}
            VERBATIM)
        if(WB_FOLDER)
            set_target_properties("${WB_NAME_PREFIX}-js-build" PROPERTIES FOLDER "${WB_FOLDER}")
        endif()
        message(STATUS "polyorch_rust_wasm_bindgen: aggregate button ${WB_NAME_PREFIX}-js-build (${_flavor_count} flavor(s))")
    endif()
endfunction()

# polyorch_rust_wasm_serve(TARGET <bindgen-target> NAME_PREFIX <p>
#     DIRECTORY <dir> SOURCES <file>... DATA <file>...
#     [FLAVOR <f>] [PORT <n>] [FOLDER <ide>])
#
# The wasm delivery chain's last mile: assemble a static demo directory
# (page files + data + ONE bindgen flavor's pkg mounted as pkg/) and
# serve it with python3's http.server -- ONE button, from stale sources
# to a running page. Serving a stale pkg is structurally impossible: the
# serve target depends on the flavor's file-level OUTPUT, so the glue
# chain (and the wasm module behind it) replays first whenever stale.
#
# MIME: bare python <3.13 serves .wasm as application/octet-stream and
# browsers REJECT it; hosts with /etc/mime.types often serve it anyway
# (measured), but the serving never relies on the host: the command
# injects an extensions_map override for the wasm extension via -c.
# Port-in-use fails loud via EADDRINUSE -- a foreground dev server is
# expected to collide loudly and be restarted, not to scan ports.
function(polyorch_rust_wasm_serve)
    cmake_parse_arguments(PARSE_ARGV 0 WS ""
        "TARGET;NAME_PREFIX;DIRECTORY;FLAVOR;PORT;FOLDER" "SOURCES;DATA")
    if(WS_UNPARSED_ARGUMENTS)
        message(FATAL_ERROR
            "polyorch_rust_wasm_serve: unknown args: ${WS_UNPARSED_ARGUMENTS}")
    endif()
    foreach(_k WS_TARGET WS_NAME_PREFIX WS_DIRECTORY WS_SOURCES)
        if(NOT DEFINED ${_k} OR "${${_k}}" STREQUAL "")
            message(FATAL_ERROR
                "polyorch_rust_wasm_serve: missing required argument '${_k}'")
        endif()
    endforeach()
    # deliberately NO _polyorch_rust_require_setup: the serve surface
    # assembles files and starts a static server -- it never drives
    # cargo/rustc, so a rust toolchain is not its prerequisite (the
    # glue build edge comes from the bindgen side, which had its own
    # setup gate at registration time).
    if(NOT TARGET "${WS_TARGET}")
        message(FATAL_ERROR
            "polyorch_rust_wasm_serve: no such target '${WS_TARGET}'")
    endif()
    set(_flavor "${WS_FLAVOR}")
    if(NOT _flavor)
        set(_flavor web)
    endif()
    set(_port "${WS_PORT}")
    if(NOT _port)
        set(_port 8080)
    endif()
    # the flavor's pkg dir: the bindgen call's OUT_DIR + pkg-<flavor>
    # (the lane records it as the property; the bindgen call stamps it)
    get_target_property(_pkgroot "${WS_TARGET}" POLYORCH_WASM_PKG_ROOT)
    if(NOT _pkgroot)
        message(FATAL_ERROR
            "polyorch_rust_wasm_serve: ${WS_TARGET} carries no "
            "POLYORCH_WASM_PKG_ROOT (call polyorch_rust_wasm_bindgen first)")
    endif()
    set(_pkg "${_pkgroot}/pkg-${_flavor}")
    if(NOT EXISTS "${_pkg}")
        message(FATAL_ERROR
            "polyorch_rust_wasm_serve: pkg dir does not exist: ${_pkg}")
    endif()

    # assembly: copy_if_different each file, copy_directory the pkg.
    # DEPENDS the flavor's .js OUTPUT -- the stale-glue replay edge.
    set(_copy_cmds "")
    foreach(_f ${WS_SOURCES} ${WS_DATA})
        get_filename_component(_fn "${_f}" NAME)
        list(APPEND _copy_cmds
            COMMAND ${CMAKE_COMMAND} -E copy_if_different "${_f}" "${WS_DIRECTORY}/${_fn}")
    endforeach()
    list(APPEND _copy_cmds
        COMMAND ${CMAKE_COMMAND} -E chdir "${WS_DIRECTORY}"
                ${CMAKE_COMMAND} -E copy_directory "${_pkg}" pkg)

    # serve step: python3 http.server with the wasm MIME pinned, in the
    # assembled dir, foreground (USES_TERMINAL; Ctrl-C is the stop).
    # Two live-contact fixes baked in (2026-10-13):
    #  * the -c code is ONE argv element (quoted -- the mid-element
    #    semicolons are python's, argv must not split there);
    #  * the FIRST command creates the assembly dir and every later step
    #    (copies + server) runs `cmake -E chdir` INTO it explicitly --
    #    WORKING_DIRECTORY on the target is evaluated by the generator
    #    before the first command runs and fails on a fresh tree.
    # the server binary: serve is self-sufficient (no setup gate), so it
    # locates its own interpreter -- the pixi/conda pythons on this repo's
    # hosts all qualify; a bare host without python3 fails loud here.
    find_package(Python3 QUIET COMPONENTS Interpreter)
    if(NOT Python3_EXECUTABLE)
        message(FATAL_ERROR
            "polyorch_rust_wasm_serve: no python3 found (the static server "
            "is python3 http.server); install python3 or set Python3_EXECUTABLE")
    endif()
    # The serve body is a GENERATED .py file, not a -c one-liner: a ';'
    # inside the code re-enters CMake list semantics (the command-list
    # expansion splits it into separate argv -- measured: python ran only
    # "import http.server,sys" and exited 0, the server never bound; the
    # same C21 class wearing a new hat). Writing the script kills the
    # quoting ladder entirely.
    set(_serve_script "${CMAKE_CURRENT_BINARY_DIR}/polyorch-wasm-serve-${_port}.py")
    file(WRITE "${_serve_script}"
"import http.server
"
"h = http.server.SimpleHTTPRequestHandler
"
"h.extensions_map['wasm'] = 'application/wasm'
"
"http.server.test(HandlerClass=h, port=${_port})
")
    set(_serve_cmd "${Python3_EXECUTABLE}" "${_serve_script}")
    # the glue edge AT CONSTRUCTION: every flavor's .js OUTPUT is a file-level
    # DEPENDS (the copy_directory step reads them at RUN time -- without this
    # edge a fresh tree served an empty pkg/; measured, T-H11 live catch.
    # A post-hoc set_property(DEPENDS) does NOT reach the Ninja graph --
    # also measured; constructor is the only door).
    get_target_property(_jsouts "${WS_TARGET}" POLYORCH_WASM_JS_OUTPUTS)
    if(NOT _jsouts OR _jsouts STREQUAL "NOTFOUND")
        set(_jsouts "")
    endif()
    add_custom_target("${WS_NAME_PREFIX}-serve"
        COMMAND ${CMAKE_COMMAND} -E make_directory "${WS_DIRECTORY}"
        ${_copy_cmds}
        COMMAND ${CMAKE_COMMAND} -E chdir "${WS_DIRECTORY}" ${_serve_cmd}
        DEPENDS ${_jsouts}
        USES_TERMINAL
        VERBATIM
        COMMENT "${WS_NAME_PREFIX}: assemble + serve http://127.0.0.1:${_port} (Ctrl-C stops)")
    if(TARGET "${WS_TARGET}-build")
        add_dependencies("${WS_NAME_PREFIX}-serve" "${WS_TARGET}-build")
    endif()
    # the button shows its own stage list: the assembled page/data files ride
    # SOURCES (custom-target SOURCES are IDE display only -- nothing compiles;
    # the header_face viewer mechanism). Without it the serve node is headless
    # in the IDE tree and its inputs are only findable on disk (user catch,
    # T-H11: "that target did not include its sources").
    set_target_properties("${WS_NAME_PREFIX}-serve" PROPERTIES
        SOURCES "${WS_SOURCES};${WS_DATA}")
    if(WS_FOLDER)
        set_target_properties("${WS_NAME_PREFIX}-serve" PROPERTIES FOLDER "${WS_FOLDER}")
    endif()
    message(STATUS "polyorch_rust_wasm_serve: button ${WS_NAME_PREFIX}-serve (flavor ${_flavor}, port ${_port})")
endfunction()

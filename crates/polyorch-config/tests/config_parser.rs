use polyorch_config::{Config, ConfigError, SelectorKind, TaskKind};
use std::path::PathBuf;

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn base() -> String {
    r#"
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[env.dev]
provider = "pixi"

[exec.host]
provider = "host"

[targets.cpp]
adapter = "cmake"
manifest = "native/CMakePresets.json"
preset = "release"

[targets.rust]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
package = "host"
profile = "release"
needs = ["target:cpp"]
"#
    .to_string()
}

fn with_extra(extra: &str) -> String {
    format!("{}\n{}\n", base(), extra)
}

fn err(src: &str) -> ConfigError {
    Config::parse(src).expect_err("config should fail")
}

fn err_code(src: &str) -> String {
    err(src).code
}

#[test]
fn workspace_min_fixture_parses() {
    let cfg = Config::load(&repo("tests/fixtures/workspace-min/polyorch.toml")).unwrap();
    assert_eq!(cfg.workspace.name, "acme");
    assert_eq!(cfg.workspace.schema, 1);
    assert!(cfg.targets.contains_key("cpp_core"));
    assert!(cfg.targets.contains_key("host"));
    assert!(cfg.tasks.contains_key("release_ready"));
    assert_eq!(cfg.platform_sets["linux"].platforms, vec!["linux-x64"]);
    let copy = &cfg.tasks["copy_assets"];
    assert_eq!(copy.kind, TaskKind::Copy);
    assert_eq!(copy.from, vec!["frontend/dist/"]);
    assert_eq!(copy.to.as_deref(), Some("out/www/"));
    assert_eq!(copy.effective_outputs(), vec!["out/www/"]);
    let link = &cfg.tasks["link_lib"];
    assert_eq!(link.kind, TaskKind::Link);
    assert!(link.replace);
    let group = &cfg.tasks["release_ready"];
    assert_eq!(group.kind, TaskKind::Group);
    assert_eq!(group.needs().len(), 4);
    assert_eq!(
        cfg.resolve_target_bindings(&cfg.targets["cpp_core"])
            .unwrap(),
        ("dev".into(), "host".into(), None)
    );
    assert_eq!(
        cfg.resolve_task_bindings(&cfg.tasks["gen_bindings"])
            .unwrap(),
        ("dev".into(), "host".into(), None)
    );

    let target = cfg.resolve_selector("target:cpp_core#test").unwrap();
    assert_eq!(target.kind, SelectorKind::Target);
    assert_eq!(target.id, "cpp_core");
    assert_eq!(target.verb.as_deref(), Some("test"));
    let bare = cfg.resolve_selector("host").unwrap();
    assert_eq!(bare.kind, SelectorKind::Target);
    assert_eq!(bare.verb.as_deref(), Some("build"));
    let task = cfg.resolve_selector("task:gen_bindings").unwrap();
    assert_eq!(task.kind, SelectorKind::Task);
    assert_eq!(task.id, "gen_bindings");
    let artifact = cfg.resolve_selector("artifact:host/bin/host").unwrap();
    assert_eq!(artifact.kind, SelectorKind::Artifact);
    assert_eq!(artifact.target.as_deref(), Some("host"));
    assert_eq!(artifact.artifact.as_deref(), Some("bin/host"));
}

#[test]
fn negative_fixture_files_fail_with_expected_codes() {
    let cases = [
        ("absolute-path.toml", "POLYORCH_CONFIG_INVALID_PATH"),
        ("platform-both.toml", "POLYORCH_CONFIG_INVALID_VALUE"),
        (
            "provider-fallback.toml",
            "POLYORCH_CONFIG_PROVIDER_FALLBACK_FORBIDDEN",
        ),
        ("raw-flags.toml", "POLYORCH_CONFIG_UNKNOWN_KEY"),
        ("task-env-string.toml", "POLYORCH_CONFIG_INVALID_TYPE"),
        ("unknown-key.toml", "POLYORCH_CONFIG_UNKNOWN_KEY"),
    ];
    for (name, expected) in cases {
        let path = repo("tests/negative/config").join(name);
        let src = std::fs::read_to_string(&path).unwrap();
        let e = Config::parse(&src).expect_err(name);
        assert_eq!(e.code, expected, "{name}: {}", e.message);
    }
}

#[test]
fn syntax_and_closed_schema_errors() {
    assert_eq!(
        err_code("not = [ valid toml"),
        "POLYORCH_CONFIG_INVALID_SYNTAX"
    );
    assert_eq!(
        err_code(
            "[workspace]\nname = \"a\"\nschema = 1\npolyorch = \"0.1\"\n[workspace]\nname = \"b\""
        ),
        "POLYORCH_CONFIG_DUPLICATE_ID"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = 1\npolyorch = \"0.1\"\nmembers = []\n"),
        "POLYORCH_CONFIG_UNKNOWN_KEY"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = 1\npolyorch = \"0.1\"\n[target.x]\nadapter = \"cmake\"\nmanifest = \"x\"\n"),
        "POLYORCH_CONFIG_UNKNOWN_KEY"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = 1\npolyorch = \"0.1\"\n[metadata]\nx = 1\n"),
        "POLYORCH_CONFIG_UNKNOWN_KEY"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = 1\n"),
        "POLYORCH_CONFIG_MISSING_KEY"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = \"1\"\npolyorch = \"0.1\"\n"),
        "POLYORCH_CONFIG_INVALID_TYPE"
    );
    assert_eq!(
        err_code("[workspace]\nname = \"a\"\nschema = 2\npolyorch = \"0.1\"\n"),
        "POLYORCH_CONFIG_UNSUPPORTED_SCHEMA"
    );
    let e = err(&with_extra("[tasks.bad]\nkind = \"bogus\"\n"));
    assert_eq!(e.code, "POLYORCH_CONFIG_INVALID_VALUE");
}

#[test]
fn selector_errors_and_bare_ambiguity() {
    let src = with_extra(
        r#"
[targets.both]
adapter = "cmake"
manifest = "x"
[tasks.both]
kind = "group"
needs = []
"#,
    );
    let cfg = Config::parse(&src).unwrap();
    assert_eq!(
        cfg.resolve_selector("both").unwrap_err().code,
        "POLYORCH_CONFIG_AMBIGUOUS_SELECTOR"
    );
    assert_eq!(
        cfg.resolve_selector("target:nope").unwrap_err().code,
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
    assert_eq!(
        cfg.resolve_selector("task:nope").unwrap_err().code,
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
    assert_eq!(
        cfg.resolve_selector("artifact:nope/bin").unwrap_err().code,
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
    assert_eq!(
        cfg.resolve_selector("target:cpp#bogus").unwrap_err().code,
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        cfg.resolve_selector("artifact:cpp/bin/../x")
            .unwrap_err()
            .code,
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        cfg.resolve_selector("artifact:cpp/").unwrap_err().code,
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
    assert_eq!(
        cfg.resolve_selector("wat").unwrap_err().code,
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );
    assert_eq!(
        cfg.resolve_selector("bad:thing").unwrap_err().code,
        "POLYORCH_CONFIG_INVALID_VALUE"
    );
}

#[test]
fn dependency_cycles_and_duplicate_edges() {
    let cycle = r#"
[workspace]
name = "acme"
schema = 1
polyorch = "0.1"
[defaults]
env = "dev"
exec = "host"
[env.dev]
provider = "pixi"
[exec.host]
provider = "host"
[targets.a]
adapter = "cmake"
manifest = "a"
needs = ["target:b"]
[targets.b]
adapter = "cmake"
manifest = "b"
needs = ["target:a"]
"#;
    assert_eq!(err_code(cycle), "POLYORCH_CONFIG_CYCLE");

    let self_task = with_extra("[tasks.loop]\nkind = \"group\"\nneeds = [\"task:loop\"]\n");
    assert_eq!(err_code(&self_task), "POLYORCH_CONFIG_CYCLE");

    let cross = with_extra(
        r#"
[targets.t]
adapter = "cmake"
manifest = "t"
needs = ["task:t"]
[tasks.t]
kind = "group"
needs = ["target:t"]
"#,
    );
    assert_eq!(err_code(&cross), "POLYORCH_CONFIG_CYCLE");

    let dup = with_extra(
        r#"
[targets.dup]
adapter = "cmake"
manifest = "dup"
needs = ["target:cpp", "target:cpp#build"]
"#,
    );
    assert_eq!(err_code(&dup), "POLYORCH_CONFIG_DUPLICATE_EDGE");

    let dup_task = with_extra(
        r#"
[tasks.a]
kind = "group"
needs = ["target:rust#build", "task:b"]
[tasks.b]
kind = "group"
needs = ["target:cpp"]
[tasks.dup]
kind = "group"
needs = ["task:a", "task:a"]
"#,
    );
    assert_eq!(err_code(&dup_task), "POLYORCH_CONFIG_DUPLICATE_EDGE");
}

#[test]
fn unknown_refs_and_artifact_needs() {
    let missing_target = with_extra(
        r#"
[targets.bad]
adapter = "cmake"
manifest = "x"
needs = ["target:missing"]
"#,
    );
    assert_eq!(err_code(&missing_target), "POLYORCH_CONFIG_UNKNOWN_REF");

    let missing_task = with_extra("[tasks.bad]\nkind = \"group\"\nneeds = [\"task:missing\"]\n");
    assert_eq!(err_code(&missing_task), "POLYORCH_CONFIG_UNKNOWN_REF");

    let missing_native =
        with_extra("[tasks.bad]\nkind = \"native\"\ntarget = \"missing\"\nverb = \"build\"\n");
    assert_eq!(err_code(&missing_native), "POLYORCH_CONFIG_UNKNOWN_REF");

    let unknown_binding =
        with_extra("[targets.x]\nadapter = \"cmake\"\nmanifest = \"x\"\nenv = \"missing\"\n");
    assert_eq!(err_code(&unknown_binding), "POLYORCH_CONFIG_UNKNOWN_REF");

    let unknown_platform_set = with_extra(
        "[targets.x]\nadapter = \"cmake\"\nmanifest = \"x\"\nplatform_set = \"missing\"\n",
    );
    assert_eq!(
        err_code(&unknown_platform_set),
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );

    let unknown_artifact_target = with_extra(
        r#"
[targets.x]
adapter = "cmake"
manifest = "x"
needs = ["artifact:nope/bin"]
"#,
    );
    assert_eq!(
        err_code(&unknown_artifact_target),
        "POLYORCH_CONFIG_UNKNOWN_REF"
    );

    let good_artifact = with_extra(
        r#"
[targets.x]
adapter = "cmake"
manifest = "x"
needs = ["artifact:cpp/bin/host", "artifact:rust/lib/libengine.so"]
"#,
    );
    Config::parse(&good_artifact).unwrap();

    for bad in [
        "artifact:cpp/bin/../evil",
        "artifact:cpp/bin//x",
        "artifact:cpp/a:b",
        "target:cpp#bogus",
        "target:cpp#build#test",
        "dependency:cpp",
    ] {
        let src = with_extra(&format!(
            "[targets.x]\nadapter = \"cmake\"\nmanifest = \"x\"\nneeds = [\"{bad}\"]\n"
        ));
        assert_eq!(err_code(&src), "POLYORCH_CONFIG_INVALID_VALUE", "{bad}");
    }
}

#[test]
fn binding_resolution_and_ambiguity() {
    let ambiguous = with_extra(
        r#"
[env.second]
provider = "system"
[targets.x]
adapter = "cmake"
manifest = "x"
env = "dev"
"#,
    );
    // Explicit selection is valid even with multiple bindings.
    let cfg = Config::parse(&ambiguous).unwrap();
    let (env, exec, deps) = cfg.resolve_target_bindings(&cfg.targets["x"]).unwrap();
    assert_eq!((env.as_str(), exec.as_str(), deps), ("dev", "host", None));

    let no_default = r#"
[workspace]
name = "acme"
schema = 1
polyorch = "0.1"
[env.dev]
provider = "pixi"
[env.sys]
provider = "system"
[exec.host]
provider = "host"
[targets.x]
adapter = "cmake"
manifest = "x"
"#;
    let e = err(no_default);
    assert_eq!(e.code, "POLYORCH_CONFIG_MISSING_KEY");
    assert!(e.message.contains("ambiguous"));

    let no_env = r#"
[workspace]
name = "acme"
schema = 1
polyorch = "0.1"
[exec.host]
provider = "host"
[targets.x]
adapter = "cmake"
manifest = "x"
"#;
    assert_eq!(err_code(no_env), "POLYORCH_CONFIG_MISSING_KEY");

    let deps_explicit = with_extra(
        r#"
[deps.vcpkg]
provider = "vcpkg"
[targets.x]
adapter = "cmake"
manifest = "x"
deps = "vcpkg"
"#,
    );
    let cfg = Config::parse(&deps_explicit).unwrap();
    assert_eq!(
        cfg.resolve_target_bindings(&cfg.targets["x"]).unwrap().2,
        Some("vcpkg".into())
    );
    assert_eq!(
        cfg.resolve_target_bindings(&cfg.targets["cpp"]).unwrap().2,
        None
    );
}

#[test]
fn task_kind_rules() {
    let copy_outputs =
        with_extra("[tasks.c]\nkind = \"copy\"\nfrom = \"a\"\nto = \"b\"\noutputs = [\"x\"]\n");
    assert_eq!(err_code(&copy_outputs), "POLYORCH_CONFIG_INVALID_VALUE");

    let copy_inputs =
        with_extra("[tasks.c]\nkind = \"copy\"\nfrom = \"a\"\nto = \"b\"\ninputs = [\"x\"]\n");
    assert_eq!(err_code(&copy_inputs), "POLYORCH_CONFIG_INVALID_VALUE");

    let copy_missing_to = with_extra("[tasks.c]\nkind = \"copy\"\nfrom = \"a\"\n");
    assert_eq!(err_code(&copy_missing_to), "POLYORCH_CONFIG_MISSING_KEY");

    let copy_empty_from = with_extra("[tasks.c]\nkind = \"copy\"\nfrom = []\nto = \"b\"\n");
    assert_eq!(err_code(&copy_empty_from), "POLYORCH_CONFIG_INVALID_VALUE");

    let link_from_array = with_extra(
        "[tasks.l]\nkind = \"link\"\nmode = \"symlink\"\nfrom = [\"a\", \"b\"]\nto = \"c\"\n",
    );
    assert_eq!(err_code(&link_from_array), "POLYORCH_CONFIG_INVALID_VALUE");

    let link_single_array =
        with_extra("[tasks.l]\nkind = \"link\"\nmode = \"symlink\"\nfrom = [\"a\"]\nto = \"c\"\n");
    assert_eq!(
        err_code(&link_single_array),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );

    let link_missing_mode = with_extra("[tasks.l]\nkind = \"link\"\nfrom = \"a\"\nto = \"c\"\n");
    assert_eq!(err_code(&link_missing_mode), "POLYORCH_CONFIG_MISSING_KEY");

    let link_bad_mode =
        with_extra("[tasks.l]\nkind = \"link\"\nmode = \"copy\"\nfrom = \"a\"\nto = \"c\"\n");
    assert_eq!(err_code(&link_bad_mode), "POLYORCH_CONFIG_INVALID_VALUE");

    let link_exclude = with_extra(
        "[tasks.l]\nkind = \"link\"\nmode = \"hardlink\"\nfrom = \"a\"\nto = \"c\"\nexclude = [\"x\"]\n",
    );
    assert_eq!(err_code(&link_exclude), "POLYORCH_CONFIG_INVALID_VALUE");

    let exec_both = with_extra(
        "[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nscript = \"tools/a.js\"\nruntime = \"js\"\n",
    );
    assert_eq!(err_code(&exec_both), "POLYORCH_CONFIG_INVALID_VALUE");

    let exec_script_no_runtime =
        with_extra("[tasks.e]\nkind = \"exec\"\nscript = \"tools/a.js\"\n");
    assert_eq!(
        err_code(&exec_script_no_runtime),
        "POLYORCH_CONFIG_MISSING_KEY"
    );

    let exec_bad_runtime =
        with_extra("[tasks.e]\nkind = \"exec\"\nscript = \"tools/a.js\"\nruntime = \"python\"\n");
    assert_eq!(err_code(&exec_bad_runtime), "POLYORCH_CONFIG_INVALID_VALUE");

    let exec_args_command =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nargs = [\"--x\"]\n");
    assert_eq!(
        err_code(&exec_args_command),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );

    let exec_empty_command = with_extra("[tasks.e]\nkind = \"exec\"\ncommand = []\n");
    assert_eq!(
        err_code(&exec_empty_command),
        "POLYORCH_CONFIG_INVALID_VALUE"
    );

    let exec_empty_arg = with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\", \"\"]\n");
    assert_eq!(err_code(&exec_empty_arg), "POLYORCH_CONFIG_INVALID_VALUE");

    let group_outputs = with_extra("[tasks.g]\nkind = \"group\"\nneeds = []\noutputs = [\"x\"]\n");
    assert_eq!(err_code(&group_outputs), "POLYORCH_CONFIG_INVALID_VALUE");

    let group_timeout = with_extra("[tasks.g]\nkind = \"group\"\nneeds = []\ntimeout = \"1s\"\n");
    assert_eq!(err_code(&group_timeout), "POLYORCH_CONFIG_INVALID_VALUE");

    let group_missing_needs = with_extra("[tasks.g]\nkind = \"group\"\n");
    assert_eq!(
        err_code(&group_missing_needs),
        "POLYORCH_CONFIG_MISSING_KEY"
    );

    let native_missing_verb = with_extra("[tasks.n]\nkind = \"native\"\ntarget = \"cpp\"\n");
    assert_eq!(
        err_code(&native_missing_verb),
        "POLYORCH_CONFIG_MISSING_KEY"
    );

    let native_bad_verb =
        with_extra("[tasks.n]\nkind = \"native\"\ntarget = \"cpp\"\nverb = \"bogus\"\n");
    assert_eq!(err_code(&native_bad_verb), "POLYORCH_CONFIG_INVALID_VALUE");

    let good = with_extra(
        r#"
[tasks.n]
kind = "native"
target = "cpp"
verb = "build"
inputs = ["src/**/*.cpp"]
outputs = ["out/app"]
cwd = "."
[tasks.e]
kind = "exec"
script = "tools/a.js"
runtime = "js"
args = ["--x", ""]
limits = { time = "60s", memory = "256MiB", stack = "1MiB", ticks = 1, log_buffer = "16MiB" }
timeout = "5m"
exclusive = true
[tasks.c]
kind = "copy"
from = ["a/"]
to = "b/"
exclude = ["**/*.map"]
replace = true
[tasks.l]
kind = "link"
mode = "hardlink"
from = "a"
to = "b"
replace = false
[tasks.g]
kind = "group"
needs = ["task:n", "task:e", "task:c", "task:l"]
"#,
    );
    let cfg = Config::parse(&good).unwrap();
    assert!(cfg.tasks["e"].exclusive);
    assert_eq!(cfg.tasks["e"].env.keys().len(), 0);
    assert_eq!(cfg.tasks["n"].kind, TaskKind::Native);
}

#[test]
fn adapter_selector_checks() {
    for (section, expected) in [
        (
            "[targets.bad]\nadapter = \"cmake\"\nmanifest = \"x\"\npreset = \"--release\"\n",
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
        ),
        (
            "[targets.bad]\nadapter = \"cmake\"\nmanifest = \"x\"\npackage = \"host\"\n",
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
        ),
        (
            "[targets.bad]\nadapter = \"cargo\"\nmanifest = \"x\"\npreset = \"release\"\n",
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
        ),
        (
            "[targets.bad]\nadapter = \"process\"\nmanifest = \"x\"\npreset = \"release\"\n",
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
        ),
        (
            "[targets.bad]\nadapter = \"cargo\"\nmanifest = \"x\"\nfeatures = [\"--all\"]\n",
            "POLYORCH_CONFIG_ADAPTER_SELECTOR_INVALID",
        ),
    ] {
        assert_eq!(err_code(&with_extra(section)), expected, "{section}");
    }
    let good = with_extra(
        r#"
[targets.c]
adapter = "cmake"
manifest = "x"
preset = "release"
native_target = "host"
"#,
    );
    assert!(Config::parse(&good).is_ok());
    let good_proc = with_extra(
        "[targets.p]\nadapter = \"process\"\nmanifest = \"process.toml\"\nrequires_host = \"linux-x64\"\n",
    );
    assert!(Config::parse(&good_proc).is_ok());
    let bad_proc = with_extra(
        "[targets.p]\nadapter = \"process\"\nmanifest = \"process.toml\"\nrequires_host = \"solaris-sparc\"\n",
    );
    assert_eq!(err_code(&bad_proc), "POLYORCH_CONFIG_UNKNOWN_PLATFORM");
}

#[test]
fn path_glob_timeout_limits_and_environment_checks() {
    for bad_path in ["/abs/x", "../x", "a/../b", ""] {
        let src = with_extra(&format!(
            "[targets.bad]\nadapter = \"cmake\"\nmanifest = \"{bad_path}\"\n"
        ));
        assert_eq!(err_code(&src), "POLYORCH_CONFIG_INVALID_PATH", "{bad_path}");
    }
    let bad_cwd =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\ncwd = \"../escape\"\n");
    assert_eq!(err_code(&bad_cwd), "POLYORCH_CONFIG_INVALID_PATH");

    let bad_env_manifest =
        with_extra("[env.bad]\nprovider = \"pixi\"\nmanifest = \"/pixi.toml\"\n");
    assert_eq!(err_code(&bad_env_manifest), "POLYORCH_CONFIG_INVALID_PATH");

    let bad_input = with_extra(
        "[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\ninputs = [\"/etc/passwd\"]\n",
    );
    assert_eq!(err_code(&bad_input), "POLYORCH_TASK_GLOB_ESCAPE");

    let bad_exclude = with_extra(
        "[tasks.c]\nkind = \"copy\"\nfrom = \"a\"\nto = \"b\"\nexclude = [\"../secret\"]\n",
    );
    assert_eq!(err_code(&bad_exclude), "POLYORCH_TASK_GLOB_ESCAPE");

    let bad_output =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\noutputs = [\"../out\"]\n");
    assert_eq!(err_code(&bad_output), "POLYORCH_CONFIG_INVALID_PATH");

    for bad_glob in ["{a,b}", "@(a|b)", "[abc", "!(a)"] {
        let src = with_extra(&format!(
            "[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\ninputs = [\"{bad_glob}\"]\n"
        ));
        let code = err_code(&src);
        assert!(
            code == "POLYORCH_TASK_GLOB_INVALID" || code == "POLYORCH_CONFIG_INVALID_VALUE",
            "{bad_glob}: {code}"
        );
    }

    let bad_timeout =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\ntimeout = \"5 minutes\"\n");
    assert_eq!(err_code(&bad_timeout), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_limit_unit = with_extra(
        "[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nlimits = { memory = \"256MB\" }\n",
    );
    assert_eq!(err_code(&bad_limit_unit), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_ticks =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nlimits = { ticks = 0 }\n");
    assert_eq!(err_code(&bad_ticks), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_exclusive =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nexclusive = \"yes\"\n");
    assert_eq!(err_code(&bad_exclusive), "POLYORCH_CONFIG_INVALID_TYPE");

    let bad_secret = with_extra(
        "[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\nsecrets = [\"bad-secret\"]\n",
    );
    assert_eq!(err_code(&bad_secret), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_pass_env =
        with_extra("[tasks.e]\nkind = \"exec\"\ncommand = [\"true\"]\npass_env = [\"1BAD\"]\n");
    assert_eq!(err_code(&bad_pass_env), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_platform = with_extra(
        "[targets.bad]\nadapter = \"cmake\"\nmanifest = \"x\"\nplatforms = [\"plan9-x64\"]\n",
    );
    assert_eq!(err_code(&bad_platform), "POLYORCH_CONFIG_UNKNOWN_PLATFORM");

    let bad_platform_set = with_extra("[platform_sets.bad]\nplatforms = [\"plan9-x64\"]\n");
    assert_eq!(
        err_code(&bad_platform_set),
        "POLYORCH_CONFIG_UNKNOWN_PLATFORM"
    );

    let good = with_extra(
        r#"
[targets.c]
adapter = "cmake"
manifest = "native/CMakePresets.json"
platforms = ["linux-x64", "linux-arm64"]
[tasks.e]
kind = "exec"
command = ["echo", "hi"]
cwd = "."
inputs = ["src/**/*.?pp", "src/**/*.cpp"]
outputs = ["out/"]
pass_env = ["HOME", "_FOO2"]
secrets = ["TOKEN", "_A1"]
timeout = "30s"
exclusive = false
limits = { time = "500ms", memory = "1GiB", stack = "1MiB", ticks = 100, log_buffer = "16MiB" }
"#,
    );
    assert!(Config::parse(&good).is_ok());
}

#[test]
fn plugin_checks() {
    let bad_kind = with_extra("[plugins.p]\nkind = \"unknown\"\ncommand = [\"tools/p\"]\n");
    assert_eq!(err_code(&bad_kind), "POLYORCH_CONFIG_INVALID_VALUE");

    let empty_command = with_extra("[plugins.p]\nkind = \"adapter\"\ncommand = []\n");
    assert_eq!(err_code(&empty_command), "POLYORCH_CONFIG_INVALID_VALUE");

    let shell_command =
        with_extra("[plugins.p]\nkind = \"adapter\"\ncommand = \"tools/p --stdio\"\n");
    assert_eq!(err_code(&shell_command), "POLYORCH_CONFIG_INVALID_TYPE");

    let bad_pass_env = with_extra(
        "[plugins.p]\nkind = \"execution\"\ncommand = [\"tools/p\"]\npass_env = [\"1BAD\"]\n",
    );
    assert_eq!(err_code(&bad_pass_env), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_secret = with_extra(
        "[plugins.p]\nkind = \"environment\"\ncommand = [\"tools/p\"]\nsecrets = [\"bad\"]\n",
    );
    assert_eq!(err_code(&bad_secret), "POLYORCH_CONFIG_INVALID_VALUE");

    let bad_env_key = with_extra(
        "[plugins.p]\nkind = \"adapter\"\ncommand = [\"tools/p\"]\nenv = { \"1BAD\" = \"x\" }\n",
    );
    assert_eq!(err_code(&bad_env_key), "POLYORCH_CONFIG_INVALID_VALUE");

    let newline_arg =
        with_extra("[plugins.p]\nkind = \"adapter\"\ncommand = [\"tools/p\", \"a\\nb\"]\n");
    assert_eq!(err_code(&newline_arg), "POLYORCH_CONFIG_INVALID_VALUE");

    let good = with_extra(
        r#"
[plugins.p]
kind = "adapter"
command = ["tools/p", "--stdio"]
env = { A = "1" }
pass_env = ["HOME"]
secrets = ["TOKEN"]
"#,
    );
    assert!(Config::parse(&good).is_ok());
}

#[test]
fn cache_key_descriptor_is_stable_and_secret_free() {
    let cfg = Config::parse(&with_extra(
        r#"
[tasks.e]
kind = "exec"
command = ["echo", "hi"]
inputs = ["a.txt"]
outputs = ["out.txt"]
secrets = ["TOKEN"]
"#,
    ))
    .unwrap();
    let descriptor = cfg.cache_key_descriptor();
    assert_eq!(descriptor["cacheKeyVersion"], 1);
    assert_eq!(descriptor["tasks"]["e"]["kind"], "exec");
    assert_eq!(descriptor["tasks"]["e"]["inputs"][0], "a.txt");
    assert_eq!(descriptor["tasks"]["e"]["outputs"][0], "out.txt");
    assert_eq!(descriptor["tasks"]["e"]["secrets"][0], "TOKEN");
    assert_eq!(descriptor, cfg.cache_key_descriptor());
}

#[test]
fn optional_platform_prerequisites_validate_target_and_task() {
    let good = with_extra(
        r#"
[tasks.work]
kind = "exec"
command = ["echo", "hi"]
prerequisites = { libc = "glibc", glibc_min = "2.31", libstdcxx_min = "GLIBCXX_3.4.28", linux_kernel_min = "5.15", distro_constraint = { id = "ubuntu", version_min = "20.04", version_max = "24.04" } }
"#,
    );
    let cfg = Config::parse(&good).unwrap();
    let task = cfg.tasks.get("work").unwrap();
    assert_eq!(
        task.prerequisites.as_ref().unwrap().glibc_min.as_deref(),
        Some("2.31")
    );
    let target = with_extra(
        "\n[targets.with_prereq]\nadapter = \"process\"\nmanifest = \"process.toml\"\nprerequisites = { libc = \"musl\", linux_kernel_min = \"5.10\" }\n",
    );
    assert!(Config::parse(&target).is_ok());
    for bad in [
        "prerequisites = { libc = \"uclibc\" }",
        "prerequisites = { glibc_min = \"2\" }",
        "prerequisites = { libstdcxx_min = \"GLIBC_2.31\" }",
    ] {
        let source = with_extra(&format!(
            "[targets.with_prereq]\nadapter = \"process\"\nmanifest = \"process.toml\"\n{bad}\n"
        ));
        assert_eq!(err_code(&source), "POLYORCH_CONFIG_INVALID_VALUE", "{bad}");
    }
    let unknown = with_extra(
        "[targets.with_prereq]\nadapter = \"process\"\nmanifest = \"process.toml\"\nprerequisites = { unknown = 1 }\n",
    );
    assert_eq!(err_code(&unknown), "POLYORCH_CONFIG_UNKNOWN_KEY");
}

#[test]
fn version_requirement_evaluation() {
    use polyorch_config::version_satisfies;
    assert!(version_satisfies("0.1.0", ">=0.1,<0.2"));
    assert!(version_satisfies("0.1.5", "0.1"));
    assert!(!version_satisfies("0.2.0", "0.1"));
    assert!(version_satisfies("0.1.2", "^0.1.0"));
    assert!(!version_satisfies("0.2.0", "^0.1.0"));
    assert!(version_satisfies("1.5.0", "^1.2.3"));
    assert!(version_satisfies("0.1.9", "~0.1.2"));
    assert!(!version_satisfies("0.2.0", "~0.1.2"));
    assert!(!version_satisfies("0.1.0", ">0.1,<0.2"));
    assert!(!version_satisfies("bogus", ">=0.1,<0.2"));
}

#[test]
fn node_package_manager_validation() {
    for manager in ["pnpm", "npm", "yarn"] {
        let good = with_extra(&format!(
            "[targets.node]\nadapter = \"node\"\nmanifest = \"node/package.json\"\npackage_manager = \"{manager}\"\n"
        ));
        let cfg = Config::parse(&good).unwrap();
        assert_eq!(
            cfg.targets["node"].package_manager.as_deref(),
            Some(manager)
        );
    }
    let omitted =
        with_extra("[targets.node]\nadapter = \"node\"\nmanifest = \"node/package.json\"\n");
    assert!(Config::parse(&omitted).unwrap().targets["node"]
        .package_manager
        .is_none());
    let bad_value = with_extra(
        "[targets.node]\nadapter = \"node\"\nmanifest = \"node/package.json\"\npackage_manager = \"bun\"\n",
    );
    assert_eq!(err_code(&bad_value), "POLYORCH_CONFIG_INVALID_VALUE");
    for adapter in ["cargo", "process", "python"] {
        let manifest = match adapter {
            "python" => "python/pyproject.toml",
            "process" => "process.toml",
            _ => "Cargo.toml",
        };
        let wrong_adapter = with_extra(&format!(
            "[targets.bad]\nadapter = \"{adapter}\"\nmanifest = \"{manifest}\"\npackage_manager = \"npm\"\n"
        ));
        assert_eq!(
            err_code(&wrong_adapter),
            "POLYORCH_CONFIG_INVALID_VALUE",
            "{adapter}"
        );
    }
}

#[test]
fn deps_toolchain_tool_fields_parse_and_validate() {
    let src = with_extra(
        r#"
[env.sys]
provider = "system"

[deps.fmt]
provider = "vcpkg"
manifest = "vcpkg.json"
triplet = "x64-linux"
toolchain = "dev"
tool = "managed"
tool_version = "2026-11-30"

[deps.zlib]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
profile = "conan-profile"
toolchain = "sys"
conan_home = "conan/home"

[deps.legacy]
provider = "vcpkg"
manifest = "legacy/vcpkg.json"
"#,
    );
    let mut src = src;
    src = src.replace(
        "[defaults]\nenv = \"dev\"\nexec = \"host\"",
        "[defaults]\nenv = \"dev\"\nexec = \"host\"\ntoolchain = \"dev\"",
    );
    let cfg = Config::parse(&src).unwrap();
    assert_eq!(cfg.defaults.toolchain.as_deref(), Some("dev"));
    assert_eq!(cfg.deps["fmt"].toolchain.as_deref(), Some("dev"));
    assert_eq!(cfg.deps["fmt"].tool.as_deref(), Some("managed"));
    assert_eq!(cfg.deps["fmt"].tool_version.as_deref(), Some("2026-11-30"));
    assert_eq!(cfg.deps["fmt"].conan_home, None);
    assert_eq!(cfg.deps["zlib"].conan_home.as_deref(), Some("conan/home"));
    assert_eq!(
        cfg.resolve_dep_toolchain("fmt", None).unwrap().as_deref(),
        Some("dev")
    );
    assert_eq!(
        cfg.resolve_dep_toolchain("fmt", Some("sys"))
            .unwrap()
            .as_deref(),
        Some("sys")
    );
    assert_eq!(
        cfg.resolve_dep_toolchain("legacy", None)
            .unwrap()
            .as_deref(),
        Some("dev")
    );
    assert_eq!(cfg.dep_tool_source("fmt").unwrap(), "managed");
    assert_eq!(
        cfg.resolve_dep_tool_source("zlib", None).unwrap(),
        "toolchain"
    );
    assert_eq!(
        cfg.resolve_dep_tool_source("zlib", Some("sys")).unwrap(),
        "toolchain"
    );
}

#[test]
fn deps_toolchain_unknown_env_and_bad_tool_fields_rejected() {
    let unknown_env = with_extra(
        r#"
[deps.bad]
provider = "vcpkg"
manifest = "vcpkg.json"
toolchain = "missing"
"#,
    );
    assert_eq!(
        err_code(&unknown_env),
        "POLYORCH_CONFIG_UNKNOWN_ENV_BINDING"
    );
    let default_unknown = base().replace(
        "[defaults]\nenv = \"dev\"\nexec = \"host\"",
        "[defaults]\nenv = \"dev\"\nexec = \"host\"\ntoolchain = \"missing\"",
    );
    assert_eq!(
        err_code(&default_unknown),
        "POLYORCH_CONFIG_UNKNOWN_ENV_BINDING"
    );
    for extra in [
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\ntool_version = \"2026-11-30\"\n",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\ntool = \"managed\"\n",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\ntool = \"managed\"\ntool_version = \"latest\"\n",
        "[deps.bad]\nprovider = \"conan\"\nmanifest = \"conanfile.py\"\ntool = \"managed\"\ntool_version = \"2.0\"\n",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\ntool = \"bogus\"\n",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\ntool = \"toolchain\"\n",
        "[deps.bad]\nprovider = \"vcpkg\"\nmanifest = \"vcpkg.json\"\nconan_home = \"conan-home\"\n",
    ] {
        assert_eq!(
            err_code(&with_extra(extra)),
            "POLYORCH_CONFIG_INVALID_VALUE",
            "{extra}"
        );
    }
    let escaping = with_extra(
        "[deps.bad]\nprovider = \"conan\"\nmanifest = \"conanfile.py\"\nconan_home = \"../outside\"\n",
    );
    assert_eq!(err_code(&escaping), "POLYORCH_CONFIG_INVALID_PATH");
}

#[test]
fn deps_toolchain_defaults_and_schema_golden() {
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(repo("schemas/polyorch.schema.json")).unwrap(),
    )
    .unwrap();
    let deps_props = schema["properties"]["deps"]["additionalProperties"]["properties"]
        .as_object()
        .unwrap();
    for field in ["toolchain", "tool", "tool_version", "conan_home"] {
        assert!(
            deps_props.contains_key(field),
            "missing schema field {field}"
        );
    }
    assert!(schema["properties"]["defaults"]["properties"]
        .as_object()
        .unwrap()
        .contains_key("toolchain"));
}

#[test]
fn actions_and_bundles_parse_validate_and_resolve_selectors() {
    let src = with_extra(
        r#"
[actions.pack_sdk]
runtime = "js"
script = "scripts/pack.js"
permissions = ["process"]
inputs = ["native/**"]
outputs = ["dist/"]
requires = ["configure"]

[targets.cpp.actions.pack]
action = "pack_sdk"
out_dir = "dist/sdk"

[targets.cpp.actions.install]
prefix = "install-root"

[targets.rust.actions.custom]
action = "pack_sdk"

[bundles.sdk]
layout = "isolated"
out_dir = "dist/bundle"
members = [{ target = "cpp", slot = "cpp" }, { target = "rust", dest = "rust" }]
"#,
    );
    let cfg = Config::parse(&src).expect("actions and bundles should parse");
    assert_eq!(cfg.actions["pack_sdk"].permissions, vec!["process"]);
    assert_eq!(cfg.bundles["sdk"].members.len(), 2);
    let bundle = cfg.resolve_selector("bundle:sdk#install").unwrap();
    assert_eq!(bundle.kind, SelectorKind::Bundle);
    assert_eq!(bundle.verb.as_deref(), Some("install"));
    let custom = cfg.resolve_selector("target:rust#custom").unwrap();
    assert_eq!(custom.kind, SelectorKind::Target);
    assert_eq!(custom.verb.as_deref(), Some("custom"));
}

#[test]
fn action_and_bundle_validation_fails_closed() {
    let cases = [
        (
            with_extra(
                "[actions.pack_sdk]\nruntime = \"js\"\nscript = \"scripts/pack.js\"\npermissions = [\"network\"]\n",
            ),
            "POLYORCH_CONFIG_INVALID_VALUE",
        ),
        (
            with_extra(
                "[actions.pack_sdk]\nruntime = \"js\"\nscript = \"../escape.js\"\n",
            ),
            "POLYORCH_CONFIG_INVALID_PATH",
        ),
        (
            with_extra(
                "[actions.loop]\nruntime = \"js\"\nscript = \"scripts/loop.js\"\nrequires = [\"build\"]\n\n[targets.cpp.actions.build]\naction = \"loop\"\n",
            ),
            "POLYORCH_CONFIG_ACTION_CYCLE",
        ),
        (
            with_extra(
                "[targets.cpp.actions.configure]\nrequires = [\"build\"]\n",
            ),
            "POLYORCH_CONFIG_ACTION_CYCLE",
        ),
        (
            with_extra(
                "[targets.cpp.actions.pack]\naction = \"missing\"\n",
            ),
            "POLYORCH_CONFIG_UNKNOWN_REF",
        ),
        (
            with_extra(
                "[bundles.bad]\nmembers = [{ target = \"missing\" }]\n",
            ),
            "POLYORCH_CONFIG_UNKNOWN_REF",
        ),
        (
            with_extra(
                "[bundles.bad]\nmembers = [{ target = \"cpp\", slot = \"same\" }, { target = \"rust\", slot = \"same\" }]\n",
            ),
            "POLYORCH_CONFIG_INVALID_VALUE",
        ),
    ];
    for (src, code) in cases {
        assert_eq!(err_code(&src), code, "{src}");
    }
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(repo("schemas/polyorch.schema.json")).unwrap(),
    )
    .unwrap();
    assert!(schema["properties"]["actions"].is_object());
    assert!(schema["properties"]["bundles"].is_object());
    assert!(
        schema["properties"]["targets"]["additionalProperties"]["properties"]["actions"]
            .is_object()
    );
}

#[test]
fn shared_action_metadata_covers_standard_verbs_and_adapter_defaults() {
    assert_eq!(
        polyorch_config::action_meta::STANDARD_VERBS,
        [
            "configure",
            "build",
            "test",
            "pack",
            "clean",
            "run",
            "install",
            "deploy"
        ]
    );
    assert_eq!(
        polyorch_config::action_meta::adapter_default_prerequisites("cmake", "build"),
        &["configure"]
    );
    assert_eq!(
        polyorch_config::action_meta::adapter_default_prerequisites("cmake", "install"),
        &["pack"]
    );
    assert_eq!(
        polyorch_config::action_meta::adapter_default_prerequisites("process", "deploy"),
        &["pack"]
    );
    assert!(
        polyorch_config::action_meta::adapter_default_prerequisites("cargo", "deploy").is_empty()
    );
}

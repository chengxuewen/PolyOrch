//! Declarative all-example/target/action log contract matrix (D98).
//!
//! Discovers workspaces from `examples/*/polyorch.toml` plus root
//! `polyorch.toml`, enumerates actions from `describe`, executes every enabled
//! cell against hermetic fake tools and checks stream/lifecycle/attribution/
//! diagnostic/projection/log-file/owner invariants, normalized golden output
//! and coverage. Refresh goldens explicitly with:
//! `POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test example_log_matrix`

use polyorch_core::event_log::{
    format_record, project_event, valid_utc_timestamp, LogLinkTarget, LogSeverity, LogStream,
    LogTone,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Instant;

const STANDARD_VERBS: &[&str] = &[
    "configure",
    "build",
    "test",
    "pack",
    "clean",
    "run",
    "install",
    "deploy",
];
const GOLDEN_DIR: &str = "tests/golden/log-contract";

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn temp_dir(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "polyorch-log-matrix-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap_or(path)
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn copy_dir_filtered(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            ".pixi" | ".polyorch" | "polyorch.lock" | "dist" | ".git" | ".fake-trace"
        ) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_dir_filtered(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

fn write_fake_tools(ws: &Path) {
    let fakebin = ws.join("fakebin");
    let env_tools = ws.join("env-tools");
    fs::create_dir_all(&fakebin).unwrap();
    fs::create_dir_all(&env_tools).unwrap();
    fs::write(fakebin.join(".vcpkg-root"), b"").unwrap();
    let scripts: Vec<(&str, String)> = vec![
        ("cmake", fake_cmake()),
        ("ctest", fake_ctest()),
        ("cargo", fake_cargo()),
        ("uv", fake_uv()),
        ("pnpm", fake_pnpm()),
        ("dotnet", fake_dotnet()),
        ("pixi", fake_pixi()),
        ("vcpkg", fake_vcpkg()),
        ("conan", fake_conan()),
    ];
    let trace = format!("{}/.fake-trace", ws.display());
    let fail_file = format!("{}/.fake-fail", ws.display());
    for (name, script) in scripts {
        let script = script
            .replace("__TRACE__", &trace)
            .replace("__FAILFILE__", &fail_file);
        write_executable(&fakebin.join(name), &script);
        write_executable(&env_tools.join(name), &script);
    }
}

fn trace_prefix(tool: &str) -> String {
    format!("printf '%s %s\\n' \"{tool}\" \"$*\" >> \"__TRACE__\"\n")
}

fn fake_cmake() -> String {
    format!(
        r#"#!/bin/sh
{trace}
mode=other
case "$1" in
  --preset) mode=configure ;;
  --build) mode=build ;;
  --install) mode=install ;;
esac
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "cmake:$mode" ]; then
  printf 'fake cmake %s failed success\n' "$mode" >&2
  exit 1
fi
printf 'fake-cmake %s success\n' "$mode"
case "$mode" in
  configure)
    bin=''
    prev=''
    for arg in "$@"; do
      if [ "$prev" = "-B" ]; then bin="$arg"; fi
      prev="$arg"
    done
    /bin/mkdir -p "$bin"
    : > "$bin/CMakeCache.txt"
    ;;
  build)
    bin="$2"
    target=''
    prev=''
    for arg in "$@"; do
      if [ "$prev" = "--target" ]; then target="$arg"; fi
      prev="$arg"
    done
    /bin/mkdir -p "$bin"
    : > "$bin/CMakeCache.txt"
    if [ -n "$target" ]; then
      name="$target"
    else
      name=$(/usr/bin/basename "$(/usr/bin/dirname "$bin")")
    fi
    printf '#!/bin/sh\necho "cmake-run success"\n' > "$bin/$name"
    /bin/chmod +x "$bin/$name"
    ;;
  install)
    bin="$2"
    prefix=''
    prev=''
    for arg in "$@"; do
      if [ "$prev" = "--prefix" ]; then prefix="$arg"; fi
      prev="$arg"
    done
    /bin/mkdir -p "$prefix/include" "$prefix/lib/cmake/polyorch_fake" "$prefix/lib/pkgconfig" "$prefix/share/licenses/fake"
    echo "header" > "$prefix/include/polyorch_fake.h"
    printf 'add_library(polyorch_fake INTERFACE)\n' > "$prefix/lib/cmake/polyorch_fake/polyorch_fakeConfig.cmake"
    printf 'prefix=${{pcfiledir}}/../..\nName: polyorch_fake\nLibs: -L${{prefix}}/lib -lpolyorch_fake\nCflags: -I${{prefix}}/include\n' > "$prefix/lib/pkgconfig/polyorch_fake.pc"
    case "$bin" in
      *vcpkg_smoke*) lic="license-vcpkg-smoke" ;;
      *conan_smoke*) lic="license-conan-smoke" ;;
      *) lic="license" ;;
    esac
    echo "$lic" > "$prefix/share/licenses/fake/LICENSE"
    echo "lib" > "$prefix/lib/libpolyorch_fake.a"
    : > "$bin/install_manifest.txt"
    echo "$prefix/include/polyorch_fake.h" >> "$bin/install_manifest.txt"
    ;;
esac
printf 'fake-cmake-stderr failed\n' >&2
exit 0
"#,
        trace = trace_prefix("cmake")
    )
}

fn fake_ctest() -> String {
    format!(
        r#"#!/bin/sh
{trace}
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "ctest:test" ]; then
  printf 'fake ctest failed success\n' >&2
  exit 1
fi
printf 'fake-ctest success\n'
printf 'fake-ctest-stderr failed\n' >&2
exit 0
"#,
        trace = trace_prefix("ctest")
    )
}

fn fake_cargo() -> String {
    format!(
        r#"#!/bin/sh
{trace}
cmd="$1"
case "$cmd" in
  metadata)
    mpath=''
    prev=''
    for arg in "$@"; do
      if [ "$prev" = "--manifest-path" ]; then mpath="$arg"; fi
      prev="$arg"
    done
    name=$(/usr/bin/grep -m1 '^name = "' "$mpath" 2>/dev/null | /usr/bin/sed 's/.*"\(.*\)".*/\1/')
    [ -n "$name" ] || name=polyorch
    root=$(pwd)
    case "$mpath" in
      /*) abs="$mpath" ;;
      *) abs="$root/$mpath" ;;
    esac
    printf '{{"packages":[{{"id":"%s-id","name":"%s","version":"0.1.0","manifest_path":"%s","features":{{}},"targets":[{{"name":"%s"}}]}}],"workspace_members":["%s-id"],"workspace_default_members":["%s-id"],"workspace_root":"%s"}}\n' "$name" "$name" "$abs" "$name" "$name" "$name" "$root"
    ;;
  build|test|run|package)
    tdir=''
    mpath=''
    profile=''
    prev=''
    for arg in "$@"; do
      case "$prev" in
        --target-dir) tdir="$arg" ;;
        --manifest-path) mpath="$arg" ;;
        --profile) profile="$arg" ;;
      esac
      prev="$arg"
    done
    outdir=debug
    if [ "$profile" = "release" ]; then outdir=release; fi
    md=$(/usr/bin/dirname "$mpath")
    if [ "$md" = "." ]; then spanfile="src/main.rs"; else spanfile="$md/src/main.rs"; fi
    fail=''
    if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
    if [ "$fail" = "cargo:$cmd" ]; then
      printf '{{"reason":"compiler-message","message":{{"level":"error","message":"fake cargo failed success","code":{{"code":"EFAKE"}},"rendered":"error: fake cargo failed success\\n  --> %s:1:1\\n","spans":[{{"file_name":"%s","is_primary":true,"line_start":1,"column_start":1,"line_end":1,"column_end":2}}]}}}}\n' "$spanfile" "$spanfile"
      printf '{{"reason":"build-finished","success":false}}\n'
      printf 'fake-cargo-stderr failed\n' >&2
      exit 1
    fi
    name=$(/usr/bin/grep -m1 '^name = "' "$mpath" 2>/dev/null | /usr/bin/sed 's/.*"\(.*\)".*/\1/')
    [ -n "$name" ] || name=polyorch
    if [ "$cmd" = "package" ]; then
      /bin/mkdir -p "$tdir/package"
      echo "crate" > "$tdir/package/${{name}}-0.1.0.crate"
      printf 'fake-cargo package success\n'
      printf 'fake-cargo-stderr failed\n' >&2
      exit 0
    fi
    /bin/mkdir -p "$tdir/$outdir"
    : > "$tdir/$outdir/$name"
    /bin/chmod +x "$tdir/$outdir/$name"
    if [ "$name" = "polyglot_core" ]; then
      echo "shared-library" > "$tdir/$outdir/libpolyglot_core.so"
    fi
    absbin="$(pwd)/$tdir/$outdir/$name"
    printf '{{"reason":"compiler-message","message":{{"level":"warning","message":"fake cargo warning success","code":null,"rendered":"warning: fake cargo warning success\\n  --> %s:1:1\\n","spans":[{{"file_name":"%s","is_primary":true,"line_start":1,"column_start":1,"line_end":1,"column_end":2}}]}}}}\n' "$spanfile" "$spanfile"
    printf '{{"reason":"compiler-artifact","target":{{"name":"%s","kind":["bin"]}},"executable":"%s","filenames":["%s"]}}\n' "$name" "$absbin" "$absbin"
    printf '{{"reason":"build-finished","success":true}}\n'
    printf 'fake-cargo %s stderr failed\n' "$cmd" >&2
    ;;
esac
exit 0
"#,
        trace = trace_prefix("cargo")
    )
}

fn fake_uv() -> String {
    format!(
        r#"#!/bin/sh
{trace}
case "$1" in
  build)
    mode=build
    case " $* " in *" --sdist "*) mode=pack ;; esac
    ;;
  run)
    mode=run
    case " $* " in *" pytest "*) mode=test ;; esac
    ;;
  *) mode="$1" ;;
esac
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "uv:$mode" ]; then
  printf 'fake uv %s failed success\n' "$mode" >&2
  exit 1
fi
if [ "$mode" = "build" ] || [ "$mode" = "pack" ]; then
  out=''
  prev=''
  for arg in "$@"; do
    if [ "$prev" = "--out-dir" ]; then out="$arg"; fi
    prev="$arg"
  done
  /bin/mkdir -p "$out"
  stem=polyglot_python_example
  if [ -f pyproject.toml ] && /usr/bin/grep -q '^name = "polyglot-core-python"' pyproject.toml; then
    stem=polyglot_core_python
  fi
  : > "$out/${{stem}}-0.1.0-py3-none-any.whl"
  if [ "$mode" = "pack" ]; then
    : > "$out/${{stem}}-0.1.0.tar.gz"
  fi
fi
printf 'fake-uv %s success\n' "$mode"
printf 'fake-uv-stderr failed\n' >&2
exit 0
"#,
        trace = trace_prefix("uv")
    )
}

fn fake_pnpm() -> String {
    format!(
        r#"#!/bin/sh
{trace}
mode=other
case " $* " in
  *" pack "*) mode=pack ;;
  *" build "*) mode=build ;;
  *" test "*) mode=test ;;
  *" start "*) mode=run ;;
esac
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "pnpm:$mode" ]; then
  printf 'fake pnpm %s failed success\n' "$mode" >&2
  exit 1
fi
pkg=''
if [ -f package.json ]; then
  pkg=$(/usr/bin/grep -m1 '"name"' package.json | /usr/bin/sed 's/.*"name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/')
fi
if [ "$mode" = "build" ]; then
  if [ "$pkg" = "polyglot-node-binding" ]; then
    /bin/mkdir -p ../../.polyorch/build/node_binding/linux-x64/node
    echo "addon" > ../../.polyorch/build/node_binding/linux-x64/node/polyglot_core.node
  fi
  if [ "$pkg" = "polyglot-web-ui" ]; then
    /bin/mkdir -p ../.polyorch/build/web_ui/linux-x64/node/static
    echo "bundle" > ../.polyorch/build/web_ui/linux-x64/node/static/app.js
    echo "<!doctype html>" > ../.polyorch/build/web_ui/linux-x64/node/static/index.html
    echo "body{{}}" > ../.polyorch/build/web_ui/linux-x64/node/static/app.css
    printf '{{"name":"polyglot-web-ui-static","private":true,"type":"module"}}\n' > ../.polyorch/build/web_ui/linux-x64/node/static/package.json
  fi
fi
if [ "$mode" = "pack" ]; then
  dest=''
  prev=''
  for arg in "$@"; do
    if [ "$prev" = "--pack-destination" ]; then dest="$arg"; fi
    prev="$arg"
  done
  /bin/mkdir -p "$dest"
  archive=polyglot-node-0.1.0.tgz
  if [ "$pkg" = "polyglot-node-binding" ]; then archive=polyglot-node-binding-0.1.0.tgz; fi
  if [ "$pkg" = "polyglot-web-ui" ]; then archive=polyglot-web-ui-0.1.0.tgz; fi
  : > "$dest/$archive"
fi
printf 'fake-pnpm %s success\n' "$mode"
printf 'fake-pnpm-stderr failed\n' >&2
exit 0
"#,
        trace = trace_prefix("pnpm")
    )
}

fn fake_dotnet() -> String {
    format!(
        r#"#!/bin/sh
{trace}
mode="$1"
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "dotnet:$mode" ]; then
  printf 'fake dotnet %s failed success\n' "$mode" >&2
  exit 1
fi
out=''
prev=''
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then out="$arg"; fi
  prev="$arg"
done
if [ "$mode" = "build" ] && [ -n "$out" ]; then
  /bin/mkdir -p "$out"
  : > "$out/TutorialApp.dll"
fi
if [ "$mode" = "pack" ] && [ -n "$out" ]; then
  /bin/mkdir -p "$out"
  pkg=TutorialApp
  ver=1.0.0
  if [ -f PolyglotCSharp.csproj ]; then pkg=PolyglotCSharp; ver=0.1.0; fi
  : > "$out/$pkg.$ver.nupkg"
fi
printf 'fake-dotnet %s success\n' "$mode"
printf 'fake-dotnet-stderr failed\n' >&2
exit 0
"#,
        trace = trace_prefix("dotnet")
    )
}

fn fake_pixi() -> String {
    format!(
        r#"#!/bin/sh
{trace}
for arg in "$@"; do
  if [ "$arg" = "install" ]; then
    /bin/mkdir -p .pixi/envs/default/bin
    if [ -d env-tools ]; then
      /bin/cp env-tools/* .pixi/envs/default/bin/ 2>/dev/null || true
      /bin/chmod +x .pixi/envs/default/bin/* 2>/dev/null || true
    fi
    printf 'fake-pixi install success\n'
    exit 0
  fi
  if [ "$arg" = "shell-hook" ]; then
    printf '{{"environment_variables":{{}},"activation_scripts":[]}}\n'
    exit 0
  fi
done
printf 'fake-pixi setup success\n'
exit 0
"#,
        trace = trace_prefix("pixi")
    )
}

fn fake_vcpkg() -> String {
    format!(
        r#"#!/bin/sh
{trace}
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "vcpkg:install" ]; then
  printf 'fake vcpkg install failed success\n' >&2
  exit 1
fi
root=''
for arg in "$@"; do
  case "$arg" in
    --x-install-root=*) root="${{arg#--x-install-root=}}" ;;
  esac
done
if [ -n "$root" ]; then
  /bin/mkdir -p "$root/vcpkg" "$root/x64-linux"
  echo ok > "$root/vcpkg/status"
  echo ok > "$root/x64-linux/.installed"
  printf '{{"compiler":"%s/.pixi/envs/default/bin/c++"}}\n' "$(pwd)" > "$root/vcpkg/compiler-file-hash-cache.json"
  printf '{{"manifest-path":"%s/vcpkg.json"}}\n' "$(pwd)" > "$root/vcpkg/manifest-info.json"
fi
printf 'fake-vcpkg install success\n'
exit 0
"#,
        trace = trace_prefix("vcpkg")
    )
}

fn fake_conan() -> String {
    format!(
        r#"#!/bin/sh
{trace}
mode="$1"
fail=''
if [ -f "__FAILFILE__" ]; then IFS= read -r fail < "__FAILFILE__"; fi
if [ "$fail" = "conan:$mode" ]; then
  printf 'fake conan %s failed success\n' "$mode" >&2
  exit 1
fi
if [ "$mode" = "profile" ]; then
  /bin/mkdir -p "$CONAN_HOME/profiles"
  printf '[settings]\nos=Linux\n' > "$CONAN_HOME/profiles/default"
fi
if [ "$mode" = "install" ]; then
  out=''
  prev=''
  for arg in "$@"; do
    if [ "$prev" = "--output-folder" ]; then out="$arg"; fi
    prev="$arg"
  done
  /bin/mkdir -p "$out"
  echo "toolchain" > "$out/conan_toolchain.cmake"
fi
printf 'fake-conan %s success\n' "$mode"
exit 0
"#,
        trace = trace_prefix("conan")
    )
}

fn prepare_workspace(label: &str, source: &Path) -> PathBuf {
    let ws = temp_dir(&label.replace(['/', ':'], "-"));
    if label == "root" {
        for name in [
            "polyorch.toml",
            "pixi.toml",
            "pixi.lock",
            "Cargo.toml",
            ".polyorch-version",
        ] {
            let from = source.join(name);
            if from.is_file() {
                fs::copy(&from, ws.join(name)).unwrap();
            }
        }
    } else {
        copy_dir_filtered(source, &ws);
    }
    if label == "examples/dependencies" {
        let manifest = ws.join("polyorch.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        let rewritten: Vec<String> = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("tool_version = "))
            .map(|line| {
                if line.trim() == "tool = \"managed\"" {
                    line.replace("managed", "system")
                } else {
                    line.to_string()
                }
            })
            .collect();
        fs::write(&manifest, format!("{}\n", rewritten.join("\n"))).unwrap();
    }
    write_fake_tools(&ws);
    ws
}

fn host_path() -> String {
    std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
}

fn workspace_env_path(ws: &Path) -> String {
    format!("{}:{}", ws.join("fakebin").display(), host_path())
}

fn run_cli(ws: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(binary());
    cmd.current_dir(ws)
        .args(args)
        .env("PATH", workspace_env_path(ws))
        .env("POLYORCH_FAKE_TRACE", ws.join(".fake-trace"))
        .env("POLYORCH_CACHE_DIR", ws.join(".cache-polyorch"))
        .env_remove("POLYORCH_FAKE_FAIL")
        .env_remove("POLYORCH_DEV_SOURCE")
        .env_remove(concat!("POLYORCH_", "TOOL_MIRROR"))
        .env_remove("CI");
    for (key, value) in extra_env {
        cmd.env(key, value);
    }
    cmd.output().unwrap()
}

fn parse_json_output(out: &Output) -> (i32, Value, String) {
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let value: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|error| {
        panic!("invalid json envelope: {error}: stdout={stdout} stderr={stderr}")
    });
    (code, value, stderr)
}

fn parse_ndjson(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            assert!(
                !line.contains('\u{1b}'),
                "raw ESC/ANSI leaked into stdout NDJSON: {line:?}"
            );
            let value: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("invalid NDJSON line: {error}: {line}"));
            assert!(value.is_object(), "NDJSON line must be object: {line}");
            value
        })
        .collect()
}

#[derive(Clone, Debug)]
struct CellSpec {
    key: String,
    label: String,
    target: String,
    verb: String,
    enabled: bool,
    reason: Option<String>,
}

struct WorkspaceSource {
    label: String,
    path: PathBuf,
}

fn workspace_sources() -> Vec<WorkspaceSource> {
    let root = repo();
    let mut sources = Vec::new();
    let examples = root.join("examples");
    if examples.is_dir() {
        let mut dirs: Vec<PathBuf> = fs::read_dir(&examples)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join("polyorch.toml").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            sources.push(WorkspaceSource {
                label: format!("examples/{name}"),
                path: dir,
            });
        }
    }
    if root.join("polyorch.toml").is_file() {
        sources.push(WorkspaceSource {
            label: "root".to_string(),
            path: root,
        });
    }
    sources
}

fn discover_cells() -> Vec<CellSpec> {
    let mut cells = Vec::new();
    for source in workspace_sources() {
        let ws = prepare_workspace(&source.label, &source.path);
        let out = run_cli(&ws, &["list", "--json"], &[]);
        let (code, list, stderr) = parse_json_output(&out);
        assert_eq!(code, 0, "list failed for {}: {stderr}", source.label);
        let targets: Vec<String> = list["data"]["targets"]
            .as_array()
            .unwrap_or_else(|| panic!("missing targets for {}: {list}", source.label))
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert!(!targets.is_empty(), "no targets in {}", source.label);
        for target in targets {
            let selector = format!("target:{target}");
            let out = run_cli(&ws, &["describe", &selector, "--json"], &[]);
            let (code, described, stderr) = parse_json_output(&out);
            assert_eq!(
                code, 0,
                "describe {selector} failed for {}: {stderr}",
                source.label
            );
            let actions = described["data"]["actions"].as_array().unwrap_or_else(|| {
                panic!(
                    "describe {selector} missing actions in {}: {described}",
                    source.label
                )
            });
            assert_eq!(
                actions.len(),
                STANDARD_VERBS.len(),
                "expected all standard action rows in {selector}: {actions:?}"
            );
            for action in actions {
                let verb = action["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("action missing id: {action}"))
                    .to_string();
                assert!(
                    STANDARD_VERBS.contains(&verb.as_str()),
                    "custom action in public example needs a fake profile: {}:{}:{}",
                    source.label,
                    target,
                    verb
                );
                let enabled = action["enabled"].as_bool().unwrap_or(false);
                let reason = action["reason"].as_str().map(str::to_string);
                if !enabled {
                    assert!(
                        reason
                            .as_deref()
                            .is_some_and(|text| !text.trim().is_empty()),
                        "disabled action without truthful reason: {} {action}",
                        source.label
                    );
                }
                let key = format!("{}:{}:{}", source.label, target, verb);
                cells.push(CellSpec {
                    key,
                    label: source.label.clone(),
                    target: target.clone(),
                    verb,
                    enabled,
                    reason,
                });
            }
        }
        let _ = fs::remove_dir_all(&ws);
    }
    cells.sort_by(|a, b| a.key.cmp(&b.key));
    cells
}

fn is_action_tool_trace_line(line: &str) -> bool {
    let tool = line.split_whitespace().next().unwrap_or("");
    if tool == "cargo" && line.starts_with("cargo metadata ") {
        return false;
    }
    matches!(tool, "cmake" | "ctest" | "cargo" | "uv" | "pnpm" | "dotnet")
}

fn normalize_timestamp_replacements(events: &[Value], ws: &Path) -> Vec<(String, String)> {
    let mut replacements: Vec<(String, String)> = Vec::new();
    let mut timestamps = BTreeSet::new();
    for event in events {
        if let Some(ts) = event.get("timestamp").and_then(Value::as_str) {
            timestamps.insert(ts.to_string());
        }
    }
    for ts in timestamps {
        replacements.push((ts, "<ts>".to_string()));
    }
    let mut run_ids = BTreeSet::new();
    for event in events {
        if let Some(run_id) = event.get("runId").and_then(Value::as_str) {
            run_ids.insert(run_id.to_string());
        }
        if let Some(dir) = event.get("runDir").and_then(Value::as_str) {
            if let Some(id) = dir.strip_prefix(".polyorch/runs/") {
                run_ids.insert(id.to_string());
            }
        }
    }
    let mut replacements_run: Vec<(String, String)> = run_ids
        .into_iter()
        .filter(|id| !id.is_empty())
        .map(|id| (id, "<runId>".to_string()))
        .collect();
    replacements_run.sort_by_key(|item| std::cmp::Reverse(item.0.len()));
    replacements.extend(replacements_run);
    let ws_text = ws.to_string_lossy().into_owned();
    replacements.push((ws_text, "<workspace>".to_string()));
    if let Ok(canonical) = ws.canonicalize() {
        let canonical = canonical.to_string_lossy().into_owned();
        if canonical != ws.to_string_lossy() {
            replacements.push((canonical, "<workspace>".to_string()));
        }
    }
    replacements.sort_by_key(|item| std::cmp::Reverse(item.0.len()));
    replacements
}

fn normalize_duration_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find("duration=") {
        let (head, tail) = rest.split_at(index);
        out.push_str(head);
        out.push_str("duration=");
        let tail = &tail["duration=".len()..];
        let digits = tail
            .char_indices()
            .take_while(|(_, ch)| ch.is_ascii_digit())
            .count();
        if digits > 0 {
            out.push_str("<ms>");
            rest = &tail[digits..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

fn normalize_text(mut text: String, replacements: &[(String, String)]) -> String {
    for (from, to) in replacements {
        if !from.is_empty() && text.contains(from) {
            text = text.replace(from, to);
        }
    }
    normalize_duration_tokens(&text)
}

fn normalize_value(value: &Value, replacements: &[(String, String)]) -> Value {
    match value {
        Value::String(text) => Value::String(normalize_text(text.clone(), replacements)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| normalize_value(v, replacements))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                if matches!(key.as_str(), "durationMs" | "planDigest") {
                    continue;
                }
                if key == "parallel" {
                    out.insert(key.clone(), normalize_parallel(item));
                    continue;
                }
                out.insert(key.clone(), normalize_value(item, replacements));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn normalize_parallel(value: &Value) -> Value {
    let Some(map) = value.as_object() else {
        return value.clone();
    };
    let mut out = Map::new();
    for (key, item) in map {
        match key.as_str() {
            "jobs" | "workers" | "effectiveCpus" => {
                out.insert(key.clone(), Value::String("<dynamic>".into()));
            }
            "memoryGuard" => {
                let mut guard = Map::new();
                if let Some(obj) = item.as_object() {
                    for (gk, gv) in obj {
                        if matches!(
                            gk.as_str(),
                            "reserveBytes" | "totalBytes" | "availableBytes"
                        ) {
                            guard.insert(gk.clone(), Value::String("<bytes>".into()));
                        } else {
                            guard.insert(gk.clone(), gv.clone());
                        }
                    }
                }
                out.insert(key.clone(), Value::Object(guard));
            }
            _ => {
                out.insert(key.clone(), item.clone());
            }
        }
    }
    Value::Object(out)
}

fn normalize_diagnostic(diag: &Value, replacements: &[(String, String)]) -> Value {
    let mut out = Map::new();
    for key in ["code", "severity", "message", "help", "target", "task"] {
        if let Some(value) = diag.get(key) {
            out.insert(key.to_string(), normalize_value(value, replacements));
        }
    }
    if let Some(location) = diag.get("detail").and_then(|detail| detail.get("location")) {
        out.insert("detail".to_string(), json!({"location": location}));
    }
    Value::Object(out)
}

fn normalize_event(event: &Value, replacements: &[(String, String)]) -> Value {
    let mut normalized = normalize_value(event, replacements);
    let Some(map) = normalized.as_object_mut() else {
        return normalized;
    };
    if let Some(diag) = map.get("diagnostic").cloned() {
        map.insert(
            "diagnostic".to_string(),
            normalize_diagnostic(&diag, replacements),
        );
    }
    if let Some(diags) = map.get("diagnostics").cloned() {
        if let Some(items) = diags.as_array() {
            map.insert(
                "diagnostics".to_string(),
                Value::Array(
                    items
                        .iter()
                        .map(|diag| normalize_diagnostic(diag, replacements))
                        .collect(),
                ),
            );
        }
    }
    if let Some(artifact) = map.get_mut("artifact").and_then(Value::as_object_mut) {
        // Directory artifacts include env marker files containing workspace paths;
        // keep locator/kind/id but drop non-normalizable digest bytes.
        artifact.remove("digest");
    }
    normalized
}

fn link_target_summary(target: &LogLinkTarget) -> String {
    match target {
        LogLinkTarget::Ref { selector, verb } => match verb {
            Some(verb) => format!("ref:{selector}#{verb}"),
            None => format!("ref:{selector}"),
        },
        LogLinkTarget::Artifact { rel } => format!("artifact:{rel}"),
        LogLinkTarget::Log { rel } => format!("log:{rel}"),
        LogLinkTarget::Run { rel } => format!("run:{rel}"),
        LogLinkTarget::Provenance { rel } => format!("provenance:{rel}"),
        LogLinkTarget::Code { path, line, column } => format!("code:{path}:{line}:{column}"),
    }
}

struct Projection {
    rendered: Vec<String>,
    links: Vec<Value>,
    records: Vec<polyorch_core::event_log::LogRecord>,
}

fn project_events(events: &[Value]) -> Projection {
    let mut rendered = Vec::new();
    let mut links = Vec::new();
    let mut records = Vec::new();
    for event in events {
        for record in project_event(event) {
            rendered.push(format_record(&record));
            for link in record.links() {
                links.push(json!({
                    "kind": format!("{:?}", link.kind).to_lowercase(),
                    "label": link.label,
                    "target": link_target_summary(&link.target),
                }));
            }
            records.push(record);
        }
    }
    Projection {
        rendered,
        links,
        records,
    }
}

fn contains_control(line: &str) -> bool {
    line.chars().any(|ch| ch.is_control() && ch != '\t')
}

fn snapshot_non_state_files(ws: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![(ws.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if rel.is_empty() && matches!(name.as_str(), ".polyorch" | ".fake-trace") {
                continue;
            }
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let path = entry.path();
            if path.is_dir() {
                stack.push((path, child_rel));
            } else {
                out.insert(child_rel);
            }
        }
    }
    out
}

fn validate_events(
    ws: &Path,
    target: &str,
    verb: &str,
    code: i32,
    events: &[Value],
    expect_success: bool,
) -> Projection {
    assert!(!events.is_empty(), "no events for {target}#{verb}");
    let terminal = events.last().unwrap();
    assert_eq!(
        terminal["type"], "runFinished",
        "terminal event: {terminal}"
    );
    assert_eq!(
        terminal["exitCode"].as_i64(),
        Some(code as i64),
        "exitCode must match process exit: {terminal}"
    );
    let run_started = events
        .iter()
        .filter(|event| event["type"] == "runStarted")
        .count();
    assert_eq!(run_started, 1, "exactly one runStarted expected");

    let mut started: BTreeMap<String, usize> = BTreeMap::new();
    let mut finished: BTreeMap<String, usize> = BTreeMap::new();
    for event in events {
        match event["type"].as_str() {
            Some("taskStarted") => {
                let id = event["taskId"].as_str().expect("taskStarted taskId");
                *started.entry(id.to_string()).or_default() += 1;
            }
            Some("taskFinished") => {
                let id = event["taskId"].as_str().expect("taskFinished taskId");
                *finished.entry(id.to_string()).or_default() += 1;
            }
            Some("taskLog") => {
                assert!(event["taskId"].as_str().is_some_and(|v| !v.is_empty()));
                assert!(matches!(
                    event["stream"].as_str(),
                    Some("stdout") | Some("stderr")
                ));
                assert!(event["text"].is_string(), "taskLog text: {event}");
            }
            Some("taskDiagnostic") => {
                let diag = event["diagnostic"]
                    .as_object()
                    .expect("taskDiagnostic object");
                assert!(diag
                    .get("code")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()));
                assert!(diag
                    .get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()));
                assert!(matches!(
                    diag.get("severity").and_then(Value::as_str),
                    Some("error" | "warning" | "note" | "help")
                ));
            }
            Some("taskArtifact") => {
                let artifact = event["artifact"].as_object().expect("artifact object");
                assert!(artifact
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()));
                assert!(artifact
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty()));
            }
            _ => {}
        }
    }
    for (id, count) in &started {
        let done = finished.get(id).copied().unwrap_or(0);
        assert!(
            done >= *count,
            "task {id} started {count} but finished {done} in {target}#{verb}"
        );
    }
    let action_ref = format!("target:{target}#{verb}");
    let action_start = events.iter().find(|event| {
        event["type"] == "taskStarted"
            && event["ref"] == action_ref.as_str()
            && event["verb"] == verb
    });
    assert!(
        action_start.is_some(),
        "missing action taskStarted ref={action_ref} verb={verb}"
    );
    let action_finish = events
        .iter()
        .find(|event| event["type"] == "taskFinished" && event["ref"] == action_ref.as_str());
    let action_finish =
        action_finish.unwrap_or_else(|| panic!("missing action taskFinished {action_ref}"));
    if expect_success {
        assert_eq!(action_finish["status"], "success", "{action_finish}");
        assert_eq!(action_finish["verb"], verb, "{action_finish}");
    }
    for event in events {
        if event["ref"] == action_ref.as_str() {
            assert_eq!(
                event["verb"], verb,
                "action-scoped event missing/misattributed verb: {event}"
            );
        }
        if event["type"] == "taskLog" && event.get("ref").is_some() {
            assert!(event["ref"].as_str().is_some_and(|v| !v.is_empty()));
        }
        if matches!(
            event["type"].as_str(),
            Some("taskStarted" | "taskFinished" | "taskLog" | "taskDiagnostic" | "taskArtifact")
        ) {
            if let Some(ref_text) = event["ref"].as_str() {
                if let Some(rest) = ref_text.strip_prefix(&format!("target:{target}#")) {
                    assert_eq!(
                        event["verb"], rest,
                        "action-scoped task event missing/misattributed verb: {event}"
                    );
                }
            } else if event["taskId"] == target {
                panic!("action-scoped task event missing ref: {event}");
            }
        }
    }

    let counts = &terminal["counts"];
    let started_count = started.values().sum::<usize>() as u64;
    let tasks_count = counts["tasks"].as_u64().expect("counts.tasks");
    let finished_failed = events
        .iter()
        .filter(|e| e["type"] == "taskFinished" && e["status"] == "failed")
        .count() as u64;
    let finished_skipped = events
        .iter()
        .filter(|e| e["type"] == "taskFinished" && e["status"] == "skipped")
        .count() as u64;
    assert_eq!(
        counts["failed"].as_u64(),
        Some(finished_failed),
        "{terminal}"
    );
    assert_eq!(
        counts["skipped"].as_u64(),
        Some(finished_skipped),
        "{terminal}"
    );
    assert_eq!(
        counts["succeeded"].as_u64().unwrap_or(0)
            + counts["failed"].as_u64().unwrap_or(0)
            + counts["skipped"].as_u64().unwrap_or(0)
            + counts["cancelled"].as_u64().unwrap_or(0)
            + counts["timedOut"].as_u64().unwrap_or(0),
        tasks_count,
        "counts must sum: {terminal}"
    );
    assert!(
        tasks_count <= started_count + 1,
        "task count {tasks_count} inconsistent with started {started_count} for {target}#{verb}"
    );
    if expect_success {
        assert_eq!(code, 0, "expected success exit for {target}#{verb}");
        assert_eq!(terminal["status"], "success", "{terminal}");
        assert_eq!(counts["failed"].as_u64(), Some(0));
        assert_eq!(counts["skipped"].as_u64(), Some(0));
    }

    let diagnostics = terminal["diagnostics"]
        .as_array()
        .expect("runFinished diagnostics array");
    for diag in diagnostics {
        assert!(diag["code"].as_str().is_some_and(|v| !v.is_empty()));
        assert!(matches!(
            diag["severity"].as_str(),
            Some("error" | "warning" | "note" | "help")
        ));
        assert!(diag["message"].as_str().is_some_and(|v| !v.is_empty()));
    }
    if expect_success {
        let has_no_git_warning = diagnostics
            .iter()
            .any(|diag| diag["code"] == "POLYORCH_RELEASE_NO_GIT" && diag["severity"] == "warning");
        assert!(
            has_no_git_warning,
            "non-git temp workspace must emit release warning: {diagnostics:?}"
        );
        assert!(
            diagnostics.iter().all(|diag| diag["severity"] != "error"),
            "success run must not carry error diagnostics: {diagnostics:?}"
        );
    }

    let projection = project_events(events);
    assert!(!projection.rendered.is_empty());
    for (record, line) in projection.records.iter().zip(projection.rendered.iter()) {
        assert!(
            record.timestamp.as_deref().is_some_and(valid_utc_timestamp),
            "event projection missing valid UTC timestamp: {record:?}"
        );
        assert_eq!(
            record
                .timestamp
                .as_deref()
                .map(|ts| ts.to_string())
                .as_deref(),
            Some(record.timestamp.as_deref().unwrap()),
            "sanity"
        );
        let prefix = record.timestamp.as_deref().unwrap();
        assert!(
            line.starts_with(prefix),
            "rendered line lacks timestamp prefix: {line:?}"
        );
        assert!(
            !contains_control(line),
            "unsanitized control in rendered line: {line:?}"
        );
        assert!(
            !line.contains('\u{1b}'),
            "raw ESC in rendered line: {line:?}"
        );
        if matches!(
            record.kind,
            polyorch_core::event_log::LogKind::TaskDiagnostic
                | polyorch_core::event_log::LogKind::RunFinished
        ) && record.code.is_some()
        {
            match record.severity {
                LogSeverity::Error => assert_eq!(record.tone, LogTone::Error),
                LogSeverity::Warning => assert_eq!(record.tone, LogTone::Warning),
                LogSeverity::Note | LogSeverity::Help => assert_eq!(record.tone, LogTone::Normal),
                _ => {}
            }
        }
        if record.stream == LogStream::Stderr {
            assert_eq!(record.tone, LogTone::Warning);
        }
        if record.kind == polyorch_core::event_log::LogKind::TaskFinished
            && record.plain_text().contains(" success ")
        {
            assert_eq!(record.tone, LogTone::Success);
        }
        let expected = format!("{} {}", prefix, record.plain_text());
        assert_eq!(
            line, &expected,
            "rendered line must be timestamp + structured segments only"
        );
        let linked_segments: Vec<_> = record
            .segments
            .iter()
            .filter(|segment| segment.link.is_some())
            .collect();
        assert_eq!(
            linked_segments.len(),
            record.links().len(),
            "each link must own exactly one segment: {record:?}"
        );
        for segment in linked_segments {
            let link = segment.link.as_ref().unwrap();
            assert_eq!(segment.text, link.label, "link span token mismatch");
            assert!(!link.label.is_empty(), "empty link label: {link:?}");
        }
        for forbidden in [
            "  ↗ ref",
            "  ↗ artifact",
            "  ↗ run ",
            "  ↗ provenance ",
            "  ↗ log ",
        ] {
            assert!(
                !line.contains(forbidden),
                "duplicate legacy link suffix {forbidden:?} in {line:?}"
            );
        }
        for link in record.links() {
            match &link.target {
                LogLinkTarget::Artifact { rel }
                | LogLinkTarget::Log { rel }
                | LogLinkTarget::Run { rel }
                | LogLinkTarget::Provenance { rel } => {
                    assert!(
                        line.matches(rel.as_str()).count() <= 1,
                        "full path {rel:?} repeated in rendered line: {line:?}"
                    );
                }
                _ => {}
            }
        }
    }
    let has_ref_link = projection.links.iter().any(|link| {
        link["kind"] == "ref" && link["target"] == format!("ref:target:{target}#{verb}")
    });
    assert!(
        has_ref_link,
        "action ref link missing in projection: {:?}",
        projection.links
    );
    let has_log_link = projection.links.iter().any(|link| link["kind"] == "log");
    assert!(has_log_link, "action log link missing in projection");
    if expect_success {
        let action_records = projection
            .records
            .iter()
            .filter(|record| record.ref_.as_deref() == Some(action_ref.as_str()));
        assert!(
            action_records
                .clone()
                .any(|record| record.tone == LogTone::Success),
            "success terminal tone missing for {action_ref}"
        );
        assert!(
            !projection
                .records
                .iter()
                .any(|record| record.severity == LogSeverity::Error),
            "success cell projected an error severity: {target}#{verb}"
        );
    }

    let run_id = terminal["runDir"]
        .as_str()
        .and_then(|dir| dir.strip_prefix(".polyorch/runs/"))
        .expect("runFinished runDir under .polyorch/runs/")
        .to_string();
    let mut log_paths = Vec::new();
    for event in events {
        if event["type"] == "taskFinished" {
            if let Some(paths) = event["logPaths"].as_array() {
                for path in paths {
                    if let Some(path) = path.as_str() {
                        log_paths.push(path.to_string());
                    }
                }
            }
        }
    }
    assert!(
        !log_paths.is_empty(),
        "no task log paths recorded for {target}#{verb}"
    );
    let mut task_generation: BTreeMap<String, usize> = BTreeMap::new();
    let mut task_streams: BTreeMap<(String, usize, String), String> = BTreeMap::new();
    for event in events {
        let Some(task_id) = event["taskId"].as_str() else {
            continue;
        };
        match event["type"].as_str() {
            Some("taskStarted") => {
                let generation = task_generation.entry(task_id.to_string()).or_default();
                *generation += 1;
            }
            Some("taskLog") => {
                let generation = task_generation.get(task_id).copied().unwrap_or(0);
                let stream = event["stream"].as_str().unwrap_or("stdout").to_string();
                let text = event["text"].as_str().unwrap_or("");
                task_streams
                    .entry((task_id.to_string(), generation, stream))
                    .or_default()
                    .push_str(text);
            }
            Some("taskFinished") => {
                let generation = task_generation.get(task_id).copied().unwrap_or(0);
                if let Some(paths) = event["logPaths"].as_array() {
                    for path in paths.iter().filter_map(Value::as_str) {
                        let (stream, suffix) = if path.ends_with(".stdout.log") {
                            ("stdout", ".stdout.log")
                        } else if path.ends_with(".stderr.log") {
                            ("stderr", ".stderr.log")
                        } else {
                            continue;
                        };
                        let _ = suffix;
                        let abs = ws.join(path);
                        let file_text = fs::read_to_string(&abs)
                            .unwrap_or_else(|error| panic!("cannot read task log {path}: {error}"));
                        let live_text = task_streams
                            .remove(&(task_id.to_string(), generation, stream.to_string()))
                            .unwrap_or_default();
                        assert_eq!(
                            live_text, file_text,
                            "live taskLog stream {stream} for {target}#{verb} task {task_id} must match log file {path} (no loss/duplication)"
                        );
                    }
                }
            }
            _ => {}
        }
    }
    let prefix = format!(".polyorch/runs/{run_id}/logs/");
    for path in &log_paths {
        assert!(
            path.starts_with(&prefix),
            "log path {path} outside private run logs dir {prefix}"
        );
        assert!(!path.contains("..") && !Path::new(path).is_absolute());
        let abs = ws.join(path);
        assert!(abs.is_file(), "log path missing on disk: {path}");
    }
    if expect_success {
        let succeeded_events: Vec<&Value> = events
            .iter()
            .filter(|e| e["type"] == "taskFinished" && e["status"] == "success")
            .collect();
        assert!(!succeeded_events.is_empty());
    }
    projection
}

fn canonicalize_task_logs(events: &[Value]) -> Vec<Value> {
    let mut reordered = events.to_vec();
    let mut generation: BTreeMap<String, usize> = BTreeMap::new();
    let mut slots: BTreeMap<(String, usize), Vec<usize>> = BTreeMap::new();
    for (index, event) in events.iter().enumerate() {
        let Some(task_id) = event["taskId"].as_str() else {
            continue;
        };
        match event["type"].as_str() {
            Some("taskStarted") => {
                let entry = generation.entry(task_id.to_string()).or_default();
                *entry += 1;
            }
            Some("taskLog") => {
                let current = generation.get(task_id).copied().unwrap_or(0);
                slots
                    .entry((task_id.to_string(), current))
                    .or_default()
                    .push(index);
            }
            _ => {}
        }
    }
    for (_, positions) in slots {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        for &index in &positions {
            let event = &events[index];
            if event["stream"] == "stderr" {
                stderr.push(event.clone());
            } else {
                stdout.push(event.clone());
            }
        }
        let mut canonical = stdout;
        canonical.extend(stderr);
        for (slot, event) in positions.into_iter().zip(canonical) {
            reordered[slot] = event;
        }
    }
    for (index, event) in reordered.iter_mut().enumerate() {
        if let Some(map) = event.as_object_mut() {
            map.insert("seq".to_string(), json!(index + 1));
        }
    }
    reordered
}

fn normalize_cell_report(ws: &Path, events: &[Value], _projection: &Projection) -> Value {
    let canonical = canonicalize_task_logs(events);
    let replacements = normalize_timestamp_replacements(&canonical, ws);
    let normalized_events: Vec<Value> = canonical
        .iter()
        .map(|event| normalize_event(event, &replacements))
        .collect();
    let projection = project_events(&canonical);
    let normalized_rendered: Vec<String> = projection
        .rendered
        .iter()
        .map(|line| normalize_text(line.clone(), &replacements))
        .collect();
    let mut links = Vec::new();
    for link in &projection.links {
        let mut link = link.clone();
        if let Some(obj) = link.as_object_mut() {
            if let Some(label) = obj.get("label").and_then(Value::as_str) {
                obj.insert(
                    "label".to_string(),
                    Value::String(normalize_text(label.to_string(), &replacements)),
                );
            }
            if let Some(target) = obj.get("target").and_then(Value::as_str) {
                obj.insert(
                    "target".to_string(),
                    Value::String(normalize_text(target.to_string(), &replacements)),
                );
            }
        }
        links.push(link);
    }
    json!({
        "kind": "execution",
        "events": normalized_events,
        "rendered": normalized_rendered,
        "links": links,
    })
}

fn artifact_locators(events: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for event in events {
        if event["type"] == "taskArtifact" {
            if let Some(locator) = event["artifact"]["locator"].as_str() {
                out.push(locator.to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn run_execution_cell(spec: &CellSpec, source: &WorkspaceSource) -> (Value, Value) {
    let ws = prepare_workspace(&spec.label, &source.path);
    let selector = format!("target:{}", spec.target);
    let mut setup_artifacts: Vec<String> = Vec::new();
    let mut pre_clean_files: Option<BTreeSet<String>> = None;
    if spec.verb == "clean" {
        let setup_out = run_cli(&ws, &["build", &selector, "--json"], &[]);
        let setup_code = setup_out.status.code().unwrap_or(-1);
        let setup_stdout = String::from_utf8_lossy(&setup_out.stdout).into_owned();
        let setup_events = parse_ndjson(&setup_stdout);
        assert_eq!(
            setup_code,
            0,
            "clean setup build failed for {}: {}",
            spec.key,
            String::from_utf8_lossy(&setup_out.stderr)
        );
        assert_eq!(setup_events.last().unwrap()["type"], "runFinished");
        setup_artifacts = setup_events
            .iter()
            .filter(|event| {
                event["type"] == "taskArtifact"
                    && event["taskId"].as_str() == Some(spec.target.as_str())
            })
            .filter_map(|event| event["artifact"]["locator"].as_str().map(str::to_string))
            .collect();
        setup_artifacts.sort();
        setup_artifacts.dedup();
        pre_clean_files = Some(snapshot_non_state_files(&ws));
        let _ = fs::remove_file(ws.join(".fake-trace"));
    }
    let out = run_cli(&ws, &[&spec.verb, &selector, "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !stderr.contains('\u{1b}'),
        "raw ESC leaked into stderr for {}: {stderr:?}",
        spec.key
    );
    assert!(
        !stderr
            .lines()
            .any(|line| line.trim_start().starts_with("{\"type\":")),
        "NDJSON leaked into stderr for {}: {stderr}",
        spec.key
    );
    let events = parse_ndjson(&stdout);
    let projection = validate_events(&ws, &spec.target, &spec.verb, code, &events, true);

    if spec.verb == "clean" {
        for locator in &setup_artifacts {
            assert!(
                !ws.join(locator).exists(),
                "clean did not remove owned artifact {locator} for {}",
                spec.key
            );
        }
        let after = snapshot_non_state_files(&ws);
        let before = pre_clean_files.unwrap();
        assert_eq!(
            before, after,
            "clean must remove only adapter-owned state for {}",
            spec.key
        );
    }
    if spec.verb == "pack" {
        let action_ref = format!("target:{}#pack", spec.target);
        let artifacts = artifact_locators(&events);
        assert!(
            !artifacts.is_empty(),
            "pack cell must report artifacts for {}",
            spec.key
        );
        let finished = events
            .iter()
            .find(|e| e["type"] == "taskFinished" && e["ref"] == action_ref.as_str())
            .unwrap();
        let ids = finished["artifactIds"]
            .as_array()
            .map(|items| items.len())
            .unwrap_or(0);
        assert!(ids > 0, "pack taskFinished missing artifactIds: {finished}");
        for locator in &artifacts {
            assert!(
                ws.join(locator).exists(),
                "pack artifact missing: {locator}"
            );
        }
    }
    if spec.verb == "install" {
        // Install destinations must exist as new non-state files in the workspace.
        let new_files = snapshot_non_state_files(&ws);
        assert!(
            !new_files.is_empty(),
            "install cell produced no destination files for {}",
            spec.key
        );
        assert!(
            new_files.iter().any(|path| path.starts_with("dist/")),
            "install destination not reported under dist/: {:?}",
            new_files
        );
        assert!(projection
            .records
            .iter()
            .any(|record| record.ref_.as_deref()
                == Some(&format!("target:{}#install", spec.target))
                && record.tone == LogTone::Success));
    }
    let report = normalize_cell_report(&ws, &events, &projection);
    let _ = fs::remove_dir_all(&ws);
    (report, json!({"key": spec.key, "enabled": spec.enabled}))
}

fn run_capability_cell(spec: &CellSpec, source: &WorkspaceSource) -> (Value, bool) {
    let ws = prepare_workspace(&spec.label, &source.path);
    let selector = format!("target:{}", spec.target);
    let mut args = vec![spec.verb.as_str(), selector.as_str(), "--dry-run", "--json"];
    if spec.verb == "deploy" {
        args.push("--confirm");
    }
    let _ = fs::remove_file(ws.join(".fake-trace"));
    let _out = run_cli(&ws, &args, &[]);
    let trace_text = fs::read_to_string(ws.join(".fake-trace")).unwrap_or_default();
    let action_calls: Vec<&str> = trace_text
        .lines()
        .filter(|line| is_action_tool_trace_line(line))
        .collect();
    assert!(
        action_calls.is_empty(),
        "disabled action executed an action tool for {}: {action_calls:?}",
        spec.key
    );
    let report = json!({
        "kind": "capability",
        "enabled": false,
        "reason": spec.reason,
        "actionToolExecuted": false,
    });
    let _ = fs::remove_dir_all(&ws);
    (report, action_calls.is_empty())
}

struct FailureSpec {
    key: &'static str,
    label: &'static str,
    target: &'static str,
    verb: &'static str,
    fail_env: &'static str,
    expected_skips: &'static [&'static str],
    forbidden_trace: &'static [&'static str],
}

const FAILURES: &[FailureSpec] = &[
    FailureSpec {
        key: "failure:examples/tutorial:cpp:install",
        label: "examples/tutorial",
        target: "cpp",
        verb: "install",
        fail_env: "cmake:configure",
        expected_skips: &["target:cpp#build", "target:cpp#pack", "target:cpp#install"],
        forbidden_trace: &["cmake install", "cmake build"],
    },
    FailureSpec {
        key: "failure:examples/tutorial:python:pack",
        label: "examples/tutorial",
        target: "python",
        verb: "pack",
        fail_env: "uv:pack",
        expected_skips: &[],
        forbidden_trace: &[],
    },
    FailureSpec {
        key: "failure:examples/tutorial:node_js:build",
        label: "examples/tutorial",
        target: "node_js",
        verb: "build",
        fail_env: "pnpm:build",
        expected_skips: &[],
        forbidden_trace: &[],
    },
    FailureSpec {
        key: "failure:examples/tutorial:dotnet:pack",
        label: "examples/tutorial",
        target: "dotnet",
        verb: "pack",
        fail_env: "dotnet:pack",
        expected_skips: &[],
        forbidden_trace: &[],
    },
    FailureSpec {
        key: "failure:examples/tutorial:rust:build",
        label: "examples/tutorial",
        target: "rust",
        verb: "build",
        fail_env: "cargo:build",
        expected_skips: &[],
        forbidden_trace: &[],
    },
    FailureSpec {
        key: "failure:examples/dependencies:vcpkg_smoke:build",
        label: "examples/dependencies",
        target: "vcpkg_smoke",
        verb: "build",
        fail_env: "cmake:configure",
        expected_skips: &["target:vcpkg_smoke#build"],
        forbidden_trace: &["cmake build"],
    },
    FailureSpec {
        key: "failure:root:self:build",
        label: "root",
        target: "self",
        verb: "build",
        fail_env: "cargo:build",
        expected_skips: &[],
        forbidden_trace: &[],
    },
];

fn run_failure_fixture(spec: &FailureSpec, source: &WorkspaceSource) -> Value {
    let ws = prepare_workspace(spec.label, &source.path);
    let selector = format!("target:{}", spec.target);
    let _ = fs::remove_file(ws.join(".fake-trace"));
    fs::write(ws.join(".fake-fail"), spec.fail_env).unwrap();
    let out = run_cli(&ws, &[spec.verb, &selector, "--json"], &[]);
    let code = out.status.code().unwrap_or(-1);
    assert_ne!(
        code, 0,
        "failure fixture unexpectedly succeeded: {}",
        spec.key
    );
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!stderr.contains('\u{1b}'));
    let events = parse_ndjson(&stdout);
    let terminal = events.last().expect("events");
    assert_eq!(terminal["type"], "runFinished", "{terminal}");
    assert_eq!(terminal["status"], "failed", "{terminal}");
    assert_eq!(terminal["exitCode"].as_i64(), Some(code as i64));
    let action_ref = format!("target:{}#{}", spec.target, spec.verb);
    let finish = events
        .iter()
        .find(|event| event["type"] == "taskFinished" && event["ref"] == action_ref.as_str())
        .unwrap_or_else(|| panic!("missing action taskFinished for {}", spec.key));
    let action_skipped = spec.expected_skips.contains(&action_ref.as_str());
    assert_eq!(
        finish["status"],
        if action_skipped { "skipped" } else { "failed" },
        "{finish}"
    );
    assert_eq!(finish["verb"], spec.verb, "{finish}");
    assert!(
        events
            .iter()
            .any(|event| { event["type"] == "taskFinished" && event["status"] == "failed" }),
        "failure fixture {} has no failed taskFinished",
        spec.key
    );
    for skip_ref in spec.expected_skips {
        let skipped = events
            .iter()
            .find(|event| {
                event["type"] == "taskFinished"
                    && event["ref"].as_str() == Some(*skip_ref)
                    && event["status"] == "skipped"
            })
            .unwrap_or_else(|| panic!("missing skipped taskFinished {skip_ref} in {}", spec.key));
        assert!(
            skipped["verb"].as_str().is_some(),
            "skipped task missing verb/ref: {skipped}"
        );
        let diag = events
            .iter()
            .find(|event| {
                event["type"] == "taskDiagnostic"
                    && event["ref"].as_str() == Some(*skip_ref)
                    && event["diagnostic"]["code"] == "POLYORCH_TASK_SKIPPED"
            })
            .unwrap_or_else(|| panic!("missing POLYORCH_TASK_SKIPPED diagnostic for {skip_ref}"));
        assert_eq!(diag["diagnostic"]["severity"], "warning", "{diag}");
        let projected = project_events(std::slice::from_ref(diag));
        let record = &projected.records[0];
        assert_eq!(record.severity, LogSeverity::Warning);
        assert_eq!(record.tone, LogTone::Warning);
        assert!(format_record(record).contains("warning"));
    }
    let projection = project_events(&events);
    assert!(projection
        .records
        .iter()
        .any(|record| record.tone == LogTone::Error));
    if spec.fail_env.starts_with("cargo:") {
        assert!(projection.links.iter().any(|link| link["kind"] == "code"));
    }
    let trace_text = fs::read_to_string(ws.join(".fake-trace")).unwrap_or_default();
    for forbidden in spec.forbidden_trace {
        assert!(
            !trace_text.lines().any(|line| line.contains(forbidden)),
            "downstream action executed despite prerequisite failure: {forbidden:?} in {trace_text:?}"
        );
    }
    let report = normalize_cell_report(&ws, &events, &projection);
    let _ = fs::remove_dir_all(&ws);
    json!({"key": spec.key, "report": report})
}

struct MatrixRun {
    cells: Vec<CellSpec>,
    report: Value,
    elapsed_ms: u128,
}

fn matrix() -> &'static MatrixRun {
    static RUN: OnceLock<MatrixRun> = OnceLock::new();
    RUN.get_or_init(build_matrix)
}

fn build_matrix() -> MatrixRun {
    let started = Instant::now();
    let sources = workspace_sources();
    let cells = discover_cells();
    let mut cell_reports = BTreeMap::new();
    let mut capability_ok = BTreeMap::new();
    for spec in &cells {
        let source = sources
            .iter()
            .find(|source| source.label == spec.label)
            .unwrap_or_else(|| panic!("missing workspace source {}", spec.label));
        if spec.enabled {
            let (report, meta) = run_execution_cell(spec, source);
            assert_eq!(meta["enabled"], true);
            cell_reports.insert(spec.key.clone(), report);
        } else {
            let (report, ok) = run_capability_cell(spec, source);
            assert!(ok, "disabled capability cell executed tools: {}", spec.key);
            capability_ok.insert(spec.key.clone(), ok);
            cell_reports.insert(spec.key.clone(), report);
        }
    }
    let mut failure_reports = BTreeMap::new();
    for spec in FAILURES {
        let source = sources
            .iter()
            .find(|source| source.label == spec.label)
            .unwrap_or_else(|| panic!("missing failure workspace {}", spec.label));
        let value = run_failure_fixture(spec, source);
        failure_reports.insert(
            spec.key.to_string(),
            value.get("report").cloned().unwrap_or(Value::Null),
        );
    }
    assert!(capability_ok.values().all(|ok| *ok));
    let elapsed_ms = started.elapsed().as_millis();
    let report = json!({
        "schemaVersion": 1,
        "cells": cell_reports,
        "failureCells": failure_reports,
    });
    MatrixRun {
        cells,
        report,
        elapsed_ms,
    }
}

fn golden_dir() -> PathBuf {
    repo().join(GOLDEN_DIR)
}

fn split_report(report: &Value) -> Vec<(&'static str, Value)> {
    let cells = report["cells"].as_object().expect("cells object");
    let failures = report["failureCells"]
        .as_object()
        .expect("failureCells object");
    let group = |prefix: &str| -> Value {
        let mut out = Map::new();
        for (key, value) in cells {
            if key.starts_with(prefix) {
                out.insert(key.clone(), value.clone());
            }
        }
        json!({"schemaVersion": 1, "cells": out, "failureCells": {}})
    };
    vec![
        ("tutorial", group("examples/tutorial:")),
        ("dependencies", group("examples/dependencies:")),
        ("bindings", group("examples/bindings:")),
        ("root", group("root:")),
        (
            "failures",
            json!({"schemaVersion": 1, "cells": {}, "failureCells": failures}),
        ),
    ]
}

fn combine_golden(files: &[(&str, Value)]) -> Value {
    let mut cells = Map::new();
    let mut failure_cells = Map::new();
    for (_, file) in files {
        for (key, value) in file["cells"].as_object().expect("golden cells") {
            cells.insert(key.clone(), value.clone());
        }
        for (key, value) in file["failureCells"]
            .as_object()
            .expect("golden failureCells")
        {
            failure_cells.insert(key.clone(), value.clone());
        }
    }
    json!({
        "schemaVersion": 1,
        "cells": cells,
        "failureCells": failure_cells,
    })
}

fn load_or_update_golden(report: &Value) -> Value {
    let dir = golden_dir();
    let files = split_report(report);
    if std::env::var("POLYORCH_UPDATE_LOG_GOLDENS").ok().as_deref() == Some("1") {
        fs::create_dir_all(&dir).unwrap();
        for (name, value) in &files {
            let mut text = serde_json::to_string_pretty(value).unwrap();
            text.push('\n');
            fs::write(dir.join(format!("{name}.json")), text).unwrap();
        }
        return report.clone();
    }
    let mut loaded = Vec::new();
    for (name, _) in &files {
        let path = dir.join(format!("{name}.json"));
        let text = fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "missing log contract golden `{}` ({error}); refresh with POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test example_log_matrix",
                path.display()
            )
        });
        let value: Value = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("invalid golden JSON: {error}"));
        loaded.push((*name, value));
    }
    combine_golden(&loaded)
}

#[test]
fn dependencies_example_all_actions_default_pixi_and_explicit_install_lifecycle() {
    let source = repo().join("examples/dependencies");
    // Guard the real CMake/Conan example layout against SDK completeness/leak regressions.
    let conanfile = fs::read_to_string(source.join("conanfile.py")).unwrap();
    assert!(
        conanfile.contains("tc.blocks.remove(\"find_paths\")"),
        "{conanfile}"
    );
    assert!(conanfile.contains("CMakePresets.json"), "{conanfile}");
    assert!(!conanfile.contains("CMakeDeps"), "{conanfile}");
    for (dir, header, lib, pc, config) in [
        (
            "vcpkg",
            "include/vcpkg_smoke.h",
            "lib.cpp",
            "vcpkg_smoke.pc",
            "vcpkg_smokeConfig.cmake",
        ),
        (
            "conan",
            "include/conan_smoke.h",
            "lib.c",
            "conan_smoke.pc",
            "conan_smokeConfig.cmake",
        ),
    ] {
        assert!(source.join(dir).join(header).is_file(), "{dir}/{header}");
        assert!(source.join(dir).join(lib).is_file(), "{dir}/{lib}");
        assert!(source.join(dir).join(pc).is_file(), "{dir}/{pc}");
        assert!(source.join(dir).join("LICENSE").is_file(), "{dir}/LICENSE");
        let cmake = fs::read_to_string(source.join(dir).join("CMakeLists.txt")).unwrap();
        let compact: String = cmake.split_whitespace().collect::<Vec<_>>().join(" ");
        for needle in [
            "add_library(",
            "install( EXPORT",
            "pkgconfig",
            "licenses",
            "add_test(",
            config,
        ] {
            assert!(
                compact.contains(needle),
                "{dir}/CMakeLists.txt missing {needle}"
            );
        }
    }
    for target in ["vcpkg_smoke", "conan_smoke"] {
        let ws = prepare_workspace("examples/dependencies", &source);
        let (code, desc, stderr) = parse_json_output(&run_cli(
            &ws,
            &["describe", &format!("target:{target}"), "--json"],
            &[],
        ));
        assert_eq!(code, 0, "describe {target} failed: {stderr}");
        assert_eq!(desc["data"]["env"], "pixi", "default env for {target}");
        let actions: BTreeSet<String> = desc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|action| action["id"].as_str().map(str::to_string))
            .collect();
        let expected: BTreeSet<String> = STANDARD_VERBS
            .iter()
            .map(|verb| (*verb).to_string())
            .collect();
        assert_eq!(actions, expected, "all standard actions for {target}");
        let install = desc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|action| action["id"] == "install")
            .unwrap();
        assert_eq!(install["enabled"], true, "install default-enabled");
        assert!(
            install.get("reason").is_none_or(Value::is_null),
            "{install}"
        );
        let deploy = desc["data"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|action| action["id"] == "deploy")
            .unwrap();
        assert_eq!(deploy["enabled"], false, "deploy unsupported");

        let prefix = format!("dist/install/{target}");
        for pass in 0..2 {
            let out = run_cli(
                &ws,
                &["install", &format!("target:{target}"), "--json"],
                &[],
            );
            let code = out.status.code().unwrap_or(-1);
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(code, 0, "pass {pass} {target}: {stdout} {stderr}");
            let events = parse_ndjson(&stdout);
            let started = events
                .iter()
                .find(|event| event["type"] == "runStarted")
                .unwrap();
            assert!(
                started["envBindings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value == "pixi"),
                "{started}"
            );
            assert!(events.iter().any(|event| {
                event["type"] == "taskStarted" && event["ref"] == format!("target:{target}#install")
            }));
            assert!(ws.join(&prefix).join("include/polyorch_fake.h").is_file());
        }
        if target == "vcpkg_smoke" {
            let sdk_dep = ws.join(format!(
                ".polyorch/build/{target}/release/install/deps/vcpkg/fmt"
            ));
            assert!(
                sdk_dep.join("x64-linux/.installed").is_file(),
                "vcpkg triplet payload missing from SDK"
            );
            assert!(
                !sdk_dep.join("vcpkg").exists(),
                "vcpkg local metadata directories must not be exported into SDK"
            );
        }
        let ledger_dir = ws.join(".polyorch/state/installs");
        assert!(
            fs::read_dir(&ledger_dir)
                .unwrap()
                .flatten()
                .any(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("json")),
            "missing install ledger for {target}"
        );

        // Modified owned prefix follows the shared confirmation/replace policy.
        let installed_header = ws.join(&prefix).join("include/polyorch_fake.h");
        fs::write(&installed_header, "tampered").unwrap();
        let out = run_cli(
            &ws,
            &["install", &format!("target:{target}"), "--json"],
            &[],
        );
        assert_ne!(out.status.code(), Some(0));
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED"),
            "{combined}"
        );
        assert_eq!(fs::read_to_string(&installed_header).unwrap(), "tampered");
        let out = run_cli(
            &ws,
            &[
                "install",
                &format!("target:{target}"),
                "--replace",
                "--json",
            ],
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "replace {target}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_ne!(fs::read_to_string(&installed_header).unwrap(), "tampered");
        let override_prefix = format!("dist/install/override-{target}");
        let out = run_cli(
            &ws,
            &[
                "install",
                &format!("target:{target}"),
                "--prefix",
                &override_prefix,
                "--json",
            ],
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "explicit prefix {target}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(ws
            .join(&override_prefix)
            .join("include/polyorch_fake.h")
            .is_file());
        let _ = fs::remove_dir_all(&ws);
    }
}

#[test]
fn dependencies_example_isolated_bundle_pack_install_lifecycle() {
    let source = repo().join("examples/dependencies");
    let config = fs::read_to_string(source.join("polyorch.toml")).unwrap();
    for needle in [
        "[targets.vcpkg_smoke.actions.install]",
        "prefix = \"dist/install/vcpkg_smoke\"",
        "[targets.conan_smoke.actions.install]",
        "prefix = \"dist/install/conan_smoke\"",
        "[bundles.dependencies]",
        "layout = \"isolated\"",
        "{ target = \"vcpkg_smoke\" }",
        "{ target = \"conan_smoke\" }",
    ] {
        assert!(config.contains(needle), "example config missing {needle}");
    }
    assert_ne!(
        fs::read(source.join("vcpkg/LICENSE")).unwrap(),
        fs::read(source.join("conan/LICENSE")).unwrap(),
        "example LICENSE files must differ so merged bundle collision stays real"
    );

    let ws = prepare_workspace("examples/dependencies", &source);
    for selector in ["bundle:dependencies", "bundle:dependencies#pack"] {
        let out = run_cli(&ws, &["plan", selector, "--json"], &[]);
        let (code, plan, stderr) = parse_json_output(&out);
        assert_eq!(code, 0, "plan {selector}: {plan} {stderr}");
    }
    let out = run_cli(
        &ws,
        &[
            "plan",
            "bundle:dependencies#install",
            "--prefix",
            "dist/install/dependencies",
            "--json",
        ],
        &[],
    );
    let (code, plan, stderr) = parse_json_output(&out);
    assert_eq!(code, 0, "plan bundle install: {plan} {stderr}");

    let out = run_cli(&ws, &["pack", "bundle:dependencies", "--json"], &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "pack bundle: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(ws.join(".polyorch/bundles/dependencies/sdk-manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["layout"], "isolated", "{manifest}");
    let members: BTreeSet<String> = manifest["members"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|member| member["target"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        members,
        BTreeSet::from(["vcpkg_smoke".to_string(), "conan_smoke".to_string()]),
        "{manifest}"
    );

    let out = run_cli(&ws, &["install", "bundle:dependencies", "--json"], &[]);
    assert_ne!(
        out.status.code(),
        Some(0),
        "bundle install missing prefix must fail"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("POLYORCH_ADAPTER_INSTALL_PREFIX_REQUIRED"),
        "{combined}"
    );
    assert!(!ws.join("dist/install/dependencies").exists());

    let prefix = "dist/install/dependencies";
    for pass in 0..2 {
        let out = run_cli(
            &ws,
            &[
                "install",
                "bundle:dependencies",
                "--prefix",
                prefix,
                "--json",
            ],
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "bundle install pass {pass}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    for (member, expected_license) in [
        ("vcpkg_smoke", "license-vcpkg-smoke\n"),
        ("conan_smoke", "license-conan-smoke\n"),
    ] {
        assert!(ws
            .join(prefix)
            .join(member)
            .join("include/polyorch_fake.h")
            .is_file());
        assert_eq!(
            fs::read_to_string(
                ws.join(prefix)
                    .join(member)
                    .join("share/licenses/fake/LICENSE")
            )
            .unwrap(),
            expected_license,
            "{member} license"
        );
    }
    let ledger_dir = ws.join(".polyorch/state/installs");
    assert!(
        fs::read_dir(&ledger_dir)
            .unwrap()
            .flatten()
            .any(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("json")),
        "missing bundle install ledger"
    );

    let installed_header = ws.join(prefix).join("vcpkg_smoke/include/polyorch_fake.h");
    fs::write(&installed_header, "tampered").unwrap();
    let out = run_cli(
        &ws,
        &[
            "install",
            "bundle:dependencies",
            "--prefix",
            prefix,
            "--json",
        ],
        &[],
    );
    assert_ne!(
        out.status.code(),
        Some(0),
        "modified bundle prefix must refuse"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("POLYORCH_ADAPTER_INSTALL_DEST_REPLACE_REQUIRED"),
        "{combined}"
    );
    assert_eq!(fs::read_to_string(&installed_header).unwrap(), "tampered");
    let out = run_cli(
        &ws,
        &[
            "install",
            "bundle:dependencies",
            "--prefix",
            prefix,
            "--replace",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "bundle replace: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_ne!(fs::read_to_string(&installed_header).unwrap(), "tampered");
    let out = run_cli(&ws, &["doctor", "--json"], &[]);
    let (code, doctor, stderr) = parse_json_output(&out);
    assert_eq!(code, 0, "doctor after bundle install: {doctor} {stderr}");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn all_example_actions_match_log_contract_matrix() {
    let run = matrix();
    assert!(
        run.elapsed_ms < 30_000,
        "log matrix exceeded fast-lane budget: {} ms",
        run.elapsed_ms
    );
    let report_cells = run.report["cells"].as_object().expect("cells object");
    for spec in &run.cells {
        assert!(
            report_cells.contains_key(&spec.key),
            "cell {} produced no matrix report",
            spec.key
        );
    }
}

#[test]
fn example_action_matrix_coverage_is_complete() {
    let run = matrix();
    let discovered: BTreeSet<String> = run.cells.iter().map(|cell| cell.key.clone()).collect();
    let golden = load_or_update_golden(&run.report);
    let golden_cells: BTreeSet<String> = golden["cells"]
        .as_object()
        .expect("golden cells")
        .keys()
        .cloned()
        .collect();
    let report_cells: BTreeSet<String> = run.report["cells"]
        .as_object()
        .expect("report cells")
        .keys()
        .cloned()
        .collect();
    let unexecuted = discovered
        .difference(&report_cells)
        .cloned()
        .collect::<Vec<_>>();
    let extra = report_cells
        .difference(&discovered)
        .cloned()
        .collect::<Vec<_>>();
    let missing = discovered
        .difference(&golden_cells)
        .cloned()
        .collect::<Vec<_>>();
    let stale = golden_cells
        .difference(&discovered)
        .cloned()
        .collect::<Vec<_>>();
    assert!(
        unexecuted.is_empty() && extra.is_empty() && missing.is_empty() && stale.is_empty(),
        "log matrix coverage drift: unexecuted={unexecuted:?} extra={extra:?} golden_missing={missing:?} golden_stale={stale:?}"
    );
    for spec in &run.cells {
        let entry = &golden["cells"][&spec.key];
        assert!(entry.is_object(), "golden entry missing for {}", spec.key);
        if spec.enabled {
            assert_eq!(entry["kind"], "execution", "{}", spec.key);
        } else {
            assert_eq!(entry["kind"], "capability", "{}", spec.key);
            assert_eq!(entry["enabled"], false, "{}", spec.key);
            assert_eq!(
                entry["reason"].as_str(),
                spec.reason.as_deref(),
                "{}",
                spec.key
            );
        }
    }
}

#[test]
fn example_action_log_goldens_match_normalized_contract() {
    let run = matrix();
    let golden = load_or_update_golden(&run.report);
    if golden != run.report {
        let actual = serde_json::to_string_pretty(&run.report).unwrap();
        let expected = serde_json::to_string_pretty(&golden).unwrap();
        if let Some((index, (left, right))) = actual
            .lines()
            .zip(expected.lines())
            .enumerate()
            .find(|(_, (left, right))| left != right)
        {
            panic!(
                "normalized log golden drift at line {}:\nactual:   {left}\nexpected: {right}\nrefresh: POLYORCH_UPDATE_LOG_GOLDENS=1 cargo test -p polyorch-cli --locked --test example_log_matrix",
                index + 1
            );
        }
        panic!("normalized log golden drift (length mismatch)");
    }
}

#[test]
fn disabled_example_actions_report_truthful_reason_without_execution() {
    let run = matrix();
    let disabled: Vec<&CellSpec> = run.cells.iter().filter(|cell| !cell.enabled).collect();
    assert!(
        !disabled.is_empty(),
        "matrix must include disabled capability rows"
    );
    let report_cells = run.report["cells"].as_object().unwrap();
    for spec in disabled {
        let reason = spec.reason.as_deref().expect("disabled reason");
        assert!(!reason.trim().is_empty());
        let entry = &report_cells[&spec.key];
        assert_eq!(entry["enabled"], false);
        assert_eq!(entry["reason"], reason);
        assert_eq!(entry["actionToolExecuted"], false);
    }
}

#[test]
fn example_action_failure_and_skip_log_contract() {
    let run = matrix();
    let failure_cells = run.report["failureCells"]
        .as_object()
        .expect("report failureCells");
    for spec in FAILURES {
        let entry = failure_cells
            .get(spec.key)
            .unwrap_or_else(|| panic!("report missing failure cell {}", spec.key));
        assert_eq!(entry["kind"], "execution");
        let events = entry["events"].as_array().unwrap();
        assert!(events
            .iter()
            .any(|event| { event["type"] == "taskFinished" && event["status"] == "failed" }));
        if !spec.expected_skips.is_empty() {
            for skip_ref in spec.expected_skips {
                assert!(
                    events.iter().any(|event| {
                        event["type"] == "taskFinished"
                            && event["status"] == "skipped"
                            && event["ref"].as_str() == Some(*skip_ref)
                    }),
                    "normalized failure golden missing skipped row {skip_ref} for {}",
                    spec.key
                );
            }
            assert!(events.iter().any(|event| {
                event["type"] == "taskDiagnostic"
                    && event["diagnostic"]["code"] == "POLYORCH_TASK_SKIPPED"
                    && event["diagnostic"]["severity"] == "warning"
            }));
        }
        let rendered = entry["rendered"].as_array().unwrap();
        if spec.expected_skips.is_empty() {
            assert!(rendered.iter().any(|line| {
                line.as_str()
                    .is_some_and(|line| line.starts_with("<ts> diagnostic error"))
            }));
        } else {
            assert!(rendered.iter().any(|line| {
                line.as_str()
                    .is_some_and(|line| line.starts_with("<ts> diagnostic warning"))
            }));
        }
    }
}

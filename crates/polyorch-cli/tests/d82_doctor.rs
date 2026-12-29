//! D82 Task 2: doctor binding metadata, bound-env tool/compiler checks,
//! additive list/describe fields, and no subprocess probes in TUI mode.

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn tmp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "polyorch-d82doc-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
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

fn fake_tool(path: &Path, name: &str) {
    write_executable(
        path,
        &format!("#!/bin/sh\necho '{name} version 9.9.9'\nexit 0\n"),
    );
}

fn write_pixi_files(ws: &Path) {
    fs::write(
        ws.join("pixi.toml"),
        "[workspace]\nname = \"d82doc\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("pixi.lock"),
        "version: 6\nenvironments:\n  default:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
}

fn write_base_config(ws: &Path, extra_env: &str) {
    fs::write(
        ws.join("polyorch.toml"),
        format!(
            r#"[workspace]
name = "d82doc"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "pixi"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[env.sys]
provider = "system"

[env.unused]
provider = "system"

[exec.host]
provider = "host"

[exec.unused]
provider = "host"

[deps.dv]
provider = "vcpkg"
manifest = "vcpkg.json"

[targets.t]
adapter = "process"
manifest = "process.toml"
deps = "dv"

[targets.c]
adapter = "cmake"
manifest = "CMakePresets.json"
preset = "release"
deps = "dv"

[tasks.tk]
kind = "exec"
command = ["/bin/true"]
env_binding = "sys"
exec_binding = "host"
deps_binding = "dv"
{extra_env}"#
        ),
    )
    .unwrap();
    fs::write(
        ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    fs::write(ws.join("CMakePresets.json"), "{}\n").unwrap();
    fs::write(ws.join("vcpkg.json"), "{}\n").unwrap();
}

fn run_json(ws: &Path, args: &[&str], path: &str) -> (i32, Value, Output) {
    let out = Command::new(binary())
        .current_dir(ws)
        .env("PATH", path)
        .args(args)
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or("");
    let value: Value = serde_json::from_str(last.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value, out)
}

fn run_json_env(
    ws: &Path,
    args: &[&str],
    path: &str,
    envs: &[(&str, &str)],
) -> (i32, Value, Output) {
    let mut command = Command::new(binary());
    command.current_dir(ws).env("PATH", path).args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let out = command.output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or("");
    let value: Value = serde_json::from_str(last.trim()).unwrap_or_else(|e| {
        panic!(
            "invalid json {e}: {text}\nstderr={}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (code, value, out)
}

fn find_check<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == name)
        .unwrap_or_else(|| panic!("missing check {name}: {v}"))
}

#[test]
fn list_and_describe_include_resolved_bindings_and_override() {
    let ws = tmp("bindings");
    write_pixi_files(&ws);
    write_base_config(&ws, "");
    let path = "";
    let (code, list, out) = run_json(&ws, &["list", "--json"], path);
    assert_eq!(code, 0, "{list}\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(list["data"]["deps"], serde_json::json!(["dv"]));
    assert_eq!(list["data"]["exec"], serde_json::json!(["host", "unused"]));
    assert_eq!(
        list["data"]["envs"],
        serde_json::json!(["pixi", "sys", "unused"])
    );
    assert_eq!(list["data"]["targets"], serde_json::json!(["c", "t"]));
    assert_eq!(list["data"]["tasks"], serde_json::json!(["tk"]));

    let (code, described, _) = run_json(&ws, &["describe", "target:t", "--json"], path);
    assert_eq!(code, 0, "{described}");
    assert_eq!(described["data"]["adapter"], "process");
    assert_eq!(described["data"]["env"], "pixi");
    assert_eq!(described["data"]["exec"], "host");
    assert_eq!(described["data"]["deps"], "dv");
    assert_eq!(described["data"]["needs"], serde_json::json!([]));

    let (code, described, _) = run_json(
        &ws,
        &["describe", "target:t", "--env", "sys", "--json"],
        path,
    );
    assert_eq!(code, 0, "{described}");
    assert_eq!(described["data"]["env"], "sys");

    let (code, described, _) = run_json(&ws, &["describe", "task:tk", "--json"], path);
    assert_eq!(code, 0, "{described}");
    assert_eq!(described["data"]["env"], "sys");
    assert_eq!(described["data"]["exec"], "host");
    assert_eq!(described["data"]["deps"], "dv");

    let (code, value, _) = run_json(
        &ws,
        &["describe", "target:t", "--env", "nope", "--json"],
        path,
    );
    assert_eq!(code, 2, "{value}");
    assert!(value["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "POLYORCH_USAGE_INVALID_ARGUMENT"));

    // Existing artifact describe contract remains unchanged.
    let (code, described, _) = run_json(&ws, &["describe", "artifact:t/libfoo.a", "--json"], path);
    assert_eq!(code, 0, "{described}");
    assert_eq!(described["data"]["kind"], "artifact");
    assert!(described["data"].get("env").is_none());
    assert!(described["data"].get("exec").is_none());
}

#[test]
fn doctor_reports_env_provider_metadata_and_active_marker() {
    let ws = tmp("metadata");
    write_pixi_files(&ws);
    write_base_config(
        &ws,
        "\n[deps.conanx]\nprovider = \"conan\"\nmanifest = \"conanfile.py\"\nlockfile = \"conan.lock\"\nprofile = \"linux\"\ntriplet = \"x86_64\"\n",
    );
    fs::write(ws.join("conanfile.py"), "from conan import ConanFile\n").unwrap();
    fs::write(ws.join("conan.lock"), "version: 1\n").unwrap();
    fs::write(ws.join("linux"), "profile\n").unwrap();
    let bin = ws.join("bin");
    fake_tool(&bin.join("pixi"), "pixi");
    let path = bin.to_string_lossy().into_owned();
    assert!(!ws.join(".polyorch").exists());
    assert!(!ws.join("polyorch.lock").exists());

    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    assert!(!ws.join(".polyorch").exists());
    assert!(!ws.join("polyorch.lock").exists());

    let env_pixi = find_check(&doc, "env:pixi");
    assert_eq!(env_pixi["provider"], "pixi");
    assert_eq!(env_pixi["manifest"], "pixi.toml");
    assert_eq!(env_pixi["lockfile"], "pixi.lock");
    assert_eq!(env_pixi["environment"], "default");
    assert_eq!(env_pixi["prefix"], ".pixi/envs/default");
    assert_eq!(env_pixi["active"], true);

    let env_sys = find_check(&doc, "env:sys");
    assert_eq!(env_sys["provider"], "system");
    assert_eq!(env_sys["active"], true);
    let env_unused = find_check(&doc, "env:unused");
    assert_eq!(env_unused["provider"], "system");
    assert_eq!(env_unused["active"], false);

    let deps = find_check(&doc, "deps:dv");
    assert_eq!(deps["provider"], "vcpkg");
    assert_eq!(deps["manifest"], "vcpkg.json");
    assert_eq!(deps["active"], true);
    let conanx = find_check(&doc, "deps:conanx");
    assert_eq!(conanx["provider"], "conan");
    assert_eq!(conanx["manifest"], "conanfile.py");
    assert_eq!(conanx["lockfile"], "conan.lock");
    assert_eq!(conanx["profile"], "linux");
    assert_eq!(conanx["triplet"], "x86_64");
    assert_eq!(conanx["active"], false);
    let exec_host = find_check(&doc, "exec:host");
    assert_eq!(exec_host["provider"], "host");
    assert_eq!(exec_host["active"], true);
    let exec_unused = find_check(&doc, "exec:unused");
    assert_eq!(exec_unused["provider"], "host");
    assert_eq!(exec_unused["active"], false);

    let pixi_top = find_check(&doc, "pixi");
    assert_eq!(pixi_top["status"], "warn");
    assert!(pixi_top["hint"]
        .as_str()
        .unwrap_or("")
        .to_lowercase()
        .contains("host"));

    // --env selects only that env binding as active for env checks.
    let (code, doc, _) = run_json(&ws, &["doctor", "--env", "sys", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(find_check(&doc, "env:pixi")["active"], false);
    assert_eq!(find_check(&doc, "env:sys")["active"], true);
    assert_eq!(find_check(&doc, "env:unused")["active"], false);
    assert_eq!(find_check(&doc, "deps:dv")["active"], true);
    assert_eq!(find_check(&doc, "exec:host")["active"], true);

    // Host-only pixi warns; no pixi at all errors.
    let empty = ws.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &empty.to_string_lossy());
    assert_eq!(code, 0, "{doc}");
    assert_eq!(find_check(&doc, "pixi")["status"], "error");
}

#[test]
fn describe_reports_effective_platform_and_binding_defaults() {
    let ws = tmp("describe-defaults");
    write_pixi_files(&ws);
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82describe"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "pixi"
exec = "host"
deps = "dv"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[env.sys]
provider = "system"

[exec.host]
provider = "host"

[deps.dv]
provider = "vcpkg"
manifest = "vcpkg.json"

[targets.t]
adapter = "process"
manifest = "process.toml"

[targets.explicit]
adapter = "process"
manifest = "process.toml"
env = "sys"
exec = "host"
deps = "dv"
platform_set = "linux"

[targets.inline]
adapter = "process"
manifest = "process.toml"
platforms = ["linux-arm64"]

[tasks.tk]
kind = "exec"
command = ["/bin/true"]
"#,
    )
    .unwrap();
    fs::write(
        ws.join("process.toml"),
        "[build]
command = [\"/bin/true\"]
",
    )
    .unwrap();
    fs::write(ws.join("vcpkg.json"), "{}\n").unwrap();

    let (code, v, _) = run_json(&ws, &["describe", "target:t", "--json"], "");
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["platforms"], serde_json::json!(["linux-x64"]));
    assert_eq!(v["data"]["platformSet"], "linux");
    assert_eq!(
        v["data"]["defaulted"],
        serde_json::json!(["platforms", "platformSet", "env", "exec", "deps"])
    );

    let (code, v, _) = run_json(&ws, &["describe", "target:explicit", "--json"], "");
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["platforms"], serde_json::json!(["linux-x64"]));
    assert_eq!(v["data"]["platformSet"], "linux");
    assert!(v["data"].get("defaulted").is_none(), "{v}");

    let (code, v, _) = run_json(&ws, &["describe", "target:inline", "--json"], "");
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["platforms"], serde_json::json!(["linux-arm64"]));
    assert!(v["data"].get("platformSet").is_none(), "{v}");
    assert_eq!(
        v["data"]["defaulted"],
        serde_json::json!(["env", "exec", "deps"])
    );

    let (code, v, _) = run_json(&ws, &["describe", "task:tk", "--json"], "");
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["platforms"], serde_json::json!(["linux-x64"]));
    assert_eq!(v["data"]["platformSet"], "linux");
    assert_eq!(
        v["data"]["defaulted"],
        serde_json::json!(["platforms", "platformSet", "env", "exec", "deps"])
    );

    let (code, v, _) = run_json(&ws, &["describe", "target:t", "--env", "sys", "--json"], "");
    assert_eq!(code, 0, "{v}");
    assert_eq!(v["data"]["env"], "sys");
    assert!(!v["data"]["defaulted"]
        .as_array()
        .unwrap()
        .iter()
        .any(|field| field == "env"));
    assert!(v["data"]["defaulted"]
        .as_array()
        .unwrap()
        .iter()
        .any(|field| field == "exec"));
}

#[test]
fn doctor_checks_tools_inside_bound_pixi_prefix_not_host_path() {
    let ws = tmp("prefix-tools");
    write_pixi_files(&ws);
    write_base_config(&ws, "");
    let prefix_bin = ws.join(".pixi/envs/default/bin");
    write_executable(
        &prefix_bin.join("cmake-helper"),
        "#!/bin/sh\necho 'cmake version 9.9.9'\n",
    );
    write_executable(
        &prefix_bin.join("cmake"),
        "#!/bin/sh\ncmake-helper \"$@\"\n",
    );
    fake_tool(&prefix_bin.join("x86_64-conda-linux-gnu-cc"), "cc");
    fake_tool(&prefix_bin.join("x86_64-conda-linux-gnu-c++"), "c++");
    let bin = ws.join("bin");
    fake_tool(&bin.join("pixi"), "pixi");
    let path = bin.to_string_lossy().into_owned();
    let hostbin = ws.join("hostbin");
    fake_tool(&hostbin.join("pixi"), "pixi");
    fake_tool(&hostbin.join("cmake"), "cmake");
    fake_tool(&hostbin.join("cc"), "cc");
    fake_tool(&hostbin.join("c++"), "c++");

    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    let c = find_check(&doc, "target:c");
    assert_eq!(c["status"], "ok", "{c}");
    assert!(
        c["detail"].as_str().unwrap_or("").contains("9.9.9"),
        "version probe must use bound env PATH: {c}"
    );
    // Host PATH must not be used even for a process with no required tool.
    assert_eq!(find_check(&doc, "target:t")["status"], "ok");

    // Missing wildcard C++ compiler in the bound prefix warns and names the env.
    fs::remove_file(prefix_bin.join("x86_64-conda-linux-gnu-c++")).unwrap();
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    let c = find_check(&doc, "target:c");
    assert_eq!(c["status"], "warn", "{c}");
    let hint = c["hint"].as_str().unwrap_or("");
    assert!(
        hint.contains("pixi") && (hint.contains("C++") || hint.contains("c++")),
        "hint={hint}"
    );

    // Host PATH tools never substitute while the bound prefix exists.
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &hostbin.to_string_lossy());
    assert_eq!(code, 0, "{doc}");
    assert_eq!(find_check(&doc, "target:c")["status"], "warn");

    // Missing wildcard C compiler warns with the env id and C wording.
    fake_tool(&prefix_bin.join("x86_64-conda-linux-gnu-c++"), "c++");
    fs::remove_file(prefix_bin.join("x86_64-conda-linux-gnu-cc")).unwrap();
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    let c = find_check(&doc, "target:c");
    assert_eq!(c["status"], "warn", "{c}");
    let hint = c["hint"].as_str().unwrap_or("");
    assert!(
        hint.contains("pixi") && hint.contains("C compiler"),
        "hint={hint}"
    );

    // Missing prefix hints to materialize the selected env.
    fs::remove_dir_all(ws.join(".pixi")).unwrap();
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &hostbin.to_string_lossy());
    assert_eq!(code, 0, "{doc}");
    let c = find_check(&doc, "target:c");
    assert_eq!(c["status"], "warn", "{c}");
    let hint = c["hint"].as_str().unwrap_or("").to_lowercase();
    assert!(
        hint.contains("pixi") && (hint.contains("materializ") || hint.contains("prefix")),
        "hint={hint}"
    );
}

#[test]
fn doctor_finds_in_prefix_activation_path_tools_with_clean_probe_env() {
    let ws = tmp("activation-path-tools");
    write_pixi_files(&ws);
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82doc-activation"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "pixi"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[exec.host]
provider = "host"

[targets.dotnet]
adapter = "dotnet"
manifest = "TutorialApp.csproj"
"#,
    )
    .unwrap();
    fs::write(ws.join("TutorialApp.csproj"), "<Project />\n").unwrap();
    let bin = ws.join("bin");
    write_executable(
        &bin.join("pixi"),
        r#"#!/bin/sh
if [ "$1" = "install" ]; then
  /bin/mkdir -p .pixi/envs/default/bin .pixi/envs/default/lib/dotnet
  /bin/cp env-tools/dotnet .pixi/envs/default/lib/dotnet/dotnet
  /bin/chmod +x .pixi/envs/default/lib/dotnet/dotnet
  exit 0
fi
if [ "$1" = "shell-hook" ]; then
  printf '{"environment_variables":{"PATH":"%s/.pixi/envs/default/lib/dotnet:%s/.pixi/envs/default/bin"},"activation_scripts":[]}
' "$PWD" "$PWD"
  exit 0
fi
exit 0
"#,
    );
    write_executable(
        &ws.join("env-tools/dotnet"),
        "#!/bin/sh\nif [ -n \"$DOTNET_ROOT\" ]; then echo host-leak; exit 1; fi\necho 'dotnet version 9.9.9'\n",
    );
    let path = bin.to_string_lossy().into_owned();
    let (code, installed, out) =
        run_json(&ws, &["--env", "pixi", "env", "install", "--json"], &path);
    assert_eq!(
        code,
        0,
        "installed={installed}\nstderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .env("DOTNET_ROOT", "/host/dotnet")
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let target = find_check(&doc, "target:dotnet");
    assert_eq!(target["status"], "ok", "{target}");
    assert!(
        target["detail"].as_str().unwrap_or("").contains("9.9.9"),
        "{target}"
    );
}

#[test]
fn doctor_reports_conda_metadata_and_bound_prefix_tools() {
    let ws = tmp("conda-tools");
    write_pixi_files(&ws);
    write_base_config(
        &ws,
        "\n[env.conda]\nprovider = \"conda\"\nmanifest = \"environment.yml\"\nlockfile = \"conda.lock\"\nenvironment = \"default\"\n\n[targets.cc]\nadapter = \"cmake\"\nmanifest = \"CMakePresets.json\"\npreset = \"release\"\nenv = \"conda\"\n",
    );
    fs::write(
        ws.join("environment.yml"),
        "name: doc\ndependencies:\n  - cmake\n",
    )
    .unwrap();
    fs::write(ws.join("conda.lock"), "version: 1\nmetadata: {}\n").unwrap();
    let conda_bin = ws.join(".polyorch/envs/conda/default/bin");
    fake_tool(&conda_bin.join("cmake"), "cmake");
    fake_tool(&conda_bin.join("cc"), "cc");
    fake_tool(&conda_bin.join("c++"), "c++");
    let bin = ws.join("bin");
    fake_tool(&bin.join("pixi"), "pixi");
    fake_tool(&bin.join("conda"), "conda");
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &bin.to_string_lossy());
    assert_eq!(code, 0, "{doc}");
    let conda = find_check(&doc, "env:conda");
    assert_eq!(conda["provider"], "conda");
    assert_eq!(conda["manifest"], "environment.yml");
    assert_eq!(conda["lockfile"], "conda.lock");
    assert_eq!(conda["environment"], "default");
    assert_eq!(conda["prefix"], ".polyorch/envs/conda/default");
    assert_eq!(conda["active"], true);
    let cc = find_check(&doc, "target:cc");
    assert_eq!(cc["status"], "ok", "{cc}");
}

#[test]
fn doctor_reports_bundled_pixi_sibling_executable() {
    let ws = tmp("bundled-pixi");
    write_pixi_files(&ws);
    write_base_config(&ws, "");
    let exe_dir = tmp("bundled-bin");
    let copied = exe_dir.join("polyorch");
    fs::copy(binary(), &copied).unwrap();
    let mut perms = fs::metadata(&copied).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&copied, perms).unwrap();
    fake_tool(&exe_dir.join("pixi"), "pixi");
    let empty = ws.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let out = Command::new(&copied)
        .current_dir(&ws)
        .env("PATH", &empty)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let pixi = find_check(&doc, "pixi");
    assert_eq!(pixi["status"], "ok", "{pixi}");
    assert_eq!(
        pixi["detail"],
        serde_json::json!(format!("bundled {}", "0.87.0"))
    );
    assert_eq!(find_check(&doc, "env:pixi")["status"], "ok");
}

#[test]
fn doctor_system_env_searches_host_path() {
    let ws = tmp("system-tools");
    fs::write(ws.join("CMakePresets.json"), "[workspace]\n").unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "d82sysdoc"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "host"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.host]
provider = "system"

[exec.host]
provider = "host"

[targets.c]
adapter = "cmake"
manifest = "CMakePresets.json"
preset = "release"
"#,
    )
    .unwrap();
    let hostbin = ws.join("hostbin");
    fake_tool(&hostbin.join("cmake"), "cmake");
    fake_tool(&hostbin.join("cc"), "cc");
    fake_tool(&hostbin.join("c++"), "c++");
    let path = hostbin.to_string_lossy().into_owned();
    let (code, doc, _) = run_json(&ws, &["doctor", "--json"], &path);
    assert_eq!(code, 0, "{doc}");
    let c = find_check(&doc, "target:c");
    assert_eq!(c["status"], "ok", "{c}");
    assert_eq!(find_check(&doc, "env:host")["active"], true);
}

#[test]
fn doctor_no_subprocess_probes_in_tui_mode() {
    let ws = tmp("tui-probes");
    write_pixi_files(&ws);
    fs::write(
        ws.join("environment.yml"),
        "name: doc\ndependencies:\n  - python\n",
    )
    .unwrap();
    fs::write(ws.join("conda.lock"), "version: 1\nmetadata: {}\n").unwrap();
    write_base_config(
        &ws,
        "\n[env.conda]\nprovider = \"conda\"\nmanifest = \"environment.yml\"\nlockfile = \"conda.lock\"\nenvironment = \"default\"\n",
    );
    let bin = ws.join("bin");
    let marker = ws.join("spawn.marker");
    for name in ["pixi", "conda"] {
        write_executable(
            &bin.join(name),
            &format!("#!/bin/sh\ntouch '{}'\nexit 0\n", marker.display()),
        );
    }
    let prefix_bin = ws.join(".pixi/envs/default/bin");
    for name in ["cmake", "cc", "c++"] {
        write_executable(
            &prefix_bin.join(name),
            &format!("#!/bin/sh\ntouch '{}'\nexit 0\n", marker.display()),
        );
    }
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let mut child = Command::new(binary())
        .current_dir(&ws)
        .env("PATH", &path)
        .env_remove("CI")
        .env("TERM", "xterm")
        .args(["tui", "--plain"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"doctor\nquit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("doctor checks="), "{text}");
    assert!(
        !marker.exists(),
        "TUI doctor must not spawn pixi/conda version or shell-hook probes"
    );
    assert!(!ws.join("polyorch.lock").exists());
    assert!(!ws.join(".polyorch").exists());
}

#[test]
fn describe_target_reports_supported_verbs() {
    let ws = tmp("describe-verbs");
    write_pixi_files(&ws);
    write_base_config(&ws, "");
    let (code, described, _) = run_json(&ws, &["describe", "target:t", "--json"], "");
    assert_eq!(code, 0, "{described}");
    assert_eq!(described["data"]["adapter"], "process");
    assert_eq!(described["data"]["verbs"], serde_json::json!(["build"]));

    fs::write(
        ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n[test]\ncommand = [\"/bin/true\"]\n[clean]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    let (code, described, _) = run_json(&ws, &["describe", "target:t", "--json"], "");
    assert_eq!(code, 0, "{described}");
    assert_eq!(
        described["data"]["verbs"],
        serde_json::json!(["build", "test", "clean"])
    );

    let (code, described, _) = run_json(&ws, &["describe", "target:c", "--json"], "");
    assert_eq!(code, 0, "{described}");
    assert_eq!(
        described["data"]["verbs"],
        serde_json::json!([
            "configure",
            "build",
            "test",
            "pack",
            "clean",
            "run",
            "install"
        ])
    );
}

#[test]
fn doctor_reports_deps_toolchain_tool_source_and_hints() {
    let ws = tmp("deps-toolchain");
    write_pixi_files(&ws);
    fs::write(ws.join("vcpkg.json"), "{}\n").unwrap();
    fs::write(ws.join("conanfile.py"), "from conan import ConanFile\n").unwrap();
    fs::write(ws.join("conan.lock"), "{\"version\": 1}\n").unwrap();
    fs::write(
        ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        r#"[workspace]
name = "deps-doc"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "sys"
exec = "host"

[env.sys]
provider = "system"

[env.pixi]
provider = "pixi"
manifest = "pixi.toml"
lockfile = "pixi.lock"
environment = "default"

[deps.sysv]
provider = "vcpkg"
manifest = "vcpkg.json"
tool = "system"

[deps.managedv]
provider = "vcpkg"
manifest = "vcpkg.json"
tool = "managed"
tool_version = "2026-11-30"

[deps.pixiv]
provider = "vcpkg"
manifest = "vcpkg.json"
toolchain = "pixi"

[deps.missingc]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
toolchain = "pixi"

[deps.conanc]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
tool = "system"
conan_home = "conan/home"

[deps.conanenv]
provider = "conan"
manifest = "conanfile.py"
lockfile = "conan.lock"
toolchain = "sys"

[exec.host]
provider = "host"

[targets.t]
adapter = "process"
manifest = "process.toml"
env = "sys"
deps = "pixiv"
"#,
    )
    .unwrap();
    let bin = ws.join("bin");
    fake_tool(&bin.join("vcpkg"), "vcpkg");
    fake_tool(&bin.join("conan"), "conan");
    fs::write(bin.join(".vcpkg-root"), b"").unwrap();
    let env_bin = ws.join(".pixi/envs/default/bin");
    fake_tool(&env_bin.join("vcpkg"), "vcpkg");
    let cache = ws.join("empty-cache");
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let cache_str = cache.to_string_lossy().into_owned();
    let (code, doc, _) = run_json_env(
        &ws,
        &["doctor", "--json"],
        &path,
        &[("POLYORCH_CACHE_DIR", cache_str.as_str())],
    );
    assert_eq!(code, 0, "{doc}");
    assert!(!cache.exists(), "doctor must not create the tool cache");
    let envelope = ws.join("doctor-envelope.json");
    fs::write(&envelope, serde_json::to_vec(&doc).unwrap()).unwrap();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let validated = Command::new("python3")
        .current_dir(&repo)
        .args([
            "-c",
            "import importlib.util,json,sys; s=importlib.util.spec_from_file_location('v','scripts/ci/validate-schemas.py'); m=importlib.util.module_from_spec(s); s.loader.exec_module(m); schema=json.load(open('schemas/query.schema.json')); doc=json.load(open(sys.argv[1])); errs=m.validate(doc,schema); print(errs); sys.exit(1 if errs else 0)",
            envelope.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        validated.status.success(),
        "doctor envelope violates query schema: {}",
        String::from_utf8_lossy(&validated.stdout)
    );

    let sysv = find_check(&doc, "deps:sysv");
    assert_eq!(sysv["toolchain"], "-");
    assert_eq!(sysv["toolchainProvider"], "host");
    assert_eq!(sysv["toolSource"], "system");
    assert_eq!(
        sysv["toolPath"],
        bin.join("vcpkg").to_string_lossy().as_ref()
    );
    assert_eq!(sysv["vcpkgRoot"], bin.to_string_lossy().as_ref());
    assert_eq!(sysv["toolVersion"], "vcpkg version 9.9.9");
    assert_eq!(sysv["status"], "ok", "{sysv}");

    let managed = find_check(&doc, "deps:managedv");
    assert_eq!(managed["toolSource"], "managed");
    assert_eq!(managed["toolVersion"], "2026-11-30");
    assert_eq!(managed["tool"], "-");
    assert_eq!(managed["vcpkgRoot"], "-");
    assert_eq!(managed["status"], "warn");
    assert!(managed["hint"]
        .as_str()
        .unwrap()
        .contains("polyorch tool install vcpkg@2026-11-30"));

    let pixiv = find_check(&doc, "deps:pixiv");
    assert_eq!(pixiv["toolchain"], "pixi");
    assert_eq!(pixiv["toolchainProvider"], "pixi");
    assert_eq!(pixiv["toolSource"], "toolchain");
    assert_eq!(
        pixiv["toolPath"],
        env_bin.join("vcpkg").to_string_lossy().as_ref()
    );
    assert_eq!(pixiv["vcpkgRoot"], "-");
    assert_eq!(pixiv["status"], "warn");
    assert!(pixiv["hint"].as_str().unwrap().contains("VCPKG_ROOT"));

    let missingc = find_check(&doc, "deps:missingc");
    assert_eq!(missingc["toolchain"], "pixi");
    assert_eq!(missingc["toolSource"], "toolchain");
    assert_eq!(missingc["tool"], "-");
    assert_eq!(missingc["status"], "warn");
    assert!(missingc["hint"]
        .as_str()
        .unwrap()
        .contains("add `conan` to toolchain env binding `pixi`"));

    let conanc = find_check(&doc, "deps:conanc");
    assert_eq!(conanc["toolSource"], "system");
    assert_eq!(
        conanc["conanHome"],
        ws.join("conan/home/system").to_string_lossy().as_ref()
    );
    assert_eq!(conanc["tool"], "conan version 9.9.9");
    assert_eq!(conanc["status"], "ok", "{conanc}");

    let env_pixi = find_check(&doc, "env:pixi");
    let used_by = env_pixi["usedByDeps"].as_array().unwrap();
    assert!(used_by.iter().any(|item| item == "pixiv"), "{env_pixi}");
    assert!(used_by.iter().any(|item| item == "missingc"), "{env_pixi}");

    // A target env mismatch is surfaced as a warning hint, not a rewrite.
    let (code, override_doc, _) = run_json_env(
        &ws,
        &["doctor", "--toolchain", "sys", "--json"],
        &path,
        &[("POLYORCH_CACHE_DIR", cache_str.as_str())],
    );
    assert_eq!(code, 0, "{override_doc}");
    let overridden = find_check(&override_doc, "deps:pixiv");
    assert_eq!(overridden["toolchain"], "sys");
    assert_eq!(overridden["toolchainProvider"], "system");
    assert_eq!(overridden["toolSource"], "toolchain");
    assert_eq!(overridden["toolchainOverride"], true);
    assert!(
        !overridden["hint"]
            .as_str()
            .unwrap_or("")
            .contains("toolchain differs from target env"),
        "matching target env should not warn: {overridden}"
    );
    let (code, same_doc, _) = run_json_env(
        &ws,
        &["doctor", "--toolchain", "pixi", "--json"],
        &path,
        &[("POLYORCH_CACHE_DIR", cache_str.as_str())],
    );
    assert_eq!(code, 0, "{same_doc}");
    assert_eq!(
        find_check(&same_doc, "deps:pixiv")["toolchainOverride"],
        false
    );
    let (code, mismatch_doc, _) = run_json_env(
        &ws,
        &["doctor", "--json"],
        &path,
        &[("POLYORCH_CACHE_DIR", cache_str.as_str())],
    );
    assert_eq!(code, 0, "{mismatch_doc}");
    let mismatched = find_check(&mismatch_doc, "deps:pixiv");
    assert!(
        mismatched["hint"]
            .as_str()
            .unwrap_or("")
            .contains("toolchain differs from target env"),
        "{mismatched}"
    );

    // A symlinked workspace Conan home is reported as invalid without following it.
    fs::create_dir_all(ws.join(".polyorch/conan-home/conanenv")).unwrap();
    std::os::unix::fs::symlink(
        ws.join("ambient-conan"),
        ws.join(".polyorch/conan-home/conanenv/sys"),
    )
    .unwrap();
    let (code, env_doc, _) = run_json_env(
        &ws,
        &["doctor", "--json"],
        &path,
        &[("POLYORCH_CACHE_DIR", cache_str.as_str())],
    );
    assert_eq!(code, 0, "{env_doc}");
    let conanenv = find_check(&env_doc, "deps:conanenv");
    assert_eq!(conanenv["conanHome"], "-");
    assert_eq!(conanenv["status"], "warn");
    assert!(conanenv["hint"]
        .as_str()
        .unwrap()
        .contains("must not be a symlink"));
    let _ = fs::remove_dir_all(&ws);
}

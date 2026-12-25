//! T1B-4 onboarding/query contract tests: init template, doctor checks, dependents golden.
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_polyorch")
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "polyorch-t1b4-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&d).unwrap();
    d
}

fn write_ws(dir: &Path, body: &str) {
    fs::write(
        dir.join("polyorch.toml"),
        format!(
            "[workspace]\nname = \"app\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n[defaults]\nenv = \"dev\"\nexec = \"host\"\n[env.dev]\nprovider = \"system\"\n[exec.host]\nprovider = \"host\"\n{body}"
        ),
    )
    .unwrap();
}

fn run_json(dir: &Path, args: &[&str]) -> (i32, Value) {
    let out = Command::new(binary())
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "bad json {e}: {} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code().unwrap_or(-1), v)
}

#[test]
fn init_template_is_valid_and_starts_cleanly() {
    let d = tmp("init");
    let out = Command::new(binary())
        .current_dir(&d)
        .args(["init", "app"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let manifest = d.join("app/polyorch.toml");
    assert!(manifest.is_file());
    let (c, v) = run_json(
        &d,
        &["doctor", "--manifest", manifest.to_str().unwrap(), "--json"],
    );
    assert_eq!(c, 0, "{v}");
    assert_eq!(v["command"], "doctor");
    assert!(v["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["name"] == "config" && x["status"] == "ok"));
    let (c, v) = run_json(
        &d,
        &["list", "--manifest", manifest.to_str().unwrap(), "--json"],
    );
    assert_eq!(c, 0, "{v}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn doctor_reports_positive_and_negative_checks_with_hints() {
    let good = tmp("doctor-good");
    write_ws(
        &good,
        "\n[targets.t]\nadapter = \"process\"\nmanifest = \"process.toml\"\n",
    );
    fs::write(good.join("process.toml"), "[build]\ncommand = [\"true\"]\n").unwrap();
    let (c, v) = run_json(&good, &["doctor", "--json"]);
    assert_eq!(c, 0, "{v}");
    let checks = v["data"]["checks"].as_array().unwrap();
    assert!(checks
        .iter()
        .any(|x| x["name"] == "polyorch-version" && x["status"] == "ok"));
    assert!(checks
        .iter()
        .any(|x| x["name"] == "target:t" && x["status"] == "ok"));
    assert!(checks.iter().any(|x| x["name"] == "lock"
        && x["status"] == "warn"
        && x["hint"].as_str().unwrap().contains("build")));
    let _ = fs::remove_dir_all(&good);

    let bad = tmp("doctor-bad");
    write_ws(
        &bad,
        "\n[targets.t]\nadapter = \"process\"\nmanifest = \"missing.toml\"\n",
    );
    let (c, v) = run_json(&bad, &["doctor", "--json"]);
    assert_eq!(c, 0, "{v}");
    let checks = v["data"]["checks"].as_array().unwrap();
    let t = checks.iter().find(|x| x["name"] == "target:t").unwrap();
    assert_eq!(t["status"], "error");
    assert!(t["hint"].as_str().unwrap().contains("missing.toml"));
    let _ = fs::remove_dir_all(&bad);

    let pixi = tmp("doctor-pixi");
    write_ws(
        &pixi,
        "\n[env.pixi]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\n",
    );
    let (c, v) = run_json(&pixi, &["doctor", "--json"]);
    assert_eq!(c, 0, "{v}");
    let checks = v["data"]["checks"].as_array().unwrap();
    let e = checks.iter().find(|x| x["name"] == "env:pixi").unwrap();
    assert_eq!(e["status"], "error");
    assert!(e["hint"].as_str().unwrap().contains("pixi.toml"));
    fs::write(pixi.join("pixi.toml"), "").unwrap();
    fs::write(pixi.join("pixi.lock"), "").unwrap();
    let _ = fs::remove_dir_all(&pixi);
}

#[test]
fn dependents_query_golden_transitive_order() {
    let d = tmp("dependents");
    write_ws(
        &d,
        "\n[targets.a]\nadapter = \"process\"\nmanifest = \"p.toml\"\n\
         \n[targets.b]\nadapter = \"process\"\nmanifest = \"p.toml\"\nneeds = [\"target:a\"]\n\
         \n[targets.c]\nadapter = \"process\"\nmanifest = \"p.toml\"\nneeds = [\"target:b\"]\n\
         \n[tasks.ga]\nkind = \"group\"\nneeds = [\"target:a\"]\n",
    );
    fs::write(d.join("p.toml"), "[build]\ncommand = [\"true\"]\n").unwrap();
    let (c, v) = run_json(&d, &["dependents", "target:a", "--json"]);
    assert_eq!(c, 0, "{v}");
    assert_eq!(
        v["data"]["dependents"],
        serde_json::json!(["target:b#build", "target:c#build", "task:ga"])
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn doctor_finds_fake_pixi_on_path() {
    let d = tmp("doctor-pixi-ok");
    write_ws(
        &d,
        "\n[env.pixi]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\n",
    );
    fs::write(d.join("pixi.toml"), "").unwrap();
    fs::write(d.join("pixi.lock"), "").unwrap();
    let bin = d.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let p = bin.join("pixi");
    fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(binary())
        .current_dir(&d)
        .env("PATH", bin.display().to_string())
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let checks = v["data"]["checks"].as_array().unwrap();
    let e = checks.iter().find(|x| x["name"] == "env:pixi").unwrap();
    assert_eq!(e["status"], "ok", "{v}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn doctor_checks_plugins_permissions_and_platform() {
    let d = tmp("doctor-catalog");
    write_ws(
        &d,
        "\n[plugins.bad]\nkind = \"adapter\"\ncommand = [\"missing-plugin\"]\n",
    );
    fs::create_dir_all(d.join(".polyorch")).unwrap();
    fs::set_permissions(d.join(".polyorch"), fs::Permissions::from_mode(0o755)).unwrap();
    let (c, v) = run_json(&d, &["doctor", "--json"]);
    assert_eq!(c, 0, "{v}");
    let checks = v["data"]["checks"].as_array().unwrap();
    let plugin = checks.iter().find(|x| x["name"] == "plugin:bad").unwrap();
    assert_eq!(plugin["status"], "error");
    assert!(plugin["hint"].as_str().unwrap().contains("PATH"));
    let state = checks.iter().find(|x| x["name"] == "state-dir").unwrap();
    assert_eq!(state["status"], "error");
    assert!(state["hint"].as_str().unwrap().contains("chmod 700"));
    assert!(checks
        .iter()
        .any(|x| x["name"] == "platform" && x["status"] == "ok"));
    // non-executable pixi binary must not be reported ok
    fs::write(d.join("pixi.toml"), "").unwrap();
    fs::write(d.join("pixi.lock"), "").unwrap();
    fs::write(
        d.join("polyorch.toml"),
        "[workspace]\nname = \"app\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n[defaults]\nenv = \"dev\"\nexec = \"host\"\n[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\n[exec.host]\nprovider = \"host\"\n",
    )
    .unwrap();
    let bin = d.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("pixi"), "not executable").unwrap();
    fs::set_permissions(bin.join("pixi"), fs::Permissions::from_mode(0o644)).unwrap();
    let out = Command::new(binary())
        .current_dir(&d)
        .env("PATH", bin.display().to_string())
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let checks = v["data"]["checks"].as_array().unwrap();
    let e = checks.iter().find(|x| x["name"] == "env:dev").unwrap();
    assert_ne!(e["status"], "ok", "{v}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn bundled_pixi_sibling_wins_over_host_path_and_falls_back() {
    let ws = tmp("sibling-pixi");
    fs::write(
        ws.join("pixi.toml"),
        "[workspace]\nname = \"x\"\nchannels = [\"conda-forge\"]\nplatforms = [\"linux-64\"]\n",
    )
    .unwrap();
    fs::write(
        ws.join("pixi.lock"),
        "version: 6\nenvironments:\n  default:\n    packages: {}\npackages: []\n",
    )
    .unwrap();
    fs::write(
        ws.join("polyorch.toml"),
        "[workspace]\nname = \"app\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n[defaults]\nenv = \"dev\"\nexec = \"host\"\n[platform_sets.linux]\nplatforms = [\"linux-x64\"]\n[env.dev]\nprovider = \"pixi\"\nmanifest = \"pixi.toml\"\nlockfile = \"pixi.lock\"\nenvironment = \"default\"\n[exec.host]\nprovider = \"host\"\n[targets.t]\nadapter = \"process\"\nmanifest = \"process.toml\"\n",
    )
    .unwrap();
    fs::write(
        ws.join("process.toml"),
        "[build]\ncommand = [\"/bin/true\"]\n",
    )
    .unwrap();
    let exe_dir = tmp("sibling-pixi-bin");
    let copied = exe_dir.join("polyorch");
    fs::copy(binary(), &copied).unwrap();
    fs::set_permissions(&copied, fs::Permissions::from_mode(0o755)).unwrap();
    let sibling_log = exe_dir.join("sibling.log");
    let host_log = exe_dir.join("host.log");
    let script = |log: &Path| {
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nif [ \"$1\" = \"install\" ]; then /bin/mkdir -p .pixi/envs/default/bin; fi\nif [ \"$1\" = \"shell-hook\" ]; then printf '{{\"environment_variables\":{{}},\"activation_scripts\":[]}}\\n'; fi\nexit 0\n",
            log.display()
        )
    };
    fs::write(exe_dir.join("pixi"), script(&sibling_log)).unwrap();
    fs::set_permissions(exe_dir.join("pixi"), fs::Permissions::from_mode(0o755)).unwrap();
    let hostbin = tmp("sibling-pixi-hostbin");
    fs::write(hostbin.join("pixi"), script(&host_log)).unwrap();
    fs::set_permissions(hostbin.join("pixi"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", hostbin.display());
    // Sibling wins for provider materialization and doctor bundled check.
    let out = Command::new(&copied)
        .current_dir(&ws)
        .env("PATH", &path)
        .args(["build", "target:t", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(sibling_log.is_file(), "sibling pixi must be invoked");
    assert!(!host_log.exists(), "host pixi must not be invoked");
    let out = Command::new(&copied)
        .current_dir(&ws)
        .env("PATH", &path)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let pixi = doc["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "pixi")
        .unwrap();
    assert_eq!(pixi["status"], "ok", "{pixi}");
    assert_eq!(pixi["detail"], "bundled 0.87.0");

    // Without the sibling, resolution falls back to host PATH for dev trees.
    fs::remove_file(exe_dir.join("pixi")).unwrap();
    let _ = fs::remove_dir_all(ws.join(".polyorch"));
    let _ = fs::remove_dir_all(ws.join(".pixi"));
    let out = Command::new(&copied)
        .current_dir(&ws)
        .env("PATH", &path)
        .args(["build", "target:t", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(host_log.is_file(), "host pixi fallback must be invoked");
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&exe_dir);
}

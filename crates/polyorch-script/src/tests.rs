use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempWs {
    path: PathBuf,
}

impl TempWs {
    fn new(name: &str) -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("polyorch-script-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp workspace");
        Self { path }
    }

    fn write(&self, rel: &str, content: &str) {
        let p = self.path.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(p, content).expect("write fixture");
    }

    fn spec(&self, script_path: &str, source: Option<&str>) -> ScriptTaskSpec {
        ScriptTaskSpec {
            id: "task-1".to_string(),
            kind: "exec".to_string(),
            cwd: ".".to_string(),
            workspace_root: self.path.clone(),
            script_path: script_path.to_string(),
            source: source.map(|s| s.to_string()),
            ..Default::default()
        }
    }
}

impl Drop for TempWs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn engine_reports_pinned_snapshot() {
    assert_eq!(engine_version(), env!("POLYORCH_QUICKJS_VERSION"));
}

#[test]
fn engine_evaluates_basic_js() {
    let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
    assert_eq!(e.eval("1+2", "smoke.js").unwrap(), "3");
    assert_eq!(e.eval("'a' + 'b'", "smoke.js").unwrap(), "ab");
    let err = e.eval("throw new Error('boom')", "smoke.js").unwrap_err();
    assert!(err.contains("boom"), "unexpected error: {err}");
}

#[test]
fn engine_has_no_std_or_os_modules() {
    let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
    assert!(e.eval("typeof std", "smoke.js").unwrap() == "undefined");
    assert!(e.eval("typeof os", "smoke.js").unwrap() == "undefined");
}

#[test]
fn engine_host_bridge_stub_is_present() {
    let mut e = Engine::new(256 * 1024, 256 * 1024).expect("runtime");
    assert_eq!(
        e.eval_bridge("polyorch.task.id", "bridge.js").unwrap(),
        "fuzz"
    );
    assert_eq!(
        e.eval_bridge("polyorch.log('x'), 'ok'", "bridge.js")
            .unwrap(),
        "ok"
    );
}

#[test]
fn module_relative_import_success() {
    let ws = TempWs::new("import-ok");
    ws.write(
        "lib/util.mjs",
        "import { base } from './base.mjs';\nexport const value = base + 1;\n",
    );
    ws.write("lib/base.mjs", "export const base = 41;\n");
    let mut spec = ws.spec(
        "main.mjs",
        Some("import { value } from './lib/util.mjs';\npolyorch.log('value=' + value);\n"),
    );
    spec.args = vec!["--flag".to_string()];
    let res = run_script(&spec).expect("module import should succeed");
    assert_eq!(res.exit_code, 0);
    assert_eq!(res.logs, vec!["value=42".to_string()]);
    assert_eq!(res.metadata.seed, 0);
}

#[test]
fn module_import_rejections() {
    let ws = TempWs::new("import-reject");
    ws.write("dep.mjs", "export const v = 1;\n");
    let outside = TempWs::new("outside");
    outside.write("secret.mjs", "export const v = 2;\n");
    let outside_path = outside.path.join("secret.mjs");
    symlink(&outside_path, ws.path.join("escape.mjs")).expect("symlink");
    ws.write("node_modules/pkg.mjs", "export const v = 3;\n");

    let cases = [
        "import { v } from 'dep.mjs'; polyorch.log(v);\n",
        "import { v } from '/etc/hosts'; polyorch.log(v);\n",
        "import { v } from '../outside.mjs'; polyorch.log(v);\n",
        "import { v } from './node_modules/pkg.mjs'; polyorch.log(v);\n",
        "import { v } from './escape.mjs'; polyorch.log(v);\n",
        "await import('./dep.mjs');\n",
        "import('./dep.mjs');\n",
        "import { v } from 'std'; polyorch.log(v);\n",
    ];
    for (idx, src) in cases.iter().enumerate() {
        let spec = ws.spec("main.mjs", Some(src));
        let err = run_script(&spec).expect_err(&format!("case {idx} should fail"));
        assert_eq!(
            err.code, CODE_SCRIPT_MODULE_FORBIDDEN,
            "case {idx} code: {} msg: {}",
            err.code, err.message
        );
        assert_eq!(err.exit_code, 1);
    }
}

#[test]
fn std_os_and_host_exec_are_unavailable() {
    let ws = TempWs::new("unavailable");
    let src = r#"
const names = [
  typeof std, typeof os, typeof require, typeof process, typeof fetch,
  typeof polyorch.exec, typeof polyorch.shell, typeof polyorch.loadBytecode
];
if (!names.every((t) => t === 'undefined')) throw new Error('unexpected host binding: ' + names.join(','));
if (typeof module !== 'undefined') throw new Error('commonjs unavailable expected');
polyorch.log('clean');
"#;
    let res = run_script(ws.spec("main.mjs", Some(src))).expect("clean script");
    assert_eq!(res.logs, vec!["clean".to_string()]);
}

#[test]
fn workspace_read_and_writes_confined_to_declared_outputs() {
    let ws = TempWs::new("fs-ok");
    ws.write("input.txt", "hello");
    let src = r#"
const inText = polyorch.fs.readFile('input.txt');
polyorch.fs.mkdir('out/nested');
polyorch.fs.writeFile('out/nested/result.txt', inText + ' world');
polyorch.fs.writeFile('out/bin.dat', new Uint8Array([0, 1, 2, 255]));
const back = polyorch.fs.readFile('out/bin.dat', { binary: true });
if (!(back instanceof Uint8Array) || back.length !== 4 || back[3] !== 255) throw new Error('binary mismatch');
polyorch.fs.copy('input.txt', 'out/copy.txt');
polyorch.fs.rename('out/copy.txt', 'out/moved.txt');
polyorch.fs.link('out/moved.txt', 'out/hard.txt');
polyorch.fs.link('input.txt', 'out/sym.txt', { mode: 'symlink' });
const stats = polyorch.fs.stat('out/nested/result.txt');
if (!stats.isFile || stats.size !== 11) throw new Error('stat mismatch ' + JSON.stringify(stats));
const names = polyorch.fs.readDir('out');
if (names.indexOf('nested') < 0 || names.indexOf('moved.txt') < 0) throw new Error('readDir mismatch ' + JSON.stringify(names));
polyorch.fs.remove('out/hard.txt');
if (polyorch.fs.readFile('out/sym.txt') !== 'hello') throw new Error('symlink read mismatch');
polyorch.log(polyorch.fs.readFile('out/nested/result.txt'));
"#;
    let mut spec = ws.spec("main.mjs", Some(src));
    spec.declared_outputs = vec!["out".to_string()];
    let res = run_script(&spec).expect("fs operations should succeed");
    assert_eq!(res.logs, vec!["hello world".to_string()]);
    assert_eq!(
        fs::read_to_string(ws.path.join("out/nested/result.txt")).unwrap(),
        "hello world"
    );
    assert!(!ws.path.join("out/hard.txt").exists());

    // Writing outside declared outputs fails with a stable code and no file.
    let mut bad = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('other.txt', 'no');\n"),
    );
    bad.declared_outputs = vec!["out".to_string()];
    let err = run_script(&bad).expect_err("undeclared write should fail");
    assert_eq!(err.code, CODE_SCRIPT_WRITE_FORBIDDEN);
    assert!(!ws.path.join("other.txt").exists());

    // Workspace escape through a symlink fails.
    let outside = TempWs::new("fs-outside");
    outside.write("secret.txt", "top secret");
    symlink(outside.path.join("secret.txt"), ws.path.join("escape.txt")).expect("symlink");
    let mut escape = ws.spec("main.mjs", Some("polyorch.fs.readFile('escape.txt');\n"));
    escape.declared_outputs = vec!["out".to_string()];
    let err = run_script(&escape).expect_err("escape read should fail");
    assert_eq!(err.code, CODE_FS_ESCAPE);

    // Path traversal is rejected lexically as well.
    let traversal = ws.spec(
        "main.mjs",
        Some("polyorch.fs.readFile('../outside.txt');\n"),
    );
    let err = run_script(&traversal).expect_err("traversal should fail");
    assert_eq!(err.code, CODE_FS_ESCAPE);
}

#[test]
fn resource_limits_are_enforced() {
    let ws = TempWs::new("limits");

    let mut time_spec = ws.spec("main.mjs", Some("while (true) {}\n"));
    time_spec.limits.time_ms = 50;
    let err = run_script(&time_spec).expect_err("time limit");
    assert_eq!(err.code, CODE_SCRIPT_LIMIT_EXCEEDED);

    let mut tick_spec = ws.spec(
        "main.mjs",
        Some("let x = 0; for (let i = 0; i < 10000000; i++) x += i; polyorch.log(x);\n"),
    );
    tick_spec.limits.time_ms = 10_000;
    tick_spec.limits.interrupt_ticks = 1;
    let err = run_script(&tick_spec).expect_err("tick limit");
    assert_eq!(err.code, CODE_SCRIPT_LIMIT_EXCEEDED);

    let mut stack_spec = ws.spec("main.mjs", Some("function f() { return f() + 1; } f();\n"));
    stack_spec.limits.stack_size = 128 * 1024;
    let err = run_script(&stack_spec).expect_err("stack limit");
    assert_eq!(err.code, CODE_SCRIPT_LIMIT_EXCEEDED);

    let mut mem_spec = ws.spec(
        "main.mjs",
        Some("const a = []; while (true) { a.push(new Array(10000).fill(1)); }\n"),
    );
    mem_spec.limits.memory_limit = 2 * 1024 * 1024;
    let err = run_script(&mem_spec).expect_err("memory limit");
    assert_eq!(err.code, CODE_SCRIPT_LIMIT_EXCEEDED);

    let mut log_spec = ws.spec(
        "main.mjs",
        Some("for (let i = 0; i < 10000; i++) polyorch.log('line-' + i);\n"),
    );
    log_spec.limits.log_buffer_bytes = 128;
    let err = run_script(&log_spec).expect_err("log buffer limit");
    assert_eq!(err.code, CODE_LOG_LIMIT_EXCEEDED);
    let joined = err.logs.join("\n");
    assert!(
        joined.len() <= 128,
        "log output exceeded bound: {}",
        joined.len()
    );
}

#[test]
fn limits_defaults_and_overrides() {
    let d = EngineOptions::default();
    assert_eq!(d.memory_limit, 256 * 1024 * 1024);
    assert_eq!(d.stack_size, 1024 * 1024);
    assert_eq!(d.time_ms, 60_000);
    assert_eq!(d.interrupt_ticks, 10_000_000);
    assert_eq!(d.log_buffer_bytes, 16 * 1024 * 1024);
}

#[test]
fn deterministic_seed_and_clock() {
    let ws = TempWs::new("determinism");
    let src = r#"
const seq = [];
for (let i = 0; i < 4; i++) seq.push(polyorch.random());
polyorch.log(seq.map((x) => x.toFixed(12)).join(','));
polyorch.log('clock=' + polyorch.clockNow());
polyorch.log('date=' + Date.now());
polyorch.log('newdate=' + new Date().getTime());
"#;
    let mut a = ws.spec("main.mjs", Some(src));
    a.seed = 42;
    a.fixed_clock = 1_700_000_000_000;
    let mut b = ws.spec("main.mjs", Some(src));
    b.seed = 42;
    b.fixed_clock = 1_700_000_000_000;
    let ra = run_script(&a).expect("run a");
    let rb = run_script(&b).expect("run b");
    assert_eq!(ra.logs, rb.logs);
    assert_eq!(ra.metadata, rb.metadata);
    assert_eq!(ra.metadata.seed, 42);
    assert_eq!(ra.metadata.fixed_clock, 1_700_000_000_000);
    assert!(ra.logs.iter().any(|l| l == "clock=1700000000000"));
    assert!(ra.logs.iter().any(|l| l == "date=1700000000000"));
    assert!(ra.logs.iter().any(|l| l == "newdate=1700000000000"));

    let mut c = ws.spec("main.mjs", Some(src));
    c.seed = 43;
    c.fixed_clock = 1_700_000_000_000;
    let rc = run_script(&c).expect("run c");
    assert_ne!(ra.logs[0], rc.logs[0]);
}

#[test]
fn secret_redaction_in_logs_errors_and_stacks() {
    let ws = TempWs::new("redact");
    let secret = "super-secret-token-value";
    let src = r#"
const token = polyorch.task.secrets.API_TOKEN;
polyorch.log('token=' + token);
console.log('again ' + token);
polyorch.log('joined=' + ('super-secret-' + 'token-value'));
if (polyorch.task.env.PLAIN !== 'ok') throw new Error('env mismatch');
throw new Error('boom ' + token);
"#;
    let mut spec = ws.spec("main.mjs", Some(src));
    spec.env.insert("API_TOKEN".to_string(), secret.to_string());
    spec.env.insert("PLAIN".to_string(), "ok".to_string());
    spec.secret_names = vec!["API_TOKEN".to_string()];
    let err = run_script(&spec).expect_err("script throws");
    assert_eq!(err.code, CODE_SCRIPT_ERROR);
    assert!(
        err.message.contains("<redacted:API_TOKEN>"),
        "{}",
        err.message
    );
    assert!(!err.message.contains(secret));
    assert!(!err.stack.contains(secret));
    for log in &err.logs {
        assert!(!log.contains(secret), "leaked log: {log}");
        assert!(log.contains("<redacted:API_TOKEN>"), "log: {log}");
    }
    for diag in &err.diagnostics {
        assert!(!diag.message.contains(secret));
    }

    let fail_src = "polyorch.fail('failed super-secret-' + 'token-value');\n";
    let fail_err =
        run_script(spec_with_source(&ws, fail_src, &spec)).expect_err("polyorch.fail should fail");
    assert_eq!(fail_err.code, CODE_SCRIPT_FAILED);
    assert!(!fail_err.message.contains(secret));
    assert!(fail_err.message.contains("<redacted:API_TOKEN>"));
}

fn spec_with_source(ws: &TempWs, source: &str, template: &ScriptTaskSpec) -> ScriptTaskSpec {
    let mut spec = ws.spec("main.mjs", Some(source));
    spec.env = template.env.clone();
    spec.secret_names = template.secret_names.clone();
    spec
}

#[test]
fn streaming_redactor_handles_split_chunks() {
    let secrets = vec![("TOK".to_string(), "abcdef".to_string())];
    let mut r = redact::Redactor::new(&secrets);
    let mut out = String::new();
    for chunk in ["x-ab", "cdef-y", "abcde", "f-z"] {
        out.push_str(&r.push(chunk));
    }
    out.push_str(&r.finish());
    assert_eq!(out, "x-<redacted:TOK>-y<redacted:TOK>-z");
}

#[test]
fn thrown_fail_and_top_level_await_rejections() {
    let ws = TempWs::new("errors");
    let err = run_script(ws.spec("main.mjs", Some("throw new Error('boom');\n")))
        .expect_err("throw fails");
    assert_eq!(err.code, CODE_SCRIPT_ERROR);
    assert_eq!(err.exit_code, 1);
    assert!(err.message.contains("boom"));

    let err =
        run_script(ws.spec("main.mjs", Some("polyorch.fail('nope');\n"))).expect_err("fail fails");
    assert_eq!(err.code, CODE_SCRIPT_FAILED);
    assert_eq!(err.exit_code, 1);
    assert!(err.message.contains("nope"));

    let err = run_script(ws.spec(
        "main.mjs",
        Some("await Promise.reject(new Error('rejected'));\n"),
    ))
    .expect_err("rejected top-level await fails");
    assert_eq!(err.code, CODE_SCRIPT_ERROR);
    assert!(err.message.contains("rejected"));

    let res = run_script(ws.spec(
        "main.mjs",
        Some("await Promise.resolve(); polyorch.log('awaited');\n"),
    ))
    .expect("resolved top-level await succeeds");
    assert_eq!(res.logs, vec!["awaited".to_string()]);
}

#[test]
fn task_context_is_read_only_and_exposes_allowlists() {
    let ws = TempWs::new("context");
    ws.write("lib.mjs", "export const ok = true;\n");
    let src = r#"
import { ok } from './lib.mjs';
if (!ok) throw new Error('import failed');
let threw = false;
try { polyorch.task.id = 'mutated'; } catch (e) { threw = true; }
if (!threw) throw new Error('task not frozen');
if (polyorch.task.id !== 'task-1') throw new Error('id changed');
if (polyorch.task.kind !== 'exec') throw new Error('kind');
if (polyorch.task.platform !== 'linux-x64') throw new Error('platform ' + polyorch.task.platform);
if (polyorch.task.args[0] !== 'a1') throw new Error('args');
if (polyorch.task.outputs[0] !== 'out') throw new Error('outputs');
if (polyorch.task.env.ALLOWED !== 'yes') throw new Error('env');
if (polyorch.task.secretNames[0] !== 'API_TOKEN') throw new Error('secretNames');
if (polyorch.task.secrets.API_TOKEN !== 'tok') throw new Error('secrets');
if (polyorch.task.env.FORGOTTEN !== undefined) throw new Error('env leak');
polyorch.log('context-ok');
"#;
    let mut spec = ws.spec("main.mjs", Some(src));
    spec.args = vec!["a1".to_string()];
    spec.declared_outputs = vec!["out".to_string()];
    spec.env.insert("ALLOWED".to_string(), "yes".to_string());
    spec.env.insert("API_TOKEN".to_string(), "tok".to_string());
    spec.secret_names = vec!["API_TOKEN".to_string()];
    let res = run_script(&spec).expect("context script");
    assert_eq!(res.logs, vec!["context-ok".to_string()]);
}

#[test]
#[allow(clippy::result_large_err)]
fn cancellation_flag_stops_loop() {
    let ws = TempWs::new("cancel");
    let mut spec = ws.spec("main.mjs", Some("while (true) {}\n"));
    spec.limits.time_ms = 5_000;
    let flag = AtomicBool::new(false);
    let err = std::thread::scope(|scope| {
        let flag_ref = &flag;
        let spec_ref = &spec;
        let handle = scope.spawn(move || run_script_with_cancel(spec_ref, flag_ref));
        std::thread::sleep(Duration::from_millis(50));
        flag.store(true, Ordering::SeqCst);
        handle.join().expect("thread join").expect_err("cancelled")
    });
    assert_eq!(err.code, CODE_TASK_CANCELLED);
}

#[test]
fn dts_matches_host_api_surface() {
    let dts = generate_dts();
    assert_eq!(dts, generate_dts());
    for needle in [
        "interface TaskContext",
        "interface Fs",
        "interface Polyorch",
        "readonly task: TaskContext",
        "readFile(",
        "writeFile(",
        "mkdir(",
        "readDir(",
        "stat(",
        "remove(",
        "rename(",
        "copy(",
        "link(",
        "log(",
        "fail(",
        "clockNow(",
        "random(",
        "declare const polyorch",
        "declare const console",
    ] {
        assert!(dts.contains(needle), "dts missing {needle}");
    }
}

#[test]
fn runner_json_roundtrip_exit_codes() {
    let ws = TempWs::new("runner");
    let spec = ws.spec("main.mjs", Some("polyorch.log('runner');\n"));
    let path = ws.path.join("spec.json");
    fs::write(&path, serde_json::to_string(&spec).unwrap()).unwrap();
    assert_eq!(run_runner(path.to_str().unwrap()), 0);

    let bad = ws.spec("main.mjs", Some("polyorch.fail('nope');\n"));
    let bad_path = ws.path.join("bad.json");
    fs::write(&bad_path, serde_json::to_string(&bad).unwrap()).unwrap();
    assert_eq!(run_runner(bad_path.to_str().unwrap()), 1);
    assert_eq!(run_runner("/nonexistent/polyorch-spec.json"), 2);
}

#[test]
fn host_fs_symlink_escape_and_toctou_swap_are_rejected() {
    let ws = TempWs::new("fs-symlink");
    ws.write("input.txt", "hello");
    let outside = TempWs::new("fs-symlink-outside");
    outside.write("secret.txt", "top secret");
    symlink(outside.path.join("secret.txt"), ws.path.join("escape.txt")).expect("file symlink");
    symlink(&outside.path, ws.path.join("escape-dir")).expect("dir symlink");
    fs::create_dir_all(ws.path.join("out")).unwrap();
    symlink(
        outside.path.join("secret.txt"),
        ws.path.join("out/replace-link"),
    )
    .expect("replace symlink");
    symlink(&outside.path, ws.path.join("out/swap-dir")).expect("swap symlink");

    let mut read_escape = ws.spec("main.mjs", Some("polyorch.fs.readFile('escape.txt');\n"));
    read_escape.declared_outputs = vec!["out".to_string()];
    let err = run_script(&read_escape).expect_err("outside file symlink read must fail");
    assert_eq!(err.code, CODE_FS_ESCAPE);

    let mut parent_escape = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('escape-dir/out.txt', 'x');\n"),
    );
    parent_escape.declared_outputs = vec!["escape-dir".to_string()];
    let err = run_script(&parent_escape).expect_err("outside dir symlink write must fail");
    assert!(
        matches!(
            err.code.as_str(),
            CODE_FS_ESCAPE | "POLYORCH_INTERNAL_IO_ERROR"
        ),
        "unexpected code {}: {}",
        err.code,
        err.message
    );
    assert!(!outside.path.join("out.txt").exists());

    let mut swap_escape = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('out/swap-dir/x.txt', 'x');\n"),
    );
    swap_escape.declared_outputs = vec!["out".to_string()];
    let err = run_script(&swap_escape).expect_err("swapped parent symlink write must fail");
    assert!(
        matches!(
            err.code.as_str(),
            CODE_FS_ESCAPE | "POLYORCH_INTERNAL_IO_ERROR"
        ),
        "unexpected code {}: {}",
        err.code,
        err.message
    );
    assert!(!outside.path.join("x.txt").exists());

    let mut replace_link = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('out/replace-link', 'safe');\n"),
    );
    replace_link.declared_outputs = vec!["out".to_string()];
    run_script(&replace_link).expect("write replaces symlink itself, never follows it");
    assert_eq!(
        fs::read_to_string(outside.path.join("secret.txt")).unwrap(),
        "top secret"
    );
    let meta = fs::symlink_metadata(ws.path.join("out/replace-link")).unwrap();
    assert!(meta.is_file());
    assert_eq!(
        fs::read_to_string(ws.path.join("out/replace-link")).unwrap(),
        "safe"
    );
}

#[test]
fn host_fs_atomic_replace_and_non_empty_dir_parity() {
    let ws = TempWs::new("fs-replace");
    ws.write("input.txt", "hello");
    ws.write("src/a.txt", "a");
    ws.write("out/existing.txt", "old");
    ws.write("out/nonempty/keep.txt", "keep");
    fs::create_dir_all(ws.path.join("out/empty")).unwrap();

    let mut copy_no_replace = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('input.txt', 'out/existing.txt');\n"),
    );
    copy_no_replace.declared_outputs = vec!["out".to_string()];
    let err = run_script(&copy_no_replace).expect_err("copy without replace must fail");
    assert_eq!(err.code, "POLYORCH_TASK_COPY_FAILED");
    assert_eq!(
        fs::read_to_string(ws.path.join("out/existing.txt")).unwrap(),
        "old"
    );

    let mut copy_replace = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('input.txt', 'out/existing.txt', { replace: true });\n"),
    );
    copy_replace.declared_outputs = vec!["out".to_string()];
    run_script(&copy_replace).expect("copy with replace succeeds");
    assert_eq!(
        fs::read_to_string(ws.path.join("out/existing.txt")).unwrap(),
        "hello"
    );

    let mut link_no_replace = ws.spec(
        "main.mjs",
        Some("polyorch.fs.link('input.txt', 'out/existing.txt');\n"),
    );
    link_no_replace.declared_outputs = vec!["out".to_string()];
    let err = run_script(&link_no_replace).expect_err("link without replace must fail");
    assert_eq!(err.code, "POLYORCH_TASK_LINK_FAILED");

    let mut link_replace = ws.spec(
        "main.mjs",
        Some("polyorch.fs.link('input.txt', 'out/existing.txt', { mode: 'symlink', replace: true });\n"),
    );
    link_replace.declared_outputs = vec!["out".to_string()];
    run_script(&link_replace).expect("link replace succeeds");
    assert!(fs::symlink_metadata(ws.path.join("out/existing.txt"))
        .unwrap()
        .file_type()
        .is_symlink());

    let mut write_non_empty = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('out/nonempty', 'x');\n"),
    );
    write_non_empty.declared_outputs = vec!["out".to_string()];
    let err = run_script(&write_non_empty).expect_err("write over non-empty dir must fail");
    assert_eq!(err.code, "POLYORCH_TASK_FS_NON_EMPTY_DIR");
    assert_eq!(
        fs::read_to_string(ws.path.join("out/nonempty/keep.txt")).unwrap(),
        "keep"
    );

    let mut write_empty_dir = ws.spec(
        "main.mjs",
        Some("polyorch.fs.writeFile('out/empty', 'x');\n"),
    );
    write_empty_dir.declared_outputs = vec!["out".to_string()];
    let err = run_script(&write_empty_dir).expect_err("write over empty dir must fail");
    assert_eq!(err.code, "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED");

    let mut copy_non_empty = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('src', 'out/nonempty', { replace: true });\n"),
    );
    copy_non_empty.declared_outputs = vec!["out".to_string()];
    let err = run_script(&copy_non_empty).expect_err("replace non-empty dir must fail");
    assert_eq!(err.code, "POLYORCH_TASK_FS_NON_EMPTY_DIR");
    assert_eq!(
        fs::read_to_string(ws.path.join("out/nonempty/keep.txt")).unwrap(),
        "keep"
    );

    let mut copy_empty = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('src', 'out/empty', { replace: true });\n"),
    );
    copy_empty.declared_outputs = vec!["out".to_string()];
    run_script(&copy_empty).expect("replace empty dir succeeds");
    assert_eq!(
        fs::read_to_string(ws.path.join("out/empty/a.txt")).unwrap(),
        "a"
    );

    ws.write("out/target.txt", "old");
    let mut rename_no_replace = ws.spec(
        "main.mjs",
        Some("polyorch.fs.rename('out/empty/a.txt', 'out/target.txt', false);\n"),
    );
    rename_no_replace.declared_outputs = vec!["out".to_string()];
    let err = run_script(&rename_no_replace).expect_err("rename without replace must fail");
    assert_eq!(err.code, "POLYORCH_TASK_FS_ATOMIC_REPLACE_UNSUPPORTED");
}

#[test]
fn host_fs_operation_parity_diagnostics() {
    let ws = TempWs::new("fs-parity");
    ws.write("a.txt", "a");
    fs::hard_link(ws.path.join("a.txt"), ws.path.join("alias.txt")).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(ws.path.join("sock")).unwrap();

    let mut multi = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('alias.txt', 'out/a.txt');\n"),
    );
    multi.declared_outputs = vec!["out".to_string()];
    let err = run_script(&multi).expect_err("multi-link copy source must fail");
    assert_eq!(err.code, CODE_FS_MULTI_LINK);

    let mut special = ws.spec("main.mjs", Some("polyorch.fs.copy('sock', 'out/sock');\n"));
    special.declared_outputs = vec!["out".to_string()];
    let err = run_script(&special).expect_err("special copy source must fail");
    assert_eq!(err.code, CODE_FS_SPECIAL_FILE);

    let mut hardlink_dir = ws.spec(
        "main.mjs",
        Some("polyorch.fs.link('out', 'out/hard', { mode: 'hardlink' });\n"),
    );
    hardlink_dir.declared_outputs = vec!["out".to_string()];
    let err = run_script(&hardlink_dir).expect_err("hardlink directory must fail");
    assert_eq!(err.code, "POLYORCH_TASK_LINK_FAILED");

    let mut escape = ws.spec(
        "main.mjs",
        Some("polyorch.fs.copy('../outside.txt', 'out/copy.txt');\n"),
    );
    escape.declared_outputs = vec!["out".to_string()];
    let err = run_script(&escape).expect_err("copy escape must fail");
    assert_eq!(err.code, CODE_FS_ESCAPE);

    drop(listener);
}

#[test]
fn runner_ignores_ambient_env_spec() {
    std::env::set_var(
        "POLYORCH_SCRIPT_RUNNER_SPEC",
        "/nonexistent/polyorch-runner-spec.json",
    );
    assert_eq!(run_runner_from_env(), None);
    std::env::remove_var("POLYORCH_SCRIPT_RUNNER_SPEC");
}

#[test]
fn process_capability_denied_unless_permitted() {
    let ws = TempWs::new("process-denied");
    ws.write(
        "main.js",
        "polyorch.process.run({ program: '/bin/echo', args: ['ok'] });\n",
    );
    let spec = ws.spec("main.js", None);
    let err = run_script(&spec).expect_err("process must be denied by default");
    assert_eq!(err.code, CODE_PROCESS_FORBIDDEN);
}

#[test]
fn process_capability_argv_no_shell_clean_env_and_redaction() {
    let ws = TempWs::new("process-ok");
    let marker = "POLYORCH_PROCESS_AMBIENT_SHOULD_NOT_LEAK";
    std::env::set_var(marker, "ambient-value");
    ws.write(
        "main.js",
        "const r = polyorch.process.run({ program: '/usr/bin/env', args: [], secrets: ['TOKEN'], env: { 'ARGS_LITERAL': 'x; echo injected' } });\n\
         polyorch.log(JSON.stringify(r));\n",
    );
    let mut spec = ws.spec("main.js", None);
    spec.permissions = vec!["process".into()];
    spec.secret_names = vec!["TOKEN".into()];
    spec.env.insert("TOKEN".into(), "topsecret-value".into());
    let res = run_script(&spec).expect("permitted process should run");
    let joined = res.logs.join("\n");
    assert!(joined.contains("ARGS_LITERAL=x; echo injected"), "{joined}");
    assert!(joined.contains("<redacted:TOKEN>"), "{joined}");
    assert!(!joined.contains("topsecret-value"), "{joined}");
    assert!(!joined.contains(marker), "{joined}");
    std::env::remove_var(marker);
}

#[test]
fn process_capability_timeout_kills_child() {
    let ws = TempWs::new("process-timeout");
    ws.write(
        "main.js",
        "polyorch.process.run({ program: '/bin/sleep', args: ['5'], timeoutMs: 100 });\n",
    );
    let mut spec = ws.spec("main.js", None);
    spec.permissions = vec!["process".into()];
    let started = std::time::Instant::now();
    let err = run_script(&spec).expect_err("process should time out");
    assert_eq!(
        err.code, CODE_PROCESS_TIMEOUT,
        "{}: {}",
        err.code, err.message
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn process_capability_cwd_escape_rejected() {
    let ws = TempWs::new("process-cwd-escape");
    ws.write(
        "main.js",
        "polyorch.process.run({ program: '/bin/echo', args: ['x'], cwd: '../outside' });\n",
    );
    let mut spec = ws.spec("main.js", None);
    spec.permissions = vec!["process".into()];
    let err = run_script(&spec).expect_err("cwd escape must fail");
    assert!(
        err.code == CODE_FS_ESCAPE || err.code == CODE_PROCESS_FAILED,
        "{}",
        err.code
    );
}

#[test]
fn process_pass_env_requires_action_allowlist_and_redacts_values() {
    let ws = TempWs::new("process-pass-env");
    let ambient = "POLYORCH_PROCESS_ALLOWLIST_AMBIENT";
    let allowed = "POLYORCH_PROCESS_ALLOWLIST_SHOULD_PASS";
    std::env::set_var(ambient, "ambient-leak-value");
    std::env::set_var(allowed, "ambient-override-value");
    ws.write(
        "reject.js",
        &format!(
            "polyorch.process.run({{ program: '/usr/bin/env', args: [], passEnv: ['{ambient}'] }});\n"
        ),
    );
    let mut spec = ws.spec("reject.js", None);
    spec.permissions = vec!["process".into()];
    let err = run_script(&spec).expect_err("non-allowlisted passEnv must fail");
    assert_eq!(err.code, CODE_PROCESS_FORBIDDEN, "{}", err.message);
    assert!(err.message.contains("allowlist"), "{}", err.message);
    assert!(!err.message.contains("ambient-leak-value"));

    ws.write(
        "allow.js",
        &format!(
            "const r = polyorch.process.run({{ program: '/usr/bin/env', args: [], passEnv: ['{allowed}'] }});\n\
             polyorch.log('OUT:' + r.stdout);\n"
        ),
    );
    let mut spec = ws.spec("allow.js", None);
    spec.permissions = vec!["process".into()];
    spec.pass_env_names = vec![allowed.into()];
    spec.env.insert(allowed.into(), "pass-secret-value".into());
    let res = run_script(&spec).expect("allowlisted passEnv should work");
    let joined = res.logs.join("\n");
    assert!(
        joined.contains("<redacted:ALLOWED") || joined.contains("<redacted:"),
        "{joined}"
    );
    assert!(
        joined.contains(&format!("<redacted:{allowed}>")),
        "{joined}"
    );
    assert!(!joined.contains("pass-secret-value"), "{joined}");
    assert!(!joined.contains("ambient-override-value"), "{joined}");
    assert!(!joined.contains("ambient-leak-value"), "{joined}");
    std::env::remove_var(ambient);
    std::env::remove_var(allowed);
}

#[test]
fn process_timeout_is_clamped_to_action_limit() {
    let ws = TempWs::new("process-timeout-clamp");
    ws.write(
        "main.js",
        "polyorch.process.run({ program: '/bin/sleep', args: ['5'], timeoutMs: 60000 });\n",
    );
    let mut spec = ws.spec("main.js", None);
    spec.permissions = vec!["process".into()];
    spec.limits.time_ms = 120;
    let started = std::time::Instant::now();
    let err = run_script(&spec).expect_err("process should time out at action limit");
    assert_eq!(
        err.code, CODE_PROCESS_TIMEOUT,
        "{}: {}",
        err.code, err.message
    );
    assert!(started.elapsed() < Duration::from_secs(2));
}

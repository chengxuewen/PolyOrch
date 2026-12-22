#!/usr/bin/env python3
"""Fake external JSON-RPC plugin skeleton for one of the four faces (T0B-3)."""
import json
import os
import subprocess
import sys
import time

PROTOCOL = "1.0"
METHODS = {
    "adapter": {"adapter/probe", "adapter/graph", "adapter/plan", "adapter/run", "adapter/artifacts"},
    "environment": {"env/probe", "env/resolve", "env/lockIdentity", "env/materializeLocked", "env/verifyLocked"},
    "dependency": {"dep/probe", "dep/resolve", "dep/materialize", "dep/lockIdentity", "dep/explain"},
    "execution": {"exec/probe", "exec/run", "exec/cancel"},
}
ALL_FACE_METHODS = set().union(*METHODS.values())


def send(obj):
    sys.stdout.write(json.dumps(obj, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def error(mid, code, message, data=None):
    err = {"code": code, "message": message}
    if data is not None:
        err["data"] = data
    send({"jsonrpc": "2.0", "id": mid, "error": err})


def spawn_child():
    child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL)
    pid_path = os.environ.get("PLUGIN_CHILD_PID_FILE")
    if pid_path:
        with open(pid_path, "w", encoding="utf-8") as handle:
            handle.write(str(child.pid))


def main():
    if len(sys.argv) < 2:
        print("usage: fake_plugin.py <adapter|environment|dependency|execution> [mode]", file=sys.stderr)
        return 2
    face = sys.argv[1]
    mode = sys.argv[2] if len(sys.argv) > 2 else "ok"
    if face not in METHODS:
        print("unknown face", file=sys.stderr)
        return 2
    initialized = False
    shutdown = False
    pending = {}
    for raw in sys.stdin.buffer:
        try:
            msg = json.loads(raw.decode("utf-8"))
        except Exception:
            error(None, -32700, "Parse error")
            continue
        if isinstance(msg, list):
            error(None, -32600, "Batch requests are not allowed")
            continue
        if isinstance(msg, dict) and "method" not in msg:
            if mode == "reverse":
                return 0
            if mode == "reverse_probe" and msg.get("id") == "rev-1":
                err = msg.get("error") or {}
                if err.get("code") != -32601:
                    return 3
                original = pending.pop("rev-1", None)
                if original is not None:
                    send({"jsonrpc": "2.0", "id": original,
                          "result": {"face": face, "reverseRejected": True}})
            continue
        method = msg.get("method")
        mid = msg.get("id")
        params = msg.get("params") or {}
        is_notification = "id" not in msg
        if is_notification:
            if method == "initialized":
                initialized = True
                if mode == "reverse":
                    send({"jsonrpc": "2.0", "id": "rev1", "method": "core/ping", "params": {}})
            elif method == "exit":
                if mode == "exit_error":
                    return 2
                return 0 if shutdown else 1
            elif method == "$/cancelRequest":
                rid = params.get("id")
                if rid in pending:
                    pending.pop(rid)
                    if mode in ("cancel_ignore", "child_cancel"):
                        send({"jsonrpc": "2.0", "id": rid,
                              "error": {"code": -32001, "message": "RequestCancelled"}})
                    elif mode == "cancel_race":
                        send({"jsonrpc": "2.0", "id": rid, "result": {"late": True}})
            continue
        if method == "initialize":
            vers = params.get("supportedProtocolVersions") or []
            if PROTOCOL not in vers:
                error(mid, -32002, "UnsupportedProtocolVersion",
                      {"supportedProtocolVersions": [PROTOCOL]})
                return 0
            send({"jsonrpc": "2.0", "id": mid, "result": {
                "protocolVersion": "9.9" if mode == "bad_version" else PROTOCOL,
                "serverInfo": {"name": "fake-" + face, "version": "0.1.0"},
                "capabilities": {"face": face, "protocolContract": "1.0"},
            }})
            continue
        if not initialized:
            error(mid, -32003, "NotInitialized")
            continue
        if shutdown:
            error(mid, -32007, "ProtocolViolation: only exit is allowed after shutdown")
            continue
        if method == "shutdown":
            if mode == "shutdown_eof":
                return 0
            if mode == "shutdown_hang":
                time.sleep(10)
                return 0
            if mode == "shutdown_error":
                error(mid, -32603, "shutdown failed", {"pluginCode": "E_SHUTDOWN"})
                continue
            if mode == "shutdown_not_null":
                shutdown = True
                send({"jsonrpc": "2.0", "id": mid, "result": {"ok": True}})
                continue
            shutdown = True
            send({"jsonrpc": "2.0", "id": mid, "result": None})
            continue
        if method in ("doctor", "explain"):
            send({"jsonrpc": "2.0", "id": mid, "result": {"ok": True}})
            continue
        if method in METHODS[face]:
            if params.get("__invalidParams") is True:
                error(mid, -32602, "Invalid params")
                continue
            if mode in ("malformed_json", "invalid_utf8", "embedded_newline", "batch_message"):
                raw = {
                    "malformed_json": b"{not json\n",
                    "invalid_utf8": b"\xff\xfe\n",
                    "embedded_newline": ('{"jsonrpc":"2.0","id":%d,"result":{"x":"a\nb"}}\n'
                                         % mid).encode(),
                    "batch_message": b'[{"jsonrpc":"2.0","id":1,"result":{}}]\n',
                }[mode]
                sys.stdout.buffer.write(raw)
                sys.stdout.buffer.flush()
                time.sleep(10)
                return 0
            if mode == "reverse_probe":
                import json as _json
                pending["rev-1"] = mid
                send({"jsonrpc": "2.0", "id": "rev-1", "method": "core/ping", "params": {}})
                continue
            if mode == "bad_version":
                # initialize never succeeded, so report not initialized like a real server.
                error(mid, -32003, "NotInitialized")
                continue
            if mode == "event_flood":
                for index in range(5000):
                    send({"jsonrpc": "2.0", "method": "$/event",
                          "params": {"requestId": mid,
                                     "event": {"type": "taskLog", "taskId": "fake",
                                               "stream": "stdout", "text": str(index)}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "stderr_flood":
                secret = os.environ.get("PLUGIN_TEST_SECRET", "")
                sys.stderr.write("stderr-start " + secret + "\n")
                filler = "x" * 1024
                for index in range(1200):
                    sys.stderr.write("stderr-line-%d-%s\n" % (index, filler))
                sys.stderr.write("stderr-end\n")
                sys.stderr.flush()
            if mode == "error_bad_data":
                secret = os.environ.get("PLUGIN_TEST_SECRET", "missing")
                error(mid, -32603, "plugin failed with " + secret,
                      {"pluginCode": {"nested": secret}, "retryable": "yes",
                       "diagnostic": {"code": "POLYORCH_TASK_FAILED", "severity": "error",
                                      "message": secret}})
                continue
            if mode == "spoof_artifact_real":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskArtifact", "taskId": "fake",
                                           "outputs": ["spoof"], "digests": ["spoof"],
                                           "artifact": {"id": "real", "kind": "file",
                                                        "locator": "tests/fixtures/workspace-min/README.md",
                                                        "digest": "sha256:" + ("0" * 64),
                                                        "outputs": ["spoof"],
                                                        "classification": "core-computed"}}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "spoof_artifact_escape":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskArtifact", "taskId": "fake",
                                           "artifact": {"id": "escape", "kind": "file",
                                                        "locator": "../escape.txt",
                                                        "digest": "sha256:" + ("0" * 64)}}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode in ("crash", "child_crash"):
                if mode == "child_crash":
                    spawn_child()
                return 3
            if mode in ("eof", "child_eof"):
                if mode == "child_eof":
                    spawn_child()
                sys.stdout.close()
                return 0
            if mode in ("hang", "child_hang"):
                if mode == "child_hang":
                    spawn_child()
                time.sleep(10)
                return 0
            if mode == "error":
                error(mid, -32603, "Internal error",
                      {"pluginCode": "E_CUSTOM", "retryable": True,
                       "diagnostic": {"code": "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT",
                                      "severity": "error", "message": "plugin failure"}})
                continue
            if mode == "error_secret":
                secret = os.environ.get("PLUGIN_TEST_SECRET", "missing")
                error(mid, -32603, "plugin failed with secret " + secret,
                      {"pluginCode": "E_SECRET", "retryable": False, "secret": secret,
                       "diagnostic": {"code": "POLYORCH_TASK_FAILED",
                                      "severity": "error", "message": secret}})
                continue
            if mode == "forbidden_event":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "runFinished", "status": "success",
                                           "exitCode": 0}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "spoof_artifact":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskArtifact", "taskId": "fake",
                                           "exitCode": 0, "authoritative": True,
                                           "artifact": {"id": "spoof", "kind": "file",
                                                        "digest": "sha256:" + ("0" * 64),
                                                        "classification": "core-computed"}}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "spoof_diagnostic":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskDiagnostic", "taskId": "fake",
                                           "diagnostic": {"code": "POLYORCH_TASK_FAILED",
                                                          "severity": "error",
                                                          "message": "spoofed"}}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "spoof_diagnostic_nested":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskDiagnostic", "taskId": "fake",
                                           "diagnostic": {"code": "E_PLUGIN",
                                                          "severity": "warning",
                                                          "message": "plugin warning",
                                                          "help": "fix it",
                                                          "exitCode": 0,
                                                          "digest": "sha256:" + ("0" * 64),
                                                          "outputs": ["spoof"],
                                                          "authoritative": True,
                                                          "seq": 1,
                                                          "extra": "drop"}}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "wrong_event_id":
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid + 100,
                                 "event": {"type": "taskLog", "taskId": "fake",
                                           "stream": "stdout", "text": "wrong-id"}}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face}})
                continue
            if mode == "stale_response":
                send({"jsonrpc": "2.0", "id": 9999, "result": {"stale": True}})
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face, "fresh": True}})
                continue
            if mode == "late_event":
                send({"jsonrpc": "2.0", "id": mid, "result": {"face": face, "late": True}})
                send({"jsonrpc": "2.0", "method": "$/event",
                      "params": {"requestId": mid,
                                 "event": {"type": "taskLog", "taskId": "fake",
                                           "stream": "stdout", "text": "late"}}})
                continue
            if mode == "child_cancel":
                spawn_child()
                pending[mid] = True
                continue
            if mode in ("cancel_ignore", "cancel_race"):
                pending[mid] = True
                continue
            if mode == "oversize":
                blob = "x" * (16777216 + 16)
                sys.stdout.write('{"jsonrpc":"2.0","id":%s,"result":{"blob":"%s"}}\n' % (json.dumps(mid), blob))
                sys.stdout.flush()
                continue
            text = os.environ.get("PLUGIN_TEST_SECRET", "plugin-event")
            send({"jsonrpc": "2.0", "method": "$/event",
                  "params": {"requestId": mid,
                             "event": {"type": "taskLog", "taskId": "fake",
                                       "stream": "stdout", "text": text}}})
            send({"jsonrpc": "2.0", "id": mid, "result": {
                "face": face, "method": method,
                "capabilities": {"readonlyProbe": True},
                "readonly": params.get("readonly", False),
                "configure": params.get("configure", False),
                "leakedAmbient": "POLYORCH_TEST_AMBIENT" in os.environ,
                "passedEnv": os.environ.get("POLYORCH_TEST_PASS", ""),
                "secretLen": len(os.environ.get("PLUGIN_TEST_SECRET", "")),
                "args": sys.argv[3:],
            }})
            continue
        if method in ALL_FACE_METHODS:
            error(mid, -32004, "CapabilityUnavailable")
        else:
            error(mid, -32601, "Method not found")
    return 0


if __name__ == "__main__":
    sys.exit(main())

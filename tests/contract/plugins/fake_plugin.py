#!/usr/bin/env python3
"""Fake external JSON-RPC plugin skeleton for one of the four faces (T0B-3)."""
import json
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
                return 0 if shutdown else 1
            elif method == "$/cancelRequest":
                rid = params.get("id")
                if rid in pending:
                    pending.pop(rid)
                    if mode == "cancel_ignore":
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
                "protocolVersion": PROTOCOL,
                "serverInfo": {"name": "fake-" + face, "version": "0.1.0"},
                "capabilities": {"face": face, "protocolContract": "1.0"},
            }})
            continue
        if not initialized:
            error(mid, -32003, "NotInitialized")
            continue
        if method == "shutdown":
            shutdown = True
            send({"jsonrpc": "2.0", "id": mid, "result": None})
            continue
        if method in ("doctor", "explain"):
            send({"jsonrpc": "2.0", "id": mid, "result": {"ok": True}})
            continue
        if method in METHODS[face]:
            if mode == "crash":
                return 3
            if mode == "eof":
                sys.stdout.close()
                return 0
            if mode == "hang":
                time.sleep(10)
                return 0
            if mode == "error":
                error(mid, -32603, "Internal error",
                      {"pluginCode": "E_CUSTOM", "retryable": True,
                       "diagnostic": {"code": "POLYORCH_PROVIDER_CONTRIBUTION_CONFLICT",
                                      "severity": "error", "message": "plugin failure"}})
                continue
            if mode in ("cancel_ignore", "cancel_race"):
                pending[mid] = True
                continue
            if mode == "oversize":
                blob = "x" * (16777216 + 16)
                sys.stdout.write('{"jsonrpc":"2.0","id":%s,"result":{"blob":"%s"}}\n' % (json.dumps(mid), blob))
                sys.stdout.flush()
                continue
            import os
            text = os.environ.get("PLUGIN_TEST_SECRET", "plugin-event")
            send({"jsonrpc": "2.0", "method": "$/event",
                  "params": {"requestId": mid,
                             "event": {"type": "taskLog", "taskId": "fake",
                                       "stream": "stdout", "text": text}}})
            send({"jsonrpc": "2.0", "id": mid, "result": {
                "face": face, "method": method,
                "capabilities": {"readonlyProbe": True},
            }})
            continue
        if method in ALL_FACE_METHODS:
            error(mid, -32004, "CapabilityUnavailable")
        else:
            error(mid, -32601, "Method not found")
    return 0


if __name__ == "__main__":
    sys.exit(main())

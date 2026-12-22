#!/usr/bin/env python3
"""Four-face JSON-RPC protocol fixture harness (T2A1-1 frozen suite)."""
import argparse
import json
import os
import pathlib
import select
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
TABLES = ROOT / "tests/contract/protocol/tables.json"
CASES = ROOT / "tests/contract/protocol/cases.json"
PLUGINS = ROOT / "tests/contract/plugins"
MAXLEN = 16777216
PREFIX = {"adapter": "adapter", "environment": "env", "dependency": "dep", "execution": "exec"}


class Oversize(Exception):
    pass


class Timeout(Exception):
    pass


class Peer:
    def __init__(self, face, mode="ok", plugins=None):
        self.proc = subprocess.Popen(
            [sys.executable, str((plugins or PLUGINS) / ("%s.py" % face)), mode],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.buf = b""

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
        return False

    def send(self, obj):
        data = obj if isinstance(obj, bytes) else (json.dumps(obj) + "\n").encode("utf-8")
        if not data.endswith(b"\n"):
            data += b"\n"
        self.proc.stdin.write(data)
        self.proc.stdin.flush()

    def read_line(self, timeout=2.0, max_bytes=MAXLEN):
        deadline = time.time() + timeout
        fd = self.proc.stdout.fileno()
        while True:
            if b"\n" in self.buf:
                line, self.buf = self.buf.split(b"\n", 1)
                return line
            remaining = deadline - time.time()
            if remaining <= 0:
                raise Timeout()
            r, _, _ = select.select([fd], [], [], remaining)
            if not r:
                raise Timeout()
            chunk = os.read(fd, 65536)
            if not chunk:
                return b""
            self.buf += chunk
            if len(self.buf) > max_bytes:
                raise Oversize()

    def read_msg(self, timeout=2.0, max_bytes=MAXLEN):
        line = self.read_line(timeout, max_bytes)
        if not line:
            return None
        return json.loads(line.decode("utf-8"))

    def close(self):
        try:
            if self.proc.poll() is None:
                self.proc.kill()
            self.proc.wait(timeout=2)
        except Exception:
            pass


def init(p):
    p.send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"clientInfo": {"name": "polyorch", "version": "0.1.0"},
                       "supportedProtocolVersions": ["1.0"], "capabilities": {}}})
    resp = p.read_msg()
    assert resp["id"] == 1 and resp["result"]["protocolVersion"] == "1.0", resp
    p.send({"jsonrpc": "2.0", "method": "initialized"})
    return resp


FACE_METHODS = {
    "adapter": ["adapter/probe", "adapter/graph", "adapter/plan", "adapter/run", "adapter/artifacts"],
    "environment": ["env/probe", "env/resolve", "env/lockIdentity", "env/materializeLocked", "env/verifyLocked"],
    "dependency": ["dep/probe", "dep/resolve", "dep/materialize", "dep/lockIdentity", "dep/explain"],
    "execution": ["exec/probe", "exec/run", "exec/cancel"],
}


def positive(face):
    with Peer(face) as p:
        init(p)
        rid = 2
        for method in FACE_METHODS[face]:
            params = {"readonly": True} if method.endswith("/probe") else {"configure": True}
            p.send({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
            ev = p.read_msg()
            assert ev["method"] == "$/event" and ev["params"]["requestId"] == rid, ev
            assert ev["params"]["event"]["type"] == "taskLog", ev
            resp = p.read_msg()
            assert resp["id"] == rid and resp["result"]["face"] == face, resp
            assert resp["result"]["method"] == method, resp
            rid += 1
        for method in ("doctor", "explain"):
            p.send({"jsonrpc": "2.0", "id": rid, "method": method, "params": {}})
            resp = p.read_msg()
            assert resp["id"] == rid and resp["result"]["ok"] is True, resp
            rid += 1
        p.send({"jsonrpc": "2.0", "id": rid, "method": "shutdown"})
        assert p.read_msg()["result"] is None
        p.send({"jsonrpc": "2.0", "method": "exit"})
        assert p.proc.wait(timeout=2) == 0


def run_case(name):
    if name == "positive-four-faces":
        for f in ("adapter", "environment", "dependency", "execution"):
            positive(f)
        return
    if name == "batch-rejected":
        with Peer("adapter") as p:
            p.send([{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}])
            assert p.read_msg()["error"]["code"] == -32600
        return
    if name == "reverse-request-rejected":
        with Peer("adapter", "reverse") as p:
            init(p)
            req = p.read_msg()
            assert req.get("method") == "core/ping" and req.get("id") == "rev1", req
            p.send({"jsonrpc": "2.0", "id": "rev1", "error": {"code": -32601, "message": "Method not found"}})
            assert p.proc.wait(timeout=2) == 0
        return
    if name == "pre-init-request":
        with Peer("environment") as p:
            p.send({"jsonrpc": "2.0", "id": 1, "method": "env/probe", "params": {}})
            assert p.read_msg()["error"]["code"] == -32003
        return
    if name == "version-mismatch":
        with Peer("dependency") as p:
            p.send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": {"clientInfo": {"name": "p", "version": "0"},
                               "supportedProtocolVersions": ["9.9"], "capabilities": {}}})
            resp = p.read_msg()
            assert resp["error"]["code"] == -32002, resp
            assert resp["error"]["data"]["supportedProtocolVersions"] == ["1.0"], resp
            assert p.proc.wait(timeout=2) == 0
        return
    if name in ("malformed-json", "invalid-utf8", "embedded-raw-newline"):
        with Peer("execution") as p:
            init(p)
            bad = {
                "malformed-json": b"{not json\n",
                "invalid-utf8": b"\xff\xfe\n",
                "embedded-raw-newline": b'{"jsonrpc":"2.0","id":2,"method":"exec/probe","params":{"x":"a\nb"}}\n',
            }[name]
            p.send(bad)
            resp = p.read_msg()
            assert resp is not None and resp["error"]["code"] == -32700, resp
        return
    if name == "oversize-line":
        with Peer("adapter", "oversize") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            try:
                p.read_msg(timeout=8.0)
                raise AssertionError("oversize line accepted")
            except Oversize:
                pass
        return
    if name == "timeout":
        with Peer("adapter", "hang") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            try:
                p.read_msg(timeout=0.3)
                raise AssertionError("hang did not time out")
            except Timeout:
                pass
        return
    if name in ("crash", "eof"):
        with Peer("adapter", name) as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            msg = p.read_msg(timeout=2.0)
            assert msg is None, msg
            rc = p.proc.wait(timeout=2)
            assert (rc != 0) if name == "crash" else (rc == 0), rc
        return
    if name in ("cancel-race", "cancel-ignore-request-cancelled"):
        mode = "cancel_race" if name == "cancel-race" else "cancel_ignore"
        with Peer("adapter", mode) as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            p.send({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 2}})
            msg = p.read_msg(timeout=2.0)
            assert msg is not None and msg.get("id") == 2, msg
            if name == "cancel-ignore-request-cancelled":
                assert msg["error"]["code"] == -32001, msg
            else:
                assert "result" in msg or msg["error"]["code"] == -32001, msg
            try:
                assert p.read_line(timeout=0.2) == b""
            except Timeout:
                pass
        return
    if name == "error-mapping-pluginCode":
        registry = {e["code"] for e in json.loads((ROOT / "schemas/diagnostics.json").read_text(encoding="utf-8"))["codes"]}
        with Peer("adapter", "error") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            resp = p.read_msg()
            assert resp["error"]["code"] == -32603, resp
            assert resp["error"]["data"]["pluginCode"] == "E_CUSTOM", resp
            assert resp["error"]["data"]["diagnostic"]["code"] in registry, resp
        return
    if name == "exit-without-shutdown":
        with Peer("adapter") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "method": "exit"})
            assert p.proc.wait(timeout=2) == 1
        return
    if name == "unknown-method-capability":
        with Peer("execution") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "exec/unknown", "params": {}})
            assert p.read_msg()["error"]["code"] == -32601
            p.send({"jsonrpc": "2.0", "id": 3, "method": "adapter/probe", "params": {}})
            assert p.read_msg()["error"]["code"] == -32004
        return
    if name == "invalid-params":
        with Peer("adapter") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe",
                    "params": {"__invalidParams": True}})
            assert p.read_msg()["error"]["code"] == -32602
        return
    if name == "exit-with-shutdown":
        with Peer("environment") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "shutdown"})
            assert p.read_msg()["result"] is None
            p.send({"jsonrpc": "2.0", "method": "exit"})
            assert p.proc.wait(timeout=2) == 0
        return
    if name == "post-shutdown-request":
        with Peer("environment") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "shutdown"})
            assert p.read_msg()["result"] is None
            p.send({"jsonrpc": "2.0", "id": 3, "method": "env/probe", "params": {}})
            assert p.read_msg()["error"]["code"] == -32007
        return
    if name == "stale-response-ignored":
        with Peer("adapter", "stale_response") as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            stale = p.read_msg()
            assert stale["id"] == 9999 and stale["result"]["stale"] is True, stale
            fresh = p.read_msg()
            assert fresh["id"] == 2 and fresh["result"]["fresh"] is True, fresh
        return
    if name in ("forbidden-event-scenario", "spoof-artifact-scenario"):
        mode = "forbidden_event" if name == "forbidden-event-scenario" else "spoof_artifact"
        with Peer("adapter", mode) as p:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            event = p.read_msg()
            assert event["method"] == "$/event" and event["params"]["requestId"] == 2, event
            if name == "forbidden-event-scenario":
                assert event["params"]["event"]["type"] == "runFinished", event
            else:
                art = event["params"]["event"]["artifact"]
                assert art["digest"] == "sha256:" + ("0" * 64), art
                assert art["classification"] == "core-computed", art
            resp = p.read_msg()
            assert resp["id"] == 2, resp
        return
    raise AssertionError("unhandled case " + name)


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-proto-") as tmp:
        t = pathlib.Path(tmp)
        # planted wrong positive response
        (t / "adapter.py").write_text(
            "import json,sys\n"
            "for line in sys.stdin:\n"
            "  m=json.loads(line)\n"
            "  if m.get('method')=='initialize':\n"
            "    print(json.dumps({'jsonrpc':'2.0','id':m['id'],'result':{'protocolVersion':'9.9','serverInfo':{},'capabilities':{}}}), flush=True)\n",
            encoding="utf-8")
        old = PLUGINS
        try:
            globals()["PLUGINS"] = t
            try:
                positive("adapter")
                print("check-protocol-fixtures self-test FAIL: wrong version accepted")
                return 1
            except (AssertionError, KeyError):
                pass
            # planted wrong negative response: returns result instead of -32601
            (t / "execution.py").write_text(
                "import json,sys\n"
                "for line in sys.stdin:\n"
                "  m=json.loads(line)\n"
                "  if m.get('method')=='initialize':\n"
                "    print(json.dumps({'jsonrpc':'2.0','id':m['id'],'result':{'protocolVersion':'1.0','serverInfo':{},'capabilities':{}}}), flush=True)\n"
                "  elif m.get('id')==2:\n"
                "    print(json.dumps({'jsonrpc':'2.0','id':2,'result':{}}), flush=True)\n",
                encoding="utf-8")
            try:
                run_case("unknown-method-capability")
                print("check-protocol-fixtures self-test FAIL: wrong negative response accepted")
                return 1
            except (AssertionError, KeyError):
                pass
        finally:
            globals()["PLUGINS"] = old
    print("check-protocol-fixtures self-test ok: planted positive/negative violations red")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    tables = json.loads(TABLES.read_text(encoding="utf-8"))
    assert tables["protocolVersion"] == "1.0"
    assert tables["errors"]["requestCancelled"] == -32001
    assert tables["limits"]["maxMessageBytes"] == 16777216
    cases = json.loads(CASES.read_text(encoding="utf-8"))["cases"]
    names = set()
    for c in cases:
        assert c.get("name") and c.get("expect"), c
        names.add(c["name"])
        run_case(c["name"])
    known = {"positive-four-faces", "batch-rejected", "reverse-request-rejected",
             "pre-init-request", "version-mismatch", "malformed-json", "invalid-utf8",
             "embedded-raw-newline", "oversize-line", "timeout", "crash", "eof",
             "cancel-race", "cancel-ignore-request-cancelled", "error-mapping-pluginCode",
             "exit-without-shutdown", "unknown-method-capability", "invalid-params",
             "exit-with-shutdown", "post-shutdown-request", "stale-response-ignored",
             "forbidden-event-scenario", "spoof-artifact-scenario"}
    assert names == known, (names ^ known)
    print("check-protocol-fixtures: ok (%d frozen cases, four faces)" % len(cases))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

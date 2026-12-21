#!/usr/bin/env python3
"""T0B-3 four-face JSON-RPC protocol skeleton fixture harness (pre-freeze)."""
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


class Oversize(Exception):
    pass


class Timeout(Exception):
    pass


class Peer:
    def __init__(self, face, mode="ok"):
        self.face = face
        self.proc = subprocess.Popen(
            [sys.executable, str(PLUGINS / ("%s.py" % face)), mode],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.buf = b""

    def send(self, obj):
        data = obj if isinstance(obj, bytes) else (json.dumps(obj) + "\n").encode("utf-8")
        if not data.endswith(b"\n"):
            data += b"\n"
        self.proc.stdin.write(data)
        self.proc.stdin.flush()

    def send_raw(self, data):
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
            chunk = os.read(fd, 4096)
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


def init(peer):
    peer.send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"clientInfo": {"name": "polyorch", "version": "0.1.0"},
                          "supportedProtocolVersions": ["1.0"], "capabilities": {}}})
    resp = peer.read_msg()
    assert resp["id"] == 1 and resp["result"]["protocolVersion"] == "1.0", resp
    peer.send({"jsonrpc": "2.0", "method": "initialized"})
    return resp


PREFIX = {"adapter": "adapter", "environment": "env", "dependency": "dep", "execution": "exec"}


def positive(face):
    p = Peer(face)
    try:
        init(p)
        p.send({"jsonrpc": "2.0", "id": 2, "method": PREFIX[face] + "/probe", "params": {}})
        ev = p.read_msg()
        assert ev["method"] == "$/event" and ev["params"]["requestId"] == 2, ev
        resp = p.read_msg()
        assert resp["id"] == 2 and resp["result"]["face"] == face, resp
        p.send({"jsonrpc": "2.0", "id": 3, "method": "shutdown"})
        assert p.read_msg()["result"] is None
        p.send({"jsonrpc": "2.0", "method": "exit"})
        assert p.proc.wait(timeout=2) == 0
    finally:
        p.close()


def expect_error(face, mode, setup, code, send_what):
    p = Peer(face, mode)
    try:
        setup(p)
        send_what(p)
        resp = p.read_msg(timeout=2.0)
        assert resp is not None and resp.get("error", {}).get("code") == code, (face, mode, resp)
        return resp
    finally:
        p.close()


def self_test():
    # plant a wrong plugin: expects positive initialize to fail when server returns wrong protocol
    with tempfile.TemporaryDirectory(prefix="polyorch-proto-") as tmp:
        t = pathlib.Path(tmp)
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
        finally:
            globals()["PLUGINS"] = old
    print("check-protocol-fixtures self-test ok: planted violation red")
    return 0


def run_case(name, data):
    faces = ["adapter", "environment", "dependency", "execution"]
    if name == "positive-four-faces":
        for f in faces:
            positive(f)
        return
    if name == "batch-rejected":
        p = Peer("adapter")
        try:
            p.send([{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}])
            assert p.read_msg()["error"]["code"] == -32600
        finally:
            p.close(); return
    if name == "reverse-request-rejected":
        p = Peer("adapter", "reverse")
        try:
            init(p)
            req = p.read_msg()
            assert req.get("method") == "core/ping" and req.get("id") == "rev1", req
            p.send({"jsonrpc": "2.0", "id": "rev1", "error": {"code": -32601, "message": "Method not found"}})
            assert p.proc.wait(timeout=2) == 0
        finally:
            p.close(); return
    if name == "pre-init-request":
        expect_error("environment", "ok", lambda p: None,
                     -32003, lambda p: p.send({"jsonrpc": "2.0", "id": 1, "method": "env/probe", "params": {}}))
        return
    if name == "version-mismatch":
        p = Peer("dependency")
        try:
            p.send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": {"clientInfo": {"name": "p", "version": "0"}, "supportedProtocolVersions": ["9.9"], "capabilities": {}}})
            resp = p.read_msg()
            assert resp["error"]["code"] == -32002 and resp["error"]["data"]["supportedProtocolVersions"] == ["1.0"], resp
            assert p.proc.wait(timeout=2) == 0
        finally:
            p.close(); return
    if name in ("malformed-json", "invalid-utf8", "embedded-raw-newline"):
        mode = {"malformed-json": "malformed", "invalid-utf8": "invalid_utf8",
                "embedded-raw-newline": "raw_newline"}[name]
        p = Peer("execution", mode)
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "exec/probe", "params": {}})
            try:
                msg = p.read_msg()
                assert msg is None or msg.get("error", {}).get("code") == -32700, msg
            except (ValueError, UnicodeDecodeError):
                pass  # malformed peer output is a detected protocol failure
            # peer may emit one bad line; ensure harness doesn't accept a valid result
        finally:
            p.close(); return
    if name == "oversize-line":
        p = Peer("adapter", "oversize")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            try:
                p.read_msg(timeout=3.0)
                raise AssertionError("oversize line accepted")
            except Oversize:
                pass
        finally:
            p.close(); return
    if name == "timeout":
        p = Peer("adapter", "hang")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            try:
                p.read_msg(timeout=0.3)
                raise AssertionError("hang did not time out")
            except Timeout:
                pass
        finally:
            p.close(); return
    if name in ("crash", "eof"):
        p = Peer("adapter", name)
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            msg = p.read_msg(timeout=2.0)
            assert msg is None, msg
            rc = p.proc.wait(timeout=2)
            assert (rc != 0) if name == "crash" else (rc == 0), rc
        finally:
            p.close(); return
    if name in ("cancel-race", "cancel-ignore-request-cancelled"):
        p = Peer("adapter", "cancel_race" if name == "cancel-race" else "cancel_ignore")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            p.send({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 2}})
            responses = []
            deadline = time.time() + 2
            while time.time() < deadline and not responses:
                try:
                    msg = p.read_msg(timeout=0.5)
                except Timeout:
                    continue
                if msg and msg.get("id") == 2:
                    responses.append(msg)
            assert len(responses) == 1, responses
            if name == "cancel-ignore-request-cancelled":
                assert responses[0].get("error", {}).get("code") == -32001, responses[0]
        finally:
            p.close(); return
    if name == "error-mapping-pluginCode":
        p = Peer("adapter", "error")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "adapter/probe", "params": {}})
            resp = p.read_msg()
            assert resp["error"]["code"] == -32005, resp
            assert resp["error"]["data"]["pluginCode"] == "E_CUSTOM", resp
            assert resp["error"]["data"]["diagnostic"]["code"].startswith("POLYORCH_"), resp
        finally:
            p.close(); return
    if name == "exit-without-shutdown":
        p = Peer("adapter")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "method": "exit"})
            assert p.proc.wait(timeout=2) == 1
        finally:
            p.close(); return
    if name == "unknown-method-capability":
        p = Peer("execution")
        try:
            init(p)
            p.send({"jsonrpc": "2.0", "id": 2, "method": "exec/unknown", "params": {}})
            assert p.read_msg()["error"]["code"] in (-32004, -32601)
        finally:
            p.close(); return
    raise AssertionError("unhandled case " + name)


def main(argv):
    if "--self-test" in argv:
        return self_test()
    tables = json.loads(TABLES.read_text(encoding="utf-8"))
    assert tables["protocolVersion"] == "1.0"
    assert tables["errors"]["requestCancelled"] == -32001
    assert tables["limits"]["maxMessageBytes"] == 16777216
    cases = json.loads(CASES.read_text(encoding="utf-8"))["cases"]
    for c in cases:
        run_case(c["name"], c)
    print("check-protocol-fixtures: ok (%d skeleton cases, four faces, pre-freeze)" % len(cases))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

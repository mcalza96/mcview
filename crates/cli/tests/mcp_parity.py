#!/usr/bin/env python3
"""MCP parity harness (T-RUST-08): speaks stdio JSON-RPC to BOTH servers —
the Python oracle (`python3 mcview.py --mcp`) and the Rust binary
(`mcview --mcp`) — over the same fixture project, and compares the parsed
responses case by case.

Normalisation, and only this:
- `_seconds` is stripped (it is a wall-clock measurement, different by
  construction on every call, on either server).
- An `isError` result compares by its first line only: the Python side
  appends a traceback tail that no other implementation can reproduce.
- The `mcview_status` level listing is compared sorted by name: Python
  sorts by file over a set, so ties follow the process hash seed.
- Floats compare with relative tolerance 1e-9 and are COUNTED when they
  differ at all (`EQUAL~float`): Python sums in dict/set iteration order
  (hash-seed dependent even between two Python processes), Rust in sorted
  order, so last-ulp wobble in PageRank-derived percentages is expected.

Every other difference is a FAIL, unless the case is declared a DELTA
below with its reason (`--` in the output). Exit 0 only with no FAIL.

Usage: python3 -B crates/cli/tests/mcp_parity.py [--transcript PATH]
"""
from __future__ import annotations

import json
import os
import select
import subprocess
import sys
import tempfile
import time

# crates/cli/tests/ -> repo root (parents[3]). This file lives under crates/
# on purpose: the root mcview.toml excludes crates/ from the Python project,
# and a new .py under selfcheck/ would tie-break check_view's largest-module
# pick onto Selfcheck (mass 0 there) and redden the gate.
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
RUST_BIN = os.environ.get("MCVIEW_RUST_BIN") or os.path.join(REPO, "target", "debug", "mcview")


def build_fixture(root: str) -> None:
    os.makedirs(os.path.join(root, "app"))
    with open(os.path.join(root, "mcview.toml"), "w") as fh:
        fh.write(
            '[project]\nname = "mini"\nroot = "."\n\n'
            '[roots]\ndirs = ["app/"]\nproduct_dirs = ["app/"]\n\n'
            '[modules]\n"App" = ["app/"]\n\n'
            '[[locks]]\nname = "no-bypass"\nsrc = "a"\ndst = "c"\ncannot_reach = "c"\n\n'
            '[[locks]]\nname = "must-cross-b"\nsrc = "a"\ndst = "c"\ncrosses = "b"\n'
        )
    files = {
        "main.py": "def main():\n    helper()\n    return 1\n\ndef helper():\n    return 2\n",
        "tool.py": "VALUE = 1\n",
        "a.py": "def a():\n    b()\n    return 1\n",
        "b.py": "def b():\n    c()\n    return 2\n",
        "c.py": "def c():\n    return 3\n",
        "dup.py": (
            "def f1():\n    x = 1\n    y = x + 2\n    z = y * 3\n    return z + x\n\n"
            "def f2():\n    x = 1\n    y = x + 2\n    z = y * 3\n    return z + x\n"
        ),
    }
    for name, text in files.items():
        with open(os.path.join(root, "app", name), "w") as fh:
            fh.write(text)


class Server:
    def __init__(self, argv, cwd, transcript):
        self.proc = subprocess.Popen(
            argv, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True, bufsize=1,
        )
        self.transcript = transcript
        self.label = argv[0].split("/")[-1]

    def send_raw(self, line: str) -> None:
        if self.transcript is not None:
            self.transcript.write(f">>> {self.label} {line}\n")
        self.proc.stdin.write(line + "\n")
        self.proc.stdin.flush()

    def read_resp(self, timeout=90):
        fd = self.proc.stdout.fileno()
        ready, _, _ = select.select([fd], [], [], timeout)
        if not ready:
            raise TimeoutError(f"no response from {self.label} within {timeout}s")
        line = self.proc.stdout.readline()
        if not line:
            err = self.proc.stderr.read() if self.proc.poll() is not None else ""
            raise RuntimeError(f"{self.label} closed stdout; stderr: {err[:2000]}")
        if self.transcript is not None:
            self.transcript.write(f"<<< {self.label} {line}")
        return json.loads(line)

    def close(self):
        try:
            self.proc.stdin.close()
        except BrokenPipeError:
            pass
        self.proc.wait(timeout=10)


def call(cid, name, arguments=None):
    msg = {"jsonrpc": "2.0", "id": cid, "method": "tools/call",
           "params": {"name": name, "arguments": arguments if arguments is not None else {}}}
    return json.dumps(msg)


def normalize(resp, sort_status_symbols=False):
    """Parsed-response comparison form (see module docstring)."""
    resp = json.loads(json.dumps(resp))
    result = resp.get("result")
    if isinstance(result, dict) and "content" in result:
        texts = [c.get("text", "") for c in result["content"] if c.get("type") == "text"]
        if result.get("isError"):
            first = texts[0].splitlines()[0] if texts and texts[0] else ""
            return {"isError_first_line": first}
        if len(texts) == 1:
            try:
                payload = json.loads(texts[0])
            except ValueError:
                return resp
            if isinstance(payload, dict):
                payload.pop("_seconds", None)
                if sort_status_symbols and isinstance(payload.get("symbols"), list):
                    payload["symbols"] = sorted(
                        payload["symbols"], key=lambda s: (s.get("name", ""), s.get("loc", "")))
            resp["result"] = {"payload": payload}
    return resp


import math


def deep_compare(a, b, path="$", float_diffs=None):
    """Structural equality; floats within rel tol 1e-9 count as float diffs."""
    if isinstance(a, bool) or isinstance(b, bool):
        return a is b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if a == b:
            return True
        if isinstance(a, float) or isinstance(b, float):
            if math.isclose(float(a), float(b), rel_tol=1e-9, abs_tol=1e-15):
                if float_diffs is not None:
                    float_diffs.append(path)
                return True
        return False
    if isinstance(a, dict) and isinstance(b, dict):
        if set(a) != set(b):
            return False
        return all(deep_compare(a[k], b[k], f"{path}.{k}", float_diffs) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(
            deep_compare(x, y, f"{path}[{i}]", float_diffs) for i, (x, y) in enumerate(zip(a, b)))
    return a == b


def diff_summary(a, b) -> str:
    """Top-level payload keys that differ (for DELTA reporting)."""
    def payload(r):
        res = r.get("result") or {}
        if "payload" in res:
            return res["payload"]
        return res
    pa, pb = payload(a), payload(b)
    if not isinstance(pa, dict) or not isinstance(pb, dict):
        return f"py={json.dumps(pa)[:200]} rust={json.dumps(pb)[:200]}"
    parts = []
    for k in sorted(set(pa) | set(pb)):
        if k not in pa:
            parts.append(f"only-rust:{k}")
        elif k not in pb:
            parts.append(f"only-py:{k}")
        elif pa[k] != pb[k]:
            parts.append(f"differs:{k} py={json.dumps(pa[k])[:160]} rust={json.dumps(pb[k])[:160]}")
    return "; ".join(parts) or "(deep-equal after normalisation)"


class Case:
    def __init__(self, name, sends, expect="equal", note="", session="main",
                 sort_status=False, pre=None):
        self.name = name
        self.sends = sends          # raw lines; responses expected == n_responses
        self.expect = expect
        self.note = note
        self.session = session
        self.sort_status = sort_status
        self.pre = pre              # callable(fixture_root) run before sending


def main() -> int:
    transcript_path = None
    if "--transcript" in sys.argv:
        transcript_path = sys.argv[sys.argv.index("--transcript") + 1]
    transcript = open(transcript_path, "w") if transcript_path else None

    if not os.path.exists(RUST_BIN):
        print(f"building Rust binary: cargo build -p mcview-cli (missing {RUST_BIN})")
        subprocess.run(["cargo", "build", "-p", "mcview-cli"], cwd=REPO, check=True)

    queue = []
    def C(name, sends, **kw):
        queue.append(Case(name, sends, **kw))

    C("initialize", [json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})])
    C("tools/list", [json.dumps({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})])
    C("unknown method", [json.dumps({"jsonrpc": "2.0", "id": 90, "method": "bogus/method"})])
    C("unknown-method notification then tools/list",
      [json.dumps({"jsonrpc": "2.0", "method": "bogus/method"}),
       json.dumps({"jsonrpc": "2.0", "id": 91, "method": "tools/list"})])
    C("garbage+blank lines skipped, then map",
      ["not json at all", "", call(5, "mcview_map")])
    C("map", [call(6, "mcview_map")])
    C("map limit=2", [call(7, "mcview_map", {"limit": 2})])
    C("map limit invalid -> isError first line", [call(8, "mcview_map", {"limit": "x"})])
    C("status census", [call(9, "mcview_status")])
    C("status level (order-normalised)", [call(10, "mcview_status", {"level": "ALIVE_PRODUCT"})],
      sort_status=True)
    C("status unknown level", [call(11, "mcview_status", {"level": "BOGUS"})], sort_status=True)
    C("orient main flow=false", [call(12, "mcview_orient", {"target": "main", "flow": False})])
    C("orient App flow=false", [call(13, "mcview_orient", {"target": "App", "flow": False})])
    C("orient unresolved", [call(14, "mcview_orient", {"target": "nope-xyz", "flow": False})])
    C("orient missing target -> KeyError first line", [call(15, "mcview_orient", {})])
    C("orient target=5 -> AttributeError first line",
      [call(16, "mcview_orient", {"target": 5})])
    C("orient default flow", [call(17, "mcview_orient", {"target": "main"})],
      expect="delta", note="Python adds the `flow` view (views/flow.py, not ported in T-RUST-07); Rust omits the key")
    C("orient f1 twins=false flow=false",
      [call(18, "mcview_orient", {"target": "f1", "flow": False})])
    C("orient f1 twins=true flow=false",
      [call(19, "mcview_orient", {"target": "f1", "flow": False, "twins": True})],
      expect="delta", note="Python lists the f1/f2 clone group; Rust extract carries no skeletons for .py files (the delta T-RUST-07 already declares for REDUNDANCY), so duplicates=[]")
    C("process main", [call(20, "mcview_process", {"target": "main"})])
    C("process main runtime=true", [call(21, "mcview_process", {"target": "main", "runtime": True})])
    C("process main all=true", [call(22, "mcview_process", {"target": "main", "all": True})])
    C("process main all+runtime", [call(23, "mcview_process", {"target": "main", "all": True, "runtime": True})])
    C("process main to=helper", [call(24, "mcview_process", {"target": "main", "to": "helper"})])
    C("process all+to", [call(25, "mcview_process", {"target": "main", "all": True, "to": "helper"})])
    C("process a (chain)", [call(26, "mcview_process", {"target": "a"})])
    C("process missing target -> KeyError first line", [call(27, "mcview_process", {})])
    C("process cross-repo target",
      [call(28, "mcview_process", {"target": "mini\u25b8a"})],
      expect="delta", note="Python weaves the workspace for «project▸target» (here it answers «must be «project▸target». Projects: principal»); the Rust weave does not exist (T-RUST-07 excludes it), so the target does not resolve")
    C("blueprint", [call(29, "mcview_blueprint")])
    C("seams undeclared", [call(30, "mcview_seams")])
    C("seams workspace=true -> TypeError first line",
      [call(31, "mcview_seams", {"workspace": True})],
      note="the Python oracle unpacks a list into the result dict and dies; first line reproduced")
    C("locks verify (declared)", [call(32, "mcview_locks")])
    C("locks propose a->c", [call(33, "mcview_locks", {"from": "a", "to": "c"})])
    C("locks propose c->a (no path)", [call(34, "mcview_locks", {"from": "c", "to": "a"})])
    C("route without workspace file", [call(35, "mcview_route")])
    C("exists", [call(36, "mcview_exists", {"content": "def helper():\n    return 2\n"})],
      expect="delta", note="mcview_exists (graph/index.py) not ported; Rust returns the not-ported stub")
    C("diff in non-git fixture", [call(37, "mcview_diff", {"ref": "HEAD"})],
      expect="delta", note="mcview_diff not ported (snapshot building out of the T-RUST-07 cut); Rust returns the not-ported stub")
    C("init", [call(38, "mcview_init", {})],
      expect="delta", note="mcview_init is a write tool and stays out of this ticket; Rust returns the not-ported stub")
    C("unknown tool", [call(39, "nope")])
    C("tools/call without params",
      [json.dumps({"jsonrpc": "2.0", "id": 40, "method": "tools/call"})])

    def rename_fixture(root):
        p = os.path.join(root, "mcview.toml")
        text = open(p).read().replace('name = "mini"', 'name = "mini2"')
        open(p, "w").write(text)
        time.sleep(0.05)

    C("status before toml edit (cache warm)", [call(41, "mcview_status")])
    C("status after toml edit (cache invalidated by mtime)",
      [call(42, "mcview_status")], pre=rename_fixture)

    def write_workspace(root):
        with open(os.path.join(root, "mcview.workspace.toml"), "w") as fh:
            fh.write('[[routes]]\nname = "r1"\nsrc = "a"\ndst = "c"\n')

    C("route list (workspace file present)", [call(43, "mcview_route")], pre=write_workspace)
    C("route unknown name", [call(44, "mcview_route", {"name": "nope"})])
    C("route known name", [call(45, "mcview_route", {"name": "r1"})],
      expect="delta", note="route tracing needs the workspace weave (graph/weave.py + views/route.py), not ported; Rust returns the not-ported stub")

    fixture = tempfile.mkdtemp(prefix="mcp-parity-")
    elsewhere = tempfile.mkdtemp(prefix="mcp-parity-elsewhere-")
    build_fixture(fixture)
    print(f"fixture: {fixture}")

    sessions = {}
    def get_session(which):
        if which not in sessions:
            cwd = fixture if which == "main" else elsewhere
            # projectPath cases run from an empty cwd; main ones from the fixture.
            if which == "elsewhere":
                cwd = elsewhere
            py = Server([sys.executable, "-B", os.path.join(REPO, "mcview.py"), "--mcp"], cwd, transcript)
            rs = Server([RUST_BIN, "--mcp"], cwd, transcript)
            sessions[which] = (py, rs)
        return sessions[which]

    fails = deltas = equals = float_cases = 0
    for case in queue:
        py, rs = get_session(case.session)
        if case.pre:
            case.pre(fixture)
        py_resps, rs_resps = [], []
        for line in case.sends:
            py.send_raw(line)
            rs.send_raw(line)
        # Responses expected: every send except raw garbage/blank/notification lines.
        expected = 0
        for line in case.sends:
            s = line.strip()
            if not s:
                continue
            try:
                msg = json.loads(s)
            except ValueError:
                continue
            if isinstance(msg, dict) and msg.get("method") and "id" not in msg and msg.get("method") not in ("initialize", "tools/list", "tools/call"):
                continue
            expected += 1
        for _ in range(expected):
            py_resps.append(normalize(py.read_resp(), case.sort_status))
            rs_resps.append(normalize(rs.read_resp(), case.sort_status))
        fdiffs = []
        tolerant = len(py_resps) == len(rs_resps) and all(
            deep_compare(a, b, float_diffs=fdiffs) for a, b in zip(py_resps, rs_resps))
        if py_resps == rs_resps:
            equals += 1
            print(f"EQUAL {case.name}")
        elif tolerant and case.expect != "delta":
            equals += 1
            float_cases += 1
            print(f"EQUAL~float {case.name} ({len(fdiffs)} float field(s) within 1e-9 rel, e.g. {fdiffs[:3]})")
        elif case.expect == "delta":
            deltas += 1
            detail = "; ".join(diff_summary(a, b) for a, b in zip(py_resps, rs_resps))
            print(f"DELTA {case.name} -- {case.note} || {detail}")
        else:
            fails += 1
            print(f"FAIL  {case.name}")
            for a, b in zip(py_resps, rs_resps):
                print(f"  py  : {json.dumps(a)[:600]}")
                print(f"  rust: {json.dumps(b)[:600]}")

    # Second session: servers started in an empty directory.
    py2, rs2 = get_session("elsewhere")
    extra = [
        ("map via projectPath from empty cwd", [call(50, "mcview_map", {"projectPath": fixture})]),
        ("map without config (missing-config payload)", [call(51, "mcview_map")]),
        ("unknown tool without config (config resolves first)", [call(52, "nope")]),
    ]
    for name, sends in extra:
        for line in sends:
            py2.send_raw(line)
            rs2.send_raw(line)
        a = normalize(py2.read_resp())
        b = normalize(rs2.read_resp())
        if a == b:
            equals += 1
            print(f"EQUAL {name}")
        elif deep_compare(a, b):
            equals += 1
            float_cases += 1
            print(f"EQUAL~float {name} (float fields within 1e-9 rel)")
        else:
            fails += 1
            print(f"FAIL  {name}")
            print(f"  py  : {json.dumps(a)[:600]}")
            print(f"  rust: {json.dumps(b)[:600]}")

    for py, rs in sessions.values():
        py.close()
        rs.close()
    if transcript is not None:
        transcript.close()
        print(f"transcript: {transcript_path}")

    print(f"RESULT equal={equals} (of which float-tolerant={float_cases}) delta={deltas} fail={fails}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())

"""Offline acceptance checks for review (cargo build --locked first)."""
import json
import os
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(__file__).resolve().parents[1]
binary = root / "target/debug/pcb-agent"
snapshot = root / "evidence/before.json"
baseline = json.loads(snapshot.read_text())
barriers = {goal: threading.Barrier(2, timeout=5) for goal in ("live", "snapshot")}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        data = json.loads(request["messages"][1]["content"])
        if "tools" in data:
            goal = data["goal"]
            if goal == "bad plan":
                reply = json.dumps({"tasks": [{"tool": "route", "goal": "must not run"}]})
            elif goal == "partial":
                assert "board" not in data["tools"] and "drc" not in data["tools"]
                reply = json.dumps({"tasks": [{"tool": "docs", "goal": goal, "query": "absent"}]})
            else:
                assert "board" in data["tools"] and "drc" in data["tools"]
                reply = json.dumps({"tasks": [
                    {"tool": "docs", "goal": goal, "query": "vin"},
                    {"tool": "drc", "goal": goal},
                ]})
        elif "reports" in data:
            if data["goal"] != "partial":
                assert data["baseline"]["drc_item_count"] == len(baseline["drc"])
            reply = "MOCK: 审查结果不是生产验收"
        else:
            task = data["task"]
            if task["goal"] in barriers:
                barriers[task["goal"]].wait()
            if task["tool"] == "drc":
                assert data["data"] == baseline["drc"]
            reply = json.dumps({"findings": [], "evidence": [], "unknowns": []})
        body = json.dumps({"choices": [{"message": {"content": reply}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with tempfile.TemporaryDirectory() as tmp:
    directory = Path(tmp)
    (directory / "sample.md").write_text("Notes\nVIN capacitor footprint\n")
    (directory / "z-last.txt").write_text("VIN later file\n")
    (directory / "audit.json").write_text(json.dumps(baseline))
    bad = directory / "bad.json"
    bad.write_text('{"board": {}, "drc": []}')
    cli = directory / "eda"
    cli.write_text("""#!/usr/bin/env python3
import json, sys
from pathlib import Path
assert json.loads(sys.argv[sys.argv.index('--args')+1])['action'] == 'audit'
with open('calls', 'a') as f:
    f.write('audit\\n')
print(json.dumps(dict(ok=True,value=json.loads(Path('audit.json').read_text()))))
""")
    cli.chmod(0o700)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(os.environ, PCB_API_KEY="", PCB_MODEL="mock", PCB_PROVIDER="api",
               PCB_DOCS=tmp, PCB_SESSION="test", EDA_CLI=str(cli), PCB_JOBS="2",
               PCB_URL=f"http://127.0.0.1:{server.server_port}/chat/completions")

    def review(*args):
        return json.loads(subprocess.check_output([binary, "review", *args],
                          cwd=tmp, env=env, timeout=15, text=True))

    live = review("live")
    assert live["mode"] == "live_eda" and live["audit"]["source"] == "live_eda"
    assert live["status"] == "collected"
    assert live["audit"]["data"] == baseline
    assert (directory / "calls").read_text() == "audit\n"
    hits = live["tasks"][0]["document_hits"]
    assert [(h["file"], h["line"]) for h in hits] == [("sample.md", 2), ("z-last.txt", 1)]
    assert live["model_summary"].startswith("MOCK")

    replay = review("--snapshot", str(snapshot), "snapshot")
    assert replay["audit"]["source"] == "snapshot"
    assert replay["audit"]["data"] == baseline
    assert (directory / "calls").read_text() == "audit\n"

    partial = review("--snapshot", str(bad), "partial")
    assert partial["status"] == "partial" and partial["audit"]["status"] == "unavailable"
    assert partial["tasks"][0]["status"] == "no_hits" and partial["limitations"]

    invalid = review("--snapshot", str(snapshot), "bad plan")
    assert invalid["status"] == "partial" and invalid["tasks"] == []
    assert invalid["model_summary"] is None
    assert (directory / "calls").read_text() == "audit\n"
    server.shutdown()
    print("PASS review: live single audit, parallel research, citations, replay, partial evidence and invalid plan")

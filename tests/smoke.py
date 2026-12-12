"""Offline integration checks. Run after cargo build."""
import json
import os
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

binary = Path("target/debug/pcb-agent").resolve()
tasks = [
    dict(tool="board", goal="U3"),
    dict(tool="board", goal="C1"),
    dict(tool="drc", goal="DRC"),
    dict(tool="docs", goal="datasheet", query="VIN"),
]
workers = threading.Barrier(4, timeout=8)


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        data = json.loads(request["messages"][1]["content"])
        if "tools" in data:
            reply = json.dumps(dict(tasks=tasks))
        elif "reports" in data:
            reply = json.dumps([r["result"] for r in data["reports"]])
        else:
            workers.wait()
            reply = json.dumps(data["data"])
        body = json.dumps({"choices": [{"message": {"content": reply}}]}).encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(body)


with tempfile.TemporaryDirectory() as tmp:
    directory = Path(tmp)
    (directory / "sample.md").write_text("VIN near C1")
    cli = directory / "cli"
    cli.write_text("""#!/usr/bin/env python3
import sys, time, json, os, re
code = sys.argv[-1]
if 'setTimeout' in code:
    result = {'id': int(re.search(r'id:(\\d+)',code)[1])}
else:
    os.mkdir('busy')
    time.sleep(.08)
    result = ['violation'] if json.loads(sys.argv[sys.argv.index('--args')+1])['action']=='drc' else {'parts':['C1','U3']}
    with open('calls','a') as f:
        print(result,file=f)
    os.rmdir('busy')
print(json.dumps(dict(ok=True,value=result)))
""")
    cli.chmod(0o700)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(os.environ, PCB_API_KEY="", PCB_MODEL="mock", PCB_DOCS=tmp,
               PCB_SESSION="test", EDA_CLI=str(cli), PCB_JOBS="4",
               PCB_URL=f"http://127.0.0.1:{server.server_port}/chat/completions")
    def run(*args):
        return subprocess.check_output([binary,*args], cwd=tmp,env=env,timeout=15,text=True)
    results = json.loads(run("ask","check"))
    assert results[0] == results[1] == {"parts":["C1","U3"]}
    assert results[2] == ["violation"]
    assert results[3][0]["line"] == 1
    assert len((directory/"calls").read_text().splitlines()) == 2
    probes = [json.loads(line) for line in run("probe").splitlines()]
    assert [p["requests"] for p in probes] == [1,2,4,8]
    for p in probes:
        assert [r["id"] for r in p["results"]] == list(range(p["requests"]))
    server.shutdown()
    print("PASS parallel research, coalescing, exclusive CLI, probe IDs")

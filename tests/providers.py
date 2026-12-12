"""Exercise all provider command lines without accounts or network."""
import os
from pathlib import Path
import subprocess
import tempfile

binary = Path("target/debug/pcb-agent").resolve()
with tempfile.TemporaryDirectory() as tmp:
    for name, program, login in [
        ("gpt", "codex", "login"),
        ("claude", "claude", "auth login"),
        ("dsh", "dsh", "web"),
    ]:
        cli = Path(tmp) / program
        cli.write_text('''#!/usr/bin/env python3
import sys, os, json
assert "PCB_API_KEY" not in os.environ
args = sys.argv[1:]
if " ".join(args) == os.environ["EXPECTED"]:
    print("login called")
    sys.exit()
if args[:2] == ["--profile","headless"]:
    prompt = args[2]
else:
    assert args[0] in ["exec","-p"]
    prompt = sys.stdin.read()
data = json.loads(prompt.splitlines()[-1])
if "reports" in data:
    assert data["reports"][0]["result"]["findings"] == ["ok"]
    print("merged")
elif "tools" in data:
    print('{"tasks":[{"goal":"demo","tool":"reason"}]}')
else:
    print('{"findings":["ok"]}')
''')
        cli.chmod(0o700)
        env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
                   PCB_PROVIDER=name, EXPECTED=login, PCB_API_KEY="fixture")
        for key in ["PCB_URL", "PCB_MODEL", "PCB_SESSION", "PCB_DOCS"]:
            env.pop(key, None)
        for args, expected in [(["login", name], "login called"), (["ask", "demo"], "merged")]:
            assert subprocess.check_output([binary, *args], env=env, text=True).strip() == expected
        if name == "gpt":
            assert subprocess.check_output(
                [binary, "login", "gpt", "--device-auth"],
                env=dict(env, EXPECTED="login --device-auth"), text=True,
            ).strip() == "login called"
        else:
            assert subprocess.run([binary, "login", name, "--device-auth"],
                                  env=env, capture_output=True).returncode != 0
        print("PASS", name)

"""Check the real 4.1.128 captures without starting the editor."""
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1] / "evidence"
before, after = [json.loads((root / name).read_text()) for name in
                 ("before.json", "reopened.json")]
assert before["board"]["doc"]["uuid"] == after["board"]["doc"]["uuid"]
original, = before["board"]["parts"]
moved, = after["board"]["parts"]
assert original["ref"] == "C1" and original["x"] == 500
assert moved == dict(original, x=550)
for snapshot in [before, after]:
    assert "Clearance Error" in json.dumps(snapshot["drc"])
print("PASS C1 persisted, unrelated clearance violation retained")

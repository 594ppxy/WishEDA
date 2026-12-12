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


def capture(name):
    return json.loads((root / (name + ".json")).read_text())


layout = capture("layout")
assert layout["result"]["job"]["state"] == "completed"
assert layout["submission"]["before"]["board"]["parts"][0]["x"] != layout["result"]["after"]["board"]["parts"][0]["x"]
failure = capture("no-outline")["result"]["job"]
assert failure["state"] == "failed" and "BOARD_OUTLINE" in failure["error"]["message"]
route = capture("route")
assert route["result"]["job"]["state"] == "completed"
assert [g["count"] for g in route["submission"]["before"]["drc"]] == [1, 4]
assert [g["count"] for g in route["result"]["after"]["drc"]] == [1, 2]
assert {line["net"] for line in capture("tracks")["value"]} == {"A", "B", "SIGNAL"}
print("PASS layout, missing outline, route and DRC readback")

opt = capture("optimize")
assert len(opt["trials"][0]["added"]) == 2
assert opt["trials"][1]["added"] == []
assert opt["trials"][1]["distance"] == 60
reject = capture("rejected")
assert len(reject["trials"]) == 9 and all(t["added"] for t in reject["trials"])
assert opt["selected"] == reject["original"] == reject["selected"]
assert capture("restored")["board"]["parts"] == [reject["original"]]
print("PASS rejected collision, alternative selected, all-invalid position restored")

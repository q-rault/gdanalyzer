"""Makes data/engine-<version>.json, what gdanalyzer needs from Godot's
extension_api.json (godot --headless --dump-extension-api).

    python3 scripts/slim_api.py extension_api.json data/engine-4.7.2.json
"""
import json
import sys

api = json.load(open(sys.argv[1]))
out = {"version": "{major}.{minor}.{patch}".format(**api["header"]["version"]) if "version" in api["header"] else api["header"]["version_full_name"]}
out["operators"] = []
for b in api["builtin_classes"]:
    for op in b.get("operators", []):
        out["operators"].append([b["name"], op["name"], op.get("right_type", ""), op["return_type"]])
out["classes"] = {c["name"]: c.get("inherits", "") for c in api["classes"]}
out["singletons"] = [s["name"] for s in api["singletons"]]
out["global_constants"] = {c["name"]: c["value"] for c in api["global_constants"]}
out["global_enums"] = {}
for e in api["global_enums"]:
    out["global_enums"][e["name"]] = {v["name"]: v["value"] for v in e["values"]}
out["utility_functions"] = {f["name"]: f.get("return_type", "void") for f in api["utility_functions"]}
json.dump(out, open(sys.argv[2], "w"), separators=(",", ":"), sort_keys=True)

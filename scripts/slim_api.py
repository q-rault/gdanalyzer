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
out["classes"] = {}
for c in api["classes"]:
    out["classes"][c["name"]] = {
        "inherits": c.get("inherits", ""),
        "instantiable": c.get("is_instantiable", False),
        "methods": {m["name"]: [m.get("return_value", {}).get("type", "void"), m.get("is_static", False), len(m.get("arguments", [])), m.get("is_vararg", False)] for m in c.get("methods", [])},
        "properties": {p["name"]: p["type"] for p in c.get("properties", [])},
        "signals": [s["name"] for s in c.get("signals", [])],
        "constants": {k["name"]: k["value"] for k in c.get("constants", [])},
        "enums": {e["name"]: {v["name"]: v["value"] for v in e["values"]} for e in c.get("enums", [])},
    }
out["builtins"] = {}
for b in api["builtin_classes"]:
    out["builtins"][b["name"]] = {
        "methods": {m["name"]: [m.get("return_type", "void"), m.get("is_static", False)] for m in b.get("methods", [])},
        "members": {m["name"]: m["type"] for m in b.get("members", [])},
        "constants": {k["name"]: k["type"] for k in b.get("constants", [])},
        "enums": {e["name"]: {v["name"]: v["value"] for v in e["values"]} for e in b.get("enums", [])},
    }
out["singletons"] = [s["name"] for s in api["singletons"]]
out["global_constants"] = {c["name"]: c["value"] for c in api["global_constants"]}
out["global_enums"] = {}
for e in api["global_enums"]:
    out["global_enums"][e["name"]] = {v["name"]: v["value"] for v in e["values"]}
out["utility_functions"] = {f["name"]: f.get("return_type", "void") for f in api["utility_functions"]}
json.dump(out, open(sys.argv[2], "w"), separators=(",", ":"), sort_keys=True)

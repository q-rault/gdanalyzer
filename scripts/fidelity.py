#!/usr/bin/env python3
"""Writes docs/fidelity.json: how close gdanalyzer is to Godot, from the
JSON totals of the benches (scripts/differential.py and scripts/mutate.py
with --json). The weekly differential workflow runs it and opens a PR; the
GDSuite docs' "How close to Godot" page is generated from the file.

    scripts/fidelity.py --errors d.json --warnings w.json --mutations m.json [--coverage c.json]
"""

import argparse
import datetime
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--errors", type=Path, required=True,
                        help="differential.py --json, the projects' own settings")
    parser.add_argument("--warnings", type=Path, required=True,
                        help="differential.py --all-warnings --json")
    parser.add_argument("--mutations", type=Path, required=True, help="mutate.py --json")
    parser.add_argument("--coverage", type=Path, help="differential.py --coverage-json")
    parser.add_argument("--out", type=Path, default=ROOT / "docs" / "fidelity.json")
    args = parser.parse_args()

    errors = json.loads(args.errors.read_text())
    warnings = json.loads(args.warnings.read_text())
    mutations = json.loads(args.mutations.read_text())
    version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    godot = re.match(r"[\d.]+\d", errors["godot"])
    fidelity = {
        "gdanalyzer": version,
        "godot": godot[0] if godot else errors["godot"],
        "date": datetime.date.today().isoformat(),
        "corpus": {"projects": errors["projects"], "scripts": errors["scripts"]},
        "errors": errors["errors"],
        "missed_errors": errors["missed_errors"][:10],
        "warnings": warnings["warnings"],
        "missed_warnings": warnings["missed_warnings"][:10],
        "mutations": {
            "rounds": mutations["rounds"],
            "by_mutation": mutations["by_mutation"],
            "godot_errors": mutations["mutated_lines_with_godot_error"],
            "found": mutations["found"],
            "same_message": mutations["same_message"],
            "false": mutations["false_errors"],
        },
    }
    if args.coverage:
        coverage = json.loads(args.coverage.read_text())
        # What gdanalyzer types: where it doesn't, it checks nothing.
        fidelity["types"] = {
            "expressions": coverage["expressions"],
            "expressions_typed": coverage["expressions_typed"],
            "expressions_typed_percent": coverage["expressions_typed_percent"],
            "scripts": coverage["scripts"],
            "scripts_fully_typed": coverage["scripts_fully_typed"],
            "scripts_fully_typed_percent": coverage["scripts_fully_typed_percent"],
            "unknown_by_kind": coverage["unknown_by_kind"][:10],
        }
    args.out.write_text(json.dumps(fidelity, indent=2) + "\n")
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()

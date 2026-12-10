set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

test:
    cargo test --quiet

check:
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked --quiet

# Godot's test suite, with the totals per category: `just conformance`, or
# `just conformance -v <filter>` to see the differences.
conformance *args:
    cargo run --release --quiet --bin conformance -- ../gdsyntax/tests/godot/4.8 {{args}}

# A dump of everything the lowering builds for the scripts under some
# folders (default: Godot's tests), to compare before and after a change:
# `just lowering-dump before.txt`, change, `just lowering-dump after.txt`.
lowering-dump out *folders="../gdsyntax/tests/godot":
    cargo run --release --quiet --bin lowering -- dump {{out}} {{folders}}

# gdanalyzer against Godot on real projects (scripts/differential.py): any
# error only gdanalyzer reports is a false error. `just differential
# ../my-game`, or `just differential --corpus` for scripts/corpus.json.
differential *args:
    python3 scripts/differential.py {{args}}

# The same, on copies of the projects with mistakes put in their scripts
# (scripts/mutate.py): `just mutate ../my-game`.
mutate *args:
    python3 scripts/mutate.py {{args}}

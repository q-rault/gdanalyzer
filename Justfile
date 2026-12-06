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
    cargo run --release --quiet --bin conformance -- ../gdsyntax/tests/godot/4.7 {{args}}

//! The type coverage of Godot projects: how many expressions gdanalyzer
//! types, and how many scripts it types completely (`coverage` module).
//! `scripts/differential.py --coverage-json` runs it on the corpus.
//!
//!     cargo run --release --example coverage -- PROJECT...
//!
//! Scripts in `addons/` are left out, as gdcompile leaves them out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gdanalyzer::coverage::type_coverage;
use gdanalyzer::project::Project;

fn scripts(dir: &Path, root: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // As gdcompile: hidden folders, and addons/, are not the project's.
        if name.starts_with('.') || (dir == root && name == "addons") {
            continue;
        }
        if path.is_dir() {
            // A nested project is its own.
            if path != root && path.join("project.godot").exists() {
                continue;
            }
            scripts(&path, root, found);
        } else if name.ends_with(".gd") {
            found.push(path);
        }
    }
}

fn main() {
    let projects: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let (mut script_count, mut complete, mut expressions, mut unknown) = (0, 0, 0, 0);
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for root in &projects {
        let project = Project::open(root);
        let mut found = Vec::new();
        scripts(root, root, &mut found);
        found.sort();
        for path in found {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let res = format!("res://{relative}");
            let Some(source) = project.source(&res) else {
                continue;
            };
            let (script, parsed) = project.analyze_source(&source, &res);
            if !parsed {
                continue;
            }
            let coverage = type_coverage(&script);
            script_count += 1;
            complete += usize::from(coverage.is_complete());
            expressions += coverage.expressions;
            unknown += coverage.unknown;
            for (kind, n) in coverage.unknown_by_kind {
                *by_kind.entry(kind).or_default() += n;
            }
        }
    }
    let mut kinds: Vec<_> = by_kind.into_iter().collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let percent = |part: usize, all: usize| {
        if all == 0 {
            100.0
        } else {
            (part as f64 * 1000.0 / all as f64).floor() / 10.0
        }
    };
    let out = serde_json::json!({
        "projects": projects.len(),
        "scripts": script_count,
        "scripts_fully_typed": complete,
        "scripts_fully_typed_percent": percent(complete, script_count),
        "expressions": expressions,
        "expressions_typed": expressions - unknown,
        "expressions_typed_percent": percent(expressions - unknown, expressions),
        "unknown_by_kind": kinds.iter().map(|(k, n)| serde_json::json!({"kind": k, "count": n})).collect::<Vec<_>>(),
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

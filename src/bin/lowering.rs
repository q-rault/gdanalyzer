//! Compares the tree lowered from gdsyntax with the one gdanalyzer's own
//! parser builds, script by script: structure, extents, errors, warnings.
//!
//!   cargo run --release --bin lowering -- <scripts folder> [-v] [filter]

use gdanalyzer::{dump, lower, parser::Parser};
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out)
        } else if p.extension().is_some_and(|x| x == "gd") {
            out.push(p)
        }
    }
}

struct Outcome {
    errors: Vec<(i32, String)>,
    warnings: Vec<String>,
    dump: Option<dump::Dump>,
}

fn outcome(mut p: Parser) -> Outcome {
    p.apply_pending_warnings();
    let errors = p.errors.iter().map(|e| (e.start_line, e.message.clone())).collect();
    let warnings = p.warnings.iter().map(|w| format!("{} {} {:?}", w.start_line, w.code, w.symbols)).collect();
    let dump = p.head.filter(|_| p.errors.is_empty()).map(|h| dump::dump(&p.tree, h));
    Outcome { errors, warnings, dump }
}

fn first_diff(a: &[String], b: &[String]) -> Option<String> {
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i), b.get(i));
        if x != y {
            return Some(format!("\n    parser:  {}\n    lowered: {}", x.map_or("<none>", |s| s), y.map_or("<none>", |s| s)));
        }
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let filter = args.iter().skip(1).find(|a| *a != "-v").cloned().unwrap_or_default();
    let mut files = vec![];
    walk(Path::new(&args[0]), &mut files);
    files.sort();
    let (mut same_tree, mut same_errors, mut compared) = (0, 0, 0);
    let (mut structure_diff, mut extents_diff, mut warnings_diff, mut errors_diff, mut panics) = (0, 0, 0, 0, 0);
    for f in files.iter().filter(|f| f.to_string_lossy().contains(&filter)) {
        let source = std::fs::read_to_string(f).unwrap_or_default();
        compared += 1;
        let name = f.strip_prefix(&args[0]).unwrap_or(f).display().to_string();
        let a = {
            let mut p = Parser::new(&source, "res://test.gd");
            p.parse();
            outcome(p)
        };
        let b = match std::panic::catch_unwind(|| outcome(lower::parse(&source, "res://test.gd"))) {
            Ok(b) => b,
            Err(e) => {
                panics += 1;
                let m = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                println!("PANIC {name}: {m}");
                continue;
            }
        };
        if !a.errors.is_empty() || !b.errors.is_empty() {
            if a.errors.first() == b.errors.first() {
                same_errors += 1;
            } else {
                errors_diff += 1;
                println!("ERRORS {name}\n    parser:  {:?}\n    lowered: {:?}", a.errors.first(), b.errors.first());
            }
            continue;
        }
        let (da, db) = (a.dump.unwrap(), b.dump.unwrap());
        let mut ok = true;
        if let Some(d) = first_diff(&da.structure, &db.structure) {
            structure_diff += 1;
            ok = false;
            println!("STRUCTURE {name}{d}");
            if verbose {
                for (x, y) in da.structure.iter().zip(&db.structure) {
                    println!("  {} {x}\n  {} {y}", if x == y { " " } else { "<" }, if x == y { " " } else { ">" });
                }
            }
        } else if let Some(d) = first_diff(&da.extents, &db.extents) {
            extents_diff += 1;
            ok = false;
            let i: usize = d.split('#').nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()).unwrap_or(0);
            println!("EXTENTS {name}{d}\n    node:    {}", da.structure.get(i).map_or("", |s| s.as_str()));
        }
        if let Some(d) = first_diff(&a.warnings, &b.warnings) {
            warnings_diff += 1;
            ok = false;
            println!("WARNINGS {name}{d}");
        }
        if ok {
            same_tree += 1;
        }
    }
    println!(
        "\n{compared} scripts: {same_tree} same tree, extents and warnings; {same_errors} same first error\n\
         differences: structure {structure_diff}, extents {extents_diff}, warnings {warnings_diff}, errors {errors_diff}, panics {panics}"
    );
}

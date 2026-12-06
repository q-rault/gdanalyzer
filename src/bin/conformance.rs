//! Runs Godot's GDScript tests (modules/gdscript/tests/scripts) and compares
//! what gdanalyzer reports with the expected output: the status line and the
//! errors or warnings, not what the scripts print when run.
//!
//!   cargo run --release --bin conformance -- <godot>/modules/gdscript/tests/scripts [-v] [--lower] [filter]

use std::collections::BTreeMap;
use std::path::Path;

fn expected_of(out: &str) -> String {
    let mut lines = out.lines();
    let mut status = lines.next().unwrap_or("").trim().to_string();
    // Runtime tests pass analysis: what happens when they run isn't compared.
    if status == "GDTEST_RUNTIME_ERROR" {
        status = "GDTEST_OK".into();
    }
    let mut result = format!("{status}\n");
    match status.as_str() {
        "GDTEST_PARSER_ERROR" => result += &format!("{}\n", lines.next().unwrap_or("")),
        "GDTEST_ANALYZER_ERROR" => {
            for l in lines.filter(|l| l.starts_with(">> ERROR")) {
                result += &format!("{l}\n");
            }
        }
        _ => {
            for l in lines.filter(|l| l.starts_with("~~ WARNING")) {
                result += &format!("{l}\n");
            }
        }
    }
    result
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(&args[0]);
    let verbose = args.iter().any(|a| a == "-v");
    // --lower: build the tree from gdsyntax's instead of gdanalyzer's parser.
    let lowered = args.iter().any(|a| a == "--lower");
    let filter = args.iter().skip(1).find(|a| !a.starts_with('-')).cloned().unwrap_or_default();
    // (passed, total) per category, and how the outcome compares when only
    // the status line is compared.
    let mut stats: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    // Godot registers every `class_name` of the test project as a global class.
    let mut globals = std::collections::HashSet::new();
    for entry in walk(root) {
        if entry.extension().is_some_and(|e| e == "gd") {
            for line in std::fs::read_to_string(&entry).unwrap_or_default().lines() {
                if let Some(rest) = line.strip_prefix("class_name ") {
                    globals.insert(rest.split_whitespace().next().unwrap_or("").to_string());
                }
            }
        }
    }
    gdanalyzer::analyzer::set_global_classes(globals);
    // Scripts Godot accepts but gdanalyzer rejects: what a checker must avoid.
    let mut false_errors = Vec::new();
    for top in ["parser", "analyzer", "runtime"] {
        for entry in walk(&root.join(top)) {
            let path = entry.to_string_lossy().to_string();
            if !path.ends_with(".gd") || path.ends_with(".notest.gd") || !path.contains(&filter) {
                continue;
            }
            let out_path = path.trim_end_matches(".gd").to_string() + ".out";
            let Ok(out) = std::fs::read_to_string(&out_path) else { continue };
            let source = std::fs::read_to_string(&path).unwrap();
            let rel = entry.strip_prefix(root).unwrap();
            let category = rel.parent().unwrap().to_string_lossy().to_string();
            let expected = expected_of(&out);
            let check = if lowered { gdanalyzer::check_like_godot_tests_lowered } else { gdanalyzer::check_like_godot_tests };
            let actual = std::panic::catch_unwind(|| check(&source, "res://test.gd"))
                .unwrap_or_else(|_| "PANIC\n".into());
            let pass = actual == expected;
            let status_pass = actual.lines().next() == expected.lines().next();
            if expected.starts_with("GDTEST_OK") && !actual.starts_with("GDTEST_OK") {
                false_errors.push(format!("{}: {}", rel.display(), actual.lines().nth(1).unwrap_or("")));
            }
            let s = stats.entry(category).or_default();
            s.1 += 1;
            if pass {
                s.0 += 1;
            }
            if status_pass {
                s.2 += 1;
            }
            if !pass && verbose {
                println!("--- {}\nexpected:\n{}actual:\n{}", rel.display(), expected, actual);
            }
        }
    }
    let (mut p, mut t, mut sp) = (0, 0, 0);
    println!("{:<22} {:>12} {:>16}", "category", "exact", "status only");
    for (c, (pass, total, status)) in &stats {
        println!("{:<22} {:>5}/{:<6} {:>8}/{:<6}", c, pass, total, status, total);
        p += pass;
        t += total;
        sp += status;
    }
    println!("{:<22} {:>5}/{:<6} {:>8}/{:<6}", "TOTAL", p, t, sp, t);
    println!("false errors (Godot OK, gdanalyzer error): {}", false_errors.len());
    for f in &false_errors {
        println!("  {f}");
    }
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

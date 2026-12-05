//! Runs Godot's GDScript tests (modules/gdscript/tests/scripts) and compares
//! what gdanalyzer reports with the expected output: the status line and the
//! errors or warnings, not what the scripts print when run.
//!
//!   cargo run --release --bin conformance -- <godot>/modules/gdscript/tests/scripts [-v] [filter]

use std::collections::BTreeMap;
use std::path::Path;

fn expected_of(out: &str) -> String {
    let mut lines = out.lines();
    let status = lines.next().unwrap_or("").trim().to_string();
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
    let filter = args.iter().skip(1).find(|a| *a != "-v").cloned().unwrap_or_default();
    // (passed, total) per category, and how the outcome compares when only
    // the status line is compared.
    let mut stats: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for top in ["parser", "analyzer"] {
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
            let actual = std::panic::catch_unwind(|| gdanalyzer::check_like_godot_tests(&source, "res://test.gd"))
                .unwrap_or_else(|_| "PANIC\n".into());
            let pass = actual == expected;
            let status_pass = actual.lines().next() == expected.lines().next();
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

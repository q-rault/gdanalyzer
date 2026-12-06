//! Runs Godot's GDScript tests (modules/gdscript/tests/scripts) and compares
//! what gdanalyzer reports with the expected output: the status line and the
//! errors or warnings, not what the scripts print when run.
//!
//! ```text
//! cargo run --release --bin conformance -- <godot>/modules/gdscript/tests/scripts [-v] [filter]
//! ```

use gdanalyzer::conformance;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(&args[0]);
    let verbose = args.iter().any(|a| a == "-v");
    let filter = args
        .iter()
        .skip(1)
        .find(|a| !a.starts_with('-'))
        .cloned()
        .unwrap_or_default();
    let cases = conformance::run(root, &filter);
    if verbose {
        for c in cases.iter().filter(|c| !c.exact()) {
            println!(
                "--- {}\nexpected:\n{}actual:\n{}",
                c.path.display(),
                c.expected,
                c.actual
            );
        }
    }
    let (mut p, mut t, mut sp) = (0, 0, 0);
    println!("{:<22} {:>12} {:>16}", "category", "exact", "status only");
    for (c, (pass, total, status)) in conformance::stats(&cases) {
        println!(
            "{:<22} {:>5}/{:<6} {:>8}/{:<6}",
            c, pass, total, status, total
        );
        p += pass;
        t += total;
        sp += status;
    }
    println!("{:<22} {:>5}/{:<6} {:>8}/{:<6}", "TOTAL", p, t, sp, t);
    let false_errors: Vec<_> = cases.iter().filter(|c| c.false_error()).collect();
    println!(
        "false errors (Godot OK, gdanalyzer error): {}",
        false_errors.len()
    );
    for c in false_errors {
        println!(
            "  {}: {}",
            c.path.display(),
            c.actual.lines().nth(1).unwrap_or("")
        );
    }
}

//! Godot's GDScript tests (modules/gdscript/tests/scripts) as the oracle:
//! runs each script through `check_like_godot_tests` and compares the status
//! line and the errors or warnings with its `.out`, not what it prints when
//! run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The part of a `.out` file that `check_like_godot_tests` reproduces.
pub fn expected_of(out: &str) -> String {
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

/// One test script's outcome.
pub struct Case {
    /// Path relative to the tests root.
    pub path: PathBuf,
    pub expected: String,
    pub actual: String,
}

impl Case {
    pub fn exact(&self) -> bool {
        self.actual == self.expected
    }

    pub fn same_status(&self) -> bool {
        self.actual.lines().next() == self.expected.lines().next()
    }

    /// Godot accepts the script and gdanalyzer rejects it: what a checker
    /// must avoid.
    pub fn false_error(&self) -> bool {
        self.expected.starts_with("GDTEST_OK") && !self.actual.starts_with("GDTEST_OK")
    }

    pub fn category(&self) -> String {
        self.path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }
}

/// Run the tests under `root` whose path contains `filter`.
pub fn run(root: &Path, filter: &str) -> Vec<Case> {
    // The test scripts are one project, as Godot's test runner sees them:
    // `res://` is `root`, and every `class_name` is a global class.
    // Like Godot's runner, the `completion` and `lsp` folders declare no
    // global classes.
    let mut project = crate::project::Project::open(root);
    // The scripts of `tests/godot/4.7` are checked as a 4.7 project.
    let folder = root.file_name().map(|n| n.to_string_lossy().to_string());
    if let Some(version) = folder
        .as_deref()
        .and_then(crate::engine::GodotVersion::of_series)
    {
        project.set_godot_version(version);
    }
    project.remove_classes(|path| {
        path.split('/')
            .any(|part| part == "completion" || part == "lsp")
    });
    crate::analyzer::set_global_classes(project.class_names());
    let mut cases = Vec::new();
    for top in ["parser", "analyzer", "runtime"] {
        for entry in walk(&root.join(top)) {
            let path = entry.to_string_lossy().to_string();
            if !path.ends_with(".gd") || path.ends_with(".notest.gd") || !path.contains(filter) {
                continue;
            }
            let out_path = path.trim_end_matches(".gd").to_string() + ".out";
            let Ok(out) = std::fs::read_to_string(&out_path) else {
                continue;
            };
            let res = format!(
                "res://{}",
                entry
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            );
            let actual = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                project.check_like_godot_tests(&res).unwrap_or_default()
            }))
            .unwrap_or_else(|_| "PANIC\n".into());
            cases.push(Case {
                path: entry.strip_prefix(root).unwrap().to_path_buf(),
                expected: expected_of(&out),
                actual,
            });
        }
    }
    cases
}

/// (exact, total, same status) per category.
pub fn stats(cases: &[Case]) -> BTreeMap<String, (usize, usize, usize)> {
    let mut stats: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for c in cases {
        let s = stats.entry(c.category()).or_default();
        s.0 += c.exact() as usize;
        s.1 += 1;
        s.2 += c.same_status() as usize;
    }
    stats
}

fn walk(dir: &Path) -> Vec<PathBuf> {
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

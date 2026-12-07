//! Scripts analyzed within a project: the `class_name`s it declares become
//! types, and the scripts a script extends or preloads are parsed and
//! analyzed on demand, once, as Godot's `GDScriptCache` does.
//!
//! A project is read from a folder on disk ([`Project::open`]), built from
//! sources in memory ([`Project::add_script`]), or both. Scripts that depend
//! on each other in a cycle are analyzed without the part of the cycle that
//! is still being analyzed: what comes from it gets an *unknown* type, so
//! nothing is checked against it.
//!
//! ```
//! use gdanalyzer::project::Project;
//!
//! let mut project = Project::new();
//! project.add_script("res://actor.gd", "class_name Actor\nextends Node\n\nvar health: int = 10\n");
//! project.add_script(
//!     "res://player.gd",
//!     "extends Actor\n\nfunc _ready() -> void:\n\tvar name_of_health: String = health\n",
//! );
//! let report = project.check_like_godot_tests("res://player.gd").unwrap();
//! assert!(report.contains("Cannot assign a value of type int to variable"));
//! ```

use crate::script::ParsedScript;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

enum Slot {
    /// Being analyzed: a dependency cycle reached it again.
    InProgress,
    /// Analyzed, or `None` when it could not be read.
    Done(Option<Rc<ParsedScript>>),
}

/// A Godot project: its script classes, autoloads and analyzed scripts.
#[derive(Default)]
pub struct Project {
    root: Option<PathBuf>,
    /// Sources given in memory, by `res://` path; they take precedence over
    /// the files on disk.
    sources: HashMap<String, String>,
    /// `class_name` → `res://` path (Godot's global classes).
    classes: HashMap<String, String>,
    /// Autoload name → `res://` path.
    autoloads: HashMap<String, String>,
    cache: RefCell<HashMap<String, Slot>>,
}

impl Project {
    /// An empty project, to fill with [`Project::add_script`].
    pub fn new() -> Project {
        Project::default()
    }

    /// The project in `root` (the folder of `project.godot`): every `.gd`
    /// file's `class_name` and the autoloads. Folders whose name starts with
    /// a dot, folders with a `.gdignore`, and nested projects are left out,
    /// as Godot does. Scripts are read and analyzed when first needed.
    pub fn open(root: &Path) -> Project {
        let mut project = Project {
            root: Some(root.to_path_buf()),
            autoloads: gdsyntax::project::read_autoloads(root),
            ..Project::default()
        };
        let mut scripts = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !entry.file_name().to_string_lossy().starts_with('.')
                        && !path.join(".gdignore").exists()
                        && !path.join("project.godot").exists()
                    {
                        stack.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "gd")
                    && let Ok(rel) = path.strip_prefix(root)
                {
                    let res = format!("res://{}", rel.to_string_lossy().replace('\\', "/"));
                    scripts.push((res, path));
                }
            }
        }
        // The same order on every run: of two scripts declaring one name,
        // the first path wins.
        scripts.sort();
        for (res, path) in scripts {
            if let Ok(text) = std::fs::read_to_string(&path) {
                project.register_class(&res, &text);
            }
        }
        project
    }

    /// Adds (or replaces) a script given in memory, at a `res://` path.
    pub fn add_script(&mut self, path: &str, source: &str) {
        self.register_class(path, source);
        self.sources.insert(path.to_string(), source.to_string());
        self.cache.borrow_mut().clear();
    }

    /// Adds an autoload: a global name for the scene or script at `path`.
    pub fn add_autoload(&mut self, name: &str, path: &str) {
        self.autoloads.insert(name.to_string(), path.to_string());
    }

    fn register_class(&mut self, path: &str, source: &str) {
        if let Some(name) = gdsyntax::project::parse_script(source, path).class_name {
            self.classes.entry(name).or_insert_with(|| path.to_string());
        }
    }

    /// Removes global classes: those whose script path `drop` accepts.
    pub fn remove_classes(&mut self, mut drop: impl FnMut(&str) -> bool) {
        self.classes.retain(|_, path| !drop(path));
        self.cache.borrow_mut().clear();
    }

    /// The `res://` path of the script that declares `class_name name`.
    pub fn class_path(&self, name: &str) -> Option<&str> {
        self.classes.get(name).map(String::as_str)
    }

    /// The project's `class_name`s.
    pub fn class_names(&self) -> HashSet<String> {
        self.classes.keys().cloned().collect()
    }

    pub fn is_autoload(&self, name: &str) -> bool {
        self.autoloads.contains_key(name)
    }

    /// The source of a script, from memory or from disk.
    pub fn source(&self, path: &str) -> Option<String> {
        if let Some(s) = self.sources.get(path) {
            return Some(s.clone());
        }
        let rel = path.strip_prefix("res://")?;
        std::fs::read_to_string(self.root.as_ref()?.join(rel)).ok()
    }

    /// Whether a `res://` path names a script or file of the project.
    pub fn exists(&self, path: &str) -> bool {
        self.sources.contains_key(path)
            || path
                .strip_prefix("res://")
                .and_then(|rel| Some(self.root.as_ref()?.join(rel)))
                .is_some_and(|p| p.is_file())
    }

    /// The analyzed script at `path`, analyzed on first use and cached. `None`
    /// when it can't be read, or when it is being analyzed already (a
    /// dependency cycle): its types are then unknown to the caller.
    pub fn analyzed(&self, path: &str) -> Option<Rc<ParsedScript>> {
        match self.cache.borrow().get(path) {
            Some(Slot::Done(s)) => return s.clone(),
            Some(Slot::InProgress) => return None,
            None => {}
        }
        let Some(source) = self.source(path) else {
            self.cache
                .borrow_mut()
                .insert(path.to_string(), Slot::Done(None));
            return None;
        };
        self.cache
            .borrow_mut()
            .insert(path.to_string(), Slot::InProgress);
        let script = Rc::new(self.analyze_source(&source, path).0);
        self.cache
            .borrow_mut()
            .insert(path.to_string(), Slot::Done(Some(script.clone())));
        Some(script)
    }

    /// Whether the project is a folder on disk: only then can a file be
    /// known not to exist.
    pub(crate) fn is_on_disk(&self) -> bool {
        self.root.is_some()
    }

    /// Whether the script at `path` is being analyzed: a dependency cycle
    /// reached it again.
    pub(crate) fn is_in_progress(&self, path: &str) -> bool {
        matches!(self.cache.borrow().get(path), Some(Slot::InProgress))
    }

    /// Parses and analyzes a script of this project, with its pending
    /// warnings applied, and tells whether it parsed (only a script that
    /// parses is analyzed). Scripts it depends on are taken from the cache.
    pub fn analyze_source(&self, source: &str, path: &str) -> (ParsedScript, bool) {
        let mut script = crate::lower::parse(source, path);
        script.apply_pending_warnings();
        let parsed = script.errors.is_empty();
        if parsed {
            let previous = self
                .cache
                .borrow_mut()
                .insert(path.to_string(), Slot::InProgress);
            crate::analyzer::Analyzer::with_project(&mut script, self).analyze();
            script.apply_pending_warnings();
            let mut cache = self.cache.borrow_mut();
            match previous {
                Some(slot) => {
                    cache.insert(path.to_string(), slot);
                }
                None => {
                    cache.remove(path);
                }
            }
        }
        (script, parsed)
    }

    /// [`crate::check_like_godot_tests`] for a script of this project: what
    /// Godot's test runner prints for it. `None` when it can't be read.
    pub fn check_like_godot_tests(&self, path: &str) -> Option<String> {
        let source = self.source(path)?;
        let (script, parsed) = self.analyze_source(&source, path);
        Some(crate::report_like_godot_tests(&script, parsed))
    }
}

/// `String::simplify_path` and `path_join` for a path relative to a script.
pub fn resolve_path(from_script: &str, path: &str) -> String {
    let joined = if path.starts_with("res://") || path.starts_with("uid://") {
        path.to_string()
    } else {
        let dir = from_script.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        format!("{dir}/{path}")
    };
    let (prefix, rest) = match joined.strip_prefix("res://") {
        Some(rest) => ("res://", rest),
        None => ("", joined.as_str()),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    format!("{prefix}{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(resolve_path("res://a/b.gd", "c.gd"), "res://a/c.gd");
        assert_eq!(resolve_path("res://a/b.gd", "./c.gd"), "res://a/c.gd");
        assert_eq!(resolve_path("res://a/b.gd", "../c.gd"), "res://c.gd");
        assert_eq!(
            resolve_path("res://a/b.gd", "res://x//y.gd"),
            "res://x/y.gd"
        );
    }
}

//! `gdanalyzer types`: the types inferred for declarations written without
//! one. `gdanalyzer add-type`: write one declaration's type, on request.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gdanalyzer::{inferred, project::Project};

const USAGE: &str = "\
Usage:
  gdanalyzer types [--project-root DIR] [FILE...]
      List the declarations written without a type and the type inferred
      for each (all the project's scripts when no FILE is given).
  gdanalyzer add-type [--project-root DIR] [--write] FILE:LINE[:NAME]
      Write the type of the declaration on LINE (named NAME when the line
      has several): print the new line, or change the file with --write.
      Refused when the type can't be written, or would add an error.

The project root defaults to the nearest folder holding project.godot.";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("gdanalyzer: {message}");
            ExitCode::from(2)
        }
    }
}

fn run(args: Vec<String>) -> Result<ExitCode, String> {
    let mut root = None;
    let mut write = false;
    let mut rest = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-root" => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--project-root needs a folder")?,
                ))
            }
            "--write" => write = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            _ => rest.push(arg),
        }
    }
    let Some(command) = rest.first().cloned() else {
        return Err(format!("no command\n\n{USAGE}"));
    };
    let root = match root {
        Some(r) => r,
        None => find_root(&std::env::current_dir().map_err(|e| e.to_string())?)
            .ok_or("no project.godot here or above: pass --project-root")?,
    };
    let root = std::fs::canonicalize(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let project = Project::open(&root);
    match command.as_str() {
        "types" => {
            let files: Vec<String> = if rest.len() > 1 {
                rest[1..]
                    .iter()
                    .map(|f| res_path(&root, f))
                    .collect::<Result<_, _>>()?
            } else {
                scripts(&root)
            };
            for path in files {
                let Some(found) = inferred::project_declarations(&project, &path) else {
                    return Err(format!("{path} can't be read"));
                };
                let shown = path.trim_start_matches("res://");
                for d in found {
                    let how = if d.colon_equal { " (:=)" } else { "" };
                    let written = if d.annotation.is_some() {
                        ""
                    } else {
                        " (can't be written)"
                    };
                    println!(
                        "{shown}:{}:{}: {} {}: {}{how}{written}",
                        d.line,
                        d.column,
                        d.kind.keyword(),
                        d.name,
                        d.annotation.unwrap_or_else(|| d.inferred.to_string())
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "add-type" => {
            let target = rest.get(1).ok_or("add-type needs FILE:LINE")?;
            let mut parts = target.splitn(3, ':');
            let file = parts.next().unwrap_or_default();
            let line: i32 = parts
                .next()
                .and_then(|l| l.parse().ok())
                .ok_or("add-type needs FILE:LINE")?;
            let name = parts.next();
            let path = res_path(&root, file)?;
            let edited = inferred::add_type(&project, &path, line, name)
                .map_err(|e| format!("{file}:{line}: {e}"))?;
            if write {
                let disk = root.join(path.trim_start_matches("res://"));
                std::fs::write(&disk, &edited).map_err(|e| format!("{}: {e}", disk.display()))?;
            }
            let new_line = edited.lines().nth(line as usize - 1).unwrap_or_default();
            println!("{file}:{line}: {}", new_line.trim_start());
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command {other}\n\n{USAGE}")),
    }
}

fn find_root(from: &Path) -> Option<PathBuf> {
    from.ancestors()
        .find(|dir| dir.join("project.godot").is_file())
        .map(Path::to_path_buf)
}

/// A file given on the command line, as a `res://` path.
fn res_path(root: &Path, file: &str) -> Result<String, String> {
    if file.starts_with("res://") {
        return Ok(file.to_string());
    }
    let path = std::fs::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let relative = path
        .strip_prefix(root)
        .map_err(|_| format!("{file} is outside the project"))?;
    Ok(format!(
        "res://{}",
        relative.to_string_lossy().replace('\\', "/")
    ))
}

/// The project's scripts, skipping what Godot skips.
fn scripts(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if path.is_dir() {
                if !hidden
                    && !path.join(".gdignore").exists()
                    && !path.join("project.godot").exists()
                {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "gd")
                && let Ok(relative) = path.strip_prefix(root)
            {
                found.push(format!(
                    "res://{}",
                    relative.to_string_lossy().replace('\\', "/")
                ));
            }
        }
    }
    found.sort();
    found
}

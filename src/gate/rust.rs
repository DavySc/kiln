//! `kiln gate rust`: runs the project's own cargo commands and reports.
//!
//! Fast tier: format check, `cargo check`, tests of the packages that own
//! changed files. Full tier: the same over the whole workspace, plus clippy
//! with warnings as errors and doc tests.
//!
//! kiln never works out build targets or flags. It runs cargo as the project
//! has it configured, on the toolchain the project pins.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Deserialize;

use super::Tier;
use crate::run::{run, Output, Status};
use crate::verdict::{report, tail, Check, GateReport, Verdict};

pub fn gate(dir: &Path, tier: Tier, deadline: Option<Instant>) -> GateReport {
    let mut checks = Vec::new();
    if !dir.join("Cargo.toml").is_file() {
        checks.push(Check {
            name: "project".into(),
            verdict: Verdict::Undecided {
                reason: "no Cargo.toml in this directory".into(),
            },
            detail: "no Cargo.toml in this directory".into(),
            duration_ms: 0,
            output_tail: String::new(),
        });
        return report("rust", tier.name(), checks);
    }

    // Format check. rustfmt is an optional toolchain component.
    if has_subcommand(dir, "fmt") {
        let out = run("cargo", &["fmt", "--all", "--check"], dir, deadline);
        checks.push(check("fmt", "cargo fmt --all --check", out));
    } else {
        checks.push(missing("fmt", "rustfmt is not installed"));
    }

    // Type check.
    let out = run(
        "cargo",
        &["check", "--workspace", "--all-targets"],
        dir,
        deadline,
    );
    checks.push(check("check", "cargo check --workspace --all-targets", out));

    // Lints, full tier only.
    if tier == Tier::Full {
        if has_subcommand(dir, "clippy") {
            let args = [
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ];
            let out = run("cargo", &args, dir, deadline);
            checks.push(check("clippy", "cargo clippy -- -D warnings", out));
        } else {
            checks.push(missing("clippy", "clippy is not installed"));
        }
    }

    // Tests.
    let scope = match tier {
        Tier::Full => Scope::Workspace,
        Tier::Fast => changed_packages(dir),
    };
    let nextest = has_subcommand(dir, "nextest");
    let mut args: Vec<String> = if nextest {
        vec!["nextest".into(), "run".into()]
    } else {
        vec!["test".into()]
    };
    let scope_text = match &scope {
        Scope::Workspace => {
            args.push("--workspace".into());
            "whole workspace".to_string()
        }
        Scope::Packages(names) => {
            for name in names {
                args.push("-p".into());
                args.push(name.clone());
            }
            format!("changed packages: {}", names.join(", "))
        }
    };
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run("cargo", &arg_refs, dir, deadline);
    let runner = if nextest {
        "cargo nextest run"
    } else {
        "cargo test"
    };
    let mut tests = check("test", &format!("{runner}, {scope_text}"), out.clone());
    // nextest exits with 4 when it found no tests to run. That is not a failure.
    if nextest && out.status == Status::Exited(Some(4)) {
        tests.verdict = Verdict::Pass;
        tests.detail = format!("{runner}, {scope_text}: no tests found");
        tests.output_tail.clear();
    }
    checks.push(tests);

    // nextest does not run doc tests, so the full tier runs them separately.
    if tier == Tier::Full && nextest {
        let out = run("cargo", &["test", "--doc", "--workspace"], dir, deadline);
        checks.push(check("doctest", "cargo test --doc --workspace", out));
    }

    report("rust", tier.name(), checks)
}

fn check(name: &str, what: &str, out: Output) -> Check {
    let (verdict, detail) = match &out.status {
        Status::Exited(Some(0)) => (Verdict::Pass, what.to_string()),
        Status::Exited(Some(code)) => (Verdict::Fail, format!("{what}: exit code {code}")),
        Status::Exited(None) => (Verdict::Fail, format!("{what}: ended by a signal")),
        Status::TimedOut => (
            Verdict::NotRun {
                reason: "over budget".into(),
            },
            format!("{what}: over budget"),
        ),
        Status::NotStarted(error) => (
            Verdict::NotRun {
                reason: format!("could not start cargo: {error}"),
            },
            format!("{what}: could not start cargo"),
        ),
    };
    let output_tail = match verdict {
        Verdict::Fail => tail(&out.text),
        Verdict::Pass | Verdict::Undecided { .. } | Verdict::NotRun { .. } => String::new(),
    };
    Check {
        name: name.to_string(),
        verdict,
        detail,
        duration_ms: out.elapsed.as_millis() as u64,
        output_tail,
    }
}

fn missing(name: &str, reason: &str) -> Check {
    Check {
        name: name.to_string(),
        verdict: Verdict::NotRun {
            reason: reason.to_string(),
        },
        detail: reason.to_string(),
        duration_ms: 0,
        output_tail: String::new(),
    }
}

/// True when `cargo <name> --version` works, i.e. the subcommand is installed.
fn has_subcommand(dir: &Path, name: &str) -> bool {
    run("cargo", &[name, "--version"], dir, None).succeeded()
}

#[derive(Debug, PartialEq, Eq)]
enum Scope {
    Workspace,
    Packages(Vec<String>),
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
}

/// The packages that own files changed since the last commit, including new
/// untracked files. Falls back to the whole workspace whenever that cannot be
/// worked out, or when nothing changed, so tests are never silently skipped.
fn changed_packages(dir: &Path) -> Scope {
    let root = run("git", &["rev-parse", "--show-toplevel"], dir, None);
    if !root.succeeded() {
        return Scope::Workspace;
    }
    let root = PathBuf::from(root.text.trim());
    let mut files = Vec::new();
    let listings: [&[&str]; 2] = [
        &["diff", "--name-only", "HEAD"],
        &["ls-files", "--others", "--exclude-standard"],
    ];
    for args in listings {
        let out = run("git", args, &root, None);
        if !out.succeeded() {
            return Scope::Workspace;
        }
        files.extend(out.text.lines().map(|line| root.join(line)));
    }
    let meta = run(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1"],
        dir,
        None,
    );
    if !meta.succeeded() {
        return Scope::Workspace;
    }
    // cargo prints warnings on standard error, after the JSON line.
    let json = meta.text.lines().next().unwrap_or_default();
    let Ok(meta) = serde_json::from_str::<Metadata>(json) else {
        return Scope::Workspace;
    };
    let packages: Vec<(String, PathBuf)> = meta
        .packages
        .into_iter()
        .filter_map(|p| Some((p.name, p.manifest_path.parent()?.to_path_buf())))
        .collect();
    owners(&files, &packages)
}

/// Maps each file to the package whose directory contains it most closely.
/// A changed file outside every package (a workspace manifest, a lock file)
/// can affect anything, so it widens the scope to the whole workspace.
fn owners(files: &[PathBuf], packages: &[(String, PathBuf)]) -> Scope {
    if files.is_empty() {
        return Scope::Workspace;
    }
    let mut names: Vec<String> = Vec::new();
    for file in files {
        let owner = packages
            .iter()
            .filter(|(_, dir)| file.starts_with(dir))
            .max_by_key(|(_, dir)| dir.components().count());
        match owner {
            Some((name, _)) => {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            None => return Scope::Workspace,
        }
    }
    names.sort();
    Scope::Packages(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packages() -> Vec<(String, PathBuf)> {
        vec![
            ("root".into(), PathBuf::from("/w")),
            ("inner".into(), PathBuf::from("/w/crates/inner")),
        ]
    }

    #[test]
    fn nothing_changed_means_test_everything() {
        assert_eq!(owners(&[], &packages()), Scope::Workspace);
    }

    #[test]
    fn a_file_belongs_to_the_closest_package() {
        let files = [PathBuf::from("/w/crates/inner/src/lib.rs")];
        assert_eq!(
            owners(&files, &packages()),
            Scope::Packages(vec!["inner".into()])
        );
    }

    #[test]
    fn a_file_outside_every_package_widens_to_the_workspace() {
        let only_inner = vec![("inner".to_string(), PathBuf::from("/w/crates/inner"))];
        let files = [PathBuf::from("/w/Cargo.lock")];
        assert_eq!(owners(&files, &only_inner), Scope::Workspace);
    }

    #[test]
    fn packages_are_listed_once_and_sorted() {
        let files = [
            PathBuf::from("/w/src/main.rs"),
            PathBuf::from("/w/crates/inner/src/a.rs"),
            PathBuf::from("/w/crates/inner/src/b.rs"),
        ];
        assert_eq!(
            owners(&files, &packages()),
            Scope::Packages(vec!["inner".into(), "root".into()])
        );
    }
}

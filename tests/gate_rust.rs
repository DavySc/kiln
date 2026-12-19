//! End-to-end tests: build small cargo projects and run the real binary on them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, lib: &str) -> Project {
        let dir = std::env::temp_dir().join(format!("kiln-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        )
        .unwrap();
        fs::write(dir.join("src/lib.rs"), lib).unwrap();
        Project(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kiln(dir: &Path, extra: &[&str]) -> (i32, serde_json::Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_kiln"))
        .args(["gate", "rust", "--json", "--dir"])
        .arg(dir)
        .args(extra)
        .output()
        .unwrap();
    let json = serde_json::from_slice(&out.stdout).expect("report is JSON");
    (out.status.code().unwrap(), json)
}

fn verdict_of<'a>(report: &'a serde_json::Value, name: &str) -> &'a str {
    report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no check named {name}"))["verdict"]
        .as_str()
        .unwrap()
}

const GOOD: &str = "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::add(2, 2), 4);\n    }\n}\n";

#[test]
fn a_sound_project_passes() {
    let project = Project::new("sound", GOOD);
    let (code, report) = kiln(project.path(), &["--fast", "--budget-secs", "300"]);
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["pass"], true);
    assert_eq!(report["tier"], "fast");
    assert_eq!(verdict_of(&report, "test"), "pass");
}

#[test]
fn a_failing_test_fails_the_gate() {
    let lib = GOOD.replace("a + b", "a - b");
    let project = Project::new("wrong", &lib);
    let (code, report) = kiln(project.path(), &["--fast", "--budget-secs", "300"]);
    assert_eq!(code, 1, "{report}");
    assert_eq!(verdict_of(&report, "check"), "pass");
    assert_eq!(verdict_of(&report, "test"), "fail");
    assert!(report["digest"].as_str().unwrap().contains("FAIL"));
}

#[test]
fn a_compile_error_fails_the_gate() {
    let project = Project::new("broken", "pub fn f() -> u32 {\n    \"text\"\n}\n");
    let (code, report) = kiln(project.path(), &["--fast", "--budget-secs", "300"]);
    assert_eq!(code, 1, "{report}");
    assert_eq!(verdict_of(&report, "check"), "fail");
}

#[test]
fn running_out_of_budget_is_neither_pass_nor_fail() {
    let project = Project::new("slow", GOOD);
    let (code, report) = kiln(project.path(), &["--fast", "--budget-secs", "0"]);
    assert_eq!(code, 2, "{report}");
    assert_eq!(report["pass"], false);
    assert_eq!(report["verdict"], "undecided");
    assert_eq!(verdict_of(&report, "check"), "not_run");
    assert!(!report["not_run"].as_array().unwrap().is_empty());
}

#[test]
fn a_directory_without_a_project_is_undecided() {
    let dir = std::env::temp_dir().join(format!("kiln-test-{}-empty", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (code, report) = kiln(&dir, &[]);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(code, 2, "{report}");
    assert_eq!(report["verdict"], "undecided");
}

#[test]
fn a_usage_error_does_not_look_like_a_verdict() {
    let out = Command::new(env!("CARGO_BIN_EXE_kiln"))
        .args(["gate", "cobol"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}

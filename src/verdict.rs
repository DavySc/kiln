//! Check results and how they combine.
//!
//! Every result is one of four cases. Code that turns a result into an exit
//! code or a summary matches on all four, so adding a case, or treating
//! "could not tell" as a pass, is a compile error and not a silent bug.

use serde::Serialize;

/// The result of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// The check ran and held.
    Pass,
    /// The check ran and found a problem.
    Fail,
    /// The check ran but could not decide.
    Undecided { reason: String },
    /// The check did not run (over budget, tool missing, not applicable here).
    NotRun { reason: String },
}

/// The result of a whole gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Overall {
    Pass,
    Fail,
    Undecided,
}

impl Overall {
    /// Process exit code: 0 pass, 1 fail, 2 could not tell.
    /// Exit code 3 is reserved for usage and internal errors.
    pub fn exit_code(self) -> i32 {
        match self {
            Overall::Pass => 0,
            Overall::Fail => 1,
            Overall::Undecided => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Overall::Pass => "PASS",
            Overall::Fail => "FAIL",
            Overall::Undecided => "UNDECIDED",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    #[serde(flatten)]
    pub verdict: Verdict,
    /// One line for the summary.
    pub detail: String,
    pub duration_ms: u64,
    /// Tail of the tool's own output, kept for failed checks only.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub output_tail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotRun {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GateReport {
    pub gate: String,
    pub tier: String,
    pub verdict: Overall,
    /// True only when every check ran and passed.
    pub pass: bool,
    pub checks: Vec<Check>,
    pub not_run: Vec<NotRun>,
    pub policy_warnings: Vec<String>,
    pub digest: String,
}

/// A gate passes only when at least one check ran and every check passed.
/// Any failure fails it. Anything else is "could not tell".
pub fn combine(checks: &[Check]) -> Overall {
    let mut any_pass = false;
    let mut any_open = false;
    for check in checks {
        match &check.verdict {
            Verdict::Fail => return Overall::Fail,
            Verdict::Pass => any_pass = true,
            Verdict::Undecided { .. } | Verdict::NotRun { .. } => any_open = true,
        }
    }
    if any_pass && !any_open {
        Overall::Pass
    } else {
        Overall::Undecided
    }
}

const DIGEST_MAX_LINES: usize = 60;
const TAIL_LINES: usize = 15;

pub fn report(gate: &str, tier: &str, checks: Vec<Check>) -> GateReport {
    let verdict = combine(&checks);
    let not_run = checks
        .iter()
        .filter_map(|c| match &c.verdict {
            Verdict::NotRun { reason } => Some(NotRun {
                name: c.name.clone(),
                reason: reason.clone(),
            }),
            Verdict::Pass | Verdict::Fail | Verdict::Undecided { .. } => None,
        })
        .collect();
    let digest = digest(gate, tier, verdict, &checks);
    GateReport {
        gate: gate.to_string(),
        tier: tier.to_string(),
        verdict,
        pass: verdict == Overall::Pass,
        checks,
        not_run,
        policy_warnings: Vec::new(),
        digest,
    }
}

fn digest(gate: &str, tier: &str, verdict: Overall, checks: &[Check]) -> String {
    let mut lines = vec![format!("kiln gate {gate} ({tier}): {}", verdict.label())];
    for check in checks {
        let word = match &check.verdict {
            Verdict::Pass => "pass",
            Verdict::Fail => "FAIL",
            Verdict::Undecided { .. } => "undecided",
            Verdict::NotRun { .. } => "not run",
        };
        let secs = check.duration_ms as f64 / 1000.0;
        lines.push(format!(
            "  {word:<9} {:<8} {} ({secs:.1}s)",
            check.name, check.detail
        ));
        if check.verdict == Verdict::Fail {
            for line in check.output_tail.lines() {
                lines.push(format!("      {line}"));
            }
        }
    }
    if lines.len() > DIGEST_MAX_LINES {
        let dropped = lines.len() - (DIGEST_MAX_LINES - 1);
        lines.truncate(DIGEST_MAX_LINES - 1);
        lines.push(format!(
            "  ... {dropped} more lines; use --json for all of it"
        ));
    }
    lines.join("\n")
}

/// The last lines of a tool's output.
pub fn tail(text: &str) -> String {
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(TAIL_LINES);
    all[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(verdict: Verdict) -> Check {
        Check {
            name: "x".into(),
            verdict,
            detail: String::new(),
            duration_ms: 0,
            output_tail: String::new(),
        }
    }

    fn not_run() -> Verdict {
        Verdict::NotRun {
            reason: "over budget".into(),
        }
    }

    #[test]
    fn no_checks_is_not_a_pass() {
        assert_eq!(combine(&[]), Overall::Undecided);
    }

    #[test]
    fn all_pass_is_pass() {
        assert_eq!(
            combine(&[check(Verdict::Pass), check(Verdict::Pass)]),
            Overall::Pass
        );
    }

    #[test]
    fn a_check_that_did_not_run_is_not_a_pass() {
        assert_eq!(
            combine(&[check(Verdict::Pass), check(not_run())]),
            Overall::Undecided
        );
        let undecided = Verdict::Undecided { reason: "?".into() };
        assert_eq!(
            combine(&[check(Verdict::Pass), check(undecided)]),
            Overall::Undecided
        );
    }

    #[test]
    fn one_failure_fails_whatever_else_happened() {
        assert_eq!(
            combine(&[check(Verdict::Pass), check(not_run()), check(Verdict::Fail)]),
            Overall::Fail
        );
    }

    #[test]
    fn exit_codes_are_distinct() {
        assert_eq!(Overall::Pass.exit_code(), 0);
        assert_eq!(Overall::Fail.exit_code(), 1);
        assert_eq!(Overall::Undecided.exit_code(), 2);
    }

    #[test]
    fn digest_is_capped() {
        let mut failing = check(Verdict::Fail);
        failing.output_tail = "line\n".repeat(15);
        let report = report("rust", "fast", vec![failing; 10]);
        assert!(report.digest.lines().count() <= DIGEST_MAX_LINES);
        assert!(!report.pass);
    }

    #[test]
    fn json_names_the_verdict_of_each_check() {
        let report = report("rust", "fast", vec![check(Verdict::Pass), check(not_run())]);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["verdict"], "undecided");
        assert_eq!(json["pass"], false);
        assert_eq!(json["checks"][1]["verdict"], "not_run");
        assert_eq!(json["not_run"][0]["reason"], "over budget");
    }
}

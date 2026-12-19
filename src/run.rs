//! Run an external command with an optional deadline and capture its output.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The program ran to the end. `None` means it was ended by a signal.
    Exited(Option<i32>),
    /// The deadline passed and the program was stopped.
    TimedOut,
    /// The program could not be started.
    NotStarted(String),
}

#[derive(Debug, Clone)]
pub struct Output {
    pub status: Status,
    /// Standard output followed by standard error.
    pub text: String,
    pub elapsed: Duration,
}

impl Output {
    pub fn succeeded(&self) -> bool {
        self.status == Status::Exited(Some(0))
    }
}

/// Runs `program` with `args` in `dir`. With a deadline, the program is
/// stopped when it passes. Only the program itself is stopped: processes it
/// started may live a little longer.
pub fn run(program: &str, args: &[&str], dir: &Path, deadline: Option<Instant>) -> Output {
    let started = Instant::now();
    if deadline.is_some_and(|d| d <= started) {
        return Output {
            status: Status::TimedOut,
            text: String::new(),
            elapsed: Duration::ZERO,
        };
    }
    let spawned = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            return Output {
                status: Status::NotStarted(error.to_string()),
                text: String::new(),
                elapsed: started.elapsed(),
            }
        }
    };
    let out = reader(child.stdout.take());
    let err = reader(child.stderr.take());
    let status = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break Status::Exited(exit.code()),
            Ok(None) => {}
            Err(error) => break Status::NotStarted(error.to_string()),
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            let _ = child.kill();
            let _ = child.wait();
            break Status::TimedOut;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let mut text = out.join().unwrap_or_default();
    text.push_str(&err.join().unwrap_or_default());
    Output {
        status,
        text,
        elapsed: started.elapsed(),
    }
}

fn reader<R: Read + Send + 'static>(pipe: Option<R>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_reported_not_panicked() {
        let out = run("kiln-no-such-program", &[], Path::new("."), None);
        assert!(matches!(out.status, Status::NotStarted(_)));
        assert!(!out.succeeded());
    }

    #[test]
    fn a_passed_deadline_starts_nothing() {
        let out = run(
            "cargo",
            &["--version"],
            Path::new("."),
            Some(Instant::now()),
        );
        assert_eq!(out.status, Status::TimedOut);
    }

    #[test]
    fn output_and_exit_code_are_captured() {
        let out = run("cargo", &["--version"], Path::new("."), None);
        assert!(out.succeeded());
        assert!(out.text.starts_with("cargo "));
    }
}

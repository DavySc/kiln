//! Gates: programs with an exit code that run without any agent harness.

pub mod rust;

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Quick feedback inside a time budget. A check over budget is "not run".
    Fast,
    /// Everything, with no time budget. For CI and unattended runs.
    Full,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Tier::Fast => "fast",
            Tier::Full => "full",
        }
    }

    /// The fast tier has 60 seconds unless the caller says otherwise.
    pub fn deadline(self, budget: Option<Duration>) -> Option<Instant> {
        match (self, budget) {
            (_, Some(budget)) => Some(Instant::now() + budget),
            (Tier::Fast, None) => Some(Instant::now() + Duration::from_secs(60)),
            (Tier::Full, None) => None,
        }
    }
}

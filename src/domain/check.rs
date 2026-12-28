//! What a check of this host found.

use serde::{Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckResult {
    Ok,
    /// Worth a look, and no problem.
    Note,
    /// The check did not run, for the cause in its text.
    Skipped,
    Failed,
}

impl CheckResult {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Note => "note",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

impl Serialize for CheckResult {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// One line of `doctor`, with its fields in their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub category: &'static str,
    /// A fixed name.
    #[serde(rename = "check")]
    pub name: &'static str,
    pub result: CheckResult,
    pub text: String,
    pub next: Option<String>,
    /// Whether a mistake of the configuration kept this check from its work.
    #[serde(skip)]
    pub waits_for_the_configuration: bool,
}

/// What all checks say together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Well,
    /// Only a mistake of the configuration kept a check from its work.
    Configuration,
    Problem,
}

impl Verdict {
    pub fn of(checks: &[Check]) -> Self {
        let is_well = |check: &&Check| matches!(check.result, CheckResult::Ok | CheckResult::Note);
        let mut others = checks.iter().filter(|check| !is_well(check)).peekable();
        if others.peek().is_none() {
            Self::Well
        } else if others.all(|check| check.waits_for_the_configuration) {
            Self::Configuration
        } else {
            Self::Problem
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES doctor:failure-shows-in-the-exit-code
    #[test]
    fn only_the_configuration_has_a_verdict_of_its_own() {
        let of = |results: &[(CheckResult, bool)]| {
            let check = |(result, waits_for_the_configuration): &(CheckResult, bool)| Check {
                category: "agents",
                name: "program",
                result: *result,
                text: "x".to_owned(),
                next: None,
                waits_for_the_configuration: *waits_for_the_configuration,
            };
            Verdict::of(&results.iter().map(check).collect::<Vec<_>>())
        };
        let (ok, note) = ((CheckResult::Ok, false), (CheckResult::Note, false));
        let waits = (CheckResult::Skipped, true);
        assert_eq!(of(&[]), Verdict::Well);
        assert_eq!(of(&[ok, note]), Verdict::Well);
        assert_eq!(of(&[ok, waits, waits]), Verdict::Configuration);
        for result in [CheckResult::Skipped, CheckResult::Failed] {
            let problem = (result, false);
            assert_eq!(of(&[ok, problem]), Verdict::Problem);
            assert_eq!(of(&[waits, problem]), Verdict::Problem);
            assert_eq!(of(&[problem, waits]), Verdict::Problem);
        }
    }
}

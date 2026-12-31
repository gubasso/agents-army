//! What a check of this host found.

use serde::{Deserialize, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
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

/// The looks at the host that the service makes for the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostLook {
    /// Each agent in use.
    Agents,
    /// The program that a new login shell finds.
    LoginShell,
    /// The conversation of each agent that runs.
    Conversations,
}

/// The fixed names of the checks that need such a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostCheckName {
    InUse,
    Profile,
    Program,
    Version,
    Settings,
    Gap,
    LoginShell,
    Conversation,
}

/// A check of the host, on its way from the service to the command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCheck {
    pub name: HostCheckName,
    pub result: CheckResult,
    pub text: String,
    pub next: Option<String>,
    pub waits_for_the_configuration: bool,
}

impl From<HostCheck> for Check {
    fn from(own: HostCheck) -> Self {
        Self {
            category: match own.name {
                HostCheckName::LoginShell | HostCheckName::Conversation => "service",
                _ => "agents",
            },
            name: match own.name {
                HostCheckName::InUse => "in-use",
                HostCheckName::Profile => "profile",
                HostCheckName::Program => "program",
                HostCheckName::Version => "version",
                HostCheckName::Settings => "settings",
                HostCheckName::Gap => "gap",
                HostCheckName::LoginShell => "login-shell",
                HostCheckName::Conversation => "conversation",
            },
            result: own.result,
            text: own.text,
            next: own.next,
            waits_for_the_configuration: own.waits_for_the_configuration,
        }
    }
}

/// What a look at the host found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    Right,
    Fact,
    /// The look saw a problem.
    Wrong,
    /// Something is not there, or does not open or run. The limits of a soldier can
    /// be the cause.
    Absent,
    /// Nobody can tell.
    Unknown,
    /// Another check has the cause.
    Follows,
    /// A mistake of the configuration keeps the check from its work.
    Waits,
}

/// Who looks, and for which agent, where the look is for one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// The look of a command inside a soldier.
    pub is_inside: bool,
    /// Only a default value names the agent.
    pub is_by_default: bool,
}

impl Look {
    pub const fn result_of(self, finding: Finding) -> CheckResult {
        match finding {
            Finding::Right => CheckResult::Ok,
            Finding::Waits => CheckResult::Skipped,
            Finding::Absent | Finding::Unknown | Finding::Follows if self.is_inside => {
                CheckResult::Skipped
            }
            Finding::Fact | Finding::Unknown => CheckResult::Note,
            _ if self.is_by_default => CheckResult::Note,
            Finding::Follows => CheckResult::Skipped,
            Finding::Wrong | Finding::Absent => CheckResult::Failed,
        }
    }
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

    // VERIFIES doctor:category-runs-alone
    #[test]
    fn nobody_fails_for_what_nobody_saw() {
        use CheckResult::{Failed, Note, Ok, Skipped};
        let of = |is_inside, is_by_default| {
            let look = Look {
                is_inside,
                is_by_default,
            };
            [
                Finding::Right,
                Finding::Fact,
                Finding::Wrong,
                Finding::Absent,
                Finding::Unknown,
                Finding::Follows,
                Finding::Waits,
            ]
            .map(|finding| look.result_of(finding))
        };
        let outside = [Ok, Note, Failed, Failed, Note, Skipped, Skipped];
        assert_eq!(of(false, false), outside);
        let by_default = [Ok, Note, Note, Note, Note, Note, Skipped];
        assert_eq!(of(false, true), by_default);
        let inside = [Ok, Note, Failed, Skipped, Skipped, Skipped, Skipped];
        assert_eq!(of(true, false), inside);
        let both = [Ok, Note, Note, Skipped, Skipped, Skipped, Skipped];
        assert_eq!(of(true, true), both);
    }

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

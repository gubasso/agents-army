//! What an agent cannot do, and what happens in its place.

#[derive(Debug, PartialEq, Eq)]
pub struct Gap {
    /// The name of an event, or the path of a field in the profile.
    pub ability: &'static str,
    /// The gap counts only where the agent has this other ability.
    only_with: Option<&'static str>,
    pub effect: &'static str,
}

const fn gap(ability: &'static str, effect: &'static str) -> Gap {
    Gap {
        ability,
        only_with: None,
        effect,
    }
}

const fn part(ability: &'static str, only_with: &'static str, effect: &'static str) -> Gap {
    Gap {
        ability,
        only_with: Some(only_with),
        effect,
    }
}

const GAPS: &[Gap] = &[
    gap(
        "resume",
        "no earlier conversation goes on. A refresh still works, and all other work goes on in a \
         new soldier",
    ),
    gap("quiet", "its own notifications stay on in each rank"),
    gap(
        "message.way",
        "each message waits until the soldier reads it with `agents-army message show`",
    ),
    gap(
        "message.when_idle",
        "a message to an idle soldier waits for its next event",
    ),
    gap(
        "input_line",
        "the program does not see a text that nobody sent, so it asks the user before each \
         close",
    ),
    gap(
        "started",
        "a new soldier shows as `starting` or `unknown` until another event arrives",
    ),
    gap("prompt", "the state of its soldiers shows as `unknown`"),
    gap(
        "tool",
        "the program denies no edit and no menu, so the text of the rules is the only guard",
    ),
    gap(
        "needs_user",
        "a soldier that waits at a permission prompt or a dialog does not show as `stuck`",
    ),
    gap("turn_ended", "the state of its soldiers shows as `unknown`"),
    part(
        "interrupted",
        "turn_ended",
        "where it reports no `turn_ended` after Esc either, its soldier shows as `working` until \
         its next event",
    ),
    gap(
        "ended",
        "a soldier whose agent ended can keep its last state",
    ),
    gap(
        "compacted",
        "`agents-army whoami` gives the story back after the agent shortened its context",
    ),
    gap(
        "settings",
        "`agents-army agent settings` has no text for it, so the user finds out how it runs \
         `agents-army event`",
    ),
    gap(
        "conversation.files",
        "a handoff holds no conversation, and nobody finds out that the events of a soldier are \
         missing",
    ),
    gap(
        "conversation.context_tokens",
        "the size of its context shows as `unknown`, and no notice about a large context comes",
    ),
    gap(
        "conversation.author",
        "the first message after a handoff does not hold the last exchange",
    ),
    part(
        "conversation.skip",
        "conversation.author",
        "a summary that the agent wrote as the user counts as a text of the user",
    ),
    gap(
        "fields.conversation",
        "the program does not learn the id of its conversation, so it cannot continue it",
    ),
    part(
        "message.answers.prompt",
        "prompt",
        "`agents-army pending` shows the items that wait, and no reminder comes",
    ),
    part(
        "message.answers.compacted",
        "compacted",
        "`agents-army whoami` gives the story back after the agent shortened its context",
    ),
    part(
        "tools.edit",
        "tool",
        "the program denies no edit, so the text of the rules is the only guard",
    ),
    part(
        "tools.menu",
        "tool",
        "the program denies no menu, so the text of the rules is the only guard",
    ),
    part(
        "fields.wait",
        "needs_user",
        "the kind of a wait shows as `unknown`",
    ),
    part(
        "waits.permission",
        "fields.wait",
        "a wait at a permission prompt shows as `unknown`, or does not show",
    ),
    part(
        "waits.dialog",
        "fields.wait",
        "a wait at a dialog shows as `unknown`, or does not show",
    ),
    part(
        "waits.menu",
        "fields.wait",
        "a wait at a menu shows as `unknown`, or does not show",
    ),
    gap(
        "status",
        "an item about a wait stays until the next event of its soldier",
    ),
    gap(
        "skills",
        "`agents-army skill land` refuses, and `agents-army skill show` prints the text",
    ),
];

/// The gaps of an agent. `has` tells whether it has an ability.
pub fn gaps(has: impl Fn(&str) -> bool) -> Vec<&'static Gap> {
    let counts = |gap: &&Gap| !has(gap.ability) && gap.only_with.is_none_or(&has);
    GAPS.iter().filter(counts).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // VERIFIES agents:gap-is-stated
    #[test]
    fn a_part_of_a_missing_ability_is_no_second_gap() {
        let names = |own: &[&str]| -> Vec<&str> {
            let gaps = gaps(|ability| own.contains(&ability));
            gaps.iter().map(|gap| gap.ability).collect()
        };
        let nothing = names(&[]);
        assert!(nothing.contains(&"tool"));
        assert!(!nothing.contains(&"tools.edit"));
        // A menu of a tool is a wait too, so each agent can have one.
        assert!(nothing.contains(&"status"));
        let with_the_tool = names(&["tool", "tools.menu"]);
        assert!(!with_the_tool.contains(&"tool"));
        assert!(with_the_tool.contains(&"tools.edit"));
        assert!(!with_the_tool.contains(&"tools.menu"));
    }
}

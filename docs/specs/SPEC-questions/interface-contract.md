# Questions interface contract

The public interface of `SPEC-questions.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                   | Flag or argument                       | Value                                                                                  | Default   | Rule                                       |
| ------------------------- | -------------------------------------- | -------------------------------------------------------------------------------------- | --------- | ------------------------------------------ |
| `agents-army ask`         | `<question>`                           | one line                                                                               | required  | `questions:question-carries-its-context`   |
| `agents-army ask`         | `--context`                            | text, or `-` for stdin                                                                 | required  | `questions:question-carries-its-context`   |
| `agents-army ask`         | `--option`                             | one line, repeatable                                                                   | none      | `questions:question-carries-its-context`   |
| `agents-army ask`         | `--recommend`                          | the number of an option                                                                | none      | `questions:question-carries-its-context`   |
| `agents-army ask`         | `--open`                               | none                                                                                   | off       | `questions:question-carries-its-context`   |
| `agents-army ask`         | `--task`                               | a task id                                                                              | none      | `questions:waiting-task-is-blocked`        |
| `agents-army ask`         | `--authorize`                          | one of the forms below                                                                 | none      | `questions:authorization-names-one-action` |
| `agents-army reply <id>`  | `<text>`                               | text, or `-` for stdin                                                                 | required  | `questions:soldier-corrects-its-question`  |
| `agents-army reply <id>`  | `--context`, `--option`, `--recommend` | as for `ask`                                                                           | unchanged | `questions:soldier-corrects-its-question`  |
| `agents-army answer <id>` | `<answer>`                             | the number of an option, or text for an open question. `-` reads either one from stdin | required  | `questions:only-the-user-answers`          |
| `agents-army close <id>`  | `--result`                             | text, or `-` for stdin                                                                 | required  | `questions:asker-closes-its-question`      |
| `agents-army assign <id>` | `<aide>`                               | the name of an aide                                                                    | required  | `questions:helper-takes-a-question`        |

An answer with no text is refused, and the question stays open. With `-`, a line end after the number of an option does not count.

With `--authorize`, the program writes the question, the context, and the options. A `<question>` and a `--context` are then optional, and both stand in the context as the reason. An `--option`, a `--recommend`, or an `--open` is a wrong use. The question of an adoption or a promotion also names the rank. The question of an adoption, and that of a promotion of a soldier outside the chain, also names the id of the agent, and each other soldier that has or had the conversation. The same action with another agent is another action, so it is refused, and the authorization stays usable.

| Form of `--authorize`                           | Permits                                                                                    |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `"retire <soldier>"`                            | one retirement                                                                             |
| `"restart <soldier>"`                           | one restart                                                                                |
| `"adopt <soldier> <rank> <superior> [<agent>]"` | one adoption. The id of the agent is required where the program does not take it by itself |
| `"promote <soldier> <rank> <superior>"`         | one promotion                                                                              |
| `"move <soldier> <superior>"`                   | one move                                                                                   |

## Machine output

### `agents-army ask`

- Stream: stdout
- Format: one line, `id=d<number>`
- Rule: `questions:question-carries-its-context`

## The answer

- Encoding and syntax: UTF-8 text, in the form of a message
- Rule: `questions:answer-goes-to-the-asker`

```text
[answer to d12 from the user]
question:
> Which login method?
answer:
> 1, magic link
```

For an open question, the text of the user stands below `answer:`. For an edit that the user submitted, the line is `answer: edited`, and the exact difference stands below it. Each text has the marks of the contract of `SPEC-messages.md`. The size in `messages.inline` does not cut an answer, and it does not cut the item that an aide gets. Where such a text is longer than `message.longest` of the profile and comes in an answer of an event, its start arrives, by the interface contract of `SPEC-agents.md`.

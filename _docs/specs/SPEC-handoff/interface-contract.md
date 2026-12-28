# Handoff interface contract

The public interface of `SPEC-handoff.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                                                                           | Flag or argument | Value                             | Default                             | Rule                                   |
| --------------------------------------------------------------------------------- | ---------------- | --------------------------------- | ----------------------------------- | -------------------------------------- |
| `agents-army handoff new`                                                         | `--for`          | `refresh`, `reboot`               | `refresh`                           | `handoff:story-is-complete`            |
| `agents-army handoff story`                                                       | `<file>`         | a file, or `-` for stdin          | required                            | `handoff:handoff-is-used-by-command`   |
| `agents-army handoff add <file>`                                                  | `--shows`        | one line                          | required                            | `handoff:evidence-is-copied`           |
| `agents-army handoff log`                                                         | `<text>`         | text, or `-` for stdin            | required                            | `handoff:log-only-grows`               |
| `agents-army handoff story`, `agents-army handoff add`, `agents-army handoff log` | `--id`           | an id                             | the only open handoff of the caller | `handoff:each-handoff-has-an-id`       |
| `agents-army handoff check`                                                       | `<id>`           | an id                             | the only open handoff of the caller | `handoff:story-is-complete`            |
| `agents-army handoff show`                                                        | `<id>`           | an id                             | the only open handoff of the caller | `handoff:first-read-is-short`          |
| `agents-army handoff show`                                                        | `--file`         | the name of a file of the handoff | the story                           | `handoff:handoff-is-used-by-command`   |
| `agents-army handoff list`                                                        | `--json`         | none                              | off                                 | `handoff:first-read-is-short`          |
| `agents-army handoff close <id>`                                                  | `--result`       | text                              | required                            | `handoff:handoff-closes-with-a-result` |

## File formats

### The folder of a handoff

- Encoding and syntax: the files below
- Rule: `handoff:evidence-is-copied`

| File           | Written by      | Holds                                                           |
| -------------- | --------------- | --------------------------------------------------------------- |
| `story.md`     | `handoff story` | the story, at most 24 KiB                                       |
| `files/`       | `handoff add`   | the copies of the evidence                                      |
| `files.md`     | the program     | one line for each file, with what it shows                      |
| `state.json`   | the program     | the state of the work                                           |
| `conversation` | the program     | the conversation in the form of the agent, where it can give it |
| `log.md`       | `handoff log`   | the dated log                                                   |

### `story.md`

- Encoding and syntax: UTF-8 Markdown, with the headings below in this order
- Rule: `handoff:story-is-complete`

| Heading                 | Required for | Holds                                                           |
| ----------------------- | ------------ | --------------------------------------------------------------- |
| `## Goal`               | both         | what the work must reach                                        |
| `## Done`               | both         | what is done, with its result                                   |
| `## Why it waits`       | `reboot`     | why the host must restart                                       |
| `## Findings`           | both         | the facts, the errors, and what did not work                    |
| `## Next steps`         | both         | the first action, and the ones after it                         |
| `## Check`              | `reboot`     | how to check the result, and what it must show                  |
| `## If the check fails` | `reboot`     | what to look at, and how to go back                             |
| `## Words of the user`  | both         | each instruction that still binds, word for word, with its date |

A part with nothing to say holds the word `None`.

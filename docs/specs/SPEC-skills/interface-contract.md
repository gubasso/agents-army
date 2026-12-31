# Skills interface contract

The public interface of `SPEC-skills.md`. Each entry serves the rule that its `Rule` column names, and a test that cites that rule proves the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                          | Flag or argument | Value                               | Default          | Rule                                       |
| -------------------------------- | ---------------- | ----------------------------------- | ---------------- | ------------------------------------------ |
| `agents-army skill list`         | `--json`         | none                                | off              | `skills:skill-is-read-by-any-agent`        |
| `agents-army skill show <skill>` | none             | none                                | none             | `skills:skill-is-read-by-any-agent`        |
| `agents-army skill land`         | `--agent`        | the id of an agent in `agents.list` | `agents.default` | `skills:skill-lands-where-the-agent-looks` |

## The skills

| Skill                  | Who reads it                                               | Parts                                                                                                                                                                                                                                                                                 | Rule                               |
| ---------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| `agents-army-setup`    | the agent that helps a new user                            | the list of what the program needs, the setup, the choice of the agents, their settings, the test of each one, the sandbox, the setting that lets the commands of Codex reach the service, the list `run.watch` of each project, the correction of a problem, and `doctor` at the end | `skills:each-skill-covers-its-job` |
| `agents-army-tasks`    | a captain, a lieutenant                                    | the domains and their lieutenants, the split of a scope into tasks and tracks, the dependencies, the orders, the parallel work, the review, and the merge                                                                                                                             | `skills:each-skill-covers-its-job` |
| `agents-army-scripts`  | every soldier                                              | when a script is right, steps or Python, the templates, typed forms, good libraries, tests, the checks and their corrections, prompts, the preview, a script that is safe to run twice, when a script becomes a project of its own, and the result                                    | `skills:each-skill-covers-its-job` |
| `agents-army-handoff`  | every soldier                                              | the clean point, each part of the story, the evidence, the check, and an example of a good one and a bad one                                                                                                                                                                          | `skills:each-skill-covers-its-job` |
| `agents-army-recovery` | the general, and each owner of a handoff                   | what to write before a restart of the host, how the soldiers come back, how to continue, and what to do when a check fails                                                                                                                                                            | `skills:each-skill-covers-its-job` |
| `agents-army-rules`    | the user, and each soldier that records a rule of the user | when a rule belongs into the configuration, the narrowest place for it, how to change, add, and end a rule, for all projects or one, and how the running soldiers learn it                                                                                                            | `skills:each-skill-covers-its-job` |

A landed skill is a folder with the name of the skill, in the folder that `skills` of the profile names. It holds the file `SKILL.md`, whose front matter has `name` with the same name, and `description`. Each name begins with the name of the program, because one such folder can hold the skills of several programs. The form of the folder, the file, and the name is the one of the [Agent Skills specification](https://agentskills.io/specification).

The skill `agents-army-setup` goes through the list in the contract of `SPEC-setup.md`, in its order. For each entry, it runs the check, or asks the user where the list names none, and helps to set what is missing. It changes a file of the user only after a yes. It ends with `agents-army doctor`, and goes back to each entry that failed. For an own agent, it gives the sentence of the contract of `SPEC-agents.md` on an own profile.

For Codex, the skill runs the test first, with `agents-army doctor agents`. After a no, it asks `Does this agent have to commit?` before it shows a setting. It says that a commit fails with the smallest setting and works with full access, and that both open the way to the service. Then it says what the setting replaces in the user's own file, gives the one warning of the contract, and shows the setting for the answer. To a user with an own permission profile, it shows the setting for that profile. It says that nobody tried a commit there, and that full access takes away what the profile protects. It writes into the `args` of the entry, or into a file of Codex, only after a yes.

A user of claude-session gets one short question: `Turn off the desktop notifications of the captains, the lieutenants, and the workers?` After a yes, the skill helps with the entry and the profile for it, by the contract of `SPEC-agents.md`.

## The files of an installed skill

Rule: `skills:service-renews-each-unedited-skill`

The program records each file that it writes for a skill, in the list `created-files` of the contract of `SPEC-service.md`, with the checksum of what it wrote. This list is the record. The path of a file tells its skill, because the name of each skill begins with `agents-army-`. No file of a skill holds a version. A skill is installed while one of its recorded files is there. At its start, the service looks at each recorded file, and at each file that an installed skill has in the running program:

| What it finds                                                                                     | What it does                                                                         |
| ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| the content of the running program, in a recorded file                                            | nothing. It corrects the record where it says something else                         |
| another content, with the checksum of the record                                                  | it writes the content of the running program                                         |
| any other content, in a recorded file                                                             | it keeps the file and its line in the record, because the user edited it             |
| no file, and the record has it                                                                    | nothing. The user removed it, and it stays away until the user lands the skill again |
| no file, no record of it, and the skill is installed                                              | it writes the file, because the new version has one more                             |
| the content of the running program, in a file of an installed skill that the record does not have | it adds the file to the record                                                       |
| any other file that the record does not have                                                      | nothing                                                                              |
| a link in place of the file or of the folder of the skill                                         | nothing. It follows no link there                                                    |
| a skill that the running program does not have                                                    | nothing                                                                              |

The service writes a file as a new one, and puts it in the place of the old one in one step. The record comes after it, in the same way. If a write fails, the old file stays whole, and `program:failure-without-a-screen-is-seen` shows one item for all files. With a damaged record, the service changes no skill, by `service:damaged-file-stops-only-itself`. It also changes none while it refuses the state, by `program:newer-state-is-refused`.

## The candidates for `run.watch`

One document ships in the folder of the skill `agents-army-setup`, with the name `watched-files.md`. It lists files that decide what a command does, grouped by area. `agents-army skill show agents-army-setup` prints it below the skill, and `agents-army skill land` writes it beside the skill. It holds at least these areas:

| Area                               | Examples                                 |
| ---------------------------------- | ---------------------------------------- |
| task runners                       | `Makefile`, `justfile`                   |
| loaders of the dev environment     | `.envrc`, `mise.toml`                    |
| definitions of builds and packages | `flake.nix`, `package.json`              |
| git hooks                          | `.git/hooks/`, `.pre-commit-config.yaml` |

The skill tells its reader to look which of these files a project has, to ask the user for each project which ones to watch, and to say what an empty list means, by the interface contract of `SPEC-scripts.md`. The list goes into the section of the project in the user's own `config.toml`, and never into the repository. The document is no default: nothing in it counts before it stands in that section.

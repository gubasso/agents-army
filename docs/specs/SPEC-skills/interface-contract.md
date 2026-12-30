# Skills interface contract

The public interface of `SPEC-skills.md`. Each entry serves the rule that its `Rule` column names, and that rule's `Verify:` line holds the entry. The exit codes are those of the whole program.

## Commands and flags

| Command                          | Flag or argument | Value                               | Default          | Rule                                       |
| -------------------------------- | ---------------- | ----------------------------------- | ---------------- | ------------------------------------------ |
| `agents-army skill list`         | `--json`         | none                                | off              | `skills:skill-is-read-by-any-agent`        |
| `agents-army skill show <skill>` | none             | none                                | none             | `skills:skill-is-read-by-any-agent`        |
| `agents-army skill land`         | `--agent`        | the id of an agent in `agents.list` | `agents.default` | `skills:skill-lands-where-the-agent-looks` |

## The skills

| Skill      | Who reads it                                               | Parts                                                                                                                                                                                                                                              | Rule                               |
| ---------- | ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| `setup`    | the agent that helps a new user                            | the setup, the choice of the agents, their settings, the test of each one, the sandbox, the two forms that let the commands of Codex reach the service, the list `run.watch` of each project, and the correction of a problem                      | `skills:each-skill-covers-its-job` |
| `tasks`    | a captain, a lieutenant                                    | the domains and their lieutenants, the split of a scope into tasks and tracks, the dependencies, the orders, the parallel work, the review, and the merge                                                                                          | `skills:each-skill-covers-its-job` |
| `scripts`  | every session                                              | when a script is right, steps or Python, the templates, typed forms, good libraries, tests, the checks and their corrections, prompts, the preview, a script that is safe to run twice, when a script becomes a project of its own, and the result | `skills:each-skill-covers-its-job` |
| `handoff`  | every session                                              | the clean point, each part of the story, the evidence, the check, and an example of a good one and a bad one                                                                                                                                       | `skills:each-skill-covers-its-job` |
| `recovery` | the general, and each owner of a handoff                   | what to write before a restart of the host, how the sessions come back, how to continue, and what to do when a check fails                                                                                                                         | `skills:each-skill-covers-its-job` |
| `rules`    | the user, and each session that records a rule of the user | when a rule belongs into the configuration, the narrowest place for it, how to change, add, and end a rule, for all projects or one, and how the running sessions learn it                                                                         | `skills:each-skill-covers-its-job` |

For Codex, the skill `setup` offers the user two forms, by the contract of `SPEC-agents.md`, with one sentence and the price for each. The closed work folder is for a session that reads, reviews, or writes files with no commit. The open form is for a session that commits, and the skill calls it `full access, but no direct read of the login`. It says that the entry replaces a permission profile in the user's own file, also a stricter one. It gives the warnings of the contract on the menu `/permissions` and on the file `.codex/config.toml` of a project. The agent writes the options into the `args` of the entry in `agents.list` only after the user chose one of them. It leaves `{scratch}` and `{socket_dir}` as they stand, because the program fills them in at each start. It fills in the real path of `XDG_RUNTIME_DIR` for `<runtime folder>`, and says what no longer works with it, by the same contract. To a user who needs one of these sockets, it shows the line that opens it again, with its warning, and writes that line only after a yes. For a socket that stands directly in the runtime folder, it writes no line, and names the way that is left. It fills in the real path of the folder of Codex that the session uses, with each link resolved, and the name of the user's own profile where the user takes that way. It fills in the real path of the folder of all accounts of codex-session too, by the same contract, and the two forms are the same for codex-session. It names `~/.agents/skills` as the place for the skills that a Codex session needs. It offers to refuse only the login in the closed work folder to a user who needs the skills in the folder of Codex, with the warning of the contract.

## The candidates for `run.watch`

One document ships in the folder of the skill `setup`, with the name `watched-files.md`. It lists files that decide what a command does, grouped by area. `agents-army skill show setup` prints it below the skill, and `agents-army skill land` writes it beside the skill. It holds at least these areas:

| Area                               | Examples                                 |
| ---------------------------------- | ---------------------------------------- |
| task runners                       | `Makefile`, `justfile`                   |
| loaders of the dev environment     | `.envrc`, `mise.toml`                    |
| definitions of builds and packages | `flake.nix`, `package.json`              |
| git hooks                          | `.git/hooks/`, `.pre-commit-config.yaml` |

The skill tells its reader to look which of these files a project has, to ask the user for each project which ones to watch, and to say what an empty list means, by the interface contract of `SPEC-scripts.md`. The list goes into the section of the project in the user's own `config.toml`, and never into the repository. The document is no default: nothing in it counts before it stands in that section.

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
| `setup`    | the agent that helps a new user                            | the setup, the choice of the agents, their settings, the test of each one, the sandbox, and the correction of a problem                                                                                                                            | `skills:each-skill-covers-its-job` |
| `tasks`    | a captain, a lieutenant                                    | the domains and their lieutenants, the split of a scope into tasks and tracks, the dependencies, the orders, the parallel work, the review, and the merge                                                                                          | `skills:each-skill-covers-its-job` |
| `scripts`  | every session                                              | when a script is right, steps or Python, the templates, typed forms, good libraries, tests, the checks and their corrections, prompts, the preview, a script that is safe to run twice, when a script becomes a project of its own, and the result | `skills:each-skill-covers-its-job` |
| `handoff`  | every session                                              | the clean point, each part of the story, the evidence, the check, and an example of a good one and a bad one                                                                                                                                       | `skills:each-skill-covers-its-job` |
| `recovery` | the general, and each owner of a handoff                   | what to write before a restart of the host, how the sessions come back, how to continue, and what to do when a check fails                                                                                                                         | `skills:each-skill-covers-its-job` |
| `rules`    | the user, and each session that records a rule of the user | when a rule belongs into the configuration, the narrowest place for it, how to change, add, and end a rule, for all projects or one, and how the running sessions learn it                                                                         | `skills:each-skill-covers-its-job` |

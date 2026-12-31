# Skills Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`skills:skill-is-read-by-any-agent` — Any agent can read a skill](#skillsskill-is-read-by-any-agent--any-agent-can-read-a-skill)
  - [`skills:skill-lands-where-the-agent-looks` — A skill lands where the agent looks](#skillsskill-lands-where-the-agent-looks--a-skill-lands-where-the-agent-looks)
  - [`skills:service-renews-each-unedited-skill` — A new version brings its skills along](#skillsservice-renews-each-unedited-skill--a-new-version-brings-its-skills-along)
  - [`skills:each-skill-covers-its-job` — Each skill covers its whole job](#skillseach-skill-covers-its-job--each-skill-covers-its-whole-job)
  - [`skills:skill-commands-exist` — A skill names only commands that exist](#skillsskill-commands-exist--a-skill-names-only-commands-that-exist)

<!--TOC-->

## Purpose

The guides that an agent reads for a larger job, such as the first setup or the split of a plan into tasks. The rules that every soldier has at all times belong to `SPEC-rules.md`. The commands and the list of the skills are in [the interface contract](./SPEC-skills/interface-contract.md).

## Requirements

### `skills:skill-is-read-by-any-agent` — Any agent can read a skill

When a caller asks for a skill, the program MUST print its text, with no need of a skill feature of the agent.

#### Scenario: An agent that knows no skills

- GIVEN an agent with no such feature
- WHEN its soldier runs `agents-army skill show agents-army-scripts`
- THEN it reads the whole guide

Verify: `cargo nextest run --test acceptance -E 'test(=skills::skill_is_read_by_any_agent)'`

### `skills:skill-lands-where-the-agent-looks` — A skill lands where the agent looks

When the user lands the skills for an agent, the program MUST write them to the folder that the profile of the agent names, after it shows each file.

If a file there was changed by the user, the program keeps it, and shows the difference.

The program records each file that it writes there, by the interface contract. It also says that the service later replaces each file that the user did not change, by `skills:service-renews-each-unedited-skill`.

#### Scenario: The user changed a guide

- GIVEN the user edited the landed skill `agents-army-tasks`
- WHEN the user lands the skills of a new version
- THEN `agents-army-tasks` stays as it is with a line that says so, and each other skill is new

Verify: `cargo nextest run --test acceptance -E 'test(=skills::skill_lands_where_the_agent_looks)'`

### `skills:service-renews-each-unedited-skill` — A new version brings its skills along

When the service starts, the program MUST give each file of an installed skill that nobody edited the content of the running program, and keep each file that the user edited or removed as it is.

The interface contract says what the program does with each file. It compares the content, and no number of a version. The service answers its commands first, and this work has a limit of time. It asks nothing, because the landing said it. An agent that runs can keep the earlier text until it reads the skill again.

#### Scenario: An update of the program

- GIVEN the landed skills, of which the user edited `agents-army-tasks` and removed `agents-army-recovery`
- WHEN the service of a new version starts
- THEN `agents-army-tasks` is as the user left it, `agents-army-recovery` is not there, and each other skill has the text of the new version

#### Scenario: A folder that nobody can write

- GIVEN the landed skills in a folder that the user made read-only
- WHEN the service of a new version starts
- THEN the commands work, each skill has its whole earlier text, and one item names the folder

Verify: `cargo nextest run --test acceptance -E 'test(=skills::service_renews_each_unedited_skill)'`

### `skills:each-skill-covers-its-job` — Each skill covers its whole job

The program MUST ship each skill of the list in the contract, with every part that the list names.

#### Scenario: The guide for scripts

- GIVEN a soldier that needs a command that only the user can run
- WHEN it reads the skill `agents-army-scripts`
- THEN it finds when to write one, both forms, the checks, the tests, and what to do with the result

Verify: `cargo nextest run --test acceptance -E 'test(=skills::each_skill_covers_its_job)'`

### `skills:skill-commands-exist` — A skill names only commands that exist

The program MUST ship no skill that names a command, an option, or a file of the program that does not exist.

#### Scenario: An example with an old option

- GIVEN a skill with an example that uses a removed option
- WHEN the tests of the program run
- THEN a test fails and names the skill and the line

Verify: `cargo nextest run --test acceptance -E 'test(=skills::skill_commands_exist)'`

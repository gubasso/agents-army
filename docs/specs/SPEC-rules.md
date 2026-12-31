# Rules Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`rules:shipped-set-is-complete` — The shipped rules are enough to work](#rulesshipped-set-is-complete--the-shipped-rules-are-enough-to-work)
  - [`rules:user-changes-any-rule` — The user changes each rule](#rulesuser-changes-any-rule--the-user-changes-each-rule)
  - [`rules:mistyped-rule-is-an-error` — A change of an unknown rule is an error](#rulesmistyped-rule-is-an-error--a-change-of-an-unknown-rule-is-an-error)
  - [`rules:rules-show-their-source` — Each rule shows where it comes from](#rulesrules-show-their-source--each-rule-shows-where-it-comes-from)
  - [`rules:text-changes-no-guard` — A changed text changes no refusal](#rulestext-changes-no-guard--a-changed-text-changes-no-refusal)
  - [`rules:named-commands-exist` — A rule names only commands that exist](#rulesnamed-commands-exist--a-rule-names-only-commands-that-exist)
  - [`rules:running-soldier-shows-old-rules` — A soldier with older rules is shown](#rulesrunning-soldier-shows-old-rules--a-soldier-with-older-rules-is-shown)

<!--TOC-->

## Purpose

The text that tells each soldier how to work: the common rules, and the rules of its rank. The program ships a full set, and the user changes any part of it. What a command refuses belongs to the spec of that command, and how an agent gets the text belongs to `SPEC-agents.md`. The commands and the file of a rule are in [the interface contract](./SPEC-rules/interface-contract.md), and the text of each rule is in [the shipped rules](./SPEC-rules/shipped-rules.md).

## Requirements

### `rules:shipped-set-is-complete` — The shipped rules are enough to work

The program MUST ship every rule of the list of the shipped rules, and use it when the configuration says nothing else.

#### Scenario: A new user with no configuration

- GIVEN a host with the program and no rule of the user
- WHEN the user opens a captain
- THEN the captain has each common rule and each captain rule of the list

Verify: `cargo nextest run --test acceptance -E 'test(=rules::shipped_set_is_complete)'`

### `rules:user-changes-any-rule` — The user changes each rule

When a rule file of the user names a shipped rule, the program MUST use the text, the ranks, or the end of the rule that this file gives.

A new name adds a rule. A rule can hold for all projects or for some.

#### Scenario: The user allows pushes in one project

- GIVEN a file that turns `push-goes-to-the-user` off for the project `shop`, and adds `push-your-own-branch`
- WHEN a worker opens in `shop` and another one in `blog`
- THEN the first one has only the new rule, and the second one has only the shipped rule

Verify: `cargo nextest run --test acceptance -E 'test(=rules::user_changes_any_rule)'`

### `rules:mistyped-rule-is-an-error` — A change of an unknown rule is an error

If a file turns off or changes a part of a rule that does not exist, then the program MUST name the file, the line, and the most similar rule, and open no soldier until it is right.

#### Scenario: One wrong letter

- GIVEN a file that turns `push-goes-to-the-usr` off
- WHEN a captain opens a worker
- THEN no soldier opens, and the error names `push-goes-to-the-user`

Verify: `cargo nextest run --test acceptance -E 'test(=rules::mistyped_rule_is_an_error)'`

### `rules:rules-show-their-source` — Each rule shows where it comes from

When a caller asks for the rules of a rank, the program MUST print each one with its name, its text, and the file that set it.

#### Scenario: An old change of the user

- GIVEN a file of the user that changed one of the captain rules a year ago
- WHEN the user runs `agents-army rules show captain`
- THEN that rule shows the path of the file, and each other one shows `shipped`

Verify: `cargo nextest run --test acceptance -E 'test(=rules::rules_show_their_source)'`

### `rules:text-changes-no-guard` — A changed text changes no refusal

When the user removes or changes the text of a rule, the program MUST keep each refusal of its commands.

#### Scenario: The rule about orders is off

- GIVEN the user turned the rule `orders-from-the-superior` off
- WHEN a worker runs `agents-army retire` on another worker
- THEN the command refuses

Verify: `cargo nextest run --test acceptance -E 'test(=rules::text_changes_no_guard)'`

### `rules:named-commands-exist` — A rule names only commands that exist

The program MUST ship no rule that names a command or an option of the program that does not exist.

#### Scenario: A command got another name

- GIVEN a version that renamed an option
- WHEN its tests run with a rule that names the old option
- THEN the test fails and names the rule

Verify: `cargo nextest run --test acceptance -E 'test(=rules::named_commands_exist)'`

### `rules:running-soldier-shows-old-rules` — A soldier with older rules is shown

While a soldier runs with other rules than a new one of its rank would get, the program MUST mark it in the list with `older rules`.

It gets the new rules at its next restart, resume, or refresh.

#### Scenario: A rule changed at noon

- GIVEN three captains that run since the morning
- WHEN the user changes a captain rule and restarts one of them
- THEN the list marks the other two

Verify: `cargo nextest run --test acceptance -E 'test(=rules::running_soldier_shows_old_rules)'`

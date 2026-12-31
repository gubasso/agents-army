# Tests Specification

<!--TOC-->

- [Purpose](#purpose)
- [Requirements](#requirements)
  - [`tests:acceptance-test-stands-with-its-spec` — An acceptance test stands with its spec](#testsacceptance-test-stands-with-its-spec--an-acceptance-test-stands-with-its-spec)
  - [`tests:every-command-has-a-test` — Every command has a test](#testsevery-command-has-a-test--every-command-has-a-test)
  - [`tests:snapshot-only-for-a-large-output` — A snapshot only for a large output](#testssnapshot-only-for-a-large-output--a-snapshot-only-for-a-large-output)
  - [`tests:real-time-only-for-a-promised-limit` — Real time only for a promised limit](#testsreal-time-only-for-a-promised-limit--real-time-only-for-a-promised-limit)
  - [`tests:release-promises-no-marked-work` — A release promises no marked work](#testsrelease-promises-no-marked-work--a-release-promises-no-marked-work)
- [Unenforced](#unenforced)

<!--TOC-->

## Purpose

How the project tests the program: where a test stands, what it can touch, and how it treats time. What an acceptance test proves, how it cites its rule, and how a test of unbuilt work waits belong to `SPEC-spec-to-code.md`.

## Requirements

### `tests:acceptance-test-stands-with-its-spec` — An acceptance test stands with its spec

The author MUST put the acceptance test of a rule into the file of its spec in `tests/acceptance/`, with the name `<domain>::<rule>`, where each hyphen of the rule is an underscore.

The public interface of the program is its commands, exit codes, and outputs, the variables and the profiles that it reads, and each file, folder, and socket that a contract names. The host around the program belongs to the setup of a test, such as a stand-in for `systemctl` or another boot id.

A test does not write a file of the state in its right form, except where a contract gives that form, such as the one of `created-files`. It can set the time of such a file where a contract says that this time counts, and it can damage a file. It reads the state and the log only to show that something is not there.

#### Scenario: A test needs a soldier that is ten days old

- GIVEN a rule on an old soldier, and no command that makes one
- WHEN the author writes the file of the state by hand
- THEN the review rejects the test, because it breaks with the next form of that file, although no promise changed

Verify: reviewer confirms the acceptance test of each rule stands in the file of its spec under the name of the rule, and writes no file of the state in a right form that no contract gives

### `tests:every-command-has-a-test` — Every command has a test

The author MUST give each command of the program at least one test, in `tests/acceptance/` or in `tests/cmd_<name>.rs`.

A command can have tests in both places, but no test stands in both. The acceptance test of a rule proves each scenario and each promise in the text of the rule, except a long limit by `tests:real-time-only-for-a-promised-limit`. A test in `tests/cmd_<name>.rs` proves another case of such a promise, such as one more wrong value, a detail as below, or a behavior that no rule names. For a case or a detail of a rule, that test cites the rule with `VERIFIES`, and so does a unit test.

A detail that only an interface contract states can have its only test outside `tests/acceptance/`, when that test cites the rule of the entry. While the program does not have the detail, the acceptance test of that rule proves it too and carries the mark of unbuilt work. The `Verify:` line then fails, by `spec-to-code:a-spec-may-lead-its-code`. A detail with no test still needs one. The citation does not replace the acceptance test of the rule, and the `Verify:` line still names that one.

#### Scenario: A rule with a test in the wrong place

- GIVEN a rule with one scenario, and a test of it in `tests/cmd_list.rs` that cites the rule
- WHEN no test in `tests/acceptance/` proves that scenario
- THEN the command has its test, and the `Verify:` line of the rule still fails

Verify: reviewer confirms each command has a test in one of the two places, no test stands in both, and no scenario and no promise in the text of a rule has its only proof outside `tests/acceptance/`, except a long limit

### `tests:snapshot-only-for-a-large-output` — A snapshot only for a large output

Where a test compares an output with a stored copy, the author MUST do so only for a large output that has to stay the same and that an acceptance test cannot judge well.

#### Scenario: A short error text

- GIVEN a command that ends with 1 and one line of text
- WHEN the author stores a copy of the line for the test
- THEN the review asks for a test that looks at the exit code and at the words that the rule names

Verify: reviewer confirms each snapshot holds a large output that has to stay the same

### `tests:real-time-only-for-a-promised-limit` — Real time only for a promised limit

Where a test waits for real time to pass, the author MUST do so only to prove a limit of time that a spec promises, and only at the push stage.

A test waits for at most about a minute. This also covers work that comes back once a minute. For a longer limit, or for work that comes back less often, the first way that fits counts:

1. A key or an option sets the limit. The test sets a short one.
2. The time of a file decides the limit, and a contract says so. The test sets that time back.
3. No acceptance test proves this limit. A unit test with a paused clock proves it, with the name `limits::<rule>`, and cites the rule. Where the limit goes on while the service is off, this test also covers a new start of the service. The `Verify:` line of the rule then holds the commands of both tests with `&&` between them, so it fails while one of them fails or is missing.

The program has no switch that moves its clock, because a user finds it too.

#### Scenario: A limit of a day

- GIVEN a rule with a limit of 24 hours that no key, no option, and no file holds
- WHEN the acceptance test of the rule passes, and no test proves the limit
- THEN the `Verify:` line of the rule fails

Verify: reviewer confirms each wait for real time proves a promised limit, and the `Verify:` line of each rule with a long limit also runs its unit test

### `tests:release-promises-no-marked-work` — A release promises no marked work

While a test carries the mark of unbuilt work, the author MUST NOT promise its behavior in the notes or the guide of a release.

A feature for a later release can keep its mark, by `SPEC-spec-to-code.md`.

#### Scenario: A feature waits for the second release

- GIVEN a rule whose test has a mark, and the first release
- WHEN the author writes the notes and the guide of that release
- THEN neither text names the feature as a part of the release

Verify: reviewer compares the notes and the guide of the release with the list of the marked tests

## Unenforced

No command decides these rules. A reviewer confirms them.

| Rule                                         | Reviewer confirms                                                                                                                                                                                  |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tests:acceptance-test-stands-with-its-spec` | The acceptance test of each rule stands in the file of its spec under the name of the rule, and writes no file of the state in a right form that no contract gives                                 |
| `tests:every-command-has-a-test`             | Each command has a test in one of the two places, no test stands in both, and no scenario and no promise in the text of a rule has its only proof outside `tests/acceptance/`, except a long limit |
| `tests:snapshot-only-for-a-large-output`     | Each snapshot holds a large output that has to stay the same                                                                                                                                       |
| `tests:real-time-only-for-a-promised-limit`  | Each wait for real time proves a promised limit, and each rule with a long limit also runs its unit test                                                                                           |
| `tests:release-promises-no-marked-work`      | The notes and the guide of a release name no feature whose test has a mark                                                                                                                         |

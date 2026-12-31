# Write a test

When the last step passes, one new test proves one promise of the program, and it stands in the right file.

The example is the rule `config:highest-level-wins` and its acceptance test. Put your rule, your file, and your test in their place. The rules behind the steps are in [`SPEC-tests.md`](../specs/SPEC-tests.md) and [`SPEC-spec-to-code.md`](../specs/SPEC-spec-to-code.md).

## Preconditions

- The shell is the devshell of the project: `just --list` prints the recipes.
- You work in the worktree of your change: `git branch --show-current` prints the name of your branch.
- A spec holds the promise: ``grep -rn '^### `config:highest-level-wins`' docs/specs/`` prints one line.

## Steps

1. Read the rule.

   ```bash
   sed -n '/^### `config:highest-level-wins`/,/^Verify:/p' docs/specs/SPEC-config.md
   # check: the text of the rule, at least one scenario, and a `Verify:` line that names a test
   ```

2. Choose the kind of the test in this table.

   | The test proves                                           | Kind                                     | File                             | Option of the run   |
   | --------------------------------------------------------- | ---------------------------------------- | -------------------------------- | ------------------- |
   | A scenario or a promise of a rule                         | Acceptance test                          | `tests/acceptance/<domain>.rs`   | `--test acceptance` |
   | One more case of a promise, or a detail of a contract     | Command test                             | `tests/cmd_<name>.rs`            | `--test cmd_<name>` |
   | A limit of time that is too long for these two            | Unit test with the name `limits::<rule>` | `src/limits.rs`                  | `--bin agents-army` |
   | The result of a function                                  | Unit test                                | The file of the function, `src/` | `--bin agents-army` |
   | A fact that holds for every input of a function           | Property test                            | The file of the function, `src/` | `--bin agents-army` |
   | That a stand-in of `tests/support/` keeps to its contract | Proof of a fake                          | `tests/fakes/<name>.rs`          | `--test fakes`      |
   | What only a real desktop, systemd, or a paid agent shows  | Host test                                | `tests/host/<name>.rs`           | `just host-test`    |

   - check: one row fits your promise.
   - Two rows fit: write the test of the upper row first. Then start again at this step for the other one.

3. Search for a test that proves the same case.

   ```bash
   grep -rn 'VERIFIES config:highest-level-wins' src tests
   # check: no line, or only lines of tests that prove another case
   # a test proves the same case: extend that test in step 5, and write no second one
   ```

4. Make sure that the file of the test belongs to the test program.

   ```bash
   grep -n '^mod config;' tests/acceptance/main.rs
   # check: one line
   # no line: create the file, add its `mod` line to `main.rs`, and run this step again
   ```

   For another kind, look for the `mod` line in this file:

   - A proof of a fake: `tests/fakes/main.rs`. Without the line, the test never runs.
   - A host test: `tests/host/main.rs`.
   - A long limit: `src/main.rs`. If `src/limits.rs` is missing, create it, and add the line `mod limits;` below `#[cfg(test)]`.
   - A command test, or another unit test: no line is needed. Go to step 5.

5. Write the test from the rule: first its scenario, then each other promise of its text.

   ```rust
   // VERIFIES config:highest-level-wins
   #[test]
   fn highest_level_wins() {
       let world = World::new();
       // The calls of the user, and what the program then shows.
   }
   ```

   ```bash
   cargo nextest list --test acceptance config::highest_level_wins
   # check: one line with the name of the test in the `Verify:` line
   # no line: compare the name of the module and of the function with the `Verify:` line
   ```

   The documentation at the top of `tests/support/support.rs` shows each call of a test, and how a test waits for a state.

6. Run the test alone, with the command of the `Verify:` line. For another kind, use the option of the table in step 2. For a host test, ask a person to run `just host-test` with the name of the test, and use the result of that run.

   ```bash
   cargo nextest run --test acceptance -E 'test(=config::highest_level_wins)'
   # check: one test ran, and it passed
   # the test passed: go to step 9
   # the test failed, and the program does not have the behavior yet: go to step 7
   # the test failed for another reason: correct the test or the program, and run this step again
   # no test ran: the name is wrong, so go back to step 5, or a mark is left, so go to step 8
   ```

7. Put the mark of unbuilt work on the test, with its promise and the missing work.

   ```rust
   // VERIFIES config:highest-level-wins
   #[test]
   #[ignore = "The highest level gives the value: needs the section of a project"]
   fn highest_level_wins() {
   ```

   ```bash
   just acceptance config::highest_level_wins
   # check: the test fails at the missing behavior, and at nothing before it
   # the test passes: the behavior exists, so go to step 8
   # the test fails before the missing behavior: correct the test, and run this step again
   ```

   For another kind of test, run the command of step 6 with `--run-ignored all` instead. [Marked tests in nextest](../reference/marked-tests-in-nextest.md) gives the source of this option.

   If another change builds the behavior, go to step 9.

8. When the behavior is built, remove the line with the mark.

   ```bash
   grep -B 1 'fn highest_level_wins' tests/acceptance/config.rs
   # check: the line above the function is `#[test]`, so go back to step 6
   # the line above is `#[ignore = …]`: remove that line, and run this step again
   ```

9. Run every check.

   ```bash
   just check
   # check: no hook failed
   # a hook failed: correct the cause that it names, and run this step again
   ```

# Marked tests in nextest

This page gives the source of what the guides say about `#[ignore]` and `cargo nextest run`.

| Fact                                                                     | Source                                                                                                                    |
| ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Without the option `--run-ignored`, a test with `#[ignore]` does not run | [Running tests](https://nexte.st/docs/running/), in the help of the option: "default: Run non-ignored tests"              |
| `--run-ignored all` runs the tests with `#[ignore]` and the other ones   | [Running tests](https://nexte.st/docs/running/), in the help of the option: "all: Run both ignored and non-ignored tests" |

A person or an agent read the source on 2026-12-31, and ran both forms with cargo-nextest 0.9.152. Each form did what the source says.

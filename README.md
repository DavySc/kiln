# kiln

A thin layer over lab-maintained coding agents (Claude Code first) for work in Rust, Lean 4, C++ and SQL. kiln adds checks the agent cannot talk its way past, and later plugins, unattended runs and evals. It does not replace the agent: you keep using the stock tool, and new models and features reach you the day the lab ships them.

Two rules drive the design:

1. **Never worse than the stock tools.** Every part of kiln can be switched off, and is removed if it does not measurably help.
2. **Near-zero effort to keep up.** kiln owns no agent loop, model client or sandbox, and stores no model names.

The full design is in [docs/design](docs/design/02-harness-design.md).

## Status

Early. What works today:

| Command | What it does |
|---|---|
| `kiln gate rust --fast` | `cargo fmt --check`, `cargo check`, and the tests of the packages that own changed files, inside a 60-second budget |
| `kiln gate rust` | The same over the whole workspace, plus `clippy -D warnings` and doc tests, with no time limit |

Not built yet: the Lean, C++ and SQL gates, the Claude Code plugins, `kiln on` / `kiln off`, unattended runs, evals and the upgrade job. See the roadmap in section 10 of the design.

## Install

Needs a stable Rust toolchain. Works on Linux and Windows.

```sh
cargo install --locked --git https://github.com/DavySc/kiln
```

## Using a gate

```sh
kiln gate rust --fast        # quick feedback while working
kiln gate rust               # the full check, for CI or before a pull request
kiln gate rust --json        # machine-readable report
```

The exit code is the verdict:

| Code | Meaning |
|---|---|
| 0 | Every check ran and passed |
| 1 | At least one check failed |
| 2 | Could not tell: a check did not run (over budget, tool missing) and nothing failed |
| 3 | Usage or internal error |

A check that did not run is never counted as a pass. The fast tier gives feedback; the full tier is the one to trust.

kiln uses `cargo nextest` when it is installed and `cargo test` otherwise. It runs cargo as your project has it configured, on the toolchain your project pins.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- gate rust
```

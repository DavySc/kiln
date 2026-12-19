# Working in this repository

kiln is one Rust binary (stable toolchain) that adds gates, plugins and evals on top of Claude Code. It never replaces the harness. Read [docs/design/02-harness-design.md](docs/design/02-harness-design.md) before changing behaviour; section 1 holds the rules every change must keep.

| To change | Read first |
|---|---|
| A gate (`src/gate/`) | Design section 4, and `src/verdict.rs` |
| How results combine or exit codes | `src/verdict.rs` and its tests |
| Anything about Claude Code or Codex behaviour | Design sections 2 and 7; check the current docs, do not rely on memory |

Rules:

- A check that did not run, or could not decide, is never reported as a pass. Match on every `Verdict` case; do not add a catch-all arm.
- kiln runs the commands a project declares. It does not work out build targets, flags or dependencies.
- No model names, prices or API fields in code.
- Stable Rust only. Keep the dependency list short and say why when adding one.
- Do not get a green result by weakening a test, deleting a check or adding an exemption. If something cannot be made to pass, say which check is open and why.

Before finishing: `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, then `cargo run -- gate rust` on this repository itself.

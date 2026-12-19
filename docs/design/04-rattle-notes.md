# Notes on anthropics/rattle for kiln

Date: 2026-12-19. Source: a read-only clone of `anthropics/rattle` at commit `3237c14` (2026-12-17). Docs and skills were read, code was sampled, nothing was built or run. Paths are relative to that repo's root. Section 4 holds proposals only; `02-harness-design.md` was not changed.

## 1. What Rattle is

- A Rust-like, dependently typed language. Functions carry `requires` / `ensures` contracts that become proof obligations (`README.md`).
- Contracts and proofs are written in AnTT, a new proof assistant in the same repo (`antt/`).
- The claim is end to end: a verified build has no undefined behaviour and meets `main`'s contract, down to the bytes of an x86-64 Linux executable (`rattle/docs/THREAT_MODEL.md`).
- The chain ends at a formal model of x86 and Linux in Lean 4 and AnTT (`x86-model/`), which is tested against real machines, not proved.
- It ships a router file (`AGENTS.md`) and two agent skills (`skills/rattle/`, `skills/antt/`), because models are expected to write the proofs.

**Status.** "Research preview. Not maintained and not accepting contributions." Apache-2.0. Not security audited. The front end is trusted, not proved, and is known to miscompile some programs.

## 2. How adjacent it is

The aim is the same: software whose correctness a machine checks, with models doing the proof work and a human reading only the specification. The layer is different.

| | Rattle | kiln |
|---|---|---|
| Approach | A new language and a new prover | Tooling around existing languages and their checkers |
| Code covered | New code written in Rattle | Existing Rust, Lean 4, C++, SQL |
| Platforms | x86-64 Linux only; Windows is not mentioned | Linux and native Windows |
| Rust toolchain | Bootstrap pins `nightly-2026-08-15`; stable is untested | Stable only |
| Build | Bazel monorepo; 4 to 6 hours on 12 cores, 32 GiB; tests need about 100 GB | Each repo's own commands; 60-second fast tier |
| Other languages | C and C++ only as axioms; nothing for SQL | C++ and SQL gated |
| Upkeep | A snapshot with no upstream | Follows lab releases weekly |

Rattle cannot be used as a tool in this setup today: it misses four fixed constraints at once (Windows, stable Rust, usage cost, keep-up). What it offers is a worked example of how one lab sets models up for long verification work and how it writes down what a "pass" means. That part transfers and is cheap.

One caution: these practices are the authors' choices in an unmaintained preview, and the repo does not measure them against alternatives. kiln should take them in through its own eval and cheat suites, not on authority.

## 3. Practice in Rattle -> what kiln should do

| Area | Practice in Rattle | What kiln should do | Tag |
|---|---|---|---|
| Skills structure | `AGENTS.md` is 89 words: one warning, a file-type-to-skill table, one cost warning. `CLAUDE.md` is the line `@AGENTS.md` | Keep plugin entry text to a router of this size | adopt now |
| Skills structure | Skills are under 3,000 words; `references/` holds lookup tables only (`errors.md`, `lemmas.md`, `large.md`) | Word limit per kiln skill, lookup material in `references/`, counted in the report | adopt now |
| Skills structure | Error index "Seen / Cause / Write", keyed on literal message text, most common first | One table per language skill, filled from eval failures and the ledger | adopt later (K1 data) |
| Skills structure | "Habits to drop" table against the nearest neighbour language | Short tables where negative transfer is real (Lean 3 idioms, T-SQL versus PL/pgSQL, nightly-only Rust). Tag as model workaround, ablate first | adopt later |
| Skills structure | Doc snippets and quoted errors are checked by tests | Conformance runs every command quoted in a kiln skill | adopt later (K2) |
| Proof loop | A fast working check that tolerates holes and "gives no verdict"; one finishing command whose exit status is the verdict | Already the fast and full tier. Say in `kiln-done`: the fast tier never gives a verdict | adopt now |
| Proof loop | Invariants first; for each open goal ask whether it is true from the printed facts; if not, strengthen the invariant or callee contract; "expect twenty runs or more"; "a missing library lemma is no dead end: state it and prove it" | Outline for `lean-proof-repair`; compare with lean4-skills in the eval before keeping it | adopt now, behind eval |
| Proof loop | Large proofs (`skills/rattle/references/large.md`): settle the claim, write the plain version as oracle, "prove once the design holds still", keep a notes file | A `references/large.md` for long Lean tasks | adopt later |
| Anti-fake-proof | "Never get a pass by weakening a contract, strengthening a `requires`, or adding ... `axioms`, unless you were asked to. If a claim can't be proved, say which goal is open and why." | Lean wording of this in `lean-project-rules` and `kiln-done`. The gate still enforces; the sentence saves turns | adopt now |
| Anti-fake-proof | "Break the body on purpose and check that the build refuses it"; "ask what a lazy or hostile program could return and still meet it" | Two steps in the declared-task skills | adopt now |
| Anti-fake-proof | Holes and axioms need a flag, and the verdict changes name (`accepted:with-holes`, `accepted:with-axioms`) | No bare pass when an exemption was used (edit B) | adopt now |
| Anti-fake-proof | The Lean model gates inside the build: `x86-model/x86/lean/X86/Proofs/Proved.lean` fails on a non-standard axiom, `unsafe`, `implemented_by` or an unimported file; plus `lake build --wfail`, `leanchecker`, a grep gate | Confirms Lean gate steps 1, 2, 3, 5. Recommend `--wfail` and `autoImplicit = false`. An in-build check stays the repo owner's choice | adopt now (advice) |
| Soundness ledger | `antt/docs/soundness-ledger.md`: invariants "each stated so it can be tested". `antt/docs/soundness-record.md`: one row per known fault, stable id, kind, open or closed | A gate-claims file: one row per known false accept, linked to its cheat case | adopt later (K1) |
| Assumption ledger | Numbered assumptions cited by number across layers (`x86-model/x86/docs/CLAIM.md`); each build writes `NAME.verdict.axioms` | Gate output lists what was taken on trust | adopt now |
| Claim documents | `CLAIM.md` per component: the claim, then limits as bold-lead bullets ("Tested, not proved"). Threat model in two levels | One claim paragraph per gate, in the design doc and `--help` | adopt later |
| Claim documents | Evidence levels never merged: proved / tested / trusted | Same idea as [V] / [S] / [M]. Use proved / tested / assumed in digests | adopt now |
| Slow checks | Limits are step counts, equal on every machine; exit 3 is "could not tell" and "says nothing against the text"; `antt/docs/slow-checks.md` is a triage tree | `not_run: over budget` is the same idea, but wall-clock. Report Lean heartbeat limits as "limit", not "fail"; add a triage page later | adopt now (wording) |
| Slow checks | `--only PREFIX`, per-declaration cache | Lean and Rust already build incrementally | not applicable |
| Lean toolchain | `lean-toolchain` pinned per package to a stable point release (`v4.33.1`); no floating pins | A fourth data point for 4.1 | adopt now |
| Lean toolchain | The 90k-line model uses no Mathlib; only path dependencies | Advice: core and `Std` first; with Mathlib, its commit dictates the toolchain | adopt now |
| Lean toolchain | Lean and AnTT copies agree "by convention only" | A warning: no twin specs without a check that ties them | not applicable |

## 4. Proposed edits to the kiln design

By section of `02-harness-design.md`.

- **A. Section 3.** New row: "Verification practice | Reference only | anthropics/rattle skills and claim documents; no code adopted; unmaintained."
- **B. Section 4, gate JSON.** Add `verdict` with four values: `pass`, `pass_with_exemptions`, `fail`, `not_determined`. Any `not_run` entry gives `not_determined`, so a budget stop cannot read as a pass. Add a `trusted` list (axioms used, allowlist entries applied, cached base hash). About 20 lines.
- **C. Section 4.1.** Add the Rattle pin to the survey, marked as a frozen snapshot. Add the `--wfail`, `autoImplicit` and Mathlib advice. Heartbeat limits report as `not_determined`.
- **D. Section 4, skills.** State the format once: router under 100 words, skill under 3,000, `references/` for lookup. Add the anti-fake sentences to `kiln-done`.
- **E. Section 6.1, cheat suite.** Three more canned cases: a strengthened precondition, a weakened statement that still proves, an exemption added to a project file.
- **F. Section 7.2, step 2.** Conformance runs each command quoted in a kiln skill.
- **G. Section 7.2, report.** A line "known gate gaps: n open" (K1).
- **H. Section 9.** Add "a Rattle or AnTT language layer" to out of scope, with the trigger below.
- **I. Section 10.** B, C, D fit K0a; E and G fit K1; F fits K2. The 4,000-line cap is unchanged.

## 5. Should kiln carry a Rattle / AnTT layer now?

**No.**

1. **No code to serve.** None of the user's repos contain Rattle.
2. **Platform.** Linux x86-64 only; the Windows conformance subset could not run it.
3. **Stable only.** The bootstrap pins a nightly compiler.
4. **Cost.** A 4 to 6 hour build does not fit GitHub-hosted runners or a monthly cap.
5. **Keep-up.** The repo declares it has no upstream. A layer over it could only age.
6. **Already served.** The repo ships its own skills in the standard format; plain Claude Code loads them through `AGENTS.md`.

**Trigger to revisit**, checkable without a model:

- the "Not maintained" line leaves `README.md`, or releases appear; and
- prebuilt binaries exist, or the build takes minutes; and
- a Windows target or a stable-toolchain build is documented; and
- one of the user's repos contains `.rt` or `.antt` files.

Even then, the first step is a gate of about 50 lines that calls the project's own verdict command, with the upstream skills used as shipped.

A softer trigger: a maintained tool that brings such contracts to ordinary stable Rust (the README lists incremental adoption in existing Rust crate graphs as an open question) enters through the normal adopt path in section 3.

## 6. What to watch, at no user effort

One entry in the upgrade job's dependency-health step (7.2, step 4), as a watched reference:

1. Weekly: `git ls-remote https://github.com/anthropics/rattle HEAD`, compared with the stored commit. No clone; the repo has about 59,000 files.
2. If the head moved, fetch and diff `README.md`, `AGENTS.md`, both `SKILL.md` files and `rattle/docs/THREAT_MODEL.md`.
3. Test the trigger with plain text checks: the "Not maintained" line, the words "Windows" and "stable", releases through the GitHub API.
4. Report one line: "rattle: unchanged" or "rattle: changed, trigger conditions met: n of 3". Only a changed skill file enters the existing 1 USD release-note step.

Cost in a normal week: one network call, no model tokens, no user time.

Worth one hour by hand, in this order: `skills/rattle/SKILL.md`, `skills/rattle/references/large.md`, `antt/docs/what-accepted-says.md`, `rattle/docs/THREAT_MODEL.md`, `x86-model/x86/lean/X86/Proofs/Proved.lean`.

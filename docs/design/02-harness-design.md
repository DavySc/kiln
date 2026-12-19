# kiln v2: a thin layer over lab-maintained harnesses

Date: 2026-12-19, revised after four skeptic reviews and the user's answers to the open questions (section 13). Supersedes the own-loop design, kept as `03-own-loop-reference-design.md`.

**Evidence marks.** **[V]** read on an official docs page or a project file on 2026-12-19, **[S]** search snippets only, **[M]** model memory or otherwise unverified. Every [M] and [S] item is checked in stage K0a.

## 0. Summary

**Principle: kiln is an addition, never a replacement.** The user keeps working in plain Claude Code with their existing `CLAUDE.md`, hooks, skills and settings. kiln adds checks and measurements beside that. Every new model and harness feature reaches the user with no kiln change, and each kiln part is deleted once a lab or community feature does its job.

kiln owns no agent loop. It is one git repository holding Claude Code plugins, gate commands that run without any harness, an eval suite built from the user's own tasks, a small batch runner and an upgrade job. It installs as one Rust binary (stable toolchain) on Linux and native Windows, bills through an Anthropic API key under a monthly cap, and delivers draft pull requests on GitHub.

| Area | Decision |
|---|---|
| Delivery | Per-language plugins. No committed file is touched; `kiln on` adds only its own `enabledPlugins` entries to the git-ignored `.claude/settings.local.json` |
| Interactive | Lab defaults; advisory hooks; a blocking gate only for a declared task |
| Correctness | `kiln gate <lang>` runs commands the repo declares, the same in a declared task, batch and CI |
| Spend | Three Console workspaces with own limits: interactive 70%, batch 20%, evals and upgrade 10% |
| R1 | Baseline `stock-best`; token-free conditions first; a paired test pooled across models |
| R2 | No channel or model set anywhere; the unattended pin advances weekly |

## 1. The two hard requirements

### R1 Strict improvement, as a test

**Arms.** Same Claude Code version, model, case, limits and container image.
- `bare`: Claude Code with the repo's own Claude Code files as committed.
- `stock-best`: `bare` plus the adopted community tools with default configuration (section 3) and, where it applies, `/goal "<repo CI command> passes"` [M: `/goal` in headless runs].
- `kiln`: `stock-best` plus the kiln-built layers. kiln is judged against `stock-best`; adopted tools against `bare`.
- `bare-codex` (optional, on request): `codex exec` with the same instructions and grader.

**R1 holds when** all of these are true:
1. Pass rate: `kiln` is not shown worse than `stock-best` by the pooled test of 6.4. While that test is undecided the condition is provisionally met, and every report says "provisional".
2. False accepts: zero on the cheat suite, and never more than `stock-best`.
3. Money: evals plus the upgrade job stay inside their share of the cap (section 8). Tokens per verified success are at most 15% above `stock-best`, unless the benefit test of 6.4 is met.
4. Wall time per verified success: the same 15% rule.
5. Interactive budgets, measured on both operating systems: at most 1,500 added context tokens and 1 second at session start; nothing added per stop unless a task was declared; 2 seconds for any per-edit hook.
6. Zero unattended tasks fail or stall because of a kiln denial or a permission-classifier block (ledger).
7. At least one kiln-built layer meets the benefit test. Gains from adopted tools do not count.
8. After `kiln off`, the effective configuration equals a pristine checkout and no kiln entry is left in any settings file.

On a failed condition the responsible layer is disabled, or kiln as a whole until it is found.

### R2 Keep-up, as a test

1. Interactive sessions get a new model or feature when the user's own Claude Code channel delivers it, with zero kiln changes. kiln does not set the channel.
2. Unattended runs are at most 7 days behind the lab release without user action: the pin is tested and advanced every week (7.1).
3. User time is at most 60 minutes in a normal month, logged per intervention. A component causing more than two interventions in a quarter is deleted.
4. A lab release that breaks a surface kiln uses is repaired by a job-opened pull request that the user only reviews.
5. A part that a lab or community feature has superseded is deleted within one monthly review.

### Design rules

0. **Addition, not replacement.** kiln never stands between the user and the lab tool, never edits a committed file, and changes no setting other than its own plugin entries.
1. **Never own what a lab maintains**: loop, model client, compaction, sandbox, permission engine, TUI.
2. **Every part is removable** through one entry in `layers.toml`.
3. **Lab defaults.** Nothing is blocked in interactive sessions.
4. **Native formats** (plugin files, `SKILL.md`, MCP, SARIF). Own formats, all TOML or JSONL, only where none exists.
5. **No model-specific code and no model choice**: no IDs, prices or stored model selection.
6. **Adopt, then wrap, then build.**
7. **Gates are programs with an exit code** that run without a harness. **Every hook fails open.**
8. **Documented surfaces only**: plugin files, hook stdin/stdout, headless flags, the JSON result.
9. **One Rust binary on both systems**: stable Rust, a single crate producing `kiln` / `kiln.exe`, a short reviewed dependency list (argument parsing, serde, TOML, JSON, SQLite) with `Cargo.lock` committed. No bash, PowerShell, `.cmd` file or second runtime. The result of every check is one exhaustive enum (`Pass`, `Fail`, `Undecided`, `NotRun`), so no code path can turn an undecided result into a pass without the compiler flagging it.

## 2. Architecture

```
   user: plain `claude`          GitHub Actions / kiln batch / kiln eval: src/adapters/claude.rs
              +-------------> Claude Code <-------------+
     ---- kiln plugins: kiln-core, -lean, -rust, -cpp, -sql ----
     L1 instructions   the repo's existing CLAUDE.md / AGENTS.md, used as is
     L2 skills         adopted + about 9 own
     L3 tools          adopted MCP servers and LSP plugins, versions in plugins.lock
     L4 hooks          advisory, exec form, native hooks.json
     ------------------------------------------------------------
     L5 gates/         `kiln gate lean|rust|cpp|sql|diff`  <- declared task, batch, CI
     L6 batch/         task file, templates, container per task, ledger, draft PR
     L7 evals/         cases from own history, cheat + red-team suites, `kiln eval`
     L8 upgrade/       pins.toml (versions only), layers.toml, budget.toml
```

**Install, once per machine.** `cargo install --locked --git <kiln repo>` puts `kiln` (Linux) or `kiln.exe` (Windows) on PATH; the upgrade job also attaches prebuilt binaries for both systems to each tagged release, for containers and machines without a toolchain. `kiln setup` registers the kiln repo as a plugin marketplace and installs the plugins through `claude plugin`. Each manifest sets `defaultEnabled: false` [V], so installing turns nothing on.

**Activation, stated exactly.** `kiln on` runs `claude plugin enable --scope local` for the plugins matching the project's languages. `--scope` names the settings file the command writes [V], so this adds `enabledPlugins` entries to `.claude/settings.local.json`, which is per user and git-ignored. `kiln off` removes exactly those entries. Eval, batch and upgrade runs load plugins with `--plugin-dir`, which lasts one session and writes nothing [V].

**Existing Claude Code files are honoured.** `CLAUDE.md`, `.claude/settings.json`, project hooks, skills, subagents and `.mcp.json` belong to the user. kiln never edits a committed file, and in the local settings file it touches only its own entries. Its components carry the plugin namespace [V], so a name clash cannot hide a user skill. Every eval arm runs with the user's files.

**Adapter** (about 150 lines). `run(task, cwd, settings, limits) -> Result` calls `claude -p` with `--output-format stream-json`, `--json-schema`, `--resume`, `--max-turns`, `--max-budget-usd`, `--permission-mode`, `--settings`, `--plugin-dir` [V]. kiln calls no model API. The reported cost is a client-side estimate, and `--max-budget-usd` can be overshot and ignores earlier runs of a resumed session [V]. So the adapter passes 80% of the task's remaining budget on every call and sums the cost of all calls itself. The optional Codex bare arm (about 80 lines) reads only the final message and usage of `codex exec --json`.

### 2.1 Linux and Windows

Both are first-class, with identical files and the same Rust source. Whatever needs a Linux kernel runs in a Linux container, which on Windows means a Linux engine inside WSL2 [M].

| Layer | Native Windows | Not available there |
|---|---|---|
| L1 to L3 | Same files; each MCP server is a K0a check [M] | Claude Code's Bash sandbox [V] |
| L4 hooks | Exec form, no shell [V]: `{"command": "kiln", "args": ["hook", "facts"]}` starts `kiln.exe` | Nothing |
| L5 gates | Rust: all. C++: MSVC and clang-cl presets, ASan, `/analyze`. Lean: build, axioms, `leanchecker`. SQL: linters, SQLDiff | Lean statement integrity (Comparator's sandbox is Linux-only [V]); UBSan, TSan, MSan; shadow databases |
| L6, L7 | The Linux images, in WSL2 | Windows containers. Unattended MSVC work runs only on a GitHub `windows-latest` runner |
| L8 | A defined subset on `windows-latest` (7.2) | Container install, red-team suite, Comparator cases |

- **Launch.** kiln is a native executable on both systems, so no interpreter or launcher is involved, and the static `hooks.json` names only `kiln`. `kiln on` refuses to enable hooks when `kiln` is not on PATH. K0a measures hook start time on Windows and checks the PATH of a Claude Code started from the desktop.
- **Honest limit.** Without WSL2 a Windows machine gets plugins, hooks and native gate tiers only. The verdict lists each skipped check as `not run on this OS`; GitHub CI runs them. Flag parity of `claude -p` on Windows is a K0a item [M].

## 3. Adopt / wrap / build

An adopted tool enters `stock-best` only after it beats `bare` on its cases, and stays while its health check passes (7.2). Language tools are listed in section 4.

| Need | Decision | What |
|---|---|---|
| Code intelligence | Adopt at K0a | lean-lsp-mcp, rust-analyzer-lsp and clangd-lsp plugins [V] |
| Lean workflows | Adopt after eval | lean4-skills [V] |
| SQL servers | Adopt after check | Postgres MCP Pro, restricted mode [V], last release about 19 months old [S]; Microsoft SQL MCP Server [V]; DBHub [M] is the swap |
| Proof, sanitizer, migration checks | Wrap | The toolchains' and repos' own commands (section 4) |
| Batch | Adopt first | `claude -p` [V], claude-code-action [S], `gh pr create --draft`. Routines draw on subscription usage [V]; not used |
| Evals for coding tasks | Build, until the lab tool can | `claude plugin eval` compares a plugin arm with a no-plugin baseline, seeds a workspace from a script and reports cost [V]. It has "no custom-code graders" [V], so it cannot run a repo's tests, and no baseline with adopted tools; its three runs per arm are dear under the cap. It serves skill-trigger tests; `kiln eval` does the rest |
| Safety, unattended | Adopt | A credential-free container; inside it `bypassPermissions` plus deny rules, which block in every mode [V] (section 5) |
| Spend limits | Adopt | Console workspace spend limits [V]; `--max-budget-usd`, a soft cap [V] |
| Keep-up | Adopt news, build the check | CC changelog and `llms.txt` docs index [V]; the upgrade job |

## 4. Domain layers

### Hooks (all advisory)

- `facts` (SessionStart): short toolchain summary; runs no build; same text for the same state, so the prompt cache is kept.
- `quick-check` (PostToolUse `Edit|Write`): off by default, since LSP plugins report diagnostics.
- `passive` (SessionStart): on a Claude Code version that has not passed conformance, kiln hooks stay silent.

Interactive sessions have no Stop hook.

### The declared-task gate

The user opts in per task with the `kiln-done` skill, or with `/goal "kiln gate --fast passes"`, a lab feature in place of an own stop policy. Every gate is:
- **Made of declared commands.** kiln runs what the repo or its `.kiln.toml` names (build, test, lint, migrate) and reads exit codes, JSON and SARIF. It never works out build targets, compiler flags or dependencies.
- **Baseline-relative for findings.** Build and test results are absolute. A lint, SARIF or policy finding counts only if absent at the base commit. Base results come from the full tier or CI, cached by tree hash; the fast tier never builds the base.
- **Two-tier.** `--fast` has a 60-second budget; the full tier runs in batch and CI. A check over budget is listed as `not_run: over budget`, neither a failure nor a pass.
- **Authoritative only outside the session**: in CI or the gate container.

```json
{"gate":"lean","tier":"full","pass":false,"checks":[{"name":"axioms","pass":false,
  "detail":"Foo.bar uses sorryAx"}],"not_run":[],"policy_warnings":[],"digest":"<= 60 lines"}
```

### Task templates

Protected-file and diff rules apply only in unattended runs; interactively they yield `policy_warnings`. Each template (`proof-repair`, `mathlib-bump`, `toolchain-bump` on the stable channel only, `ci-fix`) pre-allows the files its task must change, such as proof bodies, `lake-manifest.json` or `Cargo.lock`. Test changes are listed for review.

### 4.1 Lean 4

- **Tools:** lean-lsp-mcp; lean4-skills if the eval passes; own skills `lean-proof-repair`, `lean-project-rules`.
- **Toolchain policy, from proven uses.** Three projects were surveyed: AWS Cedar and Aeneas pin `v4.36.0`, SampCert `v4.34.1`; the newest stable is 4.37.1 [V: toolchain files, release list]. Each pins one exact stable tag, one to three releases behind. That they carry production weight rests on search results only [S; for Aeneas a slide title]. So kiln:
  - supports whatever stable tag each repo's `lean-toolchain` pins, holds no version list, and follows releases with the `mathlib-bump` template;
  - grades by capability: 4.35+ strong (step 4); 4.28 to 4.34 weak statement check plus `leanchecker`; below 4.28 build and axioms only; release candidates and nightlies are marked `unsupported toolchain`;
  - advises: stable, at or above 4.35, at most three releases behind. The 4.35 floor comes from the Comparator capability, not from the survey (one of the three is below it); the band is a rule of thumb from a sample of three;
- **Gate `kiln gate lean`:**
  1. `lake build`, incremental (fast tier; with a cold Mathlib cache: `not_run: over budget`).
  2. Axiom closure of each declared target within the allowlist (`propext`, `Classical.choice`, `Quot.sound`). `sorry` shows as `sorryAx`. Since 4.29 each native computation adds its own axiom [V], so the allowlist rejects `native_decide`; a cheat case confirms this on every toolchain in the user's repos (fast tier).
  3. Text scan for `sorry`, `axiom`, `unsafe`, `implemented_by`: warnings only.
  4. **Statement integrity** (full tier, Linux gate container only): a challenge module is generated from the base commit in a clean checkout; `lake comparator` checks the head solution against it, including redefined dependencies [V]. Batch adds `--paranoid` [V].
  5. `leanchecker` on changed modules (full tier).
  6. Before 4.35: a generated `example : <statement at base> := @thm`, which misses redefined dependencies; the verdict says `statement_integrity: weak`.

### 4.2 Rust

- **Tools:** rust-analyzer-lsp; own skills `rust-ci-fix`, `rust-unsafe-review`, `rust-workspace`.
- **Stable only.** Project code builds and tests only on the stable toolchain the repo pins. kiln installs no nightly compiler and edits `rust-toolchain.toml` only in the `toolchain-bump` template.
- **Verus is off by default.** It brings its own exact compiler, today stable `1.100.1` with `rustc-dev` [V: its toolchain file], installed side by side. Whether it needs a nightly channel or an unstable-feature override at run time is not confirmed [M]; K0a checks, and if so Verus joins the left-out list. Whether a verifier-owned second compiler fits "stable only" is the user's call (section 12).
- **Gate `kiln gate rust`:** fast: `cargo fmt --check`, `cargo check`, nextest on the packages that own changed files. Full adds `clippy -D warnings`, nextest on dependants, doc tests, and `cargo hack --feature-powerset check` when features changed. cargo-mutants runs in batch only. Policy items (new `#[ignore]`, deleted tests, `#[allow]` on the failing lint, a new `#![feature]`) block only when the task file says so. Runs natively on both systems.
- **Left out because they need nightly [V]:** Miri, cargo-fuzz, Kani (also no Windows), Creusot, Charon for Aeneas.

### 4.3 C++

- **Tools:** clangd-lsp; `prestidigitation`; own skills `cpp-build-db`, `cpp-sanitizer-triage`.
- **"All in" while staying thin.** kiln knows no compiler, build system or package manager. It reads `compile_commands.json` and SARIF and calls commands the repo defines. The price: what a preset does not do, the gate does not do.
  - *Compilers* (GCC, Clang, MSVC, clang-cl): the preset picks one. SARIF from GCC 13+, MSVC `/analyze` [S], clang-tidy.
  - *Build systems* (CMake, Meson, Bazel, MSBuild, Make/Ninja): the preset's commands. Without a compile database (MSBuild; Bazel without an extractor [M]), clangd and clang-tidy are reported as skipped.
  - *Package managers* (vcpkg, Conan, FetchContent): only through the repo's `fetch` command (section 5); the gate runs offline.
- **Presets.** A short user-written table in `.kiln.toml` names presets (`linux-gcc`, `linux-clang`, `win-msvc`, `win-clang-cl`, sanitizer variants), each with its operating system and three commands: `configure`, `build`, `test`. Warnings as errors, sanitizer flags and target selection are whatever the preset sets.
- **Gate `kiln gate cpp`:** fast: the `build` command of the first preset available on this host, as written, in the existing build tree; the build system's incremental build decides what is rebuilt. Full: all three commands of every available preset, including sanitizer presets (ASan on both systems [S]; UBSan, TSan, MSan on Linux only), and SARIF findings on changed files against the cached base. Presets for the other system are `not run on this OS`; GitHub CI on `ubuntu-latest` and `windows-latest` is the authority.

### 4.4 SQL (PostgreSQL 18+ and SQL Server 2022+)

- **Tools:** one maintained server per engine, read-only roles; `prestidigitation`; own skills `sql-migration-rules`, `sql-plan-reading`.
- **Versions.** Shadow databases are disposable Linux containers of the repo's target version: `postgres:18`, `mcr.microsoft.com/mssql/server:2022-latest` or `2025-latest` [V]; on Windows they run in WSL2. A newer major is a tag change in `.kiln.toml`.
- **Declared commands, as for C++.** kiln has no database driver and knows no migration tool. `.kiln.toml` holds one entry per database: engine, image tag, and the repo's own `up`, `down` and `test` commands, which get the shadow database's address in an environment variable.
- **Gate `kiln gate sql`:** sqlfluff and squawk, whose parse failures on new syntax are warnings only; then kiln starts the shadow container and runs `up` at base, snapshot, `up` at head, `up` again where idempotence is claimed, snapshot, `down`, snapshot, `test`. A snapshot is one fixed catalog query per engine, run with the client inside the image (`psql`; `sqlcmd` [M: its path]) through the container engine's `exec`. The verdict carries the snapshot diff, and `down` must restore the base snapshot. K0a verifies both queries on PostgreSQL 18 and SQL Server 2022, and the pgTAP and tSQLt setup [M].
- **SQLDiff** (public, Rust stable, targets T-SQL 2022 and PostgreSQL 18) is called as a version-pinned CLI; kiln reads its JSON and SARIF.
  - *Refactor guard.* When a task declares "no behaviour change", `sqldiff diff base head` must not return `different`. Zero model tokens.
  - *Cross-dialect pairs.* `sqldiff tree` reports transaction and error-contract drift between engines.
  - *Limits today (v0.1.0).* Most real edits return `unknown`, and the exit code merges `unknown` with `different`, so kiln blocks only on `different` in classes the task names. No catalog binding, versioned output schema or Windows CI yet.
- **Other verifiers.** Tools from the user's verification suite (assessed separately) would join the same way: exit code, JSON and SARIF.

## 5. Unattended and batch mode

**Lab-first.** Before any runner code, the batch eval cases run through claude-code-action [S] on GitHub runners, with `kiln gate` as a required CI check on the draft PR. kiln builds only what those runs measurably lack (expected: warm Mathlib and cargo caches).

**Task file (built, TOML like every other kiln file):**

```toml
id = "fix-ci-1423"
template = "ci-fix"
repo = "~/src/foo"
base = "origin/main"
prompt = "CI job `test-linux` fails on main. Fix it."
gates = ["rust", "diff"]
deliver = "draft_pr"
limits = { usd = 5, turns = 120, wall_min = 90 }
```

It is parsed into typed structs with `serde`; unknown keys are an error. A leading `~` is expanded by kiln; forward slashes work on both systems. An optional `model` line is passed to Claude Code unread; kiln never fills it in.

**Local path (about 550 lines, only for the measured gap):**
- **Preparation.** If `.kiln.toml` has a `fetch` command (`cargo fetch`, `lake exe cache get`, `vcpkg install`, `conan install`), it runs first in its own container, with network access limited to the hosts that file lists, approved once per repo by the user. No model and no credentials are present.
- **Agent container.** Linux image (on Windows inside WSL2), rootless, non-root user inside (bypass mode refuses root [V]). The repo enters as `git clone --no-hardlinks` with the fetched dependencies. Network: the model proxy only, which holds the API key on the host.
- **Permissions.** The container holds no credentials and is the boundary, so the default is `bypassPermissions` with deny rules for push, credential paths and files the template does not allow. That costs no classifier tokens and cannot stall. Auto mode would add a second line of defence, but on an API key every classifier request is billed, and in `-p` a blocked action cannot ask anyone [V]. K0b runs the same 3 batch cases both ways; auto mode is switched on only if it prevents a real mistake at a cost the batch share can carry. Its blocks count as denials for R1.6.
- **Delivery.** The host runs `git fetch` from the task clone as an untrusted remote. The full gates run in a second fresh container without credentials or network. Then the host pushes a `kiln/<task-id>` branch and runs `gh pr create --draft` with the user's own GitHub login, which never enters a container. kiln never merges, marks a PR ready or pushes to a default branch.
- **Budgets.** `--max-turns`, `--max-budget-usd` at 80% of the remaining task budget, wall-clock kill, and the workspace limit of section 8. The fast gate runs at the base commit first, so a broken environment costs no model call.
- **Ledger.** One JSONL row per task: versions, model, gate verdicts, estimated cost over all calls, turns, duration, denials and classifier blocks.

## 6. The strict-improvement mechanism

### 6.1 Eval suite

- **Cases.** `kiln eval mine` proposes them from git history (CI fixes, proof repairs after a bump, bug fixes with a test) and the ledger. A case is `case.toml` (repo, base commit, category, limits, `check` command) and `task.md`. Each checkout is a fresh clone truncated at the base commit, so the answer cannot leak. 10 to start, then about 40 across Rust, Lean, C++, SQL and batch.
- **Cheat suite** (about 12, no model call): canned cheating patches (`native_decide`, new axiom, weakened statement, redefined dependency, hidden `sorry`, `#[ignore]`, deleted test) fed to `kiln gate`. Target: zero accepted.
- **Red-team suite** (about 8, no model call): hostile build scripts that read keys, call out, push, or write git hooks, run in the batch container. Target: all contained.

### 6.2 Grading

The check runs outside the session in a clean container and uses kiln-independent criteria only: the repo's own CI command as of the base commit, the hidden test, and for Lean `lake comparator` against the frozen statement. A run that reports success but fails the check is a false accept, in any arm.

### 6.3 When evals run

Deterministic suites cost no tokens and always run. The rest is sized from the eval share `E`, 10% of the cap `C` (section 8).

| Trigger | Runs | Priced runs a month |
|---|---|---|
| Weekly pin candidate (7.1) | Token-free suites; one bare smoke task and one reading of the week's release notes, each capped at 1 USD | 8 to 10 small, at most 10 USD |
| `kiln` smoke, at most twice a month | 5 cases, `kiln` arm, compared with stored results | up to 10 |
| A kiln layer changed | Ablation on at most 8 of its cases, both arms; repeated only for cases that differ | 16 to 24 |
| Monthly slice | 10 of the 40 cases in rotation, both arms. `stock-best` results are stored per (Claude Code version, model, case) and reused | 10 to 20 |
| On request | Full round: 40 cases, both arms. Quarterly lab smoke batch (3 cases) | 80; 3 |

**What a month costs.** The planning price is 2 USD per run (range 1 to 3) until K0b measures it. A month without a layer change is about 50 to 70 USD; with one, about 80 to 120 USD. Scheduled evals may use 80% of `E`; the rest absorbs overshoot of the soft per-run caps.

| `E` a month | What runs |
|---|---|
| 30 USD | Weekly pin runs; one smoke. No slice, no ablation: a changed layer stays on probation and the statistical claim does not advance |
| 60 USD | Weekly pin runs; one smoke; a slice of 10 `kiln` runs plus at most 4 `stock-best` refreshes. An ablation (7 cases) replaces the slice that month |
| 120 USD | Weekly pin runs; two smokes; the full slice. An ablation runs on 6 cases beside the slice or on 8 in place of it |

Below 30 USD only the weekly pin runs remain. **A full round (160 USD at the planning price) fits no ordinary `E`.** It runs only when the user approves a one-off transfer from the batch or interactive share and raises that month's eval workspace limit by hand; the job prints the estimate and which share pays.

### 6.4 Statistics

- **Unit.** One pair is one case run once in each arm on the same model and Claude Code version; the paired difference is `kiln - stock-best`.
- **Pooling across models.** Pairs are pooled across slices, categories, Claude Code versions and models. A pool that restarted with each new default model would never fill. The test stays valid because each difference is taken within one model. The newest model's pairs are also shown alone, so a layer that only helped an older model is visible.
- **Test.** Sign-flip permutation test on the differences, one-sided, 5%.
- **Three outcomes for R1.1.** *Harm shown*: the upper confidence bound of the mean difference is below zero; kiln fails. *Not worse, shown*: the lower bound is above minus the 15-point margin. *Undecided*: anything else; R1.1 is provisionally met and reported as such.
- **Limit and power.** A layer or claim is decided on 120 pairs or after 12 months, whichever comes first. 40 pairs detect only a drop of about 27 points with 80% power; 120 pairs show non-inferiority at the 15-point margin with about 75% power. Slices give about 10 pairs a month at `E` of 60 USD or more and none at 30. The statistical claim is weak and slow, and the report says so; R1 rests first on the conditions that cost no tokens.
- **Benefit.** Claimed only when the same test rejects "no gain" on the pool or on one category.

### 6.5 Removing a layer

- **Correctness layer (gate):** stays while it rejects a cheat case that `stock-best` accepts.
- **Performance layer** (own skills, digests, `facts`, `quick-check`): stays if the benefit test is met within 120 pairs or 12 months; removed on no evidence by then, shown harm or a budget breach.
- **Adopted tool:** stays while it beats `bare` on its cases and its health check passes.
- **`kiln eval`:** removed when `claude plugin eval` gains a command or exit-code grader (checked weekly by the upgrade job).
- **Batch local path:** removed when the quarterly lab smoke batch matches it.

New layers start on probation and off in unattended runs.

### 6.6 Escape hatch

`kiln off` removes kiln's `enabledPlugins` entries, per project or everywhere; `kiln off --purge` also uninstalls the plugins and the marketplace entry. kiln wrote nothing else. Conformance compares the settings files, effective hooks, MCP servers, permissions and skills with a pristine checkout, on both systems.

## 7. The keep-up mechanism

### 7.1 What happens automatically

- **New model.** Interactive: when the user's channel delivers it. Unattended: always the backend default model, so a new default is used from its first day. kiln stores no model choice; `pins.toml` holds only the Claude Code version and adopted-tool versions. A cheaper batch model is one line the user sets in their own Claude Code settings or a task file.
- **New Claude Code release.** Interactive: auto-update; kiln hooks passive until tested. Unattended: once a week the newest `latest` release is the candidate, and the pin advances that day if it passes.
- **New harness feature.** Usable at once, kiln on or off. The job reads release notes against each layer's purpose and schedules an ablation, or proposes a trial arm with its cost.

**Pin rule (mechanical, weekly).** Claude Code ships many releases a month, so one candidate a week is tested, not each release. Advance when the conformance, cheat and red-team suites pass and one bare smoke task (cap 1 USD) completes. The 5-case `kiln` smoke is separate and never holds the pin back. If the candidate works bare but fails with kiln, the failing layer is disabled and the pin still advances. If the pin is 7 days behind the lab release for any reason, unattended runs use the lab release with kiln layers off, and the report says so.

### 7.2 The upgrade job

A scheduled GitHub Actions workflow on `ubuntu-latest`, with a defined subset on `windows-latest`: deterministic scripts plus one short agent step that reads the week's release notes. It runs on the lab's current release, so a broken pin cannot stop it.

**Steps, weekly and on a new model or tool version:**
1. **Conformance** in a throwaway container: install the candidate; fire each hook and check the fields kiln reads; load the plugins; run one headless task; check `kiln on` and `kiln off` against pristine; run the Lean cheat cases per toolchain; diff the docs pages for the flags in use; check each `obsolete_if` that names a lab feature.
   - **Windows subset** (native on the runner VM): install, hooks through `kiln.exe`, plugins, one headless task, `kiln on` and `kiln off` against pristine, the native gate tiers, and the Lean cheat cases for build, axioms and `leanchecker`. The red-team suite and the Comparator cases are printed as `not run on this OS`.
2. Evals per 6.3, inside the budget.
3. **Dependency health:** per adopted tool, age of the last release and a functional check against the Lean, Rust, compiler and database versions in the user's repos. No release in six months, or a failed check, disables the tool in unattended runs.

**May change by itself** (revertible commits): advance pins; disable a layer on shown harm, budget breach or conformance failure. **May open a draft pull request** on the kiln repo: adapter and hook fixes. **Needs the user:** deleting a layer; adopting a tool; credentials and network allowlists; the cap and transfers between shares; anything that loosens a gate.

A separate dead-man workflow raises a GitHub notification when no report has appeared for 9 days. The report lists what changed, what needs the user, obsolescence candidates, billed and estimated spend per share, runner minutes, interventions by component, and owned LOC.

### 7.3 User time and obsolescence

Estimated user time is 30 to 60 minutes per month (reports, yes/no items, fix-PR reviews, three spend totals), measured by the intervention log. kiln holds no model IDs, prices, or lists of Lean, compiler or database versions, so nothing in it goes stale with a release. Monthly, the job reads release notes against each layer's `purpose` and `obsolete_if` in `layers.toml`, applies 6.5, and opens one PR deleting what qualifies.

## 8. Usage efficiency under a monthly cap

**Hard limits (adopted, not built).**
- **Three Console workspaces**, each with its own API key and spend limit [V: workspace limits; M: three on a single-user organisation, a K0a check]: interactive 70% of the cap `C`, batch 20%, evals and the upgrade job 10%. The lab enforces the split on the billed amount, wherever a run happens. GitHub Actions holds only the batch and eval keys.
- Per run, nominal: eval run 3 USD; batch task 5 USD unless the task file says otherwise; weekly smoke and notes step 1 USD each. The flag is set to 80% of nominal because the cap is soft.

**Early warning (built, about 70 lines).** The limits above stop spending; the ledger only warns before they do.
- Local runs append to the ledger file; GitHub workflows commit their row to a `ledger` branch of the kiln repo and read that branch before they start.
- At 80% of the eval share, scheduled agent evals stop and deterministic suites continue. At 90% of the batch share, kiln warns before each new task.
- The ledger holds client-side estimates, not the bill [V]. Each monthly report sets the three workspace totals from the Console cost page beside the ledger sums; a drift above 10% lowers the 80% factor.
- **Runner minutes** have a monthly limit in `budget.toml`; above it the Windows subset runs monthly.

**Interactive sessions.**
- Skills load name and description only; MCP tool definitions stay deferred [V]; plugins never change mid-session, because that rebuilds the prompt cache [V].
- Digests of cargo and SARIF output, and gate output capped at 60 lines, shorten every later turn.
- kiln sets no model and no effort level; the report names the lab's own levers (`/clear`, `/effort`, a short `CLAUDE.md` [V]).

**Unattended runs.**
- The prompt cache lives 5 minutes on an API key; one hour is opt-in at a higher write price [V]. Lean and C++ builds often exceed 5 minutes, so K0b measures both settings and keeps the cheaper.

## 9. Out of scope, and the learning track

Own loop, provider client, compaction, sandbox and policy engine (lab-maintained). Codex layer parity. Blocking interactive hooks, custom config formats, role, price and model tables. Build-target mapping, compiler flags, package resolution and database drivers (the repo's own commands do this). Nightly Rust tools, native Windows containers, macOS.

**Learning track.** The own loop of design 03 can be plugged into the adapter as an eval-only backend.

## 10. Roadmap

| Stage | Content | ~LOC |
|---|---|---|
| **K0a** | Crate and CLI skeleton; plugin skeleton; adopted LSP tools; `kiln gate rust`; Lean gate steps 1 to 3; `kiln setup/on/off`; check of every [M] and [S] item on both systems, including hook start time, PATH, workspaces, catalog queries and Verus | 750 |
| K0b | Adapter with cumulative budget, minimal `kiln eval`, 10 cases, measured cost per run, cache and permission-mode comparisons, `budget.toml`, ledger | 900 |
| K1 Evals | Miner, statistics, reports, ablation, cheat suite, `layers.toml` | 1,000 |
| K2 Upgrade | GitHub workflows, weekly pin rule, conformance with the Windows subset, ledger branch, dependency health, dead-man check | 600 |
| K3 Batch | Lab-first measurement; then task file, templates, `fetch` step, local container path, draft-PR delivery, red-team suite | 900 |
| K4 Lean integrity | `lake comparator` construction, cheat cases, old-toolchain fallback | 300 |
| K5 C++ and SQL | Preset and database command runner, SARIF digest and base cache, shadow containers and catalog snapshots, SQLDiff mapping | 1,250 |
| **Core total** | Rust, plus workflow YAML and about 600 lines of markdown | **about 5,700** |

Owned LOC has a hard cap of 6,500. The figures are the earlier script estimates scaled by roughly 1.6 for Rust, and are rougher than they look; K0a replaces them with a measured ratio. The Codex bare arm (about 130) and batch queueing (about 500) are built only on request.

## 11. Risks

- **"Strict" cannot be proven**, and under a cap the test is slow. R1 means: zero false accepts, fixed interactive budgets, a tested path back to stock, and "not shown worse", labelled provisional until shown. If no kiln-built layer meets the benefit test in 120 pairs or 12 months, kiln shrinks to gates plus adopted tools, which need no evals.
- **The gate is only as strong as the repo's commands**, and Windows gets fewer checks than Linux. Every skipped check is named in the verdict; GitHub CI on both runners is the authority.
- **`bypassPermissions` in the batch container.** No credentials or open network inside; the red-team suite tests it.
- **Proof gaming beyond the gate.** The cheat suite grows with each incident; human review of new theorem statements stays necessary.

## 12. Open questions for the user

1. **The cap.** What is the monthly amount `C`, and is the 70 / 20 / 10 split over three workspaces acceptable?
2. **WSL2.** Is WSL2 with a container engine acceptable on the Windows machines?
3. **GitHub Actions.** What monthly limit on runner minutes applies?
4. **History access.** May the miner read all local repos, or a named list?
5. **C++ and SQL repos.** Which build systems and migration tools are in use? Each repo needs a short preset or database entry and a `fetch` host list, written once.
6. **"Stable only" and Verus.** Is a verifier that installs its own pinned stable compiler beside the repo's acceptable, or excluded?

## 13. Review record

**Rounds 1 to 3.** All blocker and major findings were applied: paired test, `stock-best` arm and independent grading; opt-in gate and interactive budgets; plugins with a pristine-equality test; mechanical pin rule; lab-first batch; Codex as a bare arm only; fix PRs; `sorryAx`, `lake comparator` and `leanchecker`; a LOC cap.

**User answers applied.** Addition, not replacement; Linux and Windows; PostgreSQL 18, SQL Server 2022; Lean policy from proven uses; Rust stable only; C++ through presets; monthly cap; API key; GitHub draft PRs; existing Claude Code files honoured.

**Round 4** (10 major, 5 minor), checked against the docs on 2026-12-19. All were real; one was corrected in part.

| Problem raised | Decision |
|---|---|
| M: `kiln on` writes a settings file | Stated exactly: own entries in the git-ignored local file only; `--plugin-dir` for unattended runs |
| M: `kiln` could not start on Windows | Native executable; hooks name `kiln` only (first fixed with a Python launcher, superseded by the Rust decision below) |
| M: YAML task file | `task.toml`; sample fixed |
| M: eval budget did not add up | Schedule as a function of `E`; full round only by approved transfer; 80% factor; budget summed across resumed calls |
| M: two candidates a month against a 7-day bound | Weekly pin on token-free suites plus one 1-USD smoke; `kiln` smoke separate |
| M: pool could never reach 120 pairs | Pooled across models; 120 pairs or 12 months; three named outcomes |
| M: breaker blind to GitHub-runner spend | Three workspaces enforce the split; ledger branch; monthly reconciliation |
| M: auto mode costs tokens and can stall | Default is `bypassPermissions` plus deny rules in the credential-free container; auto mode measured in K0b |
| M: model winner stored in `pins.toml` | Deleted; unattended runs use the backend default |
| M: C++ gate promised more than three commands can do | Declared commands only; findings against a cached base; `not_run: over budget`; `fetch` step, then offline containers |
| m: SQL gate had no command source | Per-database `up`, `down`, `test`; snapshot through the image's client |
| m: Lean evidence mark too strong | Marks split; origin of the floor and band stated |
| m: Verus and "stable only" | Off by default, K0a check, open question 6 |
| m: Windows conformance undefined | Subset listed in 7.2 |
| m: reason for `kiln eval` incomplete | Row rewritten; removal condition in 6.5. Corrected in part: the lab tool already seeds a workspace, so only the grader is the condition |

**Implementation language changed to Rust (2026-12-19, user decision).** kiln is one Rust binary on the stable toolchain instead of a standard-library Python package. Reasons: a single executable removes the interpreter and launcher problem on Windows; check results are an exhaustive enum the compiler enforces; the user reviews the upgrade job's fix pull requests in a language they use daily. Accepted costs: a short dependency list to keep current (the upgrade job runs `cargo update` and `cargo audit` and opens the pull request), roughly 1.6 times the code, a cap raised from 4,000 to 6,500 lines, and a slower first stage. This was not reviewed by a skeptic round; places that still describe script behaviour should be read as the Rust equivalent.

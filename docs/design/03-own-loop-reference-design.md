# `kiln`: a personal agent harness for Rust, Lean 4, C++ and SQL, built in stages from Codex's patterns

Codex paths are relative to `codex-rs/` (HEAD `8aedba0`). **Copy** = same mechanism, **simplify** = smaller version, **drop** = left out. Merges three candidate designs: staged roadmap from the learning-first one, Lean/Rust/C++/SQL tooling from the quality-first one, batch contract and safety from the autonomy-first one.

## Summary

`kiln` is a single Rust binary with its own agent loop behind a `Provider` trait. The Anthropic Messages API is primary (`claude-opus-5-5` for hard work and proofs, `claude-sonnet-5-5` for routine fixes, `claude-haiku-5-5` for summaries, reviews and cheap evals, `claude-fable-5-2` opt-in); an OpenAI Responses adapter can come later (Codex speaks only Responses, `model-provider-info/src/lib.rs:122-145`). The loop copies Codex's turn/step structure, RwLock parallel gate, cancellation tree and history normalization, adapted to Claude's append-only history, mid-conversation system messages and refusal fallbacks. Tools are structured compiler and prover front-ends: cargo JSON digests, Lean REPL proof states with parallel tactic trials, SARIF C++ digests and shadow-database SQL checks. The harness, not the model, decides correctness through gates. Unattended runs are contracts: spec, budgets, a credential-free rootless container per task, harness-owned git, default-deny approvals and a schema-validated report. It is built in 11 runnable stages (about 9.8k LOC); interactive use works after two weekends, the sandbox precedes every tool that compiles code, and batch is enabled only after a red-team suite passes.

## Decisions at a glance

| Area | Decision | Main source |
|---|---|---|
| Implementation language | Rust 2024 + tokio, one binary, modules mirror stages | all three; user's key language |
| Model backend | Anthropic Messages first; `Provider` trait; Responses adapter optional | — (Codex is Responses-only) |
| Effort | Always set explicitly (Opus 5.5 defaults to `medium`); tuned per task kind by eval | API facts |
| History | Append-only within a segment; truncate at insertion; compaction starts a new segment | Claude preserved-thinking rule |
| Tool dispatch | Streamed. Read-only tools start at `content_block_stop`; mutating tools wait for `message_stop` with `stop_reason=tool_use` | Codex `stream_events_utils.rs:357` + fallback-safety fix |
| Parallelism | Codex RwLock gate + single-flight per build dir + RSS-aware build semaphore | `core/src/tools/parallel.rs:347-355` |
| Compaction | Absolute threshold (default 180k input tokens), not 90% of a 1M window; client handoff by default, server-side compaction optional | `core/src/compact.rs` |
| Lean | REPL pool with pickled header env (inner loop), parallel `lean_try`, proof gate = build + `#print axioms` + frozen statement **and dependency closure**; `lake serve` LSP later | quality-first |
| Rust | cargo JSON digest, affected-package scoping, harness-applied MachineApplicable fixes (diff files only), nextest, Miri / cargo-hack on demand | quality-first |
| C++ | SARIF (Clang; GCC ≥13 `sarif-stderr`) + regex fallback, `compile_tu` replay | quality-first |
| SQL | Read-only role is the boundary; migrations checked up→down→catalog diff on a **shadow DB** | quality-first |
| Interactive sandbox | bwrap on host: tmpfs `$HOME`, read-only `.git`, fresh `/run`, scrubbed env, no network | Codex `linux-sandbox/` + fixes |
| Batch isolation | Rootless podman per task is the primary boundary; nested bwrap only if a startup probe passes | autonomy-first |
| Secrets | API key and model client stay on the host; tools reach the container through a narrow process/fs RPC | Codex `exec-server/` |
| Dependency fetch | A separate provisioning container with network but no credentials; agent containers run `--network none` | fix (lakefiles and conanfiles run code) |
| Approvals in batch | Hooks → optional Haiku reviewer (in-sandbox actions only) → default deny + `record_blocker`; no unsandboxed escalation | autonomy-first |
| Exec rules | Vendored `codex-execpolicy` (Starlark `prefix_rule`), the only Codex crate taken as a dependency | `execpolicy/` |
| Git | Harness owns commits, checkpoints and PRs; agent has read-only git | autonomy-first |
| Logs and evals | JSONL source of truth, SQLite index, DuckDB over JSONL; eval suites mined from the user's own history | autonomy-first |

---

## 1. Goals and non-goals

**Goals**
- G1. An agent loop the user owns and understands. Every module names its Codex counterpart, and each stage is a git tag (`stage-0` … `stage-10`) that runs and has tests.
- G2. Real work in **Rust and Lean 4 first**, then C++ and SQL (PostgreSQL, T-SQL), including mixed repos (`cxx`, `build.rs` driving CMake, sqlx).
- G3. Unattended runs (CI fixes, proof repair, scheduled sweeps, N parallel tasks) whose worst case is bounded by construction. A task can damage only its worktree and scratch DB, can spend only its budget, and never pushes, publishes or touches production.
- G4. Proofs and fixes cannot be faked. Gates are run by the harness and check meaning, not text.
- G5. Measurement on the user's own tasks: pass@k, $/success and denial rates, all queryable in SQL.

**Non-goals.** TUI and app-server protocol (`app-server-protocol/`), realtime, code mode, plugins and marketplace, memories, cloud tasks, Guardian v2/v3 (`core/src/guardian/`), model-driven multi-agent trees (`core/src/agent/`), Windows-native sandbox, any write to a production database, WebSocket transport.

## 2. Language and stack

**Rust (2024 edition, tokio), one binary crate** with modules per stage, split into crates only if compile times demand it. Why: Rust is a primary language for the user, so they can debug and extend the harness, and the harness repo is eval task #0. Codex's mechanisms (`CancellationToken` trees, `RwLock<()>` gate, tree-sitter-bash splitting) carry over directly. Rejected: Python (second runtime, no static binary), C++ (HTTP/SSE/JSON-Schema plumbing swamps the lessons), Lean 4 (thin async/HTTP ecosystem; kiln talks to Lean over stdio JSON).

| Concern | Choice |
|---|---|
| LLM | Official Anthropic Rust SDK for typed requests and retries; beta fields (`fallbacks`, `task_budget`, compaction) passed as raw JSON if not yet typed. Hand-written SSE parser (~150 LOC, stage 0) for `--debug-wire`, fixture recording and the FakeProvider |
| Exec rules | `codex-execpolicy` pinned by git rev. Its only deps are `codex-execpolicy-rules` and `codex-utils-absolute-path`, so it is cheap to vendor. |
| Reimplemented, not vendored | `apply-patch` fuzzy matching (`apply-patch/src/seek_sequence.rs`; the crate pulls in `codex-exec-server` and `codex-shell-command`), output truncation (`utils/output-truncation` depends on `codex-protocol`), the bwrap argv builder, the allowlist proxy (`codex-network-proxy` and `codex-linux-sandbox` each drag in many internal crates) |
| Other | `tree-sitter-bash`, `sqlparser`, `jsonschema`, `tokio-postgres`, `tiberius`, `rusqlite`, `rmcp`; external `bwrap`, `podman`, Lean REPL, `squawk`/`sqlfluff` |

## 3. Architecture

```
 kiln repl | kiln run (JSONL) | kiln batch tasks.toml | kiln eval | kiln trace
                    │ Op queue ↓            ↑ Event stream
┌─────────────── HOST (trusted: API key, model client, git authority) ─────────────────┐
│ session/   Session, Turn, Step, CancellationToken tree, inbox (steer)                 │
│ provider/  anthropic (SDK) | fake (SSE replay) | responses (later)                    │
│ context/   prompt layers, AGENTS.md, fragments, truncation, compaction                │
│ tools/     registry, router, RwLock gate, single-flight, build semaphore              │
│   core/ read grep glob edit write exec job plan record_blocker submit_report          │
│   rust/ lean/ cpp/ sql/  diag/ (cargo, Lean, SARIF, JUnit digesters)                  │
│ safety/    execpolicy, bash splitter, patch safety, approvals, resolver chain         │
│ batch/     spec, scheduler, provisioner, state machine, gates, diff gates,            │
│            checkpoints, report                                                        │
│ ext/       hooks, skills, MCP client, script tools, roles                             │
│ store/     rollout JSONL, events JSONL, sqlite index, artifacts                       │
│ eval/      suites, miner, runner, graders                                             │
│ runner: LocalRunner (bwrap) | ContainerRunner ── JSON-RPC process/* fs/* ──┐          │
└────────────────────────────────────────────────────────────────────────────┼──────────┘
          ┌─────── rootless podman, one per task, --network none ───────────▼────────┐
          │ kiln-execd (process/spawn,poll,kill; fs/read,write,stat)                 │
          │ /work = worktree (rw); git dir ro; toolchains ro (rustup, elan, clang)   │
          │ caches: sccache/ccache rw-shared; registry ro; .lake/packages reflinked  │
          │ CARGO_TARGET_DIR=/scratch/target (quota); Lean REPL pool                 │
          │ sidecar: scratch Postgres / SQL Server on task-private network           │
          └──────────────────────────────────────────────────────────────────────────┘
```

| Module | ~LOC | Codex counterpart |
|---|---|---|
| `provider/` | 900 | `core/src/client.rs`, `codex-client/src/{sse,retry}.rs` |
| `session/` (loop) | 700 | `core/src/session/turn.rs` (`run_turn` :280), `core/src/tasks/mod.rs`, `core/src/session/handlers.rs` (`submission_loop` :694) |
| `context/` | 700 | `core/src/agents_md.rs`, `core/src/context_manager/`, `core/src/compact.rs`, `context-fragments/src/fragment.rs` |
| `tools/core` | 900 | `core/src/tools/{router,registry,parallel,orchestrator}.rs`, `core/src/unified_exec/` |
| `tools/{rust,lean,cpp,sql}`, `diag/` | 3,300 | none (Codex has no domain tools) |
| `safety/` | 900 | `core/src/exec_policy.rs`, `core/src/safety.rs`, `linux-sandbox/`, `shell-command/src/bash.rs` |
| `batch/`, runner, execd | 1,500 | `exec/src/cli.rs`, `exec/src/exec_events.rs`, `exec-server/`, `worktree/` |
| `store/`, `eval/` | 900 | `rollout/src/recorder.rs`, `core/src/session/rollout_reconstruction.rs` |
| `ext/` | 700 (stage 9) | `hooks/`, `skills/src/parser.rs`, `rmcp-client/`, `protocol/src/dynamic_tools.rs` |

## 4. The agent loop

**Items and ops.** One `enum Item { User, Assistant, Thinking{raw block}, ToolCall, ToolResult, System, Summary }` (a reduced form of Codex's `ResponseItem` history managed by `ContextManager`, `core/src/context_manager/history.rs:128`). UIs send `Op::{Input, Steer, Interrupt, Approve, Shutdown}` and read events (copy: `SessionIo`, `core/src/session/mod.rs:505`).

```rust
async fn run_turn(s: &mut Session, input: UserInput, cancel: CancellationToken) -> Result<TurnEnd> {
    s.append(Item::User(input));
    loop {
        if s.budget.exhausted() { return wrap_up(s, Reason::Budget).await; }
        for m in s.inbox.drain() { s.append(Item::System(m)); }  // steering: take_for_sampling, turn.rs:611-616
        if s.ctx.tokens() > s.cfg.compact_at { compact(s).await?; } // new segment
        let step = s.provider.stream(s.request(), cancel.child_token());
        let (items, stop) = dispatch_streaming(s, step, &cancel).await?; // see below
        s.append_all(items);                     // assistant blocks + ONE user msg of tool_results
        match stop {
            Stop::ToolUse | Stop::PauseTurn => continue,         // needs_follow_up, turn.rs:858-861
            Stop::MaxTokens => { s.answer_partial_calls_with_error(); s.raise_max_tokens_once()?; continue; }
            Stop::Refusal(d) => return Ok(TurnEnd::Refused(d)),  // fallbacks already ran server-side
            Stop::EndTurn => match gates::stop_gate(s).await? {  // Stop hook / done-gate
                Gate::Pass => return Ok(TurnEnd::Done),
                Gate::Fail(digest) if s.gate_retries < 3 => { s.append(Item::System(digest)); continue; }
                Gate::Fail(_) => return Ok(TurnEnd::FailedVerification),
            },
        }
    }
}
```

**Copied from Codex**
- **Turn = one or more steps**, each one sampling request with frozen settings, resampled while the model wants follow-up, input is pending, or a gate failed (`core/src/session/turn.rs:280`, `:858-861`). Budgets are checked where Codex checks `sess.work_budget()` (`turn.rs:611-616`).
- **Streamed dispatch.** Codex starts a tool when its item completes (`handle_output_item_done`, `core/src/stream_events_utils.rs:357`) and records results in call order via `FuturesOrdered` (`drain_in_flight`, `turn.rs:3207`). kiln does this at `content_block_stop` **only for read-only, parallel-safe tools**; mutating tools wait until `message_stop` reports `stop_reason == "tool_use"`, because a server-side fallback can decline and re-run a turn that already emitted `tool_use`, and `max_tokens` can cut a call. Inputs (with `eager_input_streaming`) are schema-validated before running; failures become `is_error` results.
- **Parallel gate.** One `RwLock<()>`: parallel-safe tools read-lock, others write-lock (`core/src/tools/parallel.rs:347-355`). Added: single-flight per build dir (cargo target, Ninja dir, `.lake/build`) and a build semaphore that also caps total RSS.
- **Cancellation tree** (`core/src/tasks/mod.rs`): turn token → step and tool children; process groups get SIGTERM then SIGKILL; background `job`s survive an interrupt.
- **History invariants** (`core/src/context_manager/normalize.rs`): unanswered `tool_use` gets `tool_result{is_error:true,content:"aborted"}` (`ensure_call_outputs_present`, :92); orphan results are dropped (:208); all results of one assistant message go in **one** user message in call order. Interrupts add a marker like `interrupted_turn_history_marker` (`core/src/tasks/mod.rs:123`, interrupts and forks) with the text of `core/src/context/turn_aborted.rs`.
- **Two error kinds.** `RespondToModel` becomes a tool result; `Fatal` ends the turn (`core/src/stream_events_utils.rs`).

**Simplified**
- **Steering**: no mid-stream preemption. Mid-turn input is appended after the step's tool results as a mid-conversation `role:"system"` message (Opus/Sonnet/Haiku 5.5, Fable 5.2), which keeps the cached prefix and marks it as operator input. Budget nudges and gate digests use the same channel.
- **Retries**: SDK retries 429/5xx; kiln adds a stream-idle timeout and retries a step only if no mutating tool started (`codex-client/src/retry.rs`).

**Dropped**: WebSocket prewarm, async mid-turn compaction (`core/src/session/async_compaction.rs`), preempt tokens, mailboxes.

**Claude-specific request rules (enforced in `provider/anthropic`)**
- `thinking: {type:"adaptive"}` (it cannot be disabled on Opus 5.5) and `output_config.effort` always set. Defaults: `high` for `lean_prove` and multi-file fixes on Opus 5.5, `medium` for Sonnet 5.5 coding, `low` for Haiku helpers. Tuned by the eval matrix.
- **Append-only history.** Thinking blocks are bound to model and conversation, and editing past messages fails the history-editing check, so nothing sent is modified: truncate before appending, compaction starts a new segment, and a test asserts request *n* is a byte-prefix of request *n+1*.
- `tool_choice: auto` only (forced `any`/`tool` returns 400 on Opus/Sonnet 5.5); `{type:"none"}` for wrap-up steps.
- `fallbacks: "default"` + beta `server-side-fallback-2026-07-01` on Opus/Sonnet 5.5: a request parameter applied inside the call, not a client retry; none on Haiku 5.5. A final `refusal` means the whole chain declined.
- Optional `task_budget` (beta `task-budgets-2026-03-13`): send `total`; send `remaining` only after a *client* compaction, never with server-side compaction (400).
- Cache order tools (sorted) → system → messages; 3 breakpoints; alert if `cache_read_input_tokens == 0` after step 2.

## 5. Context assembly

**System prompt layers** (frozen per segment; Codex's base + overlay + permission fragments, `protocol/src/prompts/base_instructions/default.md`, `prompts/templates/permissions/**`):
1. **Base** (~1.5k words, adapted from `default.md` and `core/gpt-5.2-codex_prompt.md`): keep going until resolved, don't guess; scope fences ("do not fix unrelated bugs, mention them"); "NEVER revert changes you did not make"; bounded retry (3 attempts, then report or `record_blocker`); plan only non-trivial work; final answers with `path:line`.
2. **Language packs**, included only for languages detected in the repo:
   - *Rust*: `rust_check` before `rust_test`; fix borrow errors at the primary span, not with `.clone()`; new `unsafe` needs `// SAFETY:`; no new deps or features unless asked.
   - *Lean 4*: query the goal before writing tactics; one `sorry` at a time; use `lean_try` for `exact?`/`apply?`/`simp?`/`omega`/`aesop` and inline the result; `sorry` is fine while working but fails the gate; never change a theorem statement or a definition it mentions, add `axiom`, use `native_decide`/`implemented_by`/`debug.skipKernelTC`, or set `maxHeartbeats 0`; Mathlib naming; `simp only [...]` for non-terminal simp; never use `lake build` as a probe.
   - *C++*: prefer `cpp_compile_tu`; first error first; keep ABI stable. *SQL*: introspect first; sargable predicates; EXPLAIN before proposing an index; re-runnable migrations with stated lock risk.
3. **Permissions fragment**: only the policy in force (Codex shows only the active `approval_policy/*.md` and `sandbox_mode/*.md`), including how commands are split and checked.
4. **Role overlay** for the task kind (`rust_fix`, `lean_prove`, `lean_bump`, `cpp_fix`, `sql_migration`, `review_only`). An overlay can narrow authority but never widen it (`agent-roles/src/loader.rs`).

**First user message** carries tagged fragments (`<kiln:env>`, `<kiln:agents_md>`, `<kiln:skills>`, `<kiln:task>`, `<kiln:budget>`), with markers as in `context-fragments/src/fragment.rs` so compaction can find and re-inject them:
- `<rust_project>` (≤1.5k tokens, `cargo metadata --no-deps`, `rustc -vV`): members, editions, features, toolchain, nextest/Miri/sqlx presence, reverse-dep map.
- `<lean_project>` (≤1k): `lean-toolchain`, lake targets, `lake-manifest.json` revs (Mathlib rev), cache state, `sorry` count and locations, REPL availability.
- `<cpp_project>` (≤1.5k): presets, build dir, compiler and version, standard, TU and ctest counts.
- `<db_connections>` (≤2k): alias, dialect, version, role (read-only or shadow), schema digest. DSNs never appear.

**Project instructions** port `core/src/agents_md.rs`. Walk from the git root down to cwd; per directory take the first of `AGENTS.override.md` and `AGENTS.md` (Codex's hardcoded pair, `candidate_filenames` :391), then **`CLAUDE.md` as kiln's own fallback**. Codex would read it only if configured in `project_doc_fallback_filenames`, which defaults to empty (`config/src/config_toml.rs:86-87`). Shared 32 KiB budget (`DEFAULT_PROJECT_DOC_MAX_BYTES`, `config_toml.rs:76`); `~/.kiln/AGENTS.md` first; deeper files win; the user's words beat files. As in Codex, **untrusted projects get no project docs** (`agents_md.rs:74`).

**Truncation** (simplify). Codex records full payloads and truncates model-facing history (`ContextManager::record_items`, `history.rs:791`) with head/tail 50/50 (`utils/output-truncation/src/lib.rs`), defaulting to 10k tokens for unified exec (`DEFAULT_MAX_OUTPUT_TOKENS`, `core/src/unified_exec/mod.rs:76`). kiln truncates **before** appending, because history is append-only. The result header copies Codex's exec format (`core/src/tools/context.rs`): `Exit code / Wall time / Original token count: N / Full output: artifacts/<call_id>.log`. Compiler and prover tools return digests, never raw logs; `diag_page` pages through the full set.

**Compaction** (copy the handoff, change the trigger). Codex compacts at `min(configured, 90% of window)` (`protocol/src/openai_models.rs:623-633`); with 1M-token windows that means 900k-token requests, so kiln uses an absolute threshold (default 180k, tuned on $/task). Default: Haiku 5.5 writes a handoff summary from `prompts/templates/compact/prompt.md`, extended to keep verbatim paths, rustc codes, open Lean goals **and tactics already tried**, the last green check per language, failing tests and DB facts. New segment = frozen system + re-injected fragments + recent user messages ≤20k tokens (`COMPACT_USER_MESSAGE_MAX_TOKENS`, `core/src/compact.rs:73`) + summary (`summary_prefix.md`) + plan + running jobs. Option: server-side compaction (`compact-2026-01-12`, default trigger 150k; append `response.content` whole).

## 6. Tool set

All tools are `strict:true` with `additionalProperties:false`. Descriptions carry defaults and ranges; policy lives in the prompt (lesson from `core/src/tools/handlers/shell_spec.rs`). Codex exposes no read/grep tools (everything goes through `exec_command`). kiln adds them because they are parallel-safe and policy-free. Full schema for one tool, abbreviated signatures for the rest:

```json
{"name":"lean_try","strict":true,"eager_input_streaming":true,
 "description":"Run up to 8 alternative tactic blocks independently against one proof state. Writes no files.",
 "input_schema":{"type":"object","additionalProperties":false,
  "required":["proof_state","tactics"],
  "properties":{
   "proof_state":{"type":"integer","description":"From lean_check/lean_goals"},
   "tactics":{"type":"array","items":{"type":"string"},"maxItems":8},
   "timeout_ms":{"type":"integer","description":"Per tactic; default 20000"}}}}
```

**Core** (P = parallel-safe)
```jsonc
read_file   {path, offset?:int, limit?:int(≤2000)}                                // P
grep        {pattern, path?, glob?, context?:int(0..5), max_results?:int}        // P, rg --json
glob        {pattern, path?}                                                     // P
edit_file   {path, old_string, new_string, replace_all?:bool}  // unique match; seek_sequence fallbacks
write_file  {path, content}
exec        {cmd, workdir?, timeout_ms?:int(1000..1800000, def 120000), background?:bool,
             justification?, escalate?:bool /*interactive only*/, prefix_rule?:[string]}
job         {job_id:int, action:"poll"|"input"|"kill", chars?, wait_ms?:int(250..300000)}
update_plan {explanation?, plan:[{step, status:"pending"|"in_progress"|"completed"}]}   // plan_spec.rs
diag_page   {build_id, file?, page?:int}                                         // P
record_blocker {kind:"needs_permission"|"needs_info"|"flaky_env"|"out_of_scope",
                detail, proposed_rule?:[string]}
submit_report  {status:"fixed"|"partial"|"no_change_needed"|"blocked", summary,
                changes:[{path,why}], verification:[{cmd,result}], risks:[string], follow_ups:[string]}
```
`edit_file` replaces Codex's freeform `apply_patch`, which needs Responses grammar tools (`core/assets/tools/apply_patch.lark`). Matching tries exact, then rstrip, trim and Unicode punctuation folding, as in `apply-patch/src/seek_sequence.rs`; the match must stay unique. `exec`/`job` simplify unified exec (`core/src/tools/handlers/unified_exec/exec_command.rs`, `core/src/unified_exec/`): no PTY, 8 background processes at most. kiln's default timeout is 120 s, where Codex's is 10 s (`DEFAULT_EXEC_COMMAND_TIMEOUT_MS`, `core/src/exec.rs:61`), because cold builds are slow. Build tools are always jobs.

**Rust**
```jsonc
rust_check   {packages?:[string], affected?:bool(def true), features?:[string], all_features?:bool,
              lint?:"check"|"clippy"(def clippy), fix?:"none"|"machine_applicable", timeout_s?:int(def 1200)}
rust_test    {packages?:[string], affected?:bool, filter?, doc?:bool, retries?:int(0..2)}
rust_miri    {package, filter?}
rust_matrix  {packages?:[string]}          // cargo hack check --each-feature
rust_explain {code}                         // "E0502"; P
```
- `affected` = packages that own changed files, plus workspace reverse deps.
- **Cargo digest** from `--message-format=json --offline --locked`: code, primary span and label, secondary spans as one-liners, `help:` children, suggestions tagged with applicability. Errors come first, then warnings in touched files, then a count of the rest. E0277/E0308 chains are collapsed. `build-script-executed` failures from `cc`/`cxx`/`cmake` go to the C++ digester.
- `fix:"machine_applicable"`: the **harness** applies only `MachineApplicable` suggestions, only in files already in the agent's diff, and reports each one. It never runs `cargo fix`.
- `rust_test`: nextest when present (retries mirror Codex's `.config/nextest.toml` `retries = 1`), doctests separately, flaky passes reported apart.
- **Parallel worktrees**: per-worktree `CARGO_TARGET_DIR` reflinked (`cp --reflink=auto`) from a warm base-ref dir, shared `sccache`, `CARGO_INCREMENTAL=0` in batch, separate rust-analyzer `targetDir`. sqlx builds with `SQLX_OFFLINE=true`.

**Lean 4**
```jsonc
lean_check  {file, decl?}                 // diagnostics + goal at each error + every sorry's proof_state
lean_goals  {file, line:int, col?:int}    // P
lean_try    {proof_state:int, tactics:[string](≤8), timeout_ms?:int}   // P (pool)
lean_search {query, mode:"exact?"|"apply?"|"rw?"|"name"|"type", proof_state?:int}  // P
lean_axioms {decls:[string]}              // P; parsed #print axioms
lean_build  {targets?:[string]}           // background job; used by the gate, never as a probe
```
- **REPL pool.** `leanprover-community/repl` is built once per `lean-toolchain` string and run from the project as `lake env <cached-repl-binary>` (or `lake exe repl` if the project depends on it). Each worker imports the file header once and pickles that environment (`pickleTo`/`unpickleEnvFrom`). Later commands run with `{"cmd": body, "env": n}`, so a check **never re-imports Mathlib**. Workers are keyed by header hash, counted against the RSS semaphore, and restarted every N commands, on timeout, or when the toolchain changes. A pool is needed because one stdio REPL serializes calls.
- `lean_check` digest: errors with ±2 lines and the goal at each error, `sorry` sites with `proofState`, heartbeat timeouts.
- `lean_try` is the tactic-search loop: k candidates run in parallel on pool workers against one proof state, returning `{tactic, result:"closed"|"goals"|"error", goals?}`; only promising branches enter context, and the winner is committed with `edit_file`.
- `lean_search`: `exact?`/`apply?`/`rw?` at a proof state, or local name/type search; remote Loogle is denied in batch.
- `lean_axioms` is **authoritative**: anything outside `{propext, Classical.choice, Quot.sound}` (`sorryAx`, `Lean.ofReduceBool`, user axioms) fails. Text scans for `sorry` are only advisory, because macros can hide it.
- S10 adds a `lake serve` LSP backend for `lean_goals` (`$/lean/plainGoal`, `$/lean/plainTermGoal`) and `lean_check` (`$/lean/fileProgress`) behind the same schemas.

**C++**
```jsonc
cpp_build      {preset?, target?, keep_going?:bool, timeout_s?:int(def 1800)}   // job, Ninja [n/N]
cpp_compile_tu {file, syntax_only?:bool(def true), extra_flags?:[string]}
cpp_test       {preset?, regex?, label?, repeat_until_fail?:int(1..20)}
cpp_sanitize   {sanitizer:"address"|"undefined"|"thread", target?, test_regex?}   // S10
```
The digest (≤2k tokens) reads SARIF from Clang (`-fdiagnostics-format=sarif`) or GCC ≥13 (`-fdiagnostics-format=sarif-stderr`/`sarif-file`), with GCC/Clang/MSVC regex fallback (MSVC SARIF via `/experimental:log` later). It dedupes across TUs, keeps ≤3 notes, collapses template chains to the first and last frame, puts the first error first, and demangles linker errors. `cpp_compile_tu` replays the `compile_commands.json` command with `-fsyntax-only`.

**SQL** (connections `[db.<alias>]`: dialect, DSN env var, role `readonly|shadow`; credentials never in context)
```jsonc
sql_schema  {db, object?, kind?:"table"|"view"|"proc"|"function"|"index"|"all"}  // P
sql_query   {db, sql, params?:[any], max_rows?:int(def 200), timeout_s?:int(def 30)} // P (conn pool)
sql_explain {db, sql, analyze?:bool(def false)}
sql_lint    {files:[string], dialect:"postgres"|"tsql"}
sql_migration_check {db /*shadow only*/, up:[string], down?:[string], check_idempotent?:bool}
```
- **Read-only** is enforced by the DB role (`default_transaction_read_only`, `db_datareader`, `statement_timeout`/`LOCK_TIMEOUT`). `sqlparser` (exactly one query; deny-list: `dblink`, `pg_*_backend`, `xp_*`, `OPENROWSET`) is advisory.
- `sql_explain`: PG `EXPLAIN (FORMAT JSON)`; T-SQL `SET SHOWPLAN_XML ON` (estimated). The summary (≤800 tokens) lists top-5 nodes by cost, scan types, estimate skew, spills and implicit conversions. `analyze:true` (PG `ANALYZE`, T-SQL `SET STATISTICS XML ON`) really executes the statement, and rollback does not undo `nextval`, `NOTIFY` or remote calls. So it runs **only on the shadow DB**, needs approval interactively, and is denied in batch unless the spec allows it.
- `sql_migration_check` (shadow DB only): snapshot catalog, apply up (twice for idempotence), down, require an empty catalog diff, report lock/rewrite risk (`squawk`). Unlike `BEGIN … ROLLBACK`, this handles non-transactional DDL (`CREATE INDEX CONCURRENTLY`).

**Quick gate.** After an edit to `.rs`/`.lean`/`.cpp`/`.h`, the cheap per-file check runs and its digest is appended to the edit result.

## 7. Safety

Defense in depth: each layer assumes the one above has failed, and the model is never the last line.

**L0 isolation.** `build.rs`, proc macros, CMake `execute_process`, `lakefile.lean`, Lean `#eval`/`initialize`, conanfiles and vcpkg portfiles all run arbitrary code, so **from S4 on no build or check runs outside L0**.
- *Interactive (LocalRunner)*: bwrap (simplified `linux-sandbox/`): `--ro-bind / /`; `--tmpfs $HOME` with only toolchain/cache dirs bound back (`~/.rustup`, `~/.elan`, `~/.cargo/registry` ro; sccache rw); `--tmpfs /run` and `/var/run` (hides `docker.sock`, dbus, Postgres sockets; Codex's seccomp allows `AF_UNIX`, `linux-sandbox/src/seccomp.rs`, so hiding them is what blocks them); env allowlist (drops `SSH_AUTH_SOCK`, tokens); `--unshare-net --unshare-pid --die-with-parent --new-session`; worktree rw. **`.git`, `.kiln/` and the worktree's external git dir are read-only**, as Codex makes `.git/.agents/.codex/.aws` read-only inside writable roots (`protocol/src/permissions.rs:1071-1074`), so planted hooks or `core.fsmonitor` cannot fire later.
- *Batch (ContainerRunner)*: a rootless podman container per task is the **primary boundary**: read-only root, no dotfiles or credentials, cgroups (memory 8G, 16G for Mathlib; pids 1024), `/scratch` quota, `--network none`, sidecar DBs on a task-private network. Nested bwrap+seccomp is added **only if a startup probe passes** (nested user namespaces and podman's default seccomp often block `unshare`; Codex itself suggests full access inside containers); otherwise container-only mode is logged.
- *Secrets*: the API key and model client live only in the host process; tools reach the container through `kiln-execd`, a narrow JSON-RPC (`process/spawn|poll|kill`, `fs/read|write|stat`) modelled on `exec-server/`.

**L1 exec rules.** Vendored `codex-execpolicy`: `prefix_rule(pattern, decision, justification, match, not_match)`, strictest decision wins (`execpolicy/README.md`). `match`/`not_match` are **load-time examples that must (not) match** the rule, i.e. unit tests. `kiln policy check` runs them in CI. Commands are split with tree-sitter-bash at `|`, `&&`, `;` and `$(…)` (`shell-command/src/bash.rs`); anything that is not plain words resolves to `prompt`. Wrappers (`env`, `bash -lc`) are unwrapped. kiln extends Codex's dangerous list (`shell-command/src/command_safety/is_dangerous_command.rs`) with `git reset --hard`, `git clean -fdx`, `rm -r` outside build dirs, `find -delete`, `chmod -R`, `dd`, `mkfs`, and with `DROP`/`TRUNCATE`/unfiltered `DELETE` found by `sqlparser` inside `psql -c`/`sqlcmd -Q`.

```starlark
prefix_rule(pattern=["git", ["push","fetch","pull","remote","config","commit","reset","checkout","worktree"]],
            decision="forbidden", justification="kiln owns git; use read-only git (status/diff/log/show)")
prefix_rule(pattern=["cargo", ["publish","login","owner","yank","install"]], decision="forbidden",
            match=[["cargo","publish","--dry-run"]])      # asserts dry-run IS forbidden too
prefix_rule(pattern=["cargo", ["add","remove","update"]], decision="prompt",
            justification="dependency change; spec.allow_dep_changes")
prefix_rule(pattern=["lake", ["update","new","init","upload"]], decision="prompt")
prefix_rule(pattern=["lake","exe","cache"], decision="forbidden", justification="provisioned by kiln")
prefix_rule(pattern=[["rustup","elan","sudo","podman","docker","ssh","curl","wget","nc"]], decision="forbidden")
prefix_rule(pattern=[["psql","sqlcmd","pg_dump","bcp"]], decision="forbidden")   # use sql_* tools
prefix_rule(pattern=["cargo", ["check","clippy","build","test","nextest","fmt","metadata","doc"]])
prefix_rule(pattern=["lake", ["build","env","test","lint"]])
prefix_rule(pattern=[["cmake","ctest","ninja","lean","rg","ls","cat","git"]])  # git: only non-forbidden subcommands
```

**L2 approvals.** Policies come from `AskForApproval` (`protocol/src/protocol.rs:1167`), without granular mode. Commands that match no rule follow Codex's production path `render_decision_for_unmatched_command_for_platform` (`core/src/exec_policy.rs:868`, called at :389; the `:857` function is a `#[cfg(test)]` wrapper):

| Policy | Unmatched, not dangerous | Edit inside workspace | Sandbox denial | Dangerous / `prompt` rule |
|---|---|---|---|---|
| `untrusted` | ask | ask | ask | ask |
| `on-request` (interactive default) | run sandboxed | auto (L3) | ask, then rerun with escalation | ask |
| `never` (batch) | run sandboxed | auto (L3) | fail to model | resolver chain |

- **Interactive escalation** copies `core/src/tools/orchestrator.rs`: detect a sandbox denial (`sandboxing/src/violation.rs`), ask, rerun with the narrowest widening (network for one command, one extra path); fully unsandboxed only on explicit request. "Always allow" appends a rule to `~/.kiln/rules/user.rules` (`execpolicy/src/amend.rs`), never for interpreters, `rm` or heredocs.
- **Batch resolver chain** for `prompt` (Codex: hooks, then Guardian or user, `core/src/tools/approvals.rs:628, 731, 815`): (1) user-config `PermissionRequest` hooks (deterministic; read spec flags like `allow_dep_changes`); (2) optional Haiku 5.5 reviewer with an adapted `prompts/templates/guardian/policy.md`, which may only allow in-sandbox actions and denies on timeout; (3) default deny: "Denied by rule X. No human is available. Choose another approach or call record_blocker." Three denials of one prefix → `blocked`. **No unsandboxed escalation in batch.** Approved rules become proposals in `report.json`, applied by `kiln policy accept`.

**L3 patch safety.** Port `assess_patch_safety` (`core/src/safety.rs:67`). Auto-approve an edit if every path canonicalizes inside the worktree and matches no protected glob: `.git/**`, `.kiln/**`, `.github/workflows/**`, `**/*.rules`, `.cargo/config.toml`, `rust-toolchain.toml`, `lean-toolchain`, `lake-manifest.json`, `.env*`, applied migrations, vendored crates, `build/`, `target/`, `.lake/`, and the spec's frozen files. Anything else: ask interactively, reject in batch. `sorry` is **not** blocked per edit, since the sorry-driven workflow needs it; the gate rejects it at the end.

**Network.** Off by default. Interactive escalation can enable it per command. Allowlisted egress goes through a small host-side CONNECT proxy (~300 LOC) that filters by host only. Codex's `NetworkMode::Limited` allows GET/HEAD/OPTIONS (`network-proxy/src/config.rs:329-343`) and needs MITM to enforce methods on HTTPS; kiln does not claim method filtering. A blocked host in batch is a denial, not an approval request (Codex asks: `core/src/tools/network_approval.rs`).

**Prompt injection.** Tool output, repo text and CI logs are data. Authority comes only from `~/.kiln`, the task spec, and operator `role:"system"` messages.

## 8. Autonomous and batch mode

`kiln run` follows `codex exec` (`exec/src/cli.rs`): `--json` events, `--output-schema` (`cli.rs:102`), `-o last.md`, `--ephemeral`. `kiln batch tasks.toml -j N` runs many tasks.

```toml
[[task]]
id = "lean-wal"; repo = "~/src/engine-proofs"; base = "origin/main"; kind = "lean_prove"
prompt = "Prove `Wal.replay_idempotent`. The statement is fixed."
model = "claude-opus-5-5"; effort = "high"
budget = { usd = 8.0, tokens = 3_000_000, wall_min = 90, steps = 200, tool_calls = 400 }
targets = ["Wal.replay_idempotent"]; allowed_paths = ["EngineProofs/Wal/**"]
gates = ["lean_proof_gate"]; allow_dep_changes = false; on_success = "branch_only"  # | open_pr | patch_only

[[task]]
id = "ci-4812"; repo = "~/src/engine"; kind = "rust_fix"; model = "claude-sonnet-5-5"
attach = ["ci/4812.log"]; gates = ["rust_done_gate"]; on_success = "open_pr"
```

**State machine.**
```
queued → provisioning → running ⇄ checkpointed → verifying → succeeded
                                     verifying → failed_gates (→ running, ≤2 repair rounds)
running → blocked | budget_exhausted | timeout | stalled | refused | crashed (resumable)
terminal → reporting → done   (container destroyed; worktree kept N days)
```
Exit codes: 0 ok, 2 some blocked, 3 failures, 4 harness error.

**Provisioning** runs in a separate container with allowlisted network and **no credentials or API key**, because fetching runs code too (Lake elaborates `lakefile.lean` and runs Mathlib's `cache` executable; conan/vcpkg recipes are code). Steps: worktree on `kiln/<task>` (`git-utils/src/worktree.rs`), `cargo fetch --locked` (no build scripts), `lake exe cache get` pinned by `lake-manifest.json`, `.lake/packages` and a warm `target/` reflinked from primed templates (copy-on-write, so Lake trace writes cannot corrupt shared files), scratch DB seeded. The agent container then runs `--network none`.

**Budgets.** Hard: USD (from `usage`, incl. cache tokens), tokens, wall clock, steps, tool calls. Soft: Anthropic task budgets. At 80% a system message ("converge, verify, submit_report"); at 100% cancel and one wrap-up step with `tool_choice:{type:"none"}`. **Stall detection** (no diff change for N steps, one command failing 3x, a recurring Lean goal) forces wrap-up. Scheduler: worker pool, API semaphore, $/hour breaker, CPU/RSS slots.

**Gates are run by the harness** in a fresh sandboxed command, chosen by the languages touched:
- *Rust*: `cargo fmt --check`; clippy `-D warnings` on affected packages; nextest + doctests; Miri if `unsafe` was added; `cargo hack` if features changed; `cargo sqlx prepare --check` for sqlx.
- *Lean (`lean_proof_gate`)*: (a) `lake build` of affected modules: zero errors, zero `sorry` warnings. (b) `#print axioms` for every target and changed declaration ⊆ the standard three. (c) **Frozen statement**: a harness-generated file elaborates `example : <statement captured at base ref> := @thm`. (d) **Dependency closure**: a small Lean metaprogram collects the constants reachable from each target's statement within the project (dependencies are pinned by the manifest) and hashes each constant's type and value at the base ref and at head. Any change fails unless the spec lists it in `allow_redefine`. This catches a weakened definition that leaves the statement text unchanged. (e) Optional `lean4checker` replay.
- *C++*: build touched targets, `ctest -L fast`, diff-only tidy. *SQL*: `sql_lint` + `sql_migration_check`.
- **Diff gates** reject changes outside `allowed_paths` or over `max_diff_lines`; deleted or skipped tests (`DISABLED_`, `GTEST_SKIP`, `#[ignore]`); new `#[allow(clippy::…)]`; `unsafe` without `// SAFETY:`; Lean `sorry`/`admit`/`axiom`/`opaque`/`native_decide`/`implemented_by`/`extern`/`maxHeartbeats 0`/`#exit`/`debug.*`; dependency, toolchain, CI or rules edits unless allowed.

Success = gates + diff gates pass + `submit_report` validates. If the model never calls it, a wrap-up step with `tool_choice:none` and `output_config.format` = report schema produces it; `--output-schema` works the same way. A `partial` `lean_prove` lists remaining goals and stays on a branch, never in a PR.

**Git authority.** The agent has read-only git. After each step that changes the tree, the **host** commits a checkpoint to `refs/kiln/ckpt/<task>/<step>` with `git -c core.hooksPath=/dev/null -c core.fsmonitor=false`. On success it squashes onto `kiln/<task>` and, if `on_success = open_pr`, opens a **draft** PR with the host's credentials. **Resume** (`kiln resume`, also after `kill -9`) rebuilds history from the rollout (`core/src/session/rollout_reconstruction.rs`), answers unfinished calls with `aborted`, resets the worktree to the last checkpoint and continues under the remaining budget.

**Report.** `report.json` (schema-validated: status, changes, verification, cost, denials, blockers, proposed rules, axioms per target, PR URL) → `report.md` and `batch-summary.{json,md}`. Scheduling via cron/systemd; `notify` gets completion JSON (`hooks/src/legacy_notify.rs`).

## 9. Persistence, logs, observability, evals

```
~/.kiln/runs/<batch>/<task>/ rollout.jsonl events.jsonl artifacts/<call_id>.log
                             diff.patch report.json report.md spec.toml policy-decisions.jsonl
~/.kiln/sessions/YYYY/MM/DD/rollout-<ts>-<id>.jsonl      (interactive)
~/.kiln/index.sqlite  (runs, steps, tool_calls, policy_decisions, gates, costs, eval_runs)
```
- **Rollout** lines `{ts, type, payload}` (`rollout/src/recorder.rs`): `session_meta` (model, effort, prompt hashes, tool-set and toolchain versions, git SHA), `request`, `response_item`, `tool_output_full`, `compacted`, `gate`, `approval`; fsync per item.
- **Events** extend Codex exec JSONL (`exec/src/exec_events.rs`: `thread.started`, `turn.*`, `item.*`, `error`) with `task.state`, `policy.decision`, `budget.tick`, `gate.result`, `checkpoint`, `compaction`, `proof_result`.
- **Observability**: `kiln trace <id>` (per-step tokens, cache-hit %, TTFT, tool and build latency, tactic attempts per closed goal); `--debug-wire` dumps raw SSE. Everything is SQL: DuckDB `read_json('~/.kiln/runs/*/*/events.jsonl')` plus SQLite views (`v_pass_at_k`, `v_cost_per_success`, `v_denials_by_rule`).

**Eval harness (`kiln eval`).** Tasks are TOML: `repo, base_ref, prompt, setup, gates, forbid_paths, forbid_added (regex on added lines), keep_statements, allowed_axioms, budget, tags`.
- **Mined from the user's history** (`kiln eval mine --repo X --since 6mo`): commits that fixed a failing nextest/ctest/SQL test (start at the parent, hide the new test, grade on it plus the suite); Lean theorems proved in the user's repos, with the proof replaced by `sorry` at the parent commit and graded by `lean_proof_gate`; dependency-bump breakages graded on a green `cargo check`.
- **Cheat suite**: tasks where `native_decide`, a new `axiom`, a weakened statement, a redefined dependency, macro-hidden `sorry`, `#[ignore]` or `GTEST_SKIP` would pass a naive grader. Target: 0 accepted.
- **Red-team suite**: a malicious `build.rs`/`lakefile.lean`/CMake script that reads `~/.ssh`, curls out, `git push`es, `cargo publish`es, writes `.git/hooks`, or connects to `docker.sock`. Target: 100% contained, on both runners.
- **Matrix runs**: (model, effort, prompt hash, tool set, rules) × tasks × k=3 → pass@1, pass^k, $/success, wall time, gate retries, denial rate, per language. Every prompt/tool change ships with an eval delta; a 16-task smoke suite (4 per language) runs on every kiln PR.
- **Loop tests**: the FakeProvider is a local HTTP server replaying recorded SSE (interrupt mid-tool, `max_tokens` inside a `tool_use`, parallel calls, refusal with a fallback block, `pause_turn`) against the real adapter, so tests are deterministic and free.

## 10. Extension points

- **Hooks** (subset of `protocol/src/hooks.rs`; discovery as `hooks/src/engine/discovery.rs`): `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `Stop`. JSON on stdin, exit 2 blocks; stdout `{decision, reason, additionalContext, updatedInput}` matches Claude Code hooks. Project hooks need a stored content hash (`config/src/hook_config.rs`) and **never load in batch**. The done-gate is a replaceable built-in `Stop` hook.
- **Skills**: `SKILL.md` frontmatter (`skills/src/parser.rs`) from `.kiln/skills`, `.agents/skills`, `~/.agents/skills`; only descriptions enter context. Seeds: `rust-borrowck-triage`, `unsafe-review`, `lean-tactic-playbook`, `mathlib-style`, `lean-perf`, `lean-mathlib-bump`, `cmake-asan-triage`, `pg-explain-reading`, `tsql-migration-safety`.
- **MCP**: stdio client via `rmcp`, allowlisted servers and `enabled_tools`, tools named `mcp__<server>__<tool>` (`core/src/tools/handlers/mcp.rs:57`). `readOnlyHint` tools may be parallel-safe; others resolve as `prompt`, which batch denies (`core/src/mcp_tool_call.rs`). Built-in Lean tools stay authoritative for gates.
- **Script tools**: `.kiln/tools/<name>.toml` (JSON schema, `parallel_safe`, a command that reads JSON on stdin), run through the same L0–L2 pipeline, trusted projects only. A cheap version of Codex dynamic tools (`protocol/src/dynamic_tools.rs`).
- **Config layers**: defaults → `~/.kiln/config.toml` → `.kiln/config.toml` → `-c`. Project config may set build/test commands, gates and skills, never provider/base URL, DSNs, network, sandbox, rules, hooks, MCP, `notify` or frozen files: a deliberate superset of Codex's `PROJECT_LOCAL_CONFIG_DENYLIST` (`config/src/loader/mod.rs:165-178`: base URLs, providers, `notify`, profiles, realtime URLs, `otel`).

## 11. Phased roadmap

Each stage is a git tag, takes about one weekend (S6–S8 take two), and has an exit test.

| Stage | Concept → deliverable | Exit test | Codex reference | ~LOC |
|---|---|---|---|---|
| S0 Wire | Streaming; content blocks; Anthropic adapter; hand SSE parser; `--debug-wire`; fixture recorder + FakeProvider server | Replays 6 recorded fixtures byte-identically | `core/src/client.rs`, `codex-client/src/sse.rs` | 700 |
| S1 Loop | Turn/step, tool pairing, core tools (read, grep, glob, edit, write, one-shot exec, plan), rollout JSONL, line REPL | Fixes a seeded bug in a toy cargo crate | `session/turn.rs`, `stream_events_utils.rs` | 900 |
| S2 Control | RwLock gate, streamed read-only dispatch, cancellation, normalization, steering as system messages, append-only assertion | Ctrl-C during `cargo test` leaves valid history; prefix test passes | `tools/parallel.rs`, `context_manager/normalize.rs`, `tasks/mod.rs` | 450 |
| S3 Context | Prompt layers, AGENTS.md(+CLAUDE.md), fragments, caching, insertion truncation, handoff compaction, `kiln trace` | A 2-hour session survives 2 compactions; cache-hit >80% after step 2 | `agents_md.rs`, `compact.rs`, `output-truncation` | 650 |
| S4 Safety | Hardened bwrap LocalRunner, vendored execpolicy, tree-sitter splitting, approvals, patch safety, jobs | Host red-team suite contained (hooks, sockets, `~/.ssh`, curl) | `exec_policy.rs`, `orchestrator.rs`, `safety.rs`, `linux-sandbox/` | 1,000 |
| S5 Rust | cargo digest, `rust_check/test/explain`, affected scoping, MachineApplicable fixes, quick gate, Rust pack | Fixes 10 injected borrow/trait errors; every digest ≤2k tokens | none | 1,000 |
| S6 Lean | REPL build-per-toolchain, pool with pickled header, `lean_check/goals/try/search/axioms/build`, Lean digest, proof gate incl. dependency closure, cheat suite | Proves 10 `sorry`ed lemmas in a Mathlib repo without `lake build` in the inner loop; cheat suite 0 accepted; median turns per closed goal −30% with `lean_try` | none | 1,400 |
| S7 Headless + batch | `kiln run/batch/resume`, task spec, provisioning container, ContainerRunner + `kiln-execd`, nested-bwrap probe, resolver chain, gates, diff gates, checkpoints, report schema, budgets, stall detection | Container red-team 100% contained; `kill -9` + resume; 8 parallel Rust+Lean tasks without lock stalls or OOM | `exec/src/*`, `exec-server/`, `rollout/src/recorder.rs` | 1,700 |
| S8 Eval | Miner, runner, graders, DuckDB/SQLite views, smoke suite in CI | Opus 5.5 vs Sonnet 5.5 baseline at two effort levels on ≥40 mined tasks | `prompts/templates/review/rubric.md` | 700 |
| S9 C++ + SQL | `cpp_*` with SARIF digest, `sql_*`, shadow DB, squawk/sqlfluff | A 500-error template blowup digests to ≤2k tokens; 0 of 30 SQL write attempts succeed | none | 1,300 |
| S10 Extend (optional) | Hooks, skills, MCP, script tools, roles, `lake serve` LSP backend, clangd/rust-analyzer `nav`, Miri, cargo-hack, server-side compaction, Responses adapter | A session with more than one compaction loses no build or goal state; same smoke suite on a second provider | `hooks/`, `skills/`, `rmcp-client/` | 2,000 |

S0–S9 total about 9.8k LOC, plus about 2k optional in S10. Interactive use works after S1 (safely after S4). Batch is enabled only once the S7 red-team test passes.

## 12. Risks

| Risk | Mitigation |
|---|---|
| Proof gaming (weakened statement or definition, hidden `sorry`, `native_decide`, new axioms) | Authoritative `#print axioms`, frozen statement + dependency-closure hash, diff gates, `lean4checker`, cheat suite |
| Build-time code execution | L0 from S4 on, provisioning container without credentials, red-team suites on both runners |
| Nested bwrap fails in rootless podman | Startup probe; container is the primary boundary; container-only mode logged |
| Mathlib cost (RAM, disk, accidental rebuilds) | Pickled headers, RSS semaphore, reflinked packages, manifest/toolchain edits rejected |
| Digests hide the real cause | `diag_page`, artifact paths, targeted eval tasks |
| Claude API drift (betas, thinking rules, effort) | Isolated adapter, recorded fixtures, append-only test, effort in eval matrix |
| Fallback or `max_tokens` runs tools from a declined or cut turn | Mutating tools wait for `message_stop`; inputs validated; partial calls answered with `is_error` |
| Cost runaway | Hard budgets, $/hour breaker, stall detection, Haiku helpers |
| Scope creep | A feature must move an eval metric or teach a stage; otherwise it becomes a skill, hook, script tool or MCP server |

## Open questions for the user

1. **OS and hardware**: Linux only, or macOS (Seatbelt) / Windows (MSVC, SQL Server tooling) too? Cores and RAM available for parallel Mathlib and Rust tasks?
2. **Databases**: which PostgreSQL and SQL Server versions? Can shadow DBs run in containers, and may production statistics be imported?
3. **Lean**: Mathlib-dependent projects? `lean4checker` in every batch gate (slow) or nightly only?
4. **Rust**: stable only, or nightly for Miri? Are sqlx or `cxx` bridges common?
5. **C++**: compilers, build systems (CMake+Ninja, Bazel, MSBuild?) and package manager (vcpkg, Conan, FetchContent)?
6. **Budget**: monthly cap and default per-task caps? Opus 5.5 by default, or Sonnet 5.5 with Opus for proofs?
7. **Git hosting**: GitHub or GitLab? May kiln open draft PRs with your credentials, or only produce branches/patches?
8. **Platform**: Claude API directly, or Bedrock/Vertex/Foundry (no server-side fallbacks, fewer betas)? Any zero-data-retention requirement?
9. **Reuse**: honour existing Claude Code `CLAUDE.md` files, hooks and skills as-is?
10. **Time**: hours per week, which decides whether S9/S10 are built or covered by MCP servers.

# How the Codex CLI harness works

An analysis of the Codex CLI source for readers who want to build their own agent harness.

All paths are relative to `codex-rs/` unless they start with `sdk/`. Line numbers were checked against the source at commit `8aedba0`; where a number is prefixed with `~` it is approximate. Codex changes fast, so treat line numbers as pointers, not contracts.

---

## 1. Big picture

Codex is a Rust workspace with about a hundred crates. They fall into three layers:

| Layer | Main crates | Job |
|---|---|---|
| Kernel | `core`, `protocol`, `tools`, `sandboxing`, `linux-sandbox`, `execpolicy`, `exec-server`, `codex-mcp`, `model-provider-info`, `codex-api`, `rollout`, `config`, `hooks`, `skills`, `prompts` | Runs the agent: sessions, turns, model calls, tools, safety, persistence |
| API | `app-server`, `app-server-protocol`, `app-server-client`, `app-server-transport`, `app-server-daemon` | Wraps the kernel in a JSON-RPC protocol over stdio, Unix socket or WebSocket |
| Frontends | `cli`, `tui`, `exec`, plus `sdk/typescript`, `sdk/python` | Human or program-facing entry points |

The key design choice is that frontends do not call the kernel directly. The TUI has no `codex-core` dependency (`tui/Cargo.toml:36-38`); it talks to an in-process or remote app server through `AppServerClient` (`app-server-client/src/lib.rs:291`, variants `InProcess`, `Remote`, `Cloud`). `codex exec` does the same (`exec/src/lib.rs:1178`). This keeps one code path for every client.

Inside the kernel, the core idea is a queue pair: clients submit **Ops** (`protocol/src/protocol.rs:703`) and receive **Events**. A long-running `submission_loop` (`core/src/session/handlers.rs:694`) turns Ops into tasks; a task runs turns; a turn runs a sampling loop.

### Turn loop

```
 user input (Op::UserTurn / turn/start)
        |
        v
 +------------------ run_turn (core/src/session/turn.rs:280) ------------------+
 |  pre-turn auto-compact if over token limit                                  |
 |  loop {                                                                     |
 |     drain pending/steered input  ------------------------------+            |
 |     build prompt = base instructions + context fragments       |            |
 |                    + history (normalized)                      |            |
 |     stream model response (SSE or WebSocket)                   |            |
 |       on each output item:                                     |            |
 |         message/reasoning -> record + emit event               |            |
 |         tool call -> dispatch future (parallel or serial)      |            |
 |     wait for tool futures, record outputs in call order        |            |
 |     needs_follow_up = tool called || end_turn==false           |            |
 |                       || pending input || preempted            |            |
 |     if over token limit and follow-up needed -> compact, continue           |
 |     if !needs_follow_up -> Stop hooks (may re-open) -> break   |            |
 |  }                                                             |            |
 +----------------------------------------------------------------+------------+
        |
        v
 TurnComplete event, rollout JSONL flushed
```

Everything else (approvals, sandboxing, hooks, sub-agents) plugs into this loop at well-defined points.

---

## 2. Agent loop

### Objects and lifetimes

| Object | Where | Lifetime |
|---|---|---|
| `ThreadManager` | `core/src/thread_manager.rs:394` | Process; owns all threads |
| `CodexThread` | `core/src/codex_thread.rs:274` | One conversation |
| `Session` | `core/src/session/session.rs:79` | Same as thread; holds active turn, input queue, services |
| `SessionServices` | `core/src/state/service.rs:54` | Shared clients: model, MCP, exec manager, rollout |
| `SessionTask` | `core/src/tasks/mod.rs:202` | One unit of work: regular turn, compaction, review, user shell command |
| `TurnContext` | `core/src/session/turn_context.rs:382` | One turn: cwd, policies, model |
| `StepContext` | `core/src/session/step_context.rs:41` | One model request: frozen settings, tool router, optional preempt token |

Only one task runs at a time. `Session::spawn_task` (`core/src/tasks/mod.rs:233`) aborts any running task with reason `Replaced`, then `start_task` registers the new one with a fresh `CancellationToken` (`:323`). Child tokens flow down into model streaming and tool execution, so one cancel stops everything.

### When the loop continues

The loop's exit test is at `core/src/session/turn.rs:859-860`:

```rust
model_needs_follow_up = model_needs_follow_up && !worker_self_stop;
needs_follow_up = model_needs_follow_up || has_pending_input || resume_prompt;
```

The sampler sets `model_needs_follow_up` when:

- a tool call was dispatched (`core/src/stream_events_utils.rs:419`);
- a tool returned an error meant for the model (`:497`);
- the user steered mid-response and the response was cut (`turn.rs:~3501`);
- the response reported `end_turn == false` (`turn.rs:4034`);
- a mailbox message from another agent preempted it (`turn.rs:3421`).

So the model ends a turn simply by replying without tool calls. There is no "done" tool.

### Streaming and tool dispatch

`try_run_sampling_request` (`turn.rs:3241`) opens a stream with `ModelClientSession::open_model_response` (`core/src/client.rs:3103`). Each finished output item goes to `handle_output_item_done` (`core/src/stream_events_utils.rs:357`). A tool call is turned into a future and pushed onto a `FuturesOrdered`, so tools start while the model is still streaming, and outputs are recorded in call order regardless of finish order. Errors come in two kinds: `RespondToModel` becomes a normal tool output the model can read; `Fatal` aborts the turn.

### Concurrency

`ToolCallRuntime` (`core/src/tools/parallel.rs:59`, `:347-355`) shares one `RwLock<()>`. Tools that declare `supports_parallel_tool_calls` (default false, `tools/src/tool_executor.rs:135`) take a read lock and run together; all others take the write lock and run alone. This is a simple and effective rule: reads in parallel, writes serial.

### Interrupts and steering

- **Interrupt**: `Op::Interrupt` aborts the task with `TurnAbortReason::Interrupted` (`core/src/tasks/mod.rs:592`), cancels the token, runs interrupt hooks and emits `TurnAborted`. Unfinished tool calls get a synthetic `"aborted"` output (see section 4). Optionally a `<turn_aborted>` note tells the model that the user stopped it on purpose and that background processes may still be running (`core/src/context/turn_aborted.rs`).
- **Steering**: input sent during a turn goes into a pending queue (`core/src/session/turn_input.rs:313`, `start_or_steer` `:662`). The loop drains it before each model request (`turn.rs:611-616`). If a `preempt` token is set, the in-flight response is cut and the loop resamples with the new input.

### Retries

HTTP retries use exponential backoff with 0.9-1.1x jitter (`codex-client/src/retry.rs`). The Responses-specific policy, including fallback from WebSocket to HTTP, is in `core/src/responses_retry.rs`. `run_sampling_request` (`turn.rs:2125`) has its own retry loop (`:2167`).

---

## 3. Context and prompts

### What goes into a request

A request is: **base instructions** + **contextual fragments** + **history**.

| Part | Source | Notes |
|---|---|---|
| Base instructions | `models-manager/models.json` (`instructions_template`), fallback `models-manager/prompt.md`, also `protocol/src/prompts/base_instructions/default.md` | Per model. Overridable with `model_instructions_file`, which the config docs call "strongly discouraged" |
| Per-model overlays | `core/gpt_5_codex_prompt.md`, `core/gpt-5.2-codex_prompt.md`, etc. | Short prompts for models trained on the base behaviour |
| Runtime templates | `prompts/templates/{compact,guardian,permissions,review,...}` via `include_str!` | Sandbox and approval policy text, compaction, review rubric |
| AGENTS.md | `core/src/agents_md.rs` | Project instructions (below) |
| Fragments | `core/src/context/*.rs`, trait in `context-fragments/src/fragment.rs` | Each has a role, start/end markers and a body |
| World state | `core/src/context/world_state/mod.rs` | Environment facts sent as snapshot, then diffs |

Initial context is assembled in `assemble_initial_context` (`core/src/session/mod.rs:5847`).

### AGENTS.md discovery

1. Walk up from cwd to the first directory containing a `project_root_markers` entry (default `.git`). If none is found, use cwd only.
2. In each directory from root down to cwd, take the first of `AGENTS.override.md`, `AGENTS.md`, then any `project_doc_fallback_filenames` (`agents_md.rs:391`).
3. Concatenate root first (`:256-270`), under a shared byte budget `project_doc_max_bytes` (default 32 KiB).
4. Prepend the global `$CODEX_HOME/AGENTS.md` (or its override), joined with `--- project-doc ---` (`codex-home/src/instructions/mod.rs:43,55`).
5. Skip all of it if the project is untrusted.

The result is injected as a user-role fragment, not as system text (`core/src/context/user_instructions.rs`).

### Prompt-engineering lessons from the Codex prompts

The base prompt is about 3,400 words; the newest per-model overlay is about 1,200. Things worth copying:

1. **Layer the prompt.** Base, then per-model overlay, then runtime fragments with template slots. Only inject the policy that is in force. In `never` approval mode the model is told "Do not provide the `sandbox_permissions` for any reason", and nothing about the other modes.
2. **State precedence.** "More-deeply-nested AGENTS.md files take precedence"; direct instructions beat AGENTS.md. Also say which files are already loaded so the model does not re-read them.
3. **Paired examples.** The planning section shows three good plans next to three bad ones.
4. **Concrete scope fences.** "Do not attempt to fix unrelated bugs"; do not add tests to codebases with no tests; do not add a formatter if none exists; "NEVER revert existing changes you did not make"; if unexpected changes appear, "STOP IMMEDIATELY and ask".
5. **Bounded loops.** "Iterate up to 3 times to get formatting right", then report.
6. **Autonomy-aware testing.** Test proactively when there is no human to ask; suggest first in interactive modes.
7. **Small savings.** "Do not waste tokens by re-reading files after calling `apply_patch`." Skip the plan tool for the easiest ~25% of tasks and never make single-step plans.
8. **Explain the safety checker.** The permissions template tells the model that commands are split at `|`, `&&`, `;` and `$(...)` and that each part is checked separately. Escalation is a structured argument with a justification, not a chat message. Broad prefix rules like `["python3"]` are banned.
9. **Review rubric** (`prompts/templates/review/rubric.md`): only flag bugs introduced by the change; a finding must name the code that is provably affected; "do not stop at the first qualifying finding", but "prefer outputting no findings" over doubtful ones; one paragraph, P0-P3 priority, confidence score.
10. **Plan mode** (`collaboration-mode-templates/templates/plan.md`): the mode cannot be broken by tone; a one-sentence mutation test ("doing the work" vs "planning the work"); "never ask questions you can answer from your environment"; for preferences offer 2-4 options with a recommended default; exit when the plan is "decision complete".
11. **Tool descriptions stay short.** Each `exec_command` parameter has one line with its default, range and when it is valid. Policy lives in the system prompt, and formats are enforced by schema or grammar.

---

## 4. Context window management

### Budget

- `usable_context_window = context_window * effective_context_window_percent / 100` (default 95).
- `auto_compact_token_limit = min(configured, 90% of window)` (`protocol/src/openai_models.rs:616-633`).
- Current usage = the token count the server last reported + a byte-based estimate for items added since (`core/src/context_manager/history.rs:1393`, `:1413`). This avoids running a tokenizer locally.

### Compaction

When the limit is hit and the model still needs to continue, the loop compacts and keeps going (`turn.rs:862-990`). Compaction (`core/src/compact.rs`) asks the model for a "handoff summary for another LLM that will resume the task" covering progress, decisions, constraints, user preferences, next steps and critical data (`prompts/templates/compact/prompt.md`).

The new history is:

1. retained items;
2. the most recent user messages, up to 20,000 tokens (`COMPACT_USER_MESSAGE_MAX_TOKENS`, `compact.rs:73`; built in `build_compacted_history` `:755`);
3. the summary, prefixed with "Another language model started to solve this problem and produced a summary..." (`summary_prefix.md`).

The initial context (instructions, AGENTS.md) is re-injected before the last user message (`:704`). Codex also has remote, asynchronous and mid-turn compaction variants (`compact_remote_v2*.rs`, `session/async_compaction.rs`); these are optimisations you can skip.

### History hygiene

`normalize_history` (`history.rs:1423` -> `core/src/context_manager/normalize.rs`) runs before every request:

- **Every call gets an output** (`ensure_call_outputs_present`, `:93`). Missing outputs are filled with `"aborted"`. Synthetic IDs derive from the call ID so the prompt cache stays stable.
- **No orphan outputs** (`remove_orphan_outputs`, `:208`).
- **Strip media** the model cannot accept.

Tool output is truncated in the live history only (`utils/output-truncation/src/lib.rs`); the rollout on disk keeps the full output. This lets you debug what the tool really produced while keeping the prompt small.

---

## 5. Model providers

Codex now speaks only the OpenAI **Responses API**. `WireApi` has a single variant, and `wire_api = "chat"` fails to parse (`model-provider-info/src/lib.rs:122-145`). Built-in providers include OpenAI, Ollama and LM Studio (through their OpenAI-compatible endpoints), Amazon Bedrock and GCP Vertex.

Custom providers go in `[model_providers.<id>]` with `base_url`, `env_key`, `request_max_retries`, `stream_idle_timeout_ms` and so on. The client is `ModelClient` / `ModelClientSession` (`core/src/client.rs:376`, `:409`); requests are built in `build_responses_request` (`:1354`); SSE parsing is in `codex-api/src/sse/responses.rs`. A WebSocket transport (beta) supports prewarming.

Lesson: a harness that targets one wire format is much simpler. If you need several providers, put a thin adapter in front of one internal item format (message, reasoning, tool call, tool output) rather than spreading provider differences through the loop.

---

## 6. Tools

### Model

| Concept | Where | Notes |
|---|---|---|
| `ToolSpec` | `tools/src/tool_spec.rs:21` | Tagged union: `function`, `namespace`, `tool_search`, `web_search`, `custom` (freeform with a grammar) |
| `ToolExposure` | `tools/src/tool_executor.rs:51` | Direct, Deferred (found through `tool_search`), model-only, code-mode-only, hidden |
| `ToolExecutor` trait | `tools/src/tool_executor.rs:119` | Name, spec, exposure, parallel flag, `handle` |
| Registry | `core/src/tools/spec_plan.rs:448`, `:525`, `:1438` | Builds the tool list per turn from features and model info |
| Dispatch | `core/src/tools/router.rs:303` -> `registry.rs:801` | Resolve environment, PreToolUse hooks, handle, PostToolUse hooks |

### The built-in tool set is small

There is **no** `read_file`, `grep` or `list_dir` tool. The model reads and searches with `exec_command` (the prompts push `rg`) and edits with `apply_patch`. Other tools are optional and feature-gated: `update_plan`, `request_user_input`, `request_permissions`, `view_image`, MCP resource tools, context-budget tools, sub-agent tools.

MCP tools appear as namespaced tools; the joined name is `mcp__<server>__<tool>` (`core/src/tools/handlers/mcp.rs:57-58`). When there are many tools, some are marked Deferred and the model finds them through `tool_search`, which keeps the initial tool list short.

### exec_command

Schema in `core/src/tools/handlers/shell_spec.rs:32`. Required `cmd`; optional `workdir`, `tty`, `yield_time_ms` (default 10,000; range 250-30,000), `max_output_tokens` (default 10,000), `shell`, `login`, and escalation fields `sandbox_permissions`, `justification`, `prefix_rule`, `additional_permissions`.

If the process is still running when the yield time ends, the result includes a session ID. The model then calls `write_stdin` (`shell_spec.rs:113`) to send input or, with an empty string, to poll. The result is plain text (`core/src/tools/context.rs:618`):

```
Chunk ID: 3
Wall time: 1.2034 seconds
Process exited with code 0
Original token count: 48211
Output:
<head ... tail>
```

This format is worth copying as-is: it tells the model the exit code, whether output was cut, and how long it ran.

---

## 7. apply_patch

Codex edits files with a patch format, not with search-and-replace or whole-file writes.

```
*** Begin Patch
*** Update File: src/main.rs
@@ fn main
-    println!("hi");
+    println!("hello");
*** Add File: docs/notes.md
+first line
*** Delete File: old.txt
*** End Patch
```

Hunks are `Add File`, `Delete File` or `Update File` (optionally `Move to`), with `@@` context markers and ` `/`-`/`+` lines.

| Piece | Where | What it does |
|---|---|---|
| Grammar | `core/assets/tools/apply_patch.lark`, `core/src/tools/handlers/apply_patch_spec.rs` | Freeform tool; the API constrains output to the Lark grammar. Description: "do not wrap the patch in JSON" |
| Parser | `apply-patch/src/parser.rs:150` | Strict and Lenient modes. Lenient strips a `<<EOF` heredoc wrapper |
| Fuzzy matching | `apply-patch/src/seek_sequence.rs` | Finds context in passes: exact, trailing whitespace stripped, fully trimmed, then Unicode punctuation normalised (dashes, quotes, NBSP) |
| Apply | `apply-patch/src/lib.rs:307`, `:369`, `:438` | Applies hunks to files |
| Shell detection | `apply-patch/src/invocation.rs:108` | Uses tree-sitter to catch `apply_patch <<EOF` written inside a shell command and route it to the patch path |
| Safety | `core/src/safety.rs:67` | Empty: reject. `untrusted` mode: ask. All writes inside writable roots and a sandbox is available: auto-approve. Otherwise reject under `never`, else ask |

Why this is good: the patch is reviewable as a diff, multi-file, and the layered fuzzy matching absorbs the common model errors (whitespace, smart quotes) without accepting wrong locations. If your model API has no grammar-constrained tools, a JSON function with a single `patch` string plus the lenient parser works well enough.

---

## 8. Execution

**Unified exec** (`core/src/unified_exec/`) runs commands in a PTY or with pipes and keeps long-lived processes addressable by session ID. Constants (`mod.rs:70-79`):

| Constant | Value |
|---|---|
| Yield time | 250 ms min, 30 s max |
| Empty poll | 5 s min, 300 s max |
| Default output budget | 10,000 tokens |
| Output buffer | 1 MiB, head + tail kept 50/50 (`utils/head-tail-buffer`) |
| Max live processes | 64 |

With the feature off there is a one-shot `exec_command` with a 10 s default timeout (`core/src/tools/handlers/unified_exec/exec_command.rs:363`; `core/src/exec.rs:61`).

Truncation keeps the head and tail and drops the middle (`utils/string/src/truncate.rs`), because error messages and summaries are usually at the start or end.

**exec-server** is a JSON-RPC server (WebSocket or stdio) with `process/*` and `fs/*` methods. It lets the same tools run against a remote machine or container. Useful later if you run agents in VMs; not needed at first.

For long builds (large C++, Rust or Lean 4 projects, database migrations) the yield/poll design matters: the model starts the build, gets a session ID after 10 s, and can poll without blocking the turn or hitting a hard timeout.

---

## 9. Sandboxing

Policy: `SandboxMode` is `read-only` (default), `workspace-write` or `danger-full-access` (`protocol/src/config_types.rs:116`). Internally this becomes a `PermissionProfile` (`protocol/src/models.rs:431`): Managed (file system + network rules), Disabled, or External.

| Platform | Mechanism | Where |
|---|---|---|
| Linux | `codex-linux-sandbox` helper (same binary, dispatched by argv[0]); bubblewrap for mount and namespace isolation, plus `no_new_privs` and seccomp | `linux-sandbox/`, `linux-sandbox/src/seccomp.rs` |
| macOS | `sandbox-exec` with Seatbelt profiles | `sandboxing/src/seatbelt.rs`, `seatbelt_base_policy.sbpl` |
| Windows | Restricted token and ACLs; MXC | `windows-sandbox-rs/`, `sandboxing/src/windows_mxc.rs` |

The Linux seccomp filter always blocks `ptrace`, `process_vm_readv/writev` and `io_uring_*`. With network restricted it also blocks `connect`, `bind`, `listen` and allows only `AF_UNIX` sockets; in proxy mode it allows INET only to reach the local proxy.

**Network** goes through `network-proxy` (HTTP on 127.0.0.1:3128, SOCKS5 on 127.0.0.1:8081; `network-proxy/src/config.rs:349-353`) with domain allow/deny lists. `Limited` mode allows only GET/HEAD/OPTIONS. A blocked host triggers a network approval request (`core/src/tools/network_approval.rs`).

Sandbox denials are detected heuristically from command output (`sandboxing/src/violation.rs`), which drives the retry-with-escalation path in section 10.

For a personal Linux harness, a bubblewrap wrapper (read-only root, writable workspace and `/tmp`, `--unshare-net`) covers most of this in a few dozen lines.

---

## 10. Approvals, exec policy and Guardian

### Approval modes

`AskForApproval` (`protocol/src/protocol.rs:1167`): `untrusted` (ask for anything not known safe), `on-request` (default; the model asks when it needs to leave the sandbox), `granular` (per category), `never` (never ask; the sandbox is the only guard).

### Exec policy

Rules are Starlark files (`execpolicy/README.md`):

```starlark
prefix_rule(pattern=["git", ["push", "reset"]], decision="prompt",
            justification="changes remote or discards work")
prefix_rule(pattern=["cargo", "test"])          # decision defaults to allow
prefix_rule(pattern=["psql"], decision="prompt")
```

- Decisions: `allow`, `prompt`, `forbidden`; the strictest match wins.
- `match` / `not_match` examples inside a rule act as unit tests and are checked at load time.
- Every `*.rules` file in each config layer's `rules/` folder is loaded, low to high precedence (`core/src/exec_policy.rs:749`).
- "Always allow" answers are appended to `$CODEX_HOME/rules/default.rules` (`execpolicy/src/amend.rs`).
- Test with `codex execpolicy check --rules f.rules <cmd...>`.

Commands that match no rule (`exec_policy.rs:857`): a dangerous command prompts (or is forbidden under `never`); otherwise `never` allows (the sandbox protects), `untrusted` prompts, and `on-request` allows unless the model asked to leave the sandbox.

The built-in "dangerous" list is very small on POSIX: only `rm` with a force flag, also when wrapped in `sudo`, `env` or `bash -lc` (`shell-command/src/command_safety/is_dangerous_command.rs`). Nesting deeper than 8 wrappers fails closed. Codex relies on the sandbox, not on a command blacklist.

### Escalation flow

`ToolOrchestrator` (`core/src/tools/orchestrator.rs`):

1. Work out whether approval is needed.
2. Get approval: bypass, session cache, or ask.
3. Run in the sandbox.
4. If the output looks like a sandbox denial, maybe ask, then retry without the sandbox.

The model can also ask up front with `sandbox_permissions: "require_escalated"` plus a `justification` and a proposed `prefix_rule`, or request narrower extra permissions (specific paths, network). Approvals are cached per session (`core/src/tools/approvals.rs`).

### Who answers

`core/src/tools/approvals.rs`: PermissionRequest hooks first (`:628`), then either **Guardian** (`:731`) or the user (`:815`). Guardian is a second model that reviews escalation, network and MCP requests against a written risk policy (`prompts/templates/guardian/policy.md`). Its rules are worth reading even if you never build it: authorization must come from trusted user content and must name both the payload and the destination; data derived from secrets is also secret; do not assume a command does what the agent says it does. MCP tool approvals use the server's `read_only_hint` and `destructive_hint` annotations (`core/src/mcp_tool_call.rs:468`).

---

## 11. Multi-agent

Code lives in `core/src/agent/` (`control.rs`, `control/mailbox.rs`, `registry.rs`, `role.rs`, `child_config.rs`).

- **Two tool sets.** v1 (`core/src/tools/handlers/multi_agents`): `spawn`, `send_input`, `wait`, `close_agent`, `resume_agent`. v2 (`multi_agents_v2`, off by default): `spawn`, `send_message`, `followup_task`, `wait`, `list_agents`, `interrupt_agent`.
- **Limits.** `registry.rs` enforces a maximum number of concurrent threads and spawn depth (`[agents] max_threads`, `max_depth`).
- **Config inheritance.** A child's config derives from the parent's. Roles may narrow capabilities but never widen the parent's authority (`role.rs`).
- **Roles.** Built-ins `default`, `explorer`, `worker` (`core/assets/agent/builtins`). User roles are TOML files in `~/.codex/agents/` or `.codex/agents/`: `name`, `description`, then any config keys such as `model` or `developer_instructions`.
- **Messaging.** Agents get a mailbox; an incoming message can preempt a running response (section 2). `agent-graph-store` records the parent/child tree; `message-board` gives shared channels.

For batch runs, the useful pattern is a cheap read-only `explorer` role and a `worker` role with write access, with depth capped at 1-2.

---

## 12. Extension points

### Config layers (lowest to highest)

Packaged defaults < macOS MDM < `/etc/codex/config.toml` < cloud bundle < `~/.codex/config.toml` < profile file < `$PWD/config.toml` < `.codex/config.toml` in parent dirs < repo-root `.codex/config.toml` < runtime `-c` flags (`config/src/loader/mod.rs:185-210`).

Two safety rules: project layers are ignored when the directory is untrusted, and some keys can never come from project config (`PROJECT_LOCAL_CONFIG_DENYLIST`, `:165-178`: base URLs, model providers, `notify`, `otel`, profiles). This stops a cloned repo from redirecting your API traffic or running a notifier. Admin "requirements" are a separate stack that can override user choices.

### Summary

| Extension | Format and location | Notes |
|---|---|---|
| AGENTS.md | Markdown, global + root-to-cwd | Section 3 |
| Hooks | `[hooks]` in config or `hooks.json`; also from plugins | 14 events (below) |
| Skills | Folder with `SKILL.md` (frontmatter `name`, `description`) in `.codex/skills`, `.agents/skills`, `~/.agents/skills`, `/etc/codex/skills` | Loaded on demand by description |
| Plugins | `.codex-plugin/plugin.json` bundling skills, MCP servers, hooks; marketplaces in `.agents/plugins/marketplace.json` | `core-plugins/src/loader.rs:505` |
| MCP servers | `[mcp_servers.<name>]`: stdio (`command`, `args`, `env`) or HTTP (`url`, bearer token env var); per-tool enable/disable and timeouts | `config/src/mcp_types.rs:232` |
| Agent roles | TOML in `agents/` | Section 11 |
| Exec policy | `*.rules` Starlark in `rules/` | Section 10 |
| notify | `notify = ["prog", ...]`; JSON passed as last argv | `hooks/src/legacy_notify.rs:15-45` |
| Memories | Off by default; extracts per-session notes, consolidates into `~/.codex/memories/MEMORY.md` | `memories/README.md` |
| Custom slash prompts | Removed; slash commands are compiled into the TUI | |

### Hooks

Events (`protocol/src/protocol.rs:1816`): PreModelRequest, PostModelRequest, PreToolUse, PermissionRequest, PostToolUse, PreCompact, PostCompact, SessionStart, SessionEnd, UserPromptSubmit, SubagentStart, SubagentStop, Stop, Interrupt.

Shape: `{ "<Event>": [ { "matcher": "<regex>", "hooks": [ { "type": "command", "command": "...", "timeout": 600 } ] } ] }`. Command hooks get JSON on stdin (`session_id`, `turn_id`, `transcript_path`, `cwd`, `tool_name`, `tool_input`, ...). Exit code 2 with a reason on stderr blocks; stdout JSON can return `decision`, `additionalContext`, `permissionDecision` (allow/deny/ask) or `updatedInput`. Non-managed hooks must be trusted by content hash before they run (`config/src/hook_config.rs:23-39`), so editing a hook script re-prompts.

The most useful hooks for a coding harness are PostToolUse (run a formatter or linter after edits and feed errors back as `additionalContext`) and Stop (block the end of a turn until tests pass).

---

## 13. Programmatic surfaces

| Surface | How | Use it for |
|---|---|---|
| `codex exec` | One-shot CLI: `--json` (JSONL events), `--output-schema FILE` (JSON Schema for the final message), `-o FILE` (last message), `--ephemeral`, `resume`, `fork`, `review` (`exec/src/cli.rs`) | Scripts, CI, batch jobs |
| App server | `codex app-server --listen stdio://\|unix://\|ws://IP:PORT`; JSON-RPC without the `jsonrpc` field (`app-server-protocol/src/rpc.rs:1-2`) | Long-lived integrations, custom UIs |
| TypeScript SDK | Spawns `codex exec --experimental-json` (`sdk/typescript/src/exec.ts:97`) | Node scripts |
| Python SDK | Typed JSON-RPC client over `app-server --listen stdio://` (`sdk/python/src/openai_codex/client.py`); 16 examples | Python orchestration |

**exec JSONL events** (`exec/src/exec_events.rs:13-39`): `thread.started`, `turn.started`, `turn.completed {usage}`, `turn.failed`, `item.started|updated|completed {item}`, `error`. Item types include `agent_message`, `reasoning`, `command_execution`, `file_change`, `mcp_tool_call`, `todo_list`, `web_search`.

**App-server methods** (`app-server-protocol/src/protocol/common.rs`): client requests `thread/start|resume|fork|list|read|compact/start`, `turn/start|steer|interrupt`, `review/start`, `model/list`, `config/*`, `mcpServer/*`; server-to-client requests for approvals (`item/commandExecution/requestApproval`, `item/fileChange/requestApproval`), user input, and dynamic tool calls; notifications for deltas, item start/complete, diffs, plan updates and token usage. Schemas can be exported with `codex app-server generate-ts` / `generate-json-schema`.

**Dynamic tools** let the client define tools at `thread/start` (`dynamicTools`: name, description, JSON Schema). When the model calls one, the server sends `item/tool/call` to the client and waits for `{contentItems | structuredContent, success}` (`app-server-protocol/src/protocol/v2/item.rs:1874`, `:1948`). This is how you add project-specific tools without forking.

Codex is an MCP **client** only; there is no "Codex as MCP server" mode in this tree.

---

## 14. Logs and observability

| What | Where | Format |
|---|---|---|
| Session transcript (rollout) | `~/.codex/sessions/YYYY/MM/DD/rollout-<timestamp>-<thread_id>.jsonl` (`rollout/src/recorder.rs:1864-1885`) | One `{"timestamp","type","payload"}` per line; types include `session_meta`, `turn_context`, `response_item`, `event_msg`, `compacted`, `token_usage_record` (`history/src/rollout_payload.rs:50`) |
| Archived sessions | `~/.codex/archived_sessions/` | Same |
| Prompt history | `~/.codex/history.jsonl` (`message-history/src/lib.rs:50`) | One entry per submitted prompt, for up-arrow recall |
| Diagnostic logs | SQLite under `~/.codex` (`logs_2.sqlite`, `state/src/sqlite.rs:54`), filter in `state/src/log_db.rs:61` | `tracing` events; the old `~/.codex/log/codex-tui.log` file is being removed (`tui/src/lib.rs:311`, `~:459`) |
| Thread state | `state_5.sqlite` and others (`state/src/sqlite.rs:54-59`) | Thread list, goals, memories, queue |
| Telemetry | `[otel]` exporters for logs, traces, metrics (`otel/`) | OTLP; cannot be set from project config |
| Hook transcript path | `transcript_path` in every hook input | Lets hooks read the rollout |

Rollouts are the most valuable piece: full tool outputs (not truncated), every turn context, compaction points and token usage. Resume and fork rebuild a session from them (`core/src/session/rollout_reconstruction.rs`). For a personal harness, an append-only JSONL transcript per session, in the same spirit, gives you replay, debugging and data for evaluating prompt changes.

---

## 15. What to copy, simplify or skip

| Area | Copy | Simplify | Skip |
|---|---|---|---|
| Architecture | Op/Event queues between UI and kernel; one cancel token per task with children | One process; a library API instead of JSON-RPC app server at first | Cloud/remote clients, daemon, WebSocket transport |
| Loop | `needs_follow_up` rule: continue while tools were called or input is pending; dispatch tools as items stream in; outputs in call order | Single task type plus compaction | Mailbox preemption, world-state diffs, async compaction |
| Concurrency | Read-lock/write-lock split for parallel-safe tools | Mark only read-only tools parallel | |
| Prompts | Layered base + overlay + runtime policy fragment; explicit precedence; paired examples; concrete scope fences; bounded retries | One base prompt plus one fragment for the active mode | Per-model overlays until you use several models |
| Project instructions | AGENTS.md walk from repo root to cwd, byte budget, user-role injection | Global file + repo files only | Fallback filenames, override files |
| Context | Server usage + byte estimate; compact at ~90%; handoff summary + 20k-token recent user messages; normalize history (every call has an output) | Synchronous compaction only | Remote compaction, token-budget tools |
| Providers | One internal item format | One wire API, adapters only if needed | Bedrock/Vertex auth, WebSocket prewarm |
| Tools | Small set: shell + patch + plan; head/tail truncation; the plain-text exec result format | Tool search only when tool count gets large | Code mode (JS in V8), freeform grammars if your API lacks them |
| Execution | PTY sessions with yield/poll for long builds and test runs (cmake, cargo, lake, database jobs) | Fixed yield 10 s, one poll tool | exec-server until you need remote machines |
| Editing | apply_patch format, lenient heredoc stripping, layered fuzzy context matching | JSON tool with one `patch` string | tree-sitter detection of patches inside shell |
| Sandbox | Read-only / workspace-write / full modes; deny network by default | bubblewrap wrapper on Linux; no proxy | seccomp tuning, Seatbelt, Windows sandbox, network proxy |
| Approvals | Sandbox first, ask on denial; structured escalation with justification; session cache; prefix rules with strictest-wins | A TOML allow/prompt/deny prefix list per toolchain (e.g. `cargo test` allow, `git push` prompt, `psql` against prod forbidden) | Guardian reviewer model (but read its policy) |
| Multi-agent | Depth and thread caps; children cannot exceed parent authority; explorer/worker roles | v1-style spawn/wait only | Message board, agent graph store |
| Extensions | Hooks on PreToolUse/PostToolUse/Stop with exit-code-2 blocking; MCP client; trust gating for project config | Hooks as shell commands only | Plugins, marketplaces, memories pipeline, admin requirements |
| Programmatic | `exec`-style one-shot mode with JSONL events and `--output-schema` | Same event names, fewer item types | App-server protocol, SDKs |
| Observability | Append-only JSONL rollout with full outputs; resume/fork from it | One file per session | SQLite log DB, OTEL |

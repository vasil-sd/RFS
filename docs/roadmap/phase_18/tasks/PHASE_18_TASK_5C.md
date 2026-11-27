# Phase 18, Task 5C - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
RESEARCH (no code change) the possibility of adding OPTIONAL terminal states to RFS: a state
declared terminal is one in which traces may END normally. Example semantics to evaluate:
(a) traces that end in a terminal state are considered normal completions, not failures; (b) the
absence of a transition for an input is NOT a deadlock if the current state is declared terminal.
Rationale: task 5's finding (4) - a state with no outgoing transitions is a DEADLOCK
configuration (reason=deadlock, exit 1); SEMANTICS.md section 8.4 even cites "a terminal state
with no outgoing transitions" as the canonical deadlock example. This forced spec authors to add
artificial exit edges (C6's `Disabled` needed a re-detect transition; task 3's B8 `Done` needed a
Reset edge) that misrepresent the real system and can create spurious liveness obligations. The
deliverable is a decision table + per-mode impact analysis + an effort estimate for a future
IMPLEMENTATION task.

## Context
- **Current deadlock semantics (verified):** SEMANTICS.md section 8.4 - a reachable configuration
  c is DEADLOCKED iff it has NO SUCCESSOR at all: for EVERY input in the canonical enumeration,
  either no transition matches and there is no `on_error` fallback, or every enabled successor is
  pruned by an active assumption. Deadlock is a FAILURE (status fail, reason=deadlock, label=-).
  Section 8.3 - an input matching no transition (and no on_error) TERMINATES THAT PATH (an
  "unexpected termination", counted in a statistic, status unchanged); deadlock is the case where
  NO input at all has a surviving successor.
- **Per-mode handling (verified in source):**
  - Exact: `ref_mc_exact.rs` detects a config with no surviving successor -> fail(deadlock).
  - SMT-bounded: trace death is handled by the `alive[]` array (task 3A) - a path that dies makes
    liveness obligations weak/vacuous; a true deadlock (no successor) is still a failure.
  - Fuzz/random: `ref_mc_fuzz.rs` counts `unexpected=` terminations in the summary (a terminal
    state would inflate this, since every input there is unmatched).
  - Generated MC runtimes: both backends mirror exact's deadlock check (`ce_deadlock_json`,
    fail_wire="deadlock", status=4).
- **Why terminal states are a real need:** a machine that is genuinely DONE (washing_machine
  Done, pcie Disabled, an ATM end-of-transaction, a completed workflow) has no further behaviour;
  modelling it as a deadlock forces a fake exit edge and can turn a normal end into a reported
  failure or a spurious liveness obligation.

## Scope

### Affected source files (READ for the research - NO edits in this task)

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | read | sections 8.3-8.4 (error/deadlock), 9.x (MC modes) - the normative baseline to extend |
| `src/mc/ref_mc_exact.rs` | read | the exact-mode deadlock check a terminal state must be excluded from |
| `src/mc/smt_plan.rs`, `src/mc/smt_emit.rs` | read | the `alive[]` trace-death classification a terminal end must feed |
| `src/mc/ref_mc_fuzz.rs` | read | the `unexpected=` counting a terminal state must not inflate |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | read | the generated runtimes' mirrored deadlock check |

### Other affected files (the research deliverable)

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5C.md` | change (append to Other information) | the decision table + per-mode impact analysis + effort estimate, recorded as the execution deliverable |

## Planned actions

### 5C.1 - Analyse the per-mode impact of terminal states
For EACH MC mode (exact, smt-bounded, fuzz/random, both generated runtimes), determine precisely
how a declared terminal state changes behaviour: which checks must exclude it (the exact deadlock
check, the generated runtimes' mirrored check), how it is classified (a declared normal end, not an
accidental path death nor an unexpected termination), and how property evaluation at the terminal
config works (safety props still checked at the final sample; liveness obligations remain
weak/vacuous per task 3A's trace-death rule - reaching a terminal end is a normal end, not a stuck
state). Record the analysis in "Other information".

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5C.md` | change (append) | the per-mode impact analysis |

### 5C.2 - Resolve the open questions with a recommendation each
Work through the open questions (can a terminal state have outgoing transitions; how are inputs
handled in a terminal state; can the initial state be terminal; multiple terminal states; must a
terminal state be reachable) and record a recommendation + rationale for each in a decision table
in "Other information".

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5C.md` | change (append) | the open-question decision table |

### 5C.3 - Propose syntax, IR representation, and validator rules
Propose the concrete design for the follow-up implementation: a module-level `terminal <State>`
declaration mirroring `initial` (multiple allowed); an ADDITIVE optional IR field (a set of
terminal-state names) with NO IR_VERSION bump + printer/JSON round-trip; and the validator rules
per the 5C.2 decisions. Record the proposal + an effort estimate for the implementation task in
"Other information".

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5C.md` | change (append) | the syntax/IR/validator proposal + effort estimate |

## Task deliverables
- A per-mode impact analysis (exact / smt-bounded / fuzz / both generated runtimes) of how a declared terminal state changes each mode's behaviour.
- An open-question decision table (question | recommendation | rationale).
- A concrete design proposal (syntax, IR representation, validator rules) + an effort estimate for the follow-up implementation task.
- All recorded in this task file's "Other information" section.

## Task exit criteria
- [ ] The per-mode impact analysis covers exact, smt-bounded, fuzz/random, and both generated MC runtimes, stating which checks exclude a terminal state and how property evaluation at the terminal config works.
- [ ] Every open question (outgoing transitions, input handling, initial-state-terminal, multiple terminals, reachability) has a recorded recommendation + rationale.
- [ ] A concrete syntax/IR/validator proposal is recorded, with an additive-IR (no version bump) representation.
- [ ] An effort estimate for the follow-up implementation task is recorded.
- [ ] NO source/test/example/training file changed (research-only); the only edit is this task file's "Other information".

## Non-goals
- NO implementation of terminal states in this task - that is a separate follow-up task scheduled from this research's proposal + effort estimate.
- No change to the `on_error` fallback (a separate mechanism; a terminal state and on_error interact and that interaction is analysed, not implemented).
- No change to production-codegen semantics beyond noting how a terminal state would surface there.

## Other information

> Research deliverable (task 5C). No code was changed; this section records the completed
> per-mode impact analysis, the open-question decision table, and the concrete design proposal
> + effort estimate for the follow-up implementation task. All source references were verified
> against the current tree; the current behaviour was confirmed empirically with a no-exit-state
> spec (`rfs mc-ref` -> `status=fail reason=deadlock label=- step=1`, with or without a liveness
> property - the deadlock fires before liveness is ever analysed).

### Per-mode impact analysis (5C.1)

| Mode | Current behaviour at a no-exit state | Change required for a declared terminal state | Property evaluation at the terminal config |
|---|---|---|---|
| Exact (`ref_mc_exact.rs`) | `if !any_successor { fail = Deadlock }` (~line 555) - a config with no surviving successor is a FAILURE (reason=deadlock, label=-). Liveness is never analysed because the safety failure short-circuits first. | Exclude terminal configs from the deadlock check: `if !any_successor && !is_terminal(state) { deadlock }`. A terminal config is marked `complete` with no successors - a NORMAL end, not a failure. The BFS simply does not expand it further. | Safety props are still checked at the final (terminal) sample as today. Liveness obligations (`bounded_eventually[N]`) active at the terminal end become WEAK/vacuous - the path ended normally before the deadline, so the obligation is unconfirmable and NOT a violation. This matches the task-3A trace-death rule already used by SMT mode (`alive[hi-1] AND NOT(...)` - a dead end makes `alive[hi-1]` false). Reaching a declared terminal state is a normal end, not a stuck state. |
| SMT-bounded (`smt_plan.rs` / `smt_emit.rs`) | A path that dies (no transition fires) sets `alive[i+1] = false`; liveness uses the `alive[]` gate so a dead end is already weak/vacuous. Bounded MC reports pass-within-bound / fail / unknown - there is no separate "deadlock" verdict. | Minimal: a terminal end is classified exactly like an existing trace death (alive goes false). The only change is that it is a DECLARED normal end rather than an accidental death - no new failure class, no formula-size change. The `alive[]` machinery needs no modification; at most a comment/note that terminal ends are expected. | Identical to today's trace-death semantics: a liveness obligation whose deadline lies past the terminal end is unconfirmable -> weak/vacuous (PASS within bound). A safety prop is checked at every alive sample including the terminal one. |
| Fuzz / random (`ref_mc_fuzz.rs`) | `Err(StepErr::UnexpectedEvent) => { unexpected_count += 1; break; }` (~line 428) - in a no-exit state EVERY input is unexpected, so a fuzz run that reaches it immediately counts an unexpected termination and stops. | Reaching a terminal state must END the run as a NORMAL completion (`status_completed` stays true), not as an unexpected termination. `step_fsm` needs to know the current state is terminal and return a "normal end" outcome instead of `UnexpectedEvent` for the unmatched inputs. The `unexpected=` summary statistic must NOT inflate from terminal-state inputs. | A fuzz run that ends at a terminal state reports a completed run (no violation, no unexpected). Any liveness obligation pending at the end is simply not confirmed (fuzz is random testing, not a liveness proof) - no change to the per-run report shape. |
| Generated MC runtimes (rust `mc.rs` ~line 1500, c mirror) | Mirror exact: `if !any_successor { status = 4; fail_wire = "deadlock"; ... }`. | Mirror the exact exclusion: `if !any_successor && !is_terminal(state) { deadlock }`. A terminal config is a normal end - the search completes it with no successors and no failure. The `ce_deadlock_json` path is untouched (it only fires on a genuine deadlock). | Same as exact mode: safety checked at the terminal sample, liveness weak/vacuous at the terminal end. Parity-pinned against exact mode (the Phase 18 unification invariant). |

### Open-question decision table (5C.2)

| # | Question | Recommendation | Rationale |
|---|---|---|---|
| 1 | Can a terminal state have outgoing transitions? | NO - a validator error if any transition is declared `on` a terminal state. | "Terminal" (traces may end here, no further behaviour) and "has successors" (it can continue) contradict. Allowing both would make the deadlock-exclusion ambiguous (is it a normal end or a live state?). If a future use case needs a state that is both a normal end AND can continue on specific inputs, that is a different concept (a "co-terminal" or "absorbing-with-exits" state) and should be designed separately - do not overload `terminal`. |
| 2 | How are input events processed in a terminal state when there is no outgoing transition - are inputs even allowed? | Every unmatched input in a terminal state is a NORMAL trace end (not an unexpected termination, not a deadlock). Since Q1 disallows outgoing transitions, ALL inputs end the trace. | This is the core of the feature: a terminal state is where a finished machine sits. Feeding it any input just ends that trace cleanly. It must not be counted as an unexpected termination (fuzz `unexpected=`) nor trigger the deadlock check (exact/generated). |
| 3 | Can the INITIAL state be terminal? | Reject - a validator error. | A machine that is done before it starts is degenerate: every trace has length 0, every liveness obligation is vacuous, and the model checks nothing. If a user wants an instantly-finished machine, that is a modelling smell worth surfacing as an error, not silently allowing. |
| 4 | Can there be MULTIPLE terminal states? | YES - allow any number of `terminal <State>` declarations. | Real machines have several normal ends (washing_machine Done AND Aborted; a workflow Approved AND Rejected; pcie L0-exit AND Disabled). Forcing a single terminal state would misrepresent the system. |
| 5 | Must a terminal state be REACHABLE? | Not required to be reachable, but WARN if a declared terminal state is unreachable. | An unreachable terminal is harmless (it never fires) but pointless - it suggests a modelling mistake (a typo in the state name, or a forgotten path). A warning surfaces it without rejecting an otherwise-valid spec. Reachability is already computable from the transition graph. |

### Design proposal for the follow-up implementation task (5C.3)

- **Syntax:** a module-level declaration `terminal <State>`, mirroring `initial <State>`:
  ```rfs
  module m {
    enum State { Run, Done, Aborted }
    initial Run
    terminal Done
    terminal Aborted        # multiple allowed
    ...
  }
  ```
  Parsed as a new `ModuleItem::Terminal(String)` via `keyword(i, "terminal")` (the parser already
  has the `initial` precedent at `parser.rs:427`); `"terminal"` is added to the KEYWORDS list
  (`parser.rs:33`). The module assembly (the `ModuleItem::Initial` arm at `parser.rs:764`) gains a
  matching `ModuleItem::Terminal` arm that pushes the name onto the new field.
- **IR:** an ADDITIVE optional field on `Module`: `pub terminal_states: Vec<String>` (empty by
  default). Because it is additive and optional, NO `IR_VERSION` bump is needed (the hand-rolled
  JSON reader-writer in `ir.rs` gains an optional key; old documents without it parse as empty).
  The printer emits one `terminal <State>` line per entry (after the `initial` line); the JSON
  round-trips it. `specgen.rs` needs no change (its walkers carry wildcard arms, so the new field
  flows through harmlessly - the task-3L precedent).
- **Validator rules** (per the decision table): (1) a terminal state with any outgoing transition
  is an error; (2) the initial state declared terminal is an error; (3) multiple terminals allowed;
  (4) an unreachable terminal state is a WARNING. A terminal state must name a declared state
  (guaranteed by parsing it as a `State` variant).
- **MC engines:** exact (`ref_mc_exact.rs`) and both generated runtimes gain the
  `!any_successor && !is_terminal(state)` deadlock exclusion; SMT-bounded needs at most a
  classification note (the `alive[]` machinery already handles dead ends); fuzz (`ref_mc_fuzz.rs`)
  returns a normal-end outcome instead of `UnexpectedEvent` in a terminal state so `unexpected=`
  does not inflate. Liveness at a terminal end is weak/vacuous per the task-3A rule (no new
  liveness algorithm needed - the existing trace-death semantics apply).
- **Docs:** SEMANTICS.md section 8.4 (the deadlock definition must carve out declared terminal
  states - it currently cites "a terminal state with no outgoing transitions" as the canonical
  deadlock example, which is exactly what this feature changes); LANGUAGE.md (the new `terminal`
  declaration); MODEL_CHECKING.md (how each mode treats a terminal end).
- **Effort estimate for the implementation task: MODERATE.** The front-end surface is small
  (parser keyword + ModuleItem arm + IR field + printer + JSON + validator rules). The bulk is the
  four MC-engine touch points (exact deadlock exclusion, SMT classification note, fuzz normal-end,
  both generated runtimes' mirrored exclusion) plus parity pins (exact vs generated vs SMT on a
  terminal-state spec, incl. a liveness-at-terminal-end weak/vacuous pin and a fuzz `unexpected=`
  non-inflation pin) and the doc sync. No new algorithm - it reuses the existing trace-death /
  weak-liveness semantics. Estimated at the same order as task 3M (a cross-mode semantic unification
  with parity pins), i.e. a single focused implementation task, not an arc.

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
- **Open questions (to be resolved in 5C.2 - the decision table is appended here during execution):**
  1. Can a terminal state have outgoing transitions? (working recommendation: NO - "terminal" and
     "has successors" contradict; a validator error. Reconsider only if a use case needs a state
     that is both a normal end AND can continue on specific inputs.)
  2. How are input events processed in a terminal state when there is no outgoing transition for
     that event - are inputs even ALLOWED in a terminal state? (working recommendation: every
     unmatched input in a terminal state is a NORMAL trace end, not an unexpected termination and
     not a deadlock; if outgoing transitions are disallowed (Q1), then ALL inputs end the trace.)
  3. Can the INITIAL state be terminal? (working recommendation: reject or warn - a machine that is
     done before it starts is degenerate.)
  4. Can there be MULTIPLE terminal states? (working recommendation: yes - e.g. Done and Aborted.)
  5. Must a terminal state be REACHABLE? (working recommendation: not required, but an unreachable
     terminal is pointless - warn.)
- **Per-mode impact (to be completed in 5C.1 - appended here during execution):** exact (exclude
  terminal configs from the section 8.4 deadlock check; safety props checked at the final sample;
  liveness weak/vacuous per 3A), smt-bounded (classify a terminal end as a declared normal end in
  the alive[] handling - not an accidental death, not an unexpected termination, not a deadlock),
  fuzz/random (do not count terminal-state unmatched inputs in `unexpected=`), generated runtimes
  (mirror exact's exclusion).
- **Design proposal (to be completed in 5C.3 - appended here during execution):** syntax
  `terminal <State>` (module-level, mirrors `initial`, multiple allowed); IR additive optional
  field (set of terminal-state names), no IR_VERSION bump, printer + JSON round-trip; validator
  rules per Q1-Q5. Effort estimate for the implementation task: MODERATE (parser + IR + printer +
  validator + exact deadlock check + smt alive classification + fuzz counting + both generated
  runtimes + parity pins + docs), concentrated in the MC engines with a small front-end surface.

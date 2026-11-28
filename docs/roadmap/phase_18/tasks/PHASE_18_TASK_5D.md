# Phase 18, Task 5D - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Implement OPTIONAL terminal states per task 5C's research proposal: a state declared
`terminal` is one in which traces may END normally - NOT a deadlock. A module-level
`terminal <State>` declaration (multiple allowed, mirroring `initial`) carves declared
terminal states out of the deadlock check in every MC mode, makes unmatched inputs there
a normal trace end (not an unexpected termination), and keeps liveness obligations at a
terminal end weak/vacuous per the task-3A trace-death rule. Rationale: task 5's finding
(4) - a no-exit state is a DEADLOCK configuration (reason=deadlock, exit 1); SEMANTICS.md
section 8.4 even cites "a terminal state with no outgoing transitions" as the canonical
deadlock example. This forced spec authors to add artificial exit edges (C6's `Disabled`
needed a re-detect transition; task 3's B8 `Done` needed a Reset edge) that misrepresent
the real system and can create spurious liveness obligations. This task is the single
focused IMPLEMENTATION of 5C's design (estimated MODERATE, same order as task 3M).

## Context
- **The 5C research deliverable** (recorded in `PHASE_18_TASK_5C.md` "Other information")
  is the authoritative design: a per-mode impact analysis, a five-question decision table,
  and a concrete syntax/IR/validator proposal. This task implements it verbatim; do not
  re-litigate the decisions. The five decisions, in short:
  1. A terminal state with ANY outgoing transition is a validator ERROR ("terminal" and
     "has successors" contradict).
  2. Every unmatched input in a terminal state is a NORMAL trace end - not an unexpected
     termination, not a deadlock. (Since Q1 forbids outgoing transitions, ALL inputs end
     the trace.)
  3. The INITIAL state declared terminal is a validator ERROR (degenerate: every trace has
     length 0, every liveness obligation vacuous).
  4. MULTIPLE terminal states are allowed.
  5. A terminal state need not be reachable, but an UNREACHABLE terminal is a WARNING
     (reuse the existing reachability computation).
- **Verified source touch points (current tree, 2026-11-28):**
  - `src/lang/parser.rs`: KEYWORDS at line 21 (`"initial"` at line 33); the `initial`
    parse arm `keyword(i, "initial")` -> `ModuleItem::Initial(name)` at line 427; the
    module-assembly `ModuleItem::Initial(s)` arm at line 764 (inside `build_module`, which
    starts from `Module { name, ..Default::default() }` at line 751). A KEYWORDS sanity
    test (line ~2241) asserts every KEYWORDS entry is referenced by the parser and vice
    versa - adding `"terminal"` REQUIRES the parser to actually call `keyword(i,
    "terminal")`.
  - `src/lang/ir.rs`: `Module` derives `Default` (line 59); `initial_state:
    Option<String>` at line 67. `to_json` emits `initial_state` as string-or-null
    (line ~505); `from_json` reads optional keys via `v.get(key)` returning `None` when
    absent (the version/on_error pattern, line ~568-578) and required ones via helpers
    (`opt_str_field`, line 360). An additive `terminal_states: Vec<String>` follows the
    SAME absent-OK pattern - old documents without the key parse as an empty vec, so NO
    IR_VERSION bump (the task-3L precedent for additive fields).
  - `src/lang/printer.rs`: prints `initial` at line 52-53 (`writeln!(s, "  initial {}",
    init)`). Terminal lines print immediately after, one per entry.
  - **CORRECTION to the 5C proposal:** 5C said "specgen.rs needs no change (its walkers
    carry wildcard arms)". That is true of specgen's WALKERS/mutation fns, but
    `src/lang/specgen.rs:828` constructs `Module` LITERALLY (`let mut module = Module {
    name, version, on_error, enums, initial_state, events, outputs, vars, transitions,
    properties, assumptions }`) - NOT via `Default`. Adding a struct field therefore
    breaks it with E0063 (missing field). specgen.rs MUST gain `terminal_states:
    Vec::new()` in that literal construction. (The other two literal constructions -
    parser.rs:751 via `..Default::default()` and ir.rs:580 in from_json - are handled by
    the Default derive and the explicit from_json field respectively.)
  - `src/lang/validator.rs`: `validate_module` (line 104) is where ERRORS go (it already
    checks initial-state validity at line 122); `module_warnings` (line 957) is where
    WARNINGS go and ALREADY computes the reachable-state set (line ~989-1013, the
    "state '{}' is unreachable from the initial state" warning) - the unreachable-terminal
    warning reuses that exact computation.
  - `src/mc/ref_mc_exact.rs`: the deadlock check is `if !any_successor { fail =
    Some((FailReason::Deadlock, "-".into(), d)); status = St::Fail; ... }` at line
    554-557. The `unexpected` counter (line 426, incremented at line 471 for every input
    with no matching effect) is a STATISTIC only - it does NOT cause failure (see the
    inline test `unexpected_inputs_are_not_failures`, line ~1736). In a terminal state
    EVERY input is unmatched, so without care `unexpected_terminations` inflates by the
    full input count; per 5C Q2 those must be normal ends, so the increment is suppressed
    when the current config's state is terminal.
  - `src/mc/ref_mc_fuzz.rs`: `step_fsm` (line ~173) returns `Result<(), StepErr>` and
    yields `Err(StepErr::UnexpectedEvent)` when no effect matches (line 183). The fuzz
    loop (line ~426-428, 485-487) maps that to `status_completed = false; unexpected_count
    += 1`. A terminal state needs a DISTINCT normal-end outcome so the run completes with
    `status_completed` true and `unexpected_count` unchanged.
  - `src/mc/smt_plan.rs` / `smt_emit.rs`: the `alive[]` trace-death machinery (task 3A)
    already renders a dead end as weak/vacuous liveness (`NOT alive[i+1] OR inner(i+1)`
    for `next`, and `alive[hi-1] AND NOT(...)` for top-level bounded obligations). A
    terminal end is classified exactly like an existing trace death - NO formula-size
    change, at most a comment/note that terminal ends are declared normal ends.
  - Generated runtimes: `src/codegen/backends/rust/mc.rs` deadlock at line 1499-1504
    (`if !any_successor { status = 4; fail_wire = "deadlock"; ... }`) and the C mirror in
    `src/codegen/backends/c/mc.rs` at line 2252-2265. Both gain the identical
    `!is_terminal(state)` exclusion. `ce_deadlock_json` (rust line 1219, c line 1952) is
    untouched - it only fires on a genuine deadlock.
- **Precedents this task follows:** task 3L (additive IR field, no version bump,
  printer/JSON round-trip, corpus sweep); task 3M (cross-mode semantic unification with
  parity pins across in-process + both generated engines, negative controls, doc move from
  residual to closed); task 4B (validator rules with two-directional test pins - accepts
  what it should, still rejects what must stay rejected).
- **Blast radius (to verify during execution):** no committed spec in `examples/valid/`,
  `crates/examples/*/`, or the test suites declares a `terminal` state (the keyword does
  not exist yet), so NO existing pin moves - the feature is purely additive. The ONE
  behavioural change to a pre-existing shape is that a no-exit state that IS declared
  terminal no longer deadlocks; every no-exit state that is NOT declared terminal still
  deadlocks exactly as today (pinned by a negative control).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 5C. | Research: optional terminal states | the authoritative design this task implements - the decision table, per-mode impact analysis, and syntax/IR/validator proposal (complete) |

### Dependent tasks (optional)

| # | Task | Description + explanation |
|---|------|----------------------------|
| 10. | Phase close-out | reads the final docs state; no change to its own scope |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/parser.rs` | change | `"terminal"` added to KEYWORDS; a `ModuleItem::Terminal(String)` parse arm via `keyword(i, "terminal")` (mirroring the `initial` arm at line 427); the `build_module` assembly gains a `ModuleItem::Terminal(s)` arm pushing onto `module.terminal_states`; +parser tests |
| `src/lang/ir.rs` | change | `Module` gains `pub terminal_states: Vec<String>` (additive, empty default, NO IR_VERSION bump); `to_json` emits the array; `from_json` reads it as an absent-OK key (version/on_error pattern) - +round-trip test |
| `src/lang/printer.rs` | change | prints one `terminal <State>` line per entry immediately after the `initial` line - +print test |
| `src/lang/specgen.rs` | change | the literal `Module { ... }` construction at line 828 gains `terminal_states: Vec::new()` (the 5C "no change" claim covered only specgen's walkers) |
| `src/lang/validator.rs` | change | `validate_module`: terminal-with-outgoing-transition = ERROR, initial-state-terminal = ERROR; `module_warnings`: unreachable-terminal = WARNING reusing the existing reachability set - +two-directional tests |
| `src/mc/ref_mc_exact.rs` | change | deadlock check becomes `if !any_successor && !is_terminal(state)`; the `unexpected` increment is suppressed for a terminal config's unmatched inputs (normal end) |
| `src/mc/ref_mc_fuzz.rs` | change | `step_fsm` returns a normal-end outcome (not `UnexpectedEvent`) when the current state is terminal, so the run completes with `status_completed` true and `unexpected_count` unchanged |
| `src/mc/smt_plan.rs`, `src/mc/smt_emit.rs` | change | classification note only - the `alive[]` trace-death machinery already treats a terminal end as weak/vacuous; no formula-size change (a comment documenting that terminal ends are declared normal ends) |
| `src/codegen/backends/rust/mc.rs` | change | generated-runtime deadlock check gains the `!is_terminal(state)` exclusion (mirrors exact) |
| `src/codegen/backends/c/mc.rs` | change | C mirror of the same exclusion |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | section 8.4 REWRITTEN: the deadlock definition carves out declared terminal states - the sentence citing "a terminal state with no outgoing transitions" as the canonical deadlock example is exactly what this feature changes; a terminal end is a normal completion, liveness there is weak/vacuous per the trace-death rule |
| `docs/user/LANGUAGE.md` | change | the new module-level `terminal <State>` declaration documented (multiple allowed; the validator rules) |
| `docs/user/MODEL_CHECKING.md` | change | how each mode (exact / smt-bounded / fuzz / generated) treats a terminal end |
| `docs/dev/mc_engine.md` | change | the deadlock-exclusion + normal-end semantics in the MC-engine fragment |
| `docs/dev/validator.md` | change | the new terminal-state validator rules fragment |
| `docs/llm/SRC_STRUCTURE.md` | change | inventory rows for the changed fns + any new helper (same commit per PROTOCOL.md section 5) |
| `docs/llm/TEST_STRUCTURE.md` | change | inventory rows for the new tests (same commit) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/parser.rs` inline tests | change | +terminal parse (single + multiple), KEYWORDS sanity still green, a terminal-with-transition parse is accepted by the parser (rejected later by the validator) |
| `src/lang/ir.rs` round-trip tests | change | +terminal_states JSON round-trip (present + absent-key -> empty vec) |
| `src/lang/printer.rs` tests | change | +terminal print (one line per entry, after initial) |
| `src/lang/validator.rs` inline tests | change | +two-directional pins: terminal-with-outgoing-transition rejected, initial-terminal rejected, multiple terminals accepted, unreachable-terminal warns, a legal terminal spec validates clean |
| `tests/ref_mc_smt_test.rs` (or a new parity suite) | change | parity-pinned: exact vs both generated vs SMT on a terminal-state spec - PASS complete (not deadlock), the liveness-at-terminal-end weak/vacuous pin, the fuzz `unexpected=` non-inflation pin; negative controls - a no-exit NON-terminal state still deadlocks (reason=deadlock) on all engines, and removing the artificial exit edge from a previously-deadlocking spec now PASSes |

### Affected example files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/<NN>_terminal_states.rfs` | new | a valid spec demonstrating one or more terminal states that model-checks to PASS complete under mc-ref exact (the DONE-machine pattern - no artificial exit edge) |
| `examples/invalid/invalid_terminal_with_transition.rfs` (+ `.rfs-validation.err`) | new | a terminal state with an outgoing transition - the validator error, pinned |
| `examples/invalid/invalid_initial_is_terminal.rfs` (+ `.rfs-validation.err`) | new | the initial state declared terminal - the validator error, pinned |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | change (regenerate) | the IR JSON schema gains the additive `terminal_states` array key (the task-3L precedent regenerated this for the cast kind) |

## Planned actions

### 5D.1 - Front-end: parser + IR + printer + specgen
Add `"terminal"` to KEYWORDS and a `ModuleItem::Terminal(String)` parse arm mirroring the
`initial` arm (`keyword(i, "terminal")` then parse the state name); add the
`build_module` assembly arm that pushes the name onto `module.terminal_states`. Add the
additive `Module.terminal_states: Vec<String>` field (empty default), its `to_json`
array emission, and its `from_json` absent-OK read (the version/on_error pattern - NO
IR_VERSION bump). Print one `terminal <State>` line per entry after the `initial` line.
Update specgen.rs:828's literal Module construction with `terminal_states: Vec::new()`
(the 5C correction). Rationale: the whole feature hangs off this small front-end surface;
getting the additive-IR + round-trip right first means every downstream engine reads the
same field.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/parser.rs` | change | KEYWORDS + parse arm + assembly arm - the `terminal <State>` declaration becomes legal syntax; the KEYWORDS sanity test forces the parser to reference the new keyword |
| `src/lang/ir.rs` | change | additive field + JSON both directions - old documents parse as empty (no version bump), new documents round-trip |
| `src/lang/printer.rs` | change | terminal lines after initial - round-trip fidelity (parse -> print -> parse is identical) |
| `src/lang/specgen.rs` | change | the literal construction gains the field - prevents an E0063 build break the 5C "no change" claim missed |

### 5D.2 - Validator rules (errors + warning)
In `validate_module`: reject a terminal state that has any outgoing transition (an ERROR
naming the state and the offending transition), and reject the initial state being
declared terminal (an ERROR). In `module_warnings`: warn on a declared terminal state that
is unreachable from the initial state, REUSING the existing reachable-set computation
(do not re-derive reachability). Rationale: these are exactly 5C's decisions 1/3/5; putting
the errors in `validate_module` and the warning in `module_warnings` matches where the
analogous initial-state checks already live, so every surface (`validate`, `mc-ref`,
`info`, `test`, `gen-spec`) enforces them uniformly with no per-engine work.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | the two ERROR rules in `validate_module` + the unreachable-terminal WARNING in `module_warnings` (reusing its reachability set) - early, actionable diagnostics instead of a silent mis-model |

### 5D.3 - Exact mode: deadlock exclusion + unexpected suppression
Change the exact-mode deadlock check to `if !any_successor && !is_terminal(state)` so a
terminal config is marked complete with no successors (a normal end, not a failure). Also
suppress the `unexpected` increment when the current config's state is terminal - its
unmatched inputs are normal trace ends per 5C Q2, not unexpected terminations. Rationale:
this is the core semantic change; without the unexpected suppression the summary statistic
would inflate by the full input count for every terminal config reached.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc_exact.rs` | change | the `!is_terminal(state)` deadlock exclusion + the terminal-gated `unexpected` suppression - a declared terminal end is a normal completion, not a deadlock nor an unexpected termination |

### 5D.4 - Fuzz mode: normal-end outcome
Give `step_fsm` a way to report "the current state is terminal and this input ends the
trace normally" as a DISTINCT outcome from `UnexpectedEvent` (a new `StepErr` variant such
as `TerminalEnd`, or an early return the caller recognises). The fuzz loop maps it to a
completed run: `status_completed` stays true, `unexpected_count` is NOT incremented, and
the run stops. Rationale: a fuzz run that reaches a terminal state must report a completed
run (no violation, no unexpected) - today every terminal-state input would count as an
unexpected termination and stop the run as incomplete.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc_fuzz.rs` | change | the normal-end outcome + the loop mapping - `unexpected=` does not inflate from terminal-state inputs and a terminal-reaching run is a completed run |

### 5D.5 - Generated runtimes: mirrored deadlock exclusion (rust + c)
Apply the identical `!any_successor && !is_terminal(state)` exclusion in BOTH generated MC
runtimes (rust mc.rs line ~1499, c mc.rs line ~2252). The `ce_deadlock_json` path is
untouched (genuine deadlocks only). Rationale: the Phase 18 unification invariant - the
generated engines must mirror exact mode byte-for-byte, so a terminal end is a normal
completion in all of them.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/rust/mc.rs` | change | the mirrored exclusion - generated Rust MC treats a terminal end as complete, not deadlock |
| `src/codegen/backends/c/mc.rs` | change | the C mirror - parity with the Rust generated runtime and with exact mode |

### 5D.6 - SMT-bounded: classification note
Confirm (and document with a comment) that a terminal end is classified by the existing
`alive[]` trace-death machinery as a weak/vacuous liveness end - NO formula-size change,
NO new failure class. Rationale: 5C verified SMT needs at most a note; adding machinery
here would be scope creep and risk moving existing SMT pins.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs`, `src/mc/smt_emit.rs` | change (comment only) | a note that terminal ends are declared normal ends handled by the existing `alive[]` gate - no behavioural change, so no SMT pin moves |

### 5D.7 - Examples FIRST + parity-pinned tests + negative controls
Add the valid terminal-state example (a DONE machine with NO artificial exit edge,
model-checking to PASS complete) and the two invalid examples (terminal-with-transition,
initial-is-terminal) with pinned `.rfs-validation.err` - per the "add examples first"
workflow rule. Then add the parity pins: exact vs both generated vs SMT on a
terminal-state spec asserting PASS complete (not deadlock), the liveness-at-terminal-end
weak/vacuous pin (a `bounded_eventually[N]` whose deadline lies past the terminal end is
unconfirmable -> not a violation), and the fuzz `unexpected=` non-inflation pin. Add the
negative controls: a no-exit NON-terminal state still deadlocks (reason=deadlock) on every
engine, and a spec whose only no-exit state is now declared terminal PASSes where it
previously deadlocked. Rationale: the feature changes accepted behaviour in exactly one
direction (terminal no-exit states stop deadlocking), so the suite must pin both the new
PASS and the preserved deadlock, or a regression would be invisible.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `examples/valid/<NN>_terminal_states.rfs` | new | the DONE-machine pattern - proves a terminal end model-checks to PASS complete with no artificial exit edge |
| `examples/invalid/invalid_terminal_with_transition.rfs` (+ `.err`) | new | pins the validator ERROR for a terminal state with an outgoing transition |
| `examples/invalid/invalid_initial_is_terminal.rfs` (+ `.err`) | new | pins the validator ERROR for the initial state being terminal |
| `tests/ref_mc_smt_test.rs` (or a new parity suite) | change | the four-engine parity pin + liveness weak/vacuous pin + fuzz non-inflation pin + the two negative controls - pins the NEW behaviour in both directions |

### 5D.8 - Docs sync + inventory + gates + full matrix
Rewrite SEMANTICS.md section 8.4 (the deadlock definition carves out declared terminal
states; the "terminal state with no outgoing transitions" canonical-deadlock sentence is
replaced); document the `terminal` declaration in LANGUAGE.md; add the per-mode
terminal-end treatment to MODEL_CHECKING.md; update the dev fragments (mc_engine,
validator). Add/update the inventory rows via `rfs-dev inventory add/update`, run
`rfs-dev sync-check` + `rfs-dev inventory audit` (must end EXACT), the doc gates
(`dev_docs_test` + `docs_md_test`), regenerate the spec-json schema, and run the full
matrix (`cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`) with
the standard activation prefix (RUSTC_WRAPPER exported, PUPPETEER_CACHE_DIR set).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md` | change | section 8.4 rewrite - the normative deadlock definition now excludes declared terminal states |
| `docs/user/LANGUAGE.md` | change | the new declaration + its validator rules, at the point of use |
| `docs/user/MODEL_CHECKING.md` | change | per-mode terminal-end treatment (exact / smt-bounded / fuzz / generated) |
| `docs/dev/mc_engine.md`, `docs/dev/validator.md` | change | the deadlock-exclusion + normal-end semantics and the new validator rules |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows for changed fns + new tests - same commit per PROTOCOL.md section 5 |
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | change (regenerate) | the additive `terminal_states` key in the IR JSON schema |

## Task deliverables
- A module-level `terminal <State>` declaration (multiple allowed) parsed, carried in an
  additive `Module.terminal_states: Vec<String>` IR field (no version bump), printed,
  and JSON round-tripped.
- The validator rules: terminal-with-outgoing-transition = error, initial-terminal =
  error, unreachable-terminal = warning.
- Every MC mode treats a declared terminal end as a NORMAL completion: exact + both
  generated runtimes exclude it from the deadlock check and do not count its unmatched
  inputs as unexpected; fuzz reports a completed run; SMT classifies it via the existing
  `alive[]` trace-death gate (weak/vacuous liveness).
- A valid terminal-state example (PASS complete, no artificial exit edge) + two invalid
  examples pinning the validator errors.
- Parity-pinned tests (exact vs generated vs SMT) + negative controls (genuine deadlock
  preserved; previously-deadlocking spec now PASSes).
- Docs synced (SEMANTICS 8.4, LANGUAGE, MODEL_CHECKING, dev fragments); inventories EXACT;
  all gates + full matrix green.

## Task exit criteria
- [ ] `rfs validate` on a spec with a terminal state that has an outgoing transition reports the ERROR; on a spec whose initial state is declared terminal reports the ERROR; on a spec with an unreachable terminal state reports the WARNING; and on a legal multi-terminal spec validates clean - all pinned by inline validator tests AND the two new invalid examples.
- [ ] `rfs mc-ref` (exact) on a no-exit state DECLARED terminal reports PASS complete (not reason=deadlock); on a no-exit state NOT declared terminal still reports reason=deadlock - both pinned.
- [ ] Both generated MC backends (rust + c) agree with exact mode byte-for-byte on the terminal-state spec (PASS complete) and on the genuine-deadlock negative control (reason=deadlock) - parity-pinned; C output gcc -Wall clean.
- [ ] smt-bounded on the terminal-state spec reports PASS WITHIN BOUND (the terminal end is a weak/vacuous liveness end via `alive[]`), parity-pinned against exact's PASS complete; no SMT pin moves.
- [ ] A fuzz run that reaches a terminal state reports a COMPLETED run with `unexpected=` NOT inflated by the terminal state's unmatched inputs - pinned.
- [ ] A `bounded_eventually[N]` liveness obligation whose deadline lies past a terminal end is weak/vacuous (NOT a violation) in exact mode - pinned (the task-3A trace-death rule applied to a declared normal end).
- [ ] The additive IR field round-trips: a document WITH `terminal_states` parses and re-emits identically; a document WITHOUT the key parses as an empty vec (no IR_VERSION bump) - pinned.
- [ ] No existing pin moves: every pre-existing deadlock / PASS / FAIL verdict on the corpus is unchanged (verified blast radius - no committed spec declares a terminal state).
- [ ] `rfs-dev sync-check` clean + `rfs-dev inventory audit` EXACT (zero per-file diffs).
- [ ] `cargo test --test dev_docs_test` + `cargo test --test docs_md_test` green.
- [ ] Full matrix (`cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`) green - root count = current baseline + the new tests, no failures.

## Non-goals
- No change to the `on_error` fallback mechanism (a separate feature; a terminal state and
  on_error interact - that interaction is noted but not implemented here).
- No "co-terminal" / absorbing-with-exits state (a state that is BOTH a normal end AND can
  continue on specific inputs) - 5C Q1 deliberately forbids outgoing transitions from a
  terminal state; that richer concept is a separate future design.
- No new liveness algorithm - the existing task-3A trace-death / weak-liveness semantics
  apply to a declared normal end.
- No production-codegen (non-MC) change beyond noting how a terminal state surfaces in
  generated production FSMs (it is simply a state with no outgoing transitions; the
  production runtime already handles that).
- No training-set changes in this task (the valid example may be fenced into the training
  set by a later task if desired).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| to_json omits `terminal_states` when empty (not "emits the array") | The planned action said "to_json emits the array." Emitting it UNCONDITIONALLY (even as `[]`) changed the whole-file canonical IR JSON for EVERY module, which changed the SHA-256 spec hash stamped into line 1 of every generated artifact - breaking the byte-identity pins (the no_std e2e header test failed: spec 01's hash moved off `0929208e6691b540`). Fixed by OMITTING the key when empty (the same convention as the optional `version`/`on_error` keys), so specs without terminal states serialize byte-identically to before. from_json already parses an absent key as an empty vec, so round-trip and old-document tolerance are unchanged. The info_format spec-json model marks the field `Field::opt` ("key omitted when none are declared") to match. |
| Fuzz non-inflation pin added as inline tests | The exit criteria require "the fuzz `unexpected=` non-inflation pin." The planned actions described the fuzz change but the pin was initially only verified live. Added two inline tests in `ref_mc_fuzz.rs` (`terminal_end_completes_run_not_unexpected`: completed=runs, unexpected=0; and `same_machine_without_terminal_declaration_is_stuck`: completed=0) so the behavior is durably pinned. |
| Corpus-count + grammar-rule pins updated | Adding the valid example `53_terminal_states.rfs` and the two invalid examples shifted hardcoded pins: `test_plan.rs` corpus 52->53 (x2), `codegen_test.rs` no_std sweep 52->53, `info_format_test.rs` invalid-corpus 15->17 (x3) and EBNF rule count 61->62. Adding "terminal" to KEYWORDS required a new `terminal_decl` production in BOTH the `ebnf_grammar` model and DESIGN.md section 6 (machine-checked parity). All are expected bookkeeping, not behavior changes. |

## Other information
- The `is_terminal(state)` test is a membership check against `module.terminal_states`
  (a `Vec<String>`; for the small state counts in this project a linear scan is fine, but
  a `HashSet` built once per run is also acceptable - the implementing session's choice,
  noted here so it is not re-derived).
- In exact mode, suppress the `unexpected` increment ONLY for the terminal config's own
  unmatched inputs; unexpected inputs in NON-terminal configs still count as today.
- The fuzz normal-end outcome must be distinguishable from a genuine `UnexpectedEvent`
  (which still sets `status_completed = false` and increments `unexpected_count`) - do not
  reuse `UnexpectedEvent` for the terminal case.
- If any pre-existing pin moves during execution, STOP: the verified blast radius says
  none should - a moving pin means a committed spec DOES declare (or will declare) a
  terminal state and needs its capture/README updated as a task correction.
- Regenerate `crates/examples/json_schema_ci/work/schemas/spec-json.json` after the IR
  field lands (the task-3L precedent did exactly this for the additive cast kind); the
  info_format walk test will catch a stale schema.

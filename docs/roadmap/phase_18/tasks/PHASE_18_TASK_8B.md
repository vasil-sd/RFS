# Phase 18, Task 8B - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. SCHEDULED AT THE END OF PHASE 18 (after tasks 6, 7, 8, 8A, 9; before
> the task-10 close-out) - the Context section below is a COMPLETE record of every design
> detail agreed during the task-5B analysis, so that nothing is re-derived or lost.

## Goal
Extend formula-pattern binding to CROSS-SAMPLE use (V2): a name captured by an `input_is`
atom at sample i becomes referenceable inside temporal-operator bodies (`next`, `always`,
`always[N]`, `bounded_eventually[N]`, `eventually`, `until`) whose establishing atom
dominates the operator - enabling correlation properties such as
`input_is(Evt(Payload(x,y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y,x))))`
("if Evt with payload (x,y) occurs, then within 5 steps Evt2 occurs whose payload fields
equal the captured y and x"). ALSO add `output_has` CAPTURE (a named field in an
`output_has` pattern may introduce a binding), with a vector-determinism rule decided at
execution. This is the V2 half of the binding feature that task 5B split: 5B implemented
same-sample binding under evaluation-order dominance with a co-evaluation gate rejecting
exactly the forms this task accepts.

## Context

### Relationship to task 5B (the foundation this task extends)
- 5B's machinery is the base: evaluation-order-dominance scoping, by-name type identity,
  constraint semantics for in-scope pattern names, fused rendering in the generated exact
  test monitors, same-step SMT aliasing. Read 5B's "Other information" decision record
  first - it states the scope rule, the valid/invalid form tables, and the soundness
  argument this task builds on.
- **The single mechanical delta for the temporal half: DELETE 5B's co-evaluation gate.**
  5B implemented the gate ("a use under a temporal node that does not also dominate the
  establishing atom is rejected") as an independent check precisely so V2 = removing it.
  Everything else in 5B (dominance for same-sample positions, type identity, structural
  validation from 4B) stays unchanged.
- **What the gate deletion admits, precisely:** a use of x inside a temporal body is legal
  iff the establishing atom DOMINATES THE TEMPORAL OPERATOR (outside-in). The capture is
  the TRIGGER-TIME value: in `input_is(E(V(x))) -> bounded_eventually[5](…x…)`, the body at
  sample j references the value captured at the trigger sample i, NOT any value at j.
- **What stays illegal (inside-out barrier):** a bind introduced INSIDE a temporal body
  never escapes it - `bounded_eventually[5](input_is(E(V(x))) && x == 5) -> x == 7` is
  rejected (the outer use would reference a capture that does not exist before the body
  runs; backwards-in-time reference). Keep 5B's inside-out rejection with its diagnostic.
- **Per-trigger capture:** `always (input_is(E(V(x))) -> bounded_eventually[5](…x…))` -
  the bind is inside the always body; at EACH sample i where the trigger fires, a FRESH
  capture starts a fresh obligation carrying that sample's value. The monitor must carry
  one capture per pending obligation, not one global capture.
- **Nested temporals:** `input_is(E(V(x))) -> always (bounded_eventually[3](…x…))` - x
  crosses two barriers outside-in; legal. The capture is the trigger-time value for the
  whole nested structure.
- **`always`-consequents are persistent:** `input_is(E(V(x))) -> always (x == 5)` checks x
  at every sample j > i until trace end - the monitor state carries x FOREVER (until the
  trace ends or the check fails). This is the most demanding carried-state shape.
- **`bounded_eventually[0]` edge:** legal per the validator ("body must hold at the trigger
  sample") - a V2 use inside a BE[0] body is same-sample as the trigger; it must behave
  exactly like the 5B same-sample case (no carried state needed for this degenerate bound).

### The motivating example and its semantics (agreed with the user)
`input_is(Evt(Payload(x,y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y,x))))`:
- At the trigger sample i: x := Payload.field1's value, y := Payload.field2's value.
- At each j in i..i+4: the body checks that the input at j is Evt2 AND Payload2.field1 == y
  AND Payload2.field2 == x (pattern-position uses of in-scope names are CONSTRAINTS against
  the trigger-time captures - 5B's constraint semantics, now across samples).
- Type identity by name applies ACROSS samples: Payload.field1's type must equal
  Payload2.field1's type where y is used, etc. (The user's illustration
  `Payload(bit<4>, bit<8>)` vs `Payload2(bit<8>, bit<4>)` with pattern `Payload2(y,x)` is a
  REJECTED case: y bound bit<4> used at a bit<8> field, x bound bit<8> used at bit<4>.)
- Cross-width uses in the body require the task-3L `bit<N>(…)` cast, as in V1.

### Monitor-state extension (exact mode - the EXPENSIVE half)
- `src/mc/ref_mc.rs` monitor states must gain CAPTURED-VALUE fields:
  - `MonSt::Obligation` (bounded_eventually / implication-triggered obligations): when the
    trigger fires at sample i, snapshot the binding environment (the values captured by
    dominating establishers) into the obligation state; body evaluation at sample j uses
    that SNAPSHOT, not sample j's fresh environment. One snapshot per pending obligation
    (per-trigger capture).
  - `MonSt::DelayedCheck` (next-forms): the one-sample-delayed check carries the capture
    across the single step.
  - The persistent-always-consequent shape (`bind -> always (…)`) needs a carried-check
    state that retains the capture until trace end or failure.
- Body evaluation resolves bound names against the carried snapshot: reuse 5B's
  `EvalCtx.binds`/`bind_types` plumbing (the snapshot IS a binds/bind_types pair).
- **Inherits task 3A's weak-at-trace-death rules (parity-pin both):** a next-obligation
  whose successor step is dead (alive[i+1] false) is unconfirmable -> not a violation (D1);
  a BE obligation whose deadline lies past path death is unconfirmable -> not a violation
  (D2). A V2 property on a spec with unmatched inputs MUST pin the death case: the capture
  exists but the obligation is weak.
- **Inherits task 3M's sample-0 check:** at sample 0 no input is consumed, so no trigger
  fires and no capture exists - V2 properties are vacuously true at sample 0; a
  bind-dependent ASSUMPTION (`assume a : input_is(E(V(x))) && x == 5`) is false at sample 0
  and triggers the unified sample-0 violation error exactly as today. Pin it.

### SMT encoding (the CHEAP half)
- The unrolling already keeps every step's payload-field vars alive: the capture at step i
  IS `fld_{i}_{g}`; the body at step j references `fld_{i}_{g}` directly - variables persist
  across steps by construction, NO carried state, NO new quantifiers.
- Trigger-to-body link: for each trigger sample i and each body sample j in the window,
  assert `A_x(i) AND trigger(i) -> body(j, x := fld_{i}_{g})`. Constraint uses inside body
  patterns are equalities between step-j field vars and step-i field vars.
- Formula-size cost: O(window) references to step-i variables - cheap; this is why the
  original variant table rated SMT trivial and exact/generated expensive.
- `smt_plan.rs`: generalize 5B's per-formula alias table from same-step (name -> current
  step's field var) to trigger-step (name -> the trigger sample's field var) for uses
  inside temporal bodies; the V1 gate deletion lets the walk carry aliases across temporal
  nodes. `smt_emit.rs` + both generated SMT runtimes render the cross-step references
  (the emitted property/expansion fns already receive per-step arrays - they index step i's
  field var from step j's evaluation).

### Generated exact test monitors (EXPENSIVE half, alongside ref_mc)
- `backends/{rust,c}/{fsm,test}.rs`: 5B's fused rendering handles same-sample signals; V2
  obligation monitors must render CARRIED captures - Rust: the monitor's per-test state
  struct gains captured-value fields, populated when the trigger matches and read by the
  body check at later samples; C: the mirror struct. The invariant re-check tests (5B's
  call sites) stay same-sample; the obligation/next test renderers gain the carry.
- gcc -Wall clean bar unchanged; parity-pinned against mc-ref exact AND the SMT surfaces.

### `output_has` capture (the second V2 feature)
- **The vector-determinism question (DECIDE AT EXECUTION, record in this file's Task
  corrections / Other information):** a sample carries `outputs: Vec<OutputVal>` - several
  outputs may match one pattern. Options:
  - (a) FIRST-MATCH-IN-EMISSION-ORDER captures (deterministic; document the order);
  - (b) ALL-MATCHING-MUST-AGREE: the atom is false unless every matching output has the
    same field value, then that value captures (stronger; "the payload is unambiguous").
  Recommend deciding by which the first real use case needs; (a) is simpler to implement
  and explain, (b) is stronger semantics. Either way, record the choice + rationale here.
- **Removes 5B's constrain-only restriction:** an unbound name in an `output_has` pattern
  becomes a fresh capture (5B's validation error naming 8B is deleted). 5B's writing
  convention ("capture left of constrain") generalizes: captures establish, constraints
  use, evaluation-order dominance decides legality - no positional convention needed once
  both atom kinds can capture.
- **Interaction with task 3C (on_error):** fallback emits are REAL outputs and can
  establish captures; on a fallback step the unmatched input is still consumed, so
  `input_is` capture works there too. Pin an on_error-step capture case.

### Typing (carried over from 5B, now across samples)
- By-name type identity applies to cross-sample uses: the captured type at i must equal
  the use-site type at j (bit<N> equal N, same enum type, bool). Cross-width expression
  uses require the 3L cast.
- Enum-typed captures: SMT encodes them as variant indices (task 3D); witness/CE display
  prints the variant NAME, not the raw index (3D's display rule). Pin an enum-capture case.

### Validator changes (delta over 5B)
- Delete the co-evaluation gate (temporal uses become legal outside-in).
- Keep the inside-out barrier rejection (a bind inside a temporal body does not escape).
- Delete the `output_has` constrain-only error (unbound names capture, per the decided
  determinism rule).
- The degenerate same-name-different-group WARNING from 5B extends to cross-group
  constraints generally.
- Dominance for same-sample positions is UNCHANGED (5B's walk; temporal nodes become
  transparent to already-established names flowing outside-in).

### What this task retires (set the expectation precisely)
- The CROSS-SAMPLE witness-var workarounds become expressible natively: C1
  (`raft_election_log`) `append_advanced` (the log-append invariant - an output implies a
  PRIOR input advanced the log) and C5 (`cache_writeback`) `dirty_data_held` (no-data-loss
  - a dirty line's data is held until writeback) are ordering invariants, i.e. cross-sample
  correlations that 5B deliberately did NOT retire. After 8B they can be rewritten as bound
  formulas (the exact reformulation is an execution-time detail). OPTIONAL follow-up action:
  rewrite the C1/C5 examples to drop the witness vars - CAVEAT: those examples carry
  byte-pinned captures and are fenced into training snippets (4 categories); rewriting
  moves pins + requires snippet/aggregate regeneration (`cargo extract-training-snippets &&
  cargo build-training && cargo test-training`). Decide at execution whether to include the
  rewrite in this task or schedule it separately.
- Same-sample witness idioms were already retired by 5B - do not double-claim.

### Parity + pin list (all five surfaces must agree)
exact (mc-ref) vs smt-bounded (ref) vs generated Rust SMT vs generated C SMT vs generated
rust/c exact test monitors:
1. The flagship correlation property - PASS variant + a FAIL variant with a pinned CE
   showing the missing Evt2 step.
2. Trace-death weak cases (3A/D1+D2): capture exists, path dies mid-window -> unconfirmable
   -> PASS; the alive twin FAILS.
3. Sample-0 vacuity (3M): no trigger at sample 0.
4. on_error-step captures (3C): fallback emits establish output captures; unmatched inputs
   establish input captures.
5. Enum-payload captures (3D): index encoding + name display.
6. Persistent always-consequent: `bind -> always (x == c)` fails at the first violating
   later sample with a pinned CE.
7. Negative controls: inside-out escape rejected; use-before-trigger rejected; cross-width
   use without cast rejected.

### Docs to update
- `docs/SEMANTICS.md`: normative V2 semantics - trigger-time capture, outside-in barrier,
  per-trigger snapshots, weak-at-trace-death composition, output-capture determinism rule.
- `docs/user/PROPERTIES.md`: the pattern-language reference (post-8A) extended with
  cross-sample binding + output capture; the witness-var idiom marked superseded for
  ordering invariants.
- `docs/user/MODEL_CHECKING.md`: per-mode treatment of carried captures (especially the
  generated test monitors).
- `docs/user/LANGUAGE.md`: the V1 gate note becomes the V2 rule.
- `KB.md` section 7: any "formula patterns bind nothing" / witness-var limitation row
  retired.

### Effort + scheduling
- HIGH (the original variant table's V2 estimate, confirmed by this analysis): the bulk is
  monitor-carried capture state in `ref_mc.rs` + both generated exact test monitors; SMT is
  cheap. Larger than tasks 3M/5D; a single focused task but the largest of the binding arc.
- Depends on: 5B (all of it). Reads: 3A (weak-at-trace-death), 3C (on_error + assumptions
  inherit binding semantics via `convert_formula`), 3D (enum encoding/display), 3L (typing),
  3M (sample 0), 4B (structural validation).
- Scheduled at phase end: after 8A (so PROPERTIES.md's pattern-language reference exists to
  extend) and task 9 (training set - the C1/C5 rewrite, if done, feeds it); BEFORE task 10
  (close-out reads the final docs state and the full matrix).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 5B. | Bind named fields in `input_is` (V1) | the foundation: dominance scoping, type identity, constraint semantics, fused rendering, same-step SMT aliasing; this task deletes its co-evaluation gate and extends captures across samples |
| 3A. | smt-bounded trace-death semantics (D1+D2) | weak-at-trace-death rules the carried obligations inherit - parity-pinned |
| 3C. | Assumptions (D3) + on_error (D4) in smt-bounded | fallback emits are real outputs (capture sources); assumptions inherit binding semantics via `convert_formula` |
| 3D. | Enum/wildcard/pattern encodings (D8) | enum captures encode as indices; witness display prints variant names |
| 3M. | Sample-0 assumption check unification | bind-dependent assumptions are false at sample 0 - the unified check composes unchanged |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 10. | Phase close-out | reads the final docs state; the full-verification matrix must include this task's pins |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` | change | delete the V1 co-evaluation gate (outside-in temporal uses legal); keep the inside-out barrier; delete the `output_has` constrain-only error (captures per the decided determinism rule); extend the degenerate warning |
| `src/mc/ref_mc.rs` | change | monitor states gain captured-value snapshots (Obligation / DelayedCheck / persistent-always-consequent); body evaluation resolves bound names against the carried snapshot via the existing `EvalCtx.binds`/`bind_types` plumbing |
| `src/codegen/backends/rust/fsm.rs` + `test.rs` | change | obligation/next test renderers carry captured values in the monitor's per-test state (Rust struct fields) |
| `src/codegen/backends/c/fsm.rs` + `test.rs` | change | C mirror carried-capture structs (gcc -Wall clean) |
| `src/mc/smt_plan.rs` | change | alias table generalized from same-step to trigger-step for uses inside temporal bodies; `output_has` capture aliases per the determinism rule |
| `src/mc/smt_emit.rs` | change | both emitters render cross-step field-var references |
| `src/codegen/backends/rust/mc.rs` | change | generated Rust SMT runtime: cross-step alias references |
| `src/codegen/backends/c/mc.rs` | change | generated C SMT runtime: same (gcc -Wall clean) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | normative V2 semantics (trigger-time capture, outside-in barrier, per-trigger snapshots, weak-at-trace-death composition, output-capture determinism) |
| `docs/user/PROPERTIES.md` | change | pattern-language reference extended with cross-sample binding + output capture; witness-var idiom marked superseded for ordering invariants |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment of carried captures |
| `docs/user/LANGUAGE.md` | change | the V1 gate note becomes the V2 rule |
| `KB.md` | change | section 7: retire the "formula patterns bind nothing" / witness-var limitation rows |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | the seven-item parity + pin list from Context (flagship PASS/FAIL, trace-death weak pair, sample-0, on_error capture, enum capture, persistent always-consequent, negative controls) across ref + both generated SMT backends |
| generated-test-monitor suite | change | carried-capture execution pins: generated rust + c test monitors run the V2 shapes with the same verdict as mc-ref exact |
| `src/lang/validator.rs` (inline tests) | change | gate-deletion positive pins (outside-in temporal uses validate), inside-out negative pin, output-capture acceptance pin, cross-sample type-identity pin |
| `docs/llm/TEST_STRUCTURE.md` / `SRC_STRUCTURE.md` | change | inventory rows (same-commit rule) |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/<new>.rfs` | new | the flagship cross-sample correlation spec (PASS under exact + smt-bounded) |
| `examples/invalid/<new>*.rfs` | new | inside-out escape; use-before-trigger; cross-sample type mismatch |
| `crates/examples/{raft_election_log,cache_writeback}/` (OPTIONAL, decide at execution) | change | rewrite C1/C5 to drop the witness vars (`append_advanced`, `dirty_data_held`) using bound formulas - moves byte-pinned captures + training snippets (4 categories fence these examples); regenerate per the training discipline |
| `training/<cat>/rfs_training.jsonl` + snippets + aggregate (only if the C1/C5 rewrite or new examples are fenced) | change | `cargo extract-training-snippets && cargo build-training && cargo test-training` |

## Planned actions

### 8B.1 - Decide the output-capture determinism rule + record it
Choose first-match-in-emission-order vs all-matching-must-agree (Context, "output_has
capture"), justified by the first real use case; record the choice + rationale in this
file's Task corrections / Other information BEFORE implementing. Rationale: every downstream
surface (validator message, matcher, SMT encoding, docs) states the rule, so it must be
fixed first.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_8B.md` | change (append) | the determinism decision recorded as the execution record |

### 8B.2 - Validator: delete the gate, admit outside-in temporal uses + output capture
Remove 5B's co-evaluation gate so a use inside a temporal body is legal when the
establishing atom dominates the operator; keep the inside-out barrier rejection; replace
the `output_has` constrain-only error with capture per the 8B.1 rule; extend the degenerate
warning; add cross-sample type identity (captured type at i vs use-site type at j). Inline
tests for every positive/negative pin in Context.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | gate deletion + inside-out barrier + output capture + cross-sample type identity + inline tests |

### 8B.3 - Exact mode: carried capture snapshots in monitor states
Extend `MonSt::Obligation`, `MonSt::DelayedCheck`, and the persistent-always-consequent
state with captured-value snapshots (a binds/bind_types pair populated when the trigger
fires, per-trigger); body evaluation resolves bound names against the snapshot through the
existing `EvalCtx` plumbing. Compose with 3A's alive-gating (weak at trace death) - pin the
death variant vs its alive twin.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | snapshot-carrying monitor states + body resolution against the snapshot |

### 8B.4 - Generated exact test monitors: carried captures (both backends)
Render obligation/next monitors with captured-value fields in the per-test state struct
(Rust) / mirror struct (C), populated on trigger match and read by later-sample body
checks. gcc -Wall clean. Execution pins against mc-ref exact verdicts.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | change | Rust carried-capture rendering |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | change | C carried-capture rendering (gcc -Wall clean) |

### 8B.5 - SMT mode: trigger-step aliases + cross-step references
Generalize the alias table to carry names across temporal nodes to the trigger sample's
field var; emit constraint equalities between step-j and step-i field vars for pattern uses
in bodies; both emitters + both generated SMT runtimes render the cross-step references.
Parity-pinned against exact mode (the cheap half - no carried state in the unrolling).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | trigger-step alias table + cross-sample constraint emission |
| `src/mc/smt_emit.rs` | change | both emitters render cross-step field-var references |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | change | generated SMT runtimes: same semantics (C gcc -Wall clean) |

### 8B.6 - Parity pins + examples + docs sync + inventory (+ optional C1/C5 rewrite)
Add the seven-item parity + pin list from Context across all five surfaces; add the new
valid/invalid examples; sweep the corpus; sync SEMANTICS.md / PROPERTIES.md /
MODEL_CHECKING.md / LANGUAGE.md / KB.md; update inventories (same-commit rule). If decided
at execution: rewrite C1/C5 to drop the witness vars, regenerate their captures + training
snippets + aggregate, and re-pin their test legs.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` + generated-test-monitor suite | change | the full parity + pin list |
| `examples/valid/<new>.rfs`, `examples/invalid/<new>*.rfs` | new | discipline examples |
| `crates/examples/{raft_election_log,cache_writeback}/` (optional) | change | witness-var retirement rewrite + capture/snippet regeneration |
| `docs/SEMANTICS.md`, `docs/user/PROPERTIES.md`, `docs/user/MODEL_CHECKING.md`, `docs/user/LANGUAGE.md`, `KB.md` | change | V2 semantics sync |
| `docs/llm/TEST_STRUCTURE.md`, `docs/llm/SRC_STRUCTURE.md` | change | inventory rows |

## Task deliverables
- Cross-sample binding (V2): trigger-time captures referenceable inside temporal bodies
  (outside-in), parity-pinned across exact + smt-bounded + both generated SMT runtimes +
  both generated exact test monitors.
- `output_has` capture with the decided vector-determinism rule, recorded in this file.
- The witness-var ordering idioms expressible natively (C1/C5 rewrite if scheduled).
- Docs state the V2 semantics; the V1 gate note is retired; inventories updated.

## Task exit criteria
- [ ] `input_is(Evt(Payload(x,y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y,x))))` validates and model-checks: PASS variant + FAIL variant with a pinned CE showing the missing Evt2 step - parity-pinned across all five surfaces.
- [ ] The 5B co-evaluation gate is deleted: outside-in temporal uses validate; the inside-out barrier still rejects (a bind inside a temporal body does not escape) with its diagnostic.
- [ ] Per-trigger capture: `always (input_is(E(V(x))) -> bounded_eventually[5](…x…))` starts a fresh snapshot per trigger - pinned.
- [ ] Weak-at-trace-death composition (3A): a V2 obligation whose window crosses path death is unconfirmable -> PASS; its alive twin FAILS - parity-pinned.
- [ ] Sample-0 vacuity (3M) and on_error-step captures (3C) pinned; enum-capture display prints variant names (3D).
- [ ] `output_has` capture works per the recorded determinism rule; 5B's constrain-only error is gone; cross-sample type identity enforced (the `Payload(bit<4>,bit<8>)` vs `Payload2(bit<8>,bit<4>)` shape rejected).
- [ ] The persistent always-consequent shape (`bind -> always (x == c)`) fails at the first violating later sample with a pinned CE.
- [ ] New valid + invalid examples; corpus sweep clean; docs synchronized; `rfs-dev inventory audit` EXACT; full checklist green (`cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`, doc gates).

## Non-goals
- No change to 5B's same-sample semantics (dominance, type identity, constraint rules stay as recorded in 5B's decision record).
- No production-codegen change (properties are not evaluated in production output) - generated TEST monitors are in scope.
- No transition-binding change.
- The C1/C5 example rewrite is OPTIONAL and decided at execution (it moves byte-pinned captures + training data); the feature itself does not depend on it.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| 8B.6 anchored-BE weak-at-trace-death fix (pre-existing gap) | The task file's Context assumed the SMT encoding of anchored `bounded_eventually[N]` obligations was already sound; execution found it was NOT on HEAD: the emitter's synthetic top-level wrapper rendered a plain horizon-clipped OR, and nested (anchored) BE bodies had no deadline-alive disjunct at all - an obligation whose window crossed path death false-FAILED (the solver satisfied the violation by killing the path before the deadline). Fixed with an `anchored: bool` flag on `Sf::BoundedEventually`: anchored nodes render bound=0 as the body at the trigger sample, a window exceeding the horizon as PENDING (true), and otherwise the OR-loop plus `NOT alive[deadline]` (alive is monotone-decreasing, so one gate suffices). The top-level synthetic wrapper keeps the pre-fix rendering byte-identically (its check site applies the deadline gate + pending guard itself - task 3A D2). All four engines (in-process sf_to_z3, both emitter renderers) + the `sf_uses_alive` walker that names the generated fns' alive parameter. Parity-pinned by task8b6_trace_death_weak_pair (death variants PASS, alive twin FAILs). |
| 8B.6 enum domain constraint (pre-existing gap) | Enum payload fields encode as variant indices in bit<ceil_log2(N)>; when N is not a power of two, width values naming no variant (N=3 -> value 3) are PHANTOM - the solver could take one for an unconstrained field, dodging cross-sample capture equalities (false FAILs) and panicking the witness display (index out of range). Fixed by asserting `fld < N` per enum field per step in all four engines, emitted ONLY when phantom values exist (N < 2^w): when N is exactly a power of two every width value names a variant and the literal N would not fit in w bits (it truncates to 0, making `fld < 0` UNSAT and vacuously passing every property - found and fixed while pinning). FIELD_ENUM_N tables emitted by both emitters (Rust Option<usize>, C 0-sentinel). Parity-pinned by task8b6_enum_capture_display. |
| 8B.6 top-level one-shot for temporal consequents (pre-existing gap) | Exact mode anchors a top-level implication with a temporal consequent (`p -> bounded_eventually[N](q)` / `p -> always(q)`) at sample 0 ONLY (SEMANTICS 5.5's one-shot rule); the task-3G Always-wrapping normalization made such properties REACTIVE in SMT mode (checked at every anchor) - a pre-existing divergence that false-FAILED one-shot specs. Fixed with `SmtProp.one_shot` (detected on the ORIGINAL top form before wrapping: Implies whose right is BoundedEventually or Always) clamping the anchor range to {0} in all four engines; PROP_ONESHOT tables emitted by both emitters. `p -> next(q)` needs no fix (exact mode's Delayed monitor is reactive per SEMANTICS 5.3, and SMT's per-anchor next-shift checks the same set). Parity-pinned by task8b6_persistent_consequent_pair + the toplevel one-shot PASS pins. |
| 8B.6 PSL evaluator weak-at-trace-death fix (pre-existing gap) | The independent PSL translation evaluator (`tests/psl_translation_test.rs`) clipped BE deadlines to the trace end and CONFIRMED violations for obligations still pending at end-of-trace - contradicting SEMANTICS 5.5's unconfirmable rule that every engine implements. Example 58's seeded random trace (Evt fires, path dies on a non-matching input before the deadline) exposed it: evaluator reported a violation the generated monitor correctly withheld. Fixed `scan_obligation` + `one_shot_obligation` to return no violation when the deadline sample does not exist in the trace. |
| 8B.6 C BoundedAlways usize::MAX rendering fix (pre-existing latent) | The C renderer formatted an unbounded always' bound (usize::MAX) as a decimal literal that overflows a C `unsigned` - a gcc -Wall warning no existing spec triggered (the persistent-always specs are the first to nest an unbounded always under an implication). Now renders the horizon-only loop condition when bound == usize::MAX. |
| 8B.6 degenerate cross-group warning barrier suppression | 5B's same-name-different-group warning false-positived on the flagship pattern itself: a capture established by input group A and constrained by input group B INSIDE a temporal body is evaluated at a LATER sample - the groups never co-occur, so there is no degeneracy. `BoundInfo` gains `barriered: bool`, set on all inherited bindings when the dominance walk enters any temporal body (Next/Always/BoundedAlways/Eventually/BoundedEventually/Until); the warning fires only for same-sample cross-group pairs. The flagship now validates warning-free. |
| 8B.6 C1/C5 witness-var rewrite: SKIPPED | The optional C1 (`raft_election_log` `append_advanced`) / C5 (`cache_writeback` `dirty_data_held`) rewrite was decided AGAINST at execution: both witnesses capture a VARIABLE's pre-step value (or an unbounded-history fact), which formula binding - payload-only, trigger-time - cannot express; the analysis and the `prev(expr)` extension proposal are recorded in `INEXPRESSIBLE.md` (project root) as the durable input for future language-design decisions. Rewriting would move byte-pinned captures + 4 training categories for a property that stays witness-based either way. |

### Changes in design decisions (optional)
- **8B.1 output-capture determinism rule: FIRST-MATCH-IN-EMISSION-ORDER (option a).** A named field in an `output_has` pattern that is not yet in scope CAPTURES the field value of the FIRST output in the sample's emission order that matches the pattern; the atom's truth condition is unchanged by the capture (`output_has(P(x))` is true exactly when `output_has(P(_))` is - at least one output matches). Chosen over (b) all-matching-must-agree because: (1) truth-preservation - naming a field never changes the atom's boolean value, so the same pattern shape cannot behave differently based on whether a field is named; (2) fails loudly - a step emitting two matching outputs with different field values still triggers the obligation (with the first match's value) and FAILs if only one is honored, surfacing the ambiguity in the CE instead of silently skipping the step as (b) would; (3) cheap encoding everywhere - exact mode walks the outputs vector for the first match; SMT uses an ite-chain over the bounded per-step output vector selecting the first match's field var (no pairwise-agreement quantification). Recorded 2026-12-01 at execution start, before any implementation.

## Other information
- This file's Context section is the durable record of the task-5B design discussion's V2
  half (agreed with the user 2026-11-29): the split rationale, the outside-in barrier,
  per-trigger snapshots, the SMT-cheap/exact-expensive asymmetry, the output-vector
  determinism question, and the witness-var retirement scope. If any detail here conflicts
  with the executed 5B, 5B's committed state wins and this file is corrected via the Task
  corrections table before execution starts.

## Execution progress (2026-12-01, session 1 of 2)

**Done and parity-verified (full `cargo test` green, 12/12 backend-parity, gcc -Wall clean):**
- **8B.1** determinism rule recorded above (first-match-in-emission-order).
- **8B.2** validator: V1 co-evaluation gate deleted; outside-in temporal uses validate;
  inside-out barrier kept; `output_has` constrain-only error removed (captures per the
  8B.1 rule); cross-sample type identity enforced. Inline pins in `src/lang/validator.rs`.
- **8B.3** exact mode (`src/mc/ref_mc.rs`): `Mon::Obligation` / `Mon::Delayed` /
  `Mon::Persistent` carry per-trigger capture snapshots (`bind_names` /
  `bind_field_types` / `bind_enum_variants`), filtered by the body's used-names
  (`filter_used`, mirroring the generated renderers' discipline); `mon_key_node`
  encodes captures into the configuration key; `Mon::Persistent` added to the monitor
  IR (`src/codegen/monitor.rs`) with its step semantics (activate-on-trigger, inner
  steps only once activated, terminal failure).
- **8B.4** generated exact test monitors, BOTH backends:
  - Rust (`src/codegen/backends/rust/fsm.rs`): per-node `n{id}_cap_<name>` fields +
    `cap_{sig}(&mut self, s)` snapshot methods (flag-gated stores); sig functions are
    now `&self` methods so bodies read captures; `render_signal_fused` takes
    `caps: &[(String, String, ExprType)]` + `store_prefix`; first-provider discipline
    (a later atom naming an already-captured bind is a constraint, never a re-capture);
    `bind_used_elsewhere` drops dead capture locals; carried names pre-seed
    `first_provider` with a sentinel so no atom of the signal "provides" them;
    `MonNode::Persistent` arm renders activation block -> gated inner (gate composes
    under nested Persistent) -> failure block; Obligation/DelayedCheck bodies get
    merged caps (own captures shadow outer).
  - C (`src/codegen/backends/c/fsm.rs`): fused check functions take a `mon_<m>_t* m`
    parameter when they read/write captures; input capture switch + output capture
    loops (first match in emission order, literal guards); establishing output atoms
    render as their matched flag (constraint atoms keep the `__oh_i` precompute);
    `input_is_constraint_expr_c` for carried-constraint input atoms; sig wrappers
    carry `(void)m`.
  - Config identity (`src/mc/plan.rs`): `MonitorNodeState.cap_fields` +
    `activated_bits`; captures filtered by body/subtree usage exactly like the
    reference key (`sig_used_names` / `mon_used_names`); both config-bytes generators
    emit the bits. Without this, generated MCs under-counted states vs the reference
    (printer_thermal regression caught it: 255990 vs 8765).
- **Examples**: `examples/valid/56_formula_output_capture.rfs` (output capture +
  next-body use) and `57_formula_temporal_bind_use.rfs` (input capture + next-body
  use) added, pinned in `tests/backend_parity_test.rs` (both FAIL with pinned CEs;
  pass/fail split now 22/7). Retired (now valid under V2):
  `invalid_formula_output_has_capture.rfs`, `invalid_formula_temporal_bind_use.rfs`.
  Corpus-count pins updated (57 valid / 23 invalid in test_plan.rs, codegen_test.rs,
  info_format_test.rs).

**Done (2026-12-01, session 2 of 2) - 8B.5 SMT mode:**
- **Conversion (`src/mc/smt_plan.rs`)**: bind aliases are now `Se::FieldAt`
  (input capture at the establishing atom's sample - the engine reads the field
  at `step_expr - 1`, saturating) and `Se::FirstMatch` (output capture - first
  matching output in emission order, the recorded determinism rule). Aliases
  carry a canonical step expression over the anchor `i` + conversion-assigned
  loop variables (`StepExpr`); temporal nodes carry outer aliases into bodies
  (outside-in) and discard inner extensions (inside-out barrier). Until's left
  operand is converted TWICE (prefix + forever renderings, separate loop vars);
  capture definitions deduplicate by identity across the double conversion.
  `SmtCaptureAtom` (group/variant/pos/width/lit+bind constraints) feeds the
  per-step capture storage; `SmtProp.top_loop_var` carries the top-level BE
  body's loop name to the emitters' synthetic wrapper.
- **In-process engine (`src/mc/ref_mc_smt.rs`)**: `sf_to_z3` threads
  (step, anchor, env) - atoms evaluate at `step`, aliases resolve against
  `anchor` + the loop-variable environment; InputIs conjuncts its cross-step
  bind equalities onto the precomputed row; OutputHas with cross constraints
  evaluates inline over emit pairs (fires/oe/cap storage in `SfCtx`);
  `cap_steps` built per sample as a reverse-order ite chain so the FIRST match
  wins. Top-level BE bodies evaluate at anchor 0 with env[loop_var]=j.
- **Emitters (`src/mc/smt_emit.rs`, both backends)**: renderers emit FieldAt as
  named field constants at the producing step and FirstMatch from the per-step
  capture storage; temporal arms bind the conversion-assigned loop variables;
  cross atoms inline the emit-pair iteration (Rust) / named-constant arg
  functions (C); capture tables + `build_capture_atom` emitted for both
  backends. **Routing fix (pre-existing bug exposed by 8B.5)**: only top-level
  BE/until (kinds 2/3) route to expand_p - FULL-class always/eventually
  properties are checked per-anchor through expr_p (they previously got dummy
  bodies and vacuous PASSes); expr_p names `k` when the body uses the horizon.
- **Generated runtimes (`src/codegen/backends/{rust,c}/mc.rs`)**: unrolling
  loops build `cap_steps`/`fires_steps`/`oe_steps`; property/assumption/
  expansion fns take the new storage (underscore-discipline for unused).
- **Tests**: `smt_bounded_task8b_temporal_captures` (examples 56/57 + same-step
  correlation FAIL + pass-shape, both generated backends byte-identical, gcc
  -Wall clean) and `smt_bounded_task8b_full_class_captures` (until + BE with
  captures). Full suite green (586 passed; one flaky clang test passes in
  isolation). NOTE: exact mode has a pre-existing gap on always(until) WITHOUT
  captures (0-bit trivially-true monitor -> pass-complete where SMT correctly
  FAILs per SEMANTICS 6.1) - out of scope for 8B.5, needs its own task.
- **Pre-existing 8B.4 gaps fixed along the way** (both failed on HEAD+session-1,
   verified by stash):
   - PSL translation evaluator (`tests/psl_translation_test.rs`) still used V1
     semantics: output_has never captured (capture=false), fresh bind maps per
     sample in next-bodies and obligation bodies, and re-naming a bound field
     overwrote instead of constraining. Now: first-match capture with rollback
     on non-matching outputs, trigger-time snapshots flow into next/obligation
     bodies (b2 = b1.clone(), ob = tb.clone()), and an already-bound name is a
     constraint (first-provider discipline) in both input and output patterns.
   - Monitor-size statistic parity: ref's mon_bits counted captures at key-word
     width (2-bit tag + 64) while the plan's config encoding stores them at the
     establishing field's type width - example 57 reported 67 vs 9 bits.
     capture_bits now uses bind_field_types (bool 1, bit<N> N, enum
     ceil_log2(variants)), matching trigger_capture_fields/type_bits.
  `target/debug/rfs-smt` was stale again - rebuilt (`cp target/debug/rfs
  target/debug/rfs-smt`) before the example-project legs.

**Remaining:**
- **8B.6** the seven-item parity + pin list across all five surfaces (items 1-7 in
  Context; exact/generated-monitor legs for items 1, 6 partially covered by examples
  56/57 - the flagship correlation property with a pinned CE showing the missing step
  is still to add); negative-control invalid examples (inside-out escape,
  use-before-trigger, cross-width without cast - check which already exist from 5B);
  corpus sweep; docs sync (SEMANTICS.md, PROPERTIES.md, MODEL_CHECKING.md,
  LANGUAGE.md, KB.md section 7); inventory rows (TEST_STRUCTURE.md, SRC_STRUCTURE.md)
  + `rfs-dev inventory audit` EXACT; optional C1/C5 witness-var rewrite (decide then).
- BUILD.md baseline numbers are stale (measured after tasks 1-3C); re-measure at the
  task-10 close-out.

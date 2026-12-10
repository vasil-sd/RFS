# Phase 18, Task 8D.2 - SMT: anchor-step var references + trigger-0 vacuity (the cheap half)

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Second subtask of the 8D split; runs after 8D.1 (keywords +
> scoping), BEFORE 8D.3 (the expensive exact-mode half) - same ordering as 8C: cheap
> half first, as the reference the expensive half must match.

## Goal
Render `value_at(trigger, expr)` / `value_at(trigger_prev, expr)` in ALL FOUR SMT
surfaces (conversion `smt_plan.rs`, in-process engine `ref_mc_smt.rs`, both emitters
`smt_emit.rs`, and verify the generated SMT runtimes need no template change beyond
emitted property fns): trigger -> the anchor step's var/state arrays, trigger_prev ->
anchor-1 with the anchor-0 instance rendered VACUOUSLY SATISFIED. Parity-pinned
against exact mode on PASS + FAIL twins (exact mode still rejects the forms with its
"not yet implemented" error until 8D.3 - so this task's pins are SMT-internal:
ref-SMT verdicts pinned against hand-computed expectations, and the five-surface
parity pins land in 8D.4 once exact mode catches up).

## Context

### Why SMT is cheap (the design argument, from task 8C/8D)
The k-step unrolling materializes EVERY step's full configuration (state array
`s_all[i]`, var array `v_all[i]`, payload-field array `fld_all[i]`) - no carried
state, no new quantifiers. In every legal position (the scoping rule from 8D.1), the
trigger sample IS the property function's anchor variable `i`: for an implication
consequent the anchor is the antecedent's sample; for a one-shot BE the anchor is
clamped to {0}. So:
- `value_at(trigger, e)` converts `e` with its var/state references pointed at step
  `i`'s arrays - EXACTLY parallel to task 8B's `Se::FieldAt` aliasing (which
  references `fld_{trigger}_{g}` for an arbitrary step).
- `value_at(trigger_prev, e)` converts `e` against step `i-1`'s arrays.
- **Vacuity**: an obligation instance triggered at sample 0 whose body references
  trigger_prev has no pre-trigger sample - the WHOLE INSTANCE renders satisfied (in
  the violation OR it contributes false). Do NOT saturate to sample 0's vars: that
  would read the trigger sample's own valuation (semantically `now`, not
  `trigger_prev`) and silently change the check.

### What exists to reuse (verified in source)
- **Conversion** (`src/mc/smt_plan.rs`): 8C's `convert_expr` arm already matches
  `Expr::ValueAt` with `Now` (desugar) / `Prev` (`Se::ValueAtPrev`) /
  `Trigger | TriggerPrev => Err("... not yet implemented (task 8D)")` - replace the
  error arms with `Se::ValueAtTrigger(inner)` / `Se::ValueAtTriggerPrev(inner)`
  (two new `Se` variants, mirroring `ValueAtPrev`). `se_type` gains the two arms
  (type = inner's type). The vacuity flags: `formula_has_trigger_prev(f)` (new
  walker - a trigger_prev under `next` STILL counts: it references anchor-1
  regardless of the body's evaluation offset, so the anchor-0 instance is vacuous
  either way; unlike `has_prev`, there is no "shifted" case) computed via 8D.1's
  `expr_uses_value_at_trigger_prev`. Store it: (a) on `Sf::BoundedEventually`
  (anchored obligations) as `has_trigger_prev: bool`, (b) on the persistent-always
  and bounded-always consequent nodes likewise, (c) on `SmtProp` for top-level
  one-shot BEs (`matches!(kind, SmtPropKind::BoundedEventually(_)) &&
  formula_has_trigger_prev(&top)` - for any other top form a trigger reference lives
  inside a nested obligation node handled by that node's own flag). Assumptions:
  `convert_assumption`'s BE arm gets the same flag (a top-level BE assumption is
  asserted per-sample - each sample is an anchor - so the anchor-0 instance is
  vacuously satisfied there too).
- **In-process engine** (`src/mc/ref_mc_smt.rs`): `se_to_z3` already threads
  `(step, anchor, env)` via the `alias` context (an `AnchorCtx` carrying
  `s_all`/`v_all`/`fld_all` + `anchor`) - 8C's `ValueAtPrev` arm renders against
  `step-1`; add `ValueAtTrigger` (render inner against `ac.anchor`'s arrays) and
  `ValueAtTriggerPrev` (against `ac.anchor - 1`; at `ac.anchor == 0` return a
  NEUTRAL value of the inner's type - bool false / bit 0 - because the enclosing
  node renders the whole instance true there anyway, so only the type must be
  right). The vacuity gates: in `sf_to_z3`'s anchored-BE arm, `if step == 0 &&
  *has_trigger_prev { return Bool::from_bool(true); }` BEFORE the bound/disjunct
  logic; the same gate in the persistent-always-consequent arm; and in
  `run_unrolled`'s one-shot-BE arm, `if prop.has_trigger_prev { continue; }`
  (the single instance is vacuously satisfied - no violation possible, skip the
  solver call entirely).
- **Emitters** (`src/mc/smt_emit.rs`, both backends): render `ValueAtTrigger` as a
  named-constant reference at the ANCHOR step and `ValueAtTriggerPrev` at anchor-1 -
  the same pattern as the existing `Se::FieldAt` / `ValueAtPrev` rendering (Rust:
  `BV::new_const(format!("v_{{}}_{j}", step), width)`; C: `Z3_mk_const(c, ..., 
  "v_%u_{j}")`). Emit the `has_trigger_prev` tables: extend the existing
  `PROP_HAS_PREV`-style emission with a per-property `PROP_HAS_TRIGGER_PREV` byte
  array (one-shot BEs) and thread the anchored-BE / persistent-always flags into
  the emitted expansion fns' instance guards (`ite(step == 0 && HAS_TRIG_PREV, true,
  ...)` - same shape as task 8B.6's deadline-alive disjunct). **CAUTION (lesson of
  this split):** every array a generated runtime references MUST be declared and
  emitted in the same change - the 8D.6 close-out shipped exactly one stray line
  referencing an unemitted `PROP_HAS_TRIGGER_PREV` and broke all generated C SMT
  builds under `--features smt` (see 8D.6's status, Found problems). Build +
  compile-check a generated SMT binary as part of this task, not later.
- **Generated SMT runtimes** (`src/codegen/backends/{rust,c}/mc.rs`): no template
  change expected beyond what the emitters produce (the property/expansion fns
  already receive per-step var arrays) - VERIFY by generating + compiling both
  backends on a trigger spec and diffing the runtime templates.

### Vacuity rules to encode (pin every case)
- **Trigger at sample 0 + `trigger_prev` in the body**: the instance is VACUOUSLY
  SATISFIED - it can never be a violation. Pin a spec where a state-based
  antecedent CAN hold at sample 0 (e.g. `counter == 7 -> be[N](value_at(trigger_prev,
  counter) == 100)` with counter init 7 incrementing forever): PASS at every bound;
a saturating or current-value trigger_prev would read 7 != 100 and false-fail.
- **Trigger at sample 0 + `trigger` in the body**: well-defined - reads sample 0's
  (initial configuration's) valuation. No vacuity. Pin a top-level one-shot BE
  `be[2](value_at(trigger, counter) == 7)` PASS and its `== 8` FAIL twin (if
  trigger-at-0 were wrongly vacuous the twin would pass).
- **`prev`/`now` inside an obligation body** keep their 8C semantics unchanged (prev
  is relative to the BODY's evaluation sample, not the trigger). Pin a composition
  case (`value_at(trigger, c) == value_at(prev, c)` with a constant counter - they
  agree one step after the trigger).
- **Persistent consequents** (`A -> always(B)`): the anchor i is the activation
  sample; identical encoding to anchored BEs. Pin both designators there.

### Branch hint (temp_phase18_task_8D - analyzed, NOT a ready solution)
The branch implemented this subtask completely and it is sound: the two `Se`
variants + `se_type` arms, `formula_has_trigger_prev`, the three flag storage sites
(anchored BE / persistent+bounded always consequents / SmtProp one-shot), the
assumption-arm flag, `se_to_z3`'s anchor/anchor-1 renderings with the neutral-at-
anchor-0 value, the two `sf_to_z3` vacuity gates + the `run_unrolled` one-shot skip,
and the emitter tables/guards. Its five parity pins in `tests/ref_mc_smt_test.rs`
(`task8d_trigger_pass`, `task8d_trigger_fail_stale_counter`,
`task8d_trigger_prev_vacuous_at_0`, `task8d_trigger_at_0_well_defined`,
`task8d_prev_trigger_compose`) use inline spec strings (an Idle/Armed machine that
stores the trigger-time counter and accepts only correctly-correlated Evt2 - PASS;
a stale-counter twin - FAIL; plus the three vacuity/composition specs). Reuse the
design + pin shapes; re-derive against current master. NOTE: on master exact mode
still rejects the forms, so adapt the branch's five-surface pins to SMT-only
assertions (ref-SMT verdict + summary fragments) here; the full five-surface parity
re-lands in 8D.4.

### Parity convention (from 8B/8C)
FAIL witnesses are solver-model-dependent across z3 versions - pins assert exit
parity + deterministic summary fragments; PASS outputs byte-compare. z3 5.3.1 at
`/workspace/host/z3` (TOOLCHAIN.md section 5); run with `PATH=/workspace/host/z3/bin:$PATH
Z3_LIBRARY_PATH_OVERRIDE=/workspace/host/z3/bin cargo test --features smt ...`.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.1. | parser + validator scoping | the forms must parse and validate; `expr_uses_value_at_trigger_prev` is this task's flag source |
| 8B. | Cross-sample formula binding (V2) | the anchored-BE rendering (the anchor variable IS the trigger sample), `Se::FieldAt` aliasing pattern, the deadline-alive disjunct shape the vacuity guard mirrors, `SmtProp.one_shot` |
| 8C. | `value_at(now/prev, expr)` | the `Se::ValueAtPrev` rendering pattern (step-i-1 references), the neutral-value contract at missing samples, the PROP_HAS_PREV emission pattern |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.3. | exact-mode trigger snapshots | must match this task's semantics surface for surface (the SMT rendering is the reference) |
| 8D.4. | generated monitors + five-surface parity | re-lands the full parity pins once exact mode accepts the forms |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/mc/smt_plan.rs` | change | two Se variants + se_type arms; conversion arms replacing the 8D error; `formula_has_trigger_prev`; flags on anchored BE / persistent+bounded always consequents / SmtProp one-shot / assumption BE arm |
| `src/mc/ref_mc_smt.rs` | change | se_to_z3 anchor/anchor-1 renderings + neutral-at-anchor-0; the two sf_to_z3 vacuity gates; run_unrolled one-shot skip |
| `src/mc/smt_emit.rs` | change | both emitters: ValueAtTrigger/ValueAtTriggerPrev rendering at anchor/anchor-1, PROP_HAS_TRIGGER_PREV table + instance guards (declared AND emitted in this same change) |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | change | verify no template change beyond emitted fns; the one-shot skip line lands HERE via the emitter's PROP_HAS_TRIGGER_PREV table (gcc -Wall clean) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | SMT-side pins: trigger PASS + FAIL twins, vacuity-at-trigger-0, trigger-at-0 well-defined (+FAIL twin), prev/trigger composition - ref-SMT verdicts vs hand-computed expectations (five-surface form deferred to 8D.4) |
| `tests/smt_bounded_test.rs` | change | generated-backend legs: both SMT backends compile + agree on the trigger specs (byte-identical output, gcc -Wall clean) |

## Planned actions

### 8D.2.1 - Conversion: Se variants + vacuity flags
Add `Se::ValueAtTrigger` / `Se::ValueAtTriggerPrev` (+ se_type arms), replace the
error conversion arms, add `formula_has_trigger_prev`, store the flags at the four
sites (anchored BE, persistent-always consequent, bounded-always consequent,
SmtProp one-shot) + the assumption BE arm. Rationale: the plan-level encoding is
what every engine surface renders - fix it once.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | all of the above |

### 8D.2.2 - In-process engine: renderings + vacuity gates
se_to_z3 arms (anchor / anchor-1 / neutral-at-anchor-0), the two sf_to_z3 instance
gates, the run_unrolled one-shot skip. Rationale: the in-process engine is the
reference SMT semantics - the emitters must match it byte-for-byte in verdicts.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc_smt.rs` | change | the renderings + gates |

### 8D.2.3 - Emitters + generated runtimes: tables and guards
Both emitters render the two Se variants at anchor/anchor-1; emit
PROP_HAS_TRIGGER_PREV (declared AND populated in the same change - the 8D.6 stray-
line lesson); instance guards in the emitted expansion fns; verify the generated
runtime templates need no other change by generating + compiling both backends on a
trigger spec. Rationale: the generated binaries are two of the five parity surfaces
- they must build and agree before 8D.3 starts.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_emit.rs` | change | both emitters' rendering + table emission |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | change | the one-shot skip via the emitted table (if the emitter routes it there) - verify, do not assume |

### 8D.2.4 - SMT-side pins
The five pin shapes from the branch hint, adapted to SMT-only assertions on master
(exact mode still errors): ref-SMT PASS/FAIL verdicts + summary fragments, both
generated backends byte-identical + gcc -Wall clean. Rationale: lock the cheap half
before the expensive half starts matching it.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change | the SMT-side pins |
| `tests/smt_bounded_test.rs` | change | the generated-backend legs |

## Task deliverables
- `value_at(trigger, …)` / `value_at(trigger_prev, …)` check correctly under
  smt-bounded on all four SMT surfaces: anchor-step reads, anchor-1 reads,
  vacuous-at-trigger-0 instances, well-defined trigger-at-0, persistent-consequent
  support.
- The vacuity rules pinned (SMT-side); the five-surface parity pins staged for 8D.4.
- Generated SMT binaries compile warning-free and agree byte-for-byte on the pins.

## Task exit criteria
- [ ] `value_at(trigger, <state var>)` inside `A -> be[N](B)` reads the variable at the antecedent's sample under smt-bounded (PASS + FAIL twins pinned, ref + both generated backends).
- [ ] `value_at(trigger_prev, …)` reads one step before the trigger; an instance triggered at sample 0 is vacuously satisfied (pinned - no false FAIL, no saturating read); a top-level one-shot BE with trigger_prev in the body is skipped entirely (no solver call).
- [ ] Trigger-at-0 + `trigger` is well-defined (initial configuration) - PASS and FAIL twins pinned.
- [ ] Persistent consequents (`A -> always(B)`) support both designators (anchor = activation sample) - pinned.
- [ ] prev/now semantics unchanged (8C pins still green); composition pin green.
- [ ] `cargo test --features smt --test ref_mc_smt_test` + `--test smt_bounded_test` green; generated C gcc -Wall clean; full `cargo test --workspace --features smt --no-fail-fast` green (nothing else moves - no corpus spec uses the forms yet).

## Non-goals
- No exact-mode work (8D.3) - mc-ref exact still reports "not yet implemented (task 8D)" on trigger specs; that error path stays until 8D.3 replaces it.
- No generated EXACT test-monitor work (8D.4).
- No corpus examples (8D.5), no docs (8D.7).
- No IR change, no parser/validator change (8D.1's boundary stands).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| Sixth pin added: one-shot trigger_prev skip | The exit criteria require "a top-level one-shot BE with trigger_prev in the body is skipped entirely (no solver call)", but the branch hint's five pins exercise only anchored-BE vacuity - never the `run_unrolled` / `PROP_HAS_TRIGGER_PREV` skip path. Added `task8d_trigger_prev_oneshot_skipped` (PASS at every bound; without the skip the neutral read 0 != 100 would false-FAIL). Same class of gap as 8D.1's missing fifth rejected-shape pin. |
| Latent width-0 bug fixed in the C ValueAtPrev neutral branch | Master emitted `z3_num(c, 0, {w}ull)` - arguments swapped against the runtime's `z3_num(c, WIDTH, VALUE)` convention - minting a width-0 bitvector. Runtime-dead on every current spec (no generated runtime evaluates prev at step 0), so it never fired; the new ValueAtTriggerPrev arm needed the corrected form and the sibling arm was made consistent. Pre-existing bug, fixed here with a comment recording the convention. |
| No separate `smt_bounded_test.rs` legs | The task file's affected-test-files table lists generated-backend legs there, but the branch (the recorded design) covers both generated backends through `parity_task1a` in `ref_mc_smt_test.rs` - it compiles each backend with gcc -Wall and byte-compares stdout on every pin spec. No separate legs added; coverage is equivalent. |

### Changes in design decisions (optional)
- None - the corrections add a pin, fix a latent argument swap, and note a coverage equivalence; the encoding (anchor/anchor-1 references, the three vacuity sites, the emitted tables) stands verbatim as written in Goal/Context.

## Other information
- Effort: MODERATE-SMALL - the branch did it as a routine extension of 8C's ValueAtPrev
  pattern; the delicate part is the vacuity gating (three sites) and keeping every
  emitted array declared+populated in one change.
- The `has_trigger_prev` flag deliberately counts trigger_prev under `next` (no
  "shifted" exception, unlike has_prev): a body's evaluation offset never moves the
  TRIGGER sample, so an anchor-0 instance is vacuous whenever the body references
  trigger_prev anywhere. Record this asymmetry in a comment at the walker.

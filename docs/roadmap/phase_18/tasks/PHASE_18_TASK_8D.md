# Phase 18, Task 8D - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. SCHEDULED immediately after task 8C (which lands the IR node, parser
> scaffolding, and carried previous-sample state this task builds on), BEFORE task 9
> (training sync) and task 10 (close-out).

## Goal
Complete the `value_at(time, expr)` operator by implementing its remaining two time
designators: `trigger` (expr evaluated at the enclosing obligation's trigger sample - the
sample where the antecedent held, i.e. "when the time span is started") and
`trigger_prev` (expr evaluated at the sample before the trigger). This generalizes task
8B's payload capture to STATE VARIABLES at the trigger moment: 8B captures payload fields
at the trigger sample; `value_at(trigger, <state var>)` reads a variable there, and
`value_at(trigger_prev, <state var>)` reads it one step earlier. No INEXPRESSIBLE.md
entry is retired by this task - it is new capability (C1 was fixed by 8C's `prev`; C5
remains out of reach for the whole value_at family).

## Context

### The design (agreed with the user 2026-12-03; the full operator record is in
`INEXPRESSIBLE.md` and task 8C's Context - read both first)
`value_at(time, expr)` with `time` from {`now`, `prev`, `trigger`, `trigger_prev`}.
Tasks 8C implemented `now`/`prev`; this task adds:

| time | semantics |
|---|---|
| `trigger` | `expr` evaluated at the enclosing obligation's TRIGGER SAMPLE - in `A -> be[N](B)`, the sample where A held (per anchor in reactive form); for a constant-true trigger (`be[N]` under `always` without an implication), the anchor sample itself; for a top-level one-shot BE, sample 0. Also defined for persistent consequents `A -> always(B)` (task 8B.6): the sample where A held. |
| `trigger_prev` | `expr` evaluated at the sample BEFORE the trigger sample. If the trigger is at sample 0, no such sample exists - see the vacuity rule below. |

The IR node (`Expr::ValueAt`) and the `ValueAtTime` enum (all four variants) already
exist from 8C - this task changes NO IR. The parser gains the two keywords; the validator
gains the scoping rule; the engines gain the renderings.

### Constraints and scoping (validate + pin all of these)
- **No nested `value_at` inside `expr`** - the 8C structural check already covers all
  four designators (re-pin for trigger/trigger_prev).
- **Temporal operators cannot appear in `expr` by construction** (formula constructors).
- **Scoping rule (NEW, this task):** `trigger`/`trigger_prev` are valid ONLY inside a body
  where a trigger sample is defined - a `bounded_eventually[N]` body that is an
  implication consequent (`A -> be[N](B)`, including always-wrapped reactive forms), a
  top-level one-shot BE (trigger = sample 0), or a persistent always consequent
  (`A -> always(B)`). Everywhere else (bare top level, under a plain `always` without an
  implication, inside `until` operands, under `next`) there is no trigger sample -
  validation error with a pinned diagnostic. Rationale: "the trigger sample" must have
  exactly one referent; the obligation shapes are precisely where SEMANTICS 5.5 defines
  one.

### Vacuity rules (the soundness core - pin every case)
- **Trigger at sample 0 + `trigger_prev` in the body:** no pre-trigger sample exists, so
  that OBLIGATION INSTANCE is VACUOUSLY SATISFIED - it can never be a violation. Encoding:
  the whole anchored-BE instance at trigger i=0 renders true (in the violation OR it
  contributes false). Do NOT saturate to sample 0's vars - that would read the trigger
  sample's own valuation (semantically `now`, not `prev`) and silently change the check.
  Pin a spec where a state-based antecedent CAN hold at sample 0 (e.g. `state == X ->
  be[N](value_at(trigger_prev, y) == c)`) and assert the instance is vacuous there.
- **Trigger at sample 0 + `trigger` in the body:** well-defined - reads sample 0's
  (initial configuration's) valuation. No vacuity. Pin it.
- **`prev`/`now` inside an obligation body** keep their 8C semantics unchanged (prev is
  relative to the BODY's evaluation sample, not the trigger). Pin a composition case.

### Implementation surface per engine (what exists to reuse)
- **Parser** (`src/lang/parser.rs`): add `trigger`/`trigger_prev` to the value_at time
  keyword set. One-line change + pins.
- **Validator** (`src/lang/validator.rs`): the scoping rule above - a walk that tracks
  whether the current position is inside an obligation body (implication consequent that
  is BE or persistent Always, or top-level one-shot BE). Reuse the existing formula walk
  structure (the `type_formula_dom` dominance walk already distinguishes these shapes for
  task 8B's barriered-binding logic - the same context flag can carry "trigger defined").
- **SMT conversion** (`src/mc/smt_plan.rs`): inside an anchored-BE rendering, the trigger
  sample IS the outer anchor variable `i` (task 8B's FieldAt aliases already reference
  `fld_{i}_{g}` - the trigger sample's field vars). So `value_at(trigger, e)` converts `e`
  with var references at step `i`'s arrays; `value_at(trigger_prev, e)` at step `i-1`,
  with the i=0 instance rendered vacuously-true. CHEAP - no new quantifiers, no carried
  state (the unrolling has every step's full configuration). Persistent consequents
  (`A -> always(B)`) work identically: the anchor i is the trigger sample.
- **In-process SMT engine** (`src/mc/ref_mc_smt.rs`): the anchored-BE arm already threads
  the anchor; add the ValueAt-at-anchor / ValueAt-at-anchor-minus-1 renderings + the i=0
  vacuity guard.
- **Emitters** (`src/mc/smt_emit.rs`, both backends): render ValueAt(trigger) as a named
  constant at the anchor step, ValueAt(trigger_prev) at anchor-1 with the ite(i==0, true,
  …) instance guard - same pattern as the existing FieldAt + anchored-BE deadline-alive
  disjunct (task 8B.6).
- **Generated SMT runtimes**: no template change expected beyond emitted property fns
  (verify, as in 8C).
- **Exact mode** (`src/mc/ref_mc.rs`): the obligation monitor (Mon::Obligation /
  Mon::Persistent with task 8B's per-trigger capture snapshot) EXTENDS its snapshot from
  "bound payload fields" to "the full var valuation at the trigger sample" - and, for
  trigger_prev, "the var valuation of the configuration that TOOK the trigger step". The
  key reuse: task 8C's carried previous-sample state IS exactly the pre-trigger
  valuation at the moment the trigger fires - so when the antecedent holds at sample i,
  the monitor snapshots current vars (trigger) AND its carried previous vars
  (trigger_prev). The vacuous-at-trigger-0 rule: an obligation instance starting at
  sample 0 with a trigger_prev reference in its body is born satisfied (never starts a
  countdown / starts already cleared).
- **Generated exact test monitors** (`src/codegen/backends/{rust,c}/{fsm,test}.rs`): the
  per-test monitor struct's obligation state gains the trigger/trigger_prev var snapshots
  (Rust fields / C mirror), populated when the trigger matches; gcc -Wall clean;
  parity-pinned.

### Demonstration example (what "it works" concretely means)
A new valid corpus example where a payload must correlate with a STATE VARIABLE at the
trigger moment - expressible ONLY with value_at(trigger, …) (8B captures payloads, not
vars). Sketch: a machine that on `Evt(x)` records `counter` in state; the property says
within N steps an `Evt2(y)` must arrive with `y == x + counter-at-trigger`:
`always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter)))`.
Design the machine so it PASSes (the Evt2 producer reads the same counter), and pin a FAIL
twin where the producer uses a stale/different counter. This example is the corpus
discipline artifact for 8D (like 8C's prev-demo).

### Effort anchor
MODERATE - smaller than 8C: the IR/parser scaffolding and carried previous-sample state
already exist; the SMT half is cheap (anchor-step var references); the exact-mode half
reuses 8B's obligation snapshot + 8C's carried state. The vacuity-at-trigger-0 rule and
the scoping rule are the delicate parts - pin them hard.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8C. | `value_at(now/prev, expr)` | the IR node + ValueAtTime enum (all four variants), parser scaffolding, no-nesting check, and the carried previous-sample state that trigger_prev snapshots reuse |
| 8B. | Cross-sample formula binding (V2) | the anchored-BE rendering (the anchor variable IS the trigger sample), the per-trigger obligation snapshot this task extends, the persistent-consequent shape, five-surface parity infrastructure |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 9. | Training set sync | runs after; picks up any final state (the new demo example is not training-fenced by convention - like all 8B/8C examples) |
| 10. | Phase close-out | reads the final docs state; the full-verification matrix includes this task's pins |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/parser.rs` | change | trigger/trigger_prev keywords in the value_at rule |
| `src/lang/validator.rs` | change | obligation-scoping rule + inline pins (scoping error, nesting re-pin) |
| `src/mc/smt_plan.rs` | change | conversion: trigger -> anchor-step var refs; trigger_prev -> anchor-1 with i=0 vacuity |
| `src/mc/ref_mc_smt.rs` | change | anchored-BE arm renderings + vacuity guard |
| `src/mc/smt_emit.rs` | change | both emitters: ValueAt at anchor / anchor-1 + ite(i==0, true, …) instance guard |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | change | generated SMT runtimes: verify no template change beyond emitted fns |
| `src/mc/ref_mc.rs` | change | obligation snapshot extended to full trigger/trigger_prev var valuations; vacuous-at-trigger-0 rule |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | change | Rust monitor: trigger/trigger_prev snapshot fields |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | change | C mirror (gcc -Wall clean) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | value_at subsection completed: trigger/trigger_prev semantics, the trigger-sample definition, vacuity-at-trigger-0, scoping rule; 9.9 note |
| `docs/user/PROPERTIES.md` | change | operator entry completed (all four designators) |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment + summary row updated |
| `INEXPRESSIBLE.md` | change | note in the value_at record that 8D landed (the trigger forms are new capability, not a C1/C5 fix) |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows (same-commit rule) + budgets if needed |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | five-surface parity pins for trigger/trigger_prev (PASS + FAIL twins), vacuity-at-trigger-0 pin, trigger-at-0 well-defined pin, scoping-error negative controls, prev-inside-body composition pin |
| `tests/smt_bounded_test.rs` | change | generated-backend legs for the new example |
| `src/lang/validator.rs` (inline tests) | change | scoping + nesting pins |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/<new>.rfs` | new | the trigger-correlation demo spec (PASS) - corpus discipline example |
| `examples/invalid/<new>.rfs` | new | scoping negative controls: value_at(trigger, …) at bare top level / under plain always / inside until |

## Planned actions

### 8D.1 - Parser + validator: keywords + scoping rule
Add the two keywords; implement the obligation-scoping walk (trigger defined iff inside a
BE body that is an implication consequent / top-level one-shot BE / persistent always
consequent). Inline pins for every scoping case (valid + each invalid shape with its
pinned diagnostic). Rationale: fix the legality boundary before any engine work.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/parser.rs` | change | keywords |
| `src/lang/validator.rs` | change | scoping walk + pins |

### 8D.2 - SMT: anchor-step var references + trigger-0 vacuity (the cheap half)
Convert trigger -> anchor-step var refs, trigger_prev -> anchor-1 with the i=0 instance
rendered vacuously-true; persistent consequents included. All four SMT surfaces. Parity-
pinned against exact on PASS + FAIL twins. Rationale: same ordering as 8C - cheap half
first, as the reference for the expensive half.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | conversion + vacuity encoding |
| `src/mc/ref_mc_smt.rs` | change | anchored-BE renderings |
| `src/mc/smt_emit.rs` | change | both emitters |
| `tests/ref_mc_smt_test.rs` | change | SMT-side parity pins |

### 8D.3 - Exact mode + generated monitors: trigger snapshots (the expensive half)
Extend the obligation snapshot to full trigger/trigger_prev var valuations (reusing 8C's
carried previous-sample state for trigger_prev); the vacuous-at-trigger-0 rule; render in
both generated exact test monitors (gcc -Wall clean). Five-surface parity. Rationale: the
bulk of the effort and the parity-critical half.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | snapshot extension + vacuity rule |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | change | Rust monitor rendering |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | change | C mirror |

### 8D.4 - Demo example + negative controls + corpus sweep
The trigger-correlation valid example (PASS) + its FAIL twin pinned; the scoping invalid
examples; corpus sweep clean. Rationale: the corpus is the user-facing proof.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `examples/valid/<new>.rfs` | new | trigger-correlation demo |
| `examples/invalid/<new>.rfs` | new | scoping negative controls |
| corpus-count pins (`src/codegen/test_plan.rs`, `tests/codegen_test.rs`, `tests/info_format_test.rs`, `tests/backend_parity_test.rs`) | change | counts bumped for the new examples |

### 8D.5 - Docs sync + inventory + full verification
Complete the value_at documentation (all four designators), INEXPRESSIBLE.md note,
inventory rows + audit EXACT, full checklist green. Rationale: normative record for the
close-out.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md`, `docs/user/PROPERTIES.md`, `docs/user/MODEL_CHECKING.md` | change | completed value_at reference |
| `INEXPRESSIBLE.md` | change | 8D-landed note |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows + budgets |

## Task deliverables
- `value_at(trigger, expr)` / `value_at(trigger_prev, expr)` parse, validate (with the
  scoping rule), and model-check with identical verdicts across all five surfaces.
- The vacuity rules pinned: trigger-at-0 + trigger_prev = vacuously satisfied instance;
  trigger-at-0 + trigger = well-defined (initial configuration); prev/now inside bodies
  unchanged.
- A new valid corpus example correlating a payload with a state variable at the trigger
  moment (expressible only via this task) + its FAIL twin + scoping negative controls.
- Docs completed for all four designators; inventory EXACT.

## Task exit criteria
- [ ] `value_at(trigger, <state var>)` inside `A -> be[N](B)` reads the variable at the antecedent's sample - five-surface parity on a PASS + FAIL twin (the demo example).
- [ ] `value_at(trigger_prev, …)` reads one step before the trigger; an instance triggered at sample 0 is vacuously satisfied (pinned, no false FAIL, no saturating read).
- [ ] Scoping rule enforced: trigger/trigger_prev rejected at bare top level, under plain always, inside until, under next - each with a pinned diagnostic.
- [ ] Persistent consequents (`A -> always(B)`) support both designators (trigger = antecedent sample).
- [ ] prev/now semantics unchanged by this task (8C pins still green); nested value_at still rejected.
- [ ] New valid + invalid examples; corpus sweep clean; docs synchronized; `rfs-dev inventory audit` EXACT; full checklist green.

## Non-goals
- No IR change (the node + enum exist from 8C).
- No C5 work: unbounded history and guard-level access remain out of reach for the whole
  value_at family - cache_writeback's witness stays.
- No `value_at` inside `expr` (nesting) - the single-step-reference restriction stands.
- No training-set regeneration (new examples are not training-fenced by convention).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| Split into subtasks 8D.1-8D.5 + 8D.7 (2026-12-10) | User-requested split of this task into smaller executable subtasks, after analysis of the unsuccessful `temp_phase18_task_8D` attempt (a near-complete 8D.1+8D.2+8D.3 WIP + the coap_retransmit quarantine, moved off master per user request). The Planned actions above are frozen as written; their content is now carried by individual task files with this numbering: **8D.1** = planned action 8D.1 (parser + validator scoping); **8D.2** = planned action 8D.2 (SMT cheap half); **8D.3** = the REF-ENGINE half of planned action 8D.3 (exact-mode trigger snapshots + vacuity + configuration keys); **8D.4** = the GENERATED-MONITOR half of planned action 8D.3 (Rust/C per-test monitor trig fields + SMT runtime verification + the five-surface parity pins - split out because the branch showed it is a large independent chunk with its own failure modes, e.g. the C fused-path accessor omission); **8D.5** = planned action 8D.4 (demo example + negative controls + corpus sweep); **8D.6** = the already-implemented inserted correction (exact-mode prev divergence fix, landed on master as e9486e7 with its own status file); **8D.7** = planned action 8D.5 (docs sync + inventory + full verification), EXPANDED with the machine-checked grammar-model/IDE/schema sync that 8D.6 had to do separately for now/prev (the cluster-A lesson) and the dual-workspace-run verification bar (plain AND --features smt - 8D.6's single plain run shipped a stray `PROP_HAS_TRIGGER_PREV` line into the generated C template that only the smt run compiles). Execution order: 8D.1 -> 8D.2 -> 8D.3 -> 8D.4 -> 8D.5 -> 8D.7 (8D.6 already done). The branch's two root-caused ref-engine bugs (unconditional trig-key words exploding trigger-free state spaces ~20x; asymmetric mon_key/mon_from_key trig-word push/read) are recorded as design requirements in `PHASE_18_TASK_8D.3.md`. |
| Inserted subtask 8D.8 - state-space explosion fix (2026-12-12) | User-requested new subtask added while preparing 8D.5: the exact-mode key over-encodes the pre-trigger var valuation (`trig_prev_cfg`) for trigger-ONLY bodies, inflating their state spaces ~2^w-fold (the bit<8> demo OOMs after ~71 min; bit<4> completes at 4369 states). 8D.8 gates the `trig_prev` key words on actual `trigger_prev` usage (symmetric push/read), restores the trigger parity tests to full pass-complete bit<8> runs, and adds state-count + wall-clock guards so an explosion regression fails fast. It runs AFTER 8D.5 (it re-pins the corpus demo 8D.5 adds) and BEFORE 8D.7 (docs + verification close-out). Execution order is now 8D.1 -> 8D.2 -> 8D.3 -> 8D.4 -> 8D.5 -> 8D.8 -> 8D.7 (8D.6 already done). Task file: `PHASE_18_TASK_8D.8.md`. |

### Changes in design decisions (optional)
- None - the split renumbers planned actions into task files but changes no design decision; every semantics/vacuity/scoping rule above stands verbatim in the subtask files. (8D.8 is an efficiency fix to the key encoding only - it changes no trigger/trigger_prev semantic, vacuity, or scoping rule.)

## Other information
- Five-surface parity convention from 8B/8C: FAIL witnesses are solver-model-dependent
  across z3 versions - pins assert exit parity + deterministic summary fragments; PASS
  outputs byte-compare.
- The trigger-sample definition deliberately EXCLUDES `until` operands (until has no
  single trigger sample - its left operand is checked throughout a prefix) and plain
  `always` bodies without an implication (no antecedent to anchor). If a future use case
  needs "value at the start of an until prefix", that is a new design decision, not an
  8D scope creep.
- If extending Mon::Obligation's snapshot proves invasive, the fallback is a separate
  carried word-pair (trigger vars + pre-trigger vars) in the obligation state - but try
  the snapshot extension first; it is the 8B pattern.

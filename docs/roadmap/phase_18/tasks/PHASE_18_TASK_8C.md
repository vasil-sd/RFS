# Phase 18, Task 8C - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. SCHEDULED after task 8B (complete), BEFORE task 9 (training sync -
> it picks up the final raft_election_log state) and task 10 (close-out). Task 8D
> (the trigger/trigger_prev designators) depends on this task and runs right after it.

## Goal
Add the expression form `value_at(time, expr)` to the RFS formula language and implement
its first two time designators: `now` (identical to bare `expr`, kept for symmetry) and
`prev` (expr evaluated at the PREVIOUS sample's post-step valuation - i.e. the current
sample's pre-step valuation). This is the adopted generalized form of the C1 `prev()`
proposal recorded in `INEXPRESSIBLE.md`: it makes "payload vs prior state" invariants
native and retires the `append_advanced` witness variable in
`crates/examples/raft_election_log`. The IR carries ALL FOUR designators from this task
(`now`, `prev`, `trigger`, `trigger_prev`) so task 8D only extends the parser, validator
scoping, and engine renderings - no IR change.

## Context

### The problem this solves (read `INEXPRESSIBLE.md` row C1 first)
RFS property bodies evaluate variables at the sample's POST-step valuation (SEMANTICS
5.1: "vars = new valuation"). Formula binding (tasks 5B/8B) captures PAYLOAD fields
across samples - never a variable's pre-step value. The raft_election_log invariant
"every emitted AppendEntry was a genuine forward advance" needs exactly that pre-step
value: the machine emits `AppendEntry` on `Leader on AppendOk(A(idx)) where idx >
last_log_index`, and after the transition runs, post-step `last_log_index == idx` - so
any post-step read of the variable returns the very value being compared. Four
formulation variants all fail for this root cause (see the catalogue row); the spec
therefore carries a witness variable `append_advanced` (set true on the advancing
transition, false on the stale one) and states `always (output_has(AppendEntry) ->
append_advanced)` - an invariant about a bookkeeping flag rather than the actual
log-index comparison. With `value_at(prev, …)` the property becomes native:

```rfs
prop log_append_only_advances :
  always (output_has(AppendEntry) -> input_is(AppendOk(A(idx))) && idx > value_at(prev, last_log_index)) ;
```

### The design (agreed with the user 2026-12-03; alternatives evaluated and rejected)
`value_at(time, expr)` with `time` from {`now`, `prev`, `trigger`, `trigger_prev`}:

| time | semantics | this task? |
|---|---|---|
| `now` | identical to bare `expr` (symmetry no-op; desugars at conversion - zero engine changes) | YES (8C) |
| `prev` | `expr` evaluated at sample s-1's post-step valuation (= sample s's pre-step valuation) | YES (8C) |
| `trigger` | `expr` evaluated at the enclosing obligation's trigger sample (in `A -> be[N](B)`, the sample where A held; constant-true trigger: the anchor itself; top-level one-shot BE: sample 0) | NO - task 8D |
| `trigger_prev` | `expr` evaluated at the sample before the trigger sample | NO - task 8D |

Rejected alternatives (recorded so they are not re-proposed): a capture-on-trigger
binding `(x is var)` (only works if it reads pre-step, in which case it is a narrower
special case of `prev`; post-step reading fails C1 like variant 1); a `let x = e in F`
baked-in-constant form and an inline `value_of(e)` (both read the POST-step valuation at
the evaluation sample - by then `last_log_index == idx`, so they fail C1 exactly like
variant 1; they are a different, still-useful extension - cross-sample freezing of
arbitrary expressions - but NOT a fix for the recorded properties).

### Constraints and scoping (validate + pin all of these)
- **No nested `value_at` inside `expr`** - structural check in the validator (walk the
  expr subtree, reject a nested `Expr::ValueAt`). Keeps every occurrence a single-step
  reference. Pinned negative control.
- **Temporal operators cannot appear in `expr` by construction** - they are formula
  constructors, not expression constructors; nothing to check, but state it in the docs.
- **`trigger`/`trigger_prev` are unparseable until task 8D** - this task's parser accepts
  only the keywords `now` and `prev`. The IR enum already has all four variants
  (forward-compatible); the validator's trigger-scoping rule lands with 8D.

### Vacuity rules (the soundness core - pin every case)
`value_at(prev, e)` evaluated at absolute sample s reads configuration s-1; at s = 0 no
previous sample exists, so the evaluation does not happen. Consequences per enclosing
construct:
- **Universal anchors** (top-level property, `always` body): anchor 0 is DROPPED - the
  check at sample 0 is vacuous. Sound exactly like the existing `next_depth` trailing-
  anchor clipping (task 3G/8B infra in `SmtProp.next_depth`): dropping an anchor can
  only miss a violation, never create a false FAIL.
- **BE obligation instances**: a body evaluation at absolute sample 0 (only possible for
  an obligation triggered at sample 0, first window position) is OMITTED from the
  satisfaction disjunction (contributes false; the obligation stays pending over the
  remaining window). This is EXACT semantics, not a weakening: "exists j in [0,N-1] with
  x==5 at j-1" = "x==5 at some sample in [0,N-2]" - the j=0 disjunct references a
  non-existent sample and is simply absent. No false FAILs.
- **Under `next`**: the body evaluates at s+1 >= 1 always, so `next(value_at(prev, e))`
  is NEVER vacuous - it is exactly `e` at the current sample (net shift 0). Pin this
  identity.
- `value_at(now, e)` is never vacuous (it is `e`).

### Implementation surface per engine (what exists to reuse)
- **IR** (`src/lang/ir.rs`): new `Expr::ValueAt { time: ValueAtTime, inner: Box<Expr> }`
  + `enum ValueAtTime { Now, Prev, Trigger, TriggerPrev }`. Hand-rolled JSON
  (`to_json`/`from_json`, D-P5-2 - key order pinned; additive variant is non-breaking).
  Printer round-trip.
- **Parser** (`src/lang/parser.rs`): `value_at` keyword + `(time, expr)` rule; time is
  one of the keywords `now`/`prev` (8D adds `trigger`/`trigger_prev`).
- **Validator** (`src/lang/validator.rs`): typing - `value_at(time, e)` has `e`'s type
  (any expression type: bool, bit<N>, enum); the no-nesting structural check. The
  existing `type_expr` walk gains the arm.
- **SMT conversion** (`src/mc/smt_plan.rs`): `value_at(prev, e)` at anchor i converts `e`
  with its variable references pointed at step i-1's var/state arrays - EXACTLY parallel
  to task 8B's `Se::FieldAt` aliasing (which references `fld_{trigger}_{g}` for an
  arbitrary step; the unrolling keeps every step's full configuration alive, so this is a
  plain index, no new quantifiers, no carried state). `value_at(now, e)` desugars to `e`.
  The vacuity rules become: universal anchor loops start at 1 when the formula contains a
  top-level-reachable `prev`; BE disjuncts at absolute sample 0 render false. (Compute a
  `prev_depth`-style flag per property, mirroring how `next_depth` is computed and
  carried in `SmtProp`.)
- **In-process SMT engine** (`src/mc/ref_mc_smt.rs`): `se_to_z3` already threads
  (step, anchor, env) - the `prev` arm renders the inner expr against step-1's var array
  (`v_vars[step-1]`, `s_vars[step-1]`; the step=0 cases are handled by the anchor/dijunct
  clipping above, so no saturating read is needed or wanted).
- **Emitters** (`src/mc/smt_emit.rs`, both backends): render `ValueAt` as a named-constant
  reference at the designated step - the same pattern as the existing `Se::FieldAt`
  rendering (Rust: `BV::new_const(format!("v_{{}}_{j}", step), width)`; C:
  `Z3_mk_const(c, ..., "v_%u_{j}")`).
- **Generated SMT runtimes** (`src/codegen/backends/{rust,c}/mc.rs`): no template change
  beyond what the emitters produce (the property/expansion fns already receive per-step
  var arrays).
- **Exact mode** (`src/mc/ref_mc.rs` + `src/mc/ref_mc_exact.rs`): the property monitor
  must carry the PREVIOUS sample's var valuation in its state (a fixed word per variable,
  updated every step) so `value_at(prev, e)` evaluates against it; the monitor skips its
  first step for prev-bearing formulas (anchor-0 vacuity). This is the "generated
  monitors carry the previous sample's var valuation in their per-test state" half of the
  recorded sketch - the EXPENSIVE side. The BFS parent configuration is available at step
  time, so the engine can seed/update the carried state directly.
- **Generated exact test monitors** (`src/codegen/backends/{rust,c}/{fsm,test}.rs`):
  render the carried previous-sample state in the per-test monitor struct (Rust fields /
  C mirror), updated each step; gcc -Wall clean; parity-pinned against mc-ref exact.

### The C1 retirement (what "fixing C1" concretely means)
`crates/examples/raft_election_log/` has three spec variants (`pass.rfs`, `fail.rfs`,
`fixed.rfs`) + pinned captures (`captures/mcref-{pass,fail,fixed}.txt`,
`mcref-fail.json`, `mc-{rust,c}-{pass,fail}.txt`, `info.txt`, `validate.txt`) + a README.
The witness appears as: `var append_advanced: bool init false`; `set append_advanced =
true;` in the advancing transition (`Leader on AppendOk(A(idx)) where idx >
last_log_index { ... emit AppendEntry; }`); `set append_advanced = false;` in the stale
transition (`where idx <= last_log_index`); and the property `always (output_has(
AppendEntry) -> append_advanced)`. Rewrite ALL THREE variants: delete the variable + both
set-actions, replace the property with the native form above. `fail.rfs` fails
`single_leader_per_term` (the majority-vote guard is removed there) - the append property
PASSES in all three variants after the rewrite; verify before re-pinning. Re-pin every
capture (run the project's `run.sh` / the example_projects_test leg and refresh). Update
the README + spec header comments that mention the witness. **Training: NOT fenced** -
verified 2026-12-03, no `raft_election_log`/`append_advanced`/`last_log_index` match in
any `training/<cat>/rfs_training.jsonl` or snippet (the 8B task file's "4 categories"
claim was an overestimate) - so NO snippet/aggregate regeneration is needed; record this
correction in the task file if re-verified at execution.

### Effort anchor
MODERATE overall (the recorded `prev()` estimate). The SMT half is cheap (step-i-1 var
references, no carry); the exact-mode + generated-monitor carried-previous-state half is
the bulk - same class as task 8B's generated-monitor work but scoped to a fixed var
valuation (no binding/scope/capture-storage machinery). Smaller than 8B.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8B. | Cross-sample formula binding (V2) | the `Se::FieldAt` cross-step reference machinery, the anchored-BE rendering, the `SmtProp.next_depth` anchor-clipping pattern, and the obligation monitor snapshots this task's exact-mode carried state parallels; all five surfaces' parity-test infrastructure |
| 3A. | smt-bounded trace-death semantics (D1+D2) | the vacuity-at-missing-sample rules compose with weak-at-trace-death (a prev-reference on a dead path is both unconfirmable and non-existent - pin the composition) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D. | `value_at(trigger/trigger_prev, expr)` | extends this task's IR node (all four variants already present), parser scaffolding, and carried previous-sample state: the trigger snapshot captures current vars (trigger) AND the carried previous vars (trigger_prev) when the obligation fires |
| 9. | Training set sync | runs AFTER this task so it picks up the rewritten raft_election_log state (though the example is not training-fenced - verified) |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/ir.rs` | change | `Expr::ValueAt` + `ValueAtTime` enum (all four variants), hand-rolled JSON both directions, printer |
| `src/lang/parser.rs` | change | `value_at(now\|prev, expr)` parse rule + keyword |
| `src/lang/validator.rs` | change | typing arm + no-nesting structural check + inline pins |
| `src/mc/smt_plan.rs` | change | conversion: prev -> step-i-1 var references; now desugar; prev anchor/dijunct clipping flag (mirrors next_depth) |
| `src/mc/ref_mc_smt.rs` | change | `se_to_z3` ValueAt arm rendering against the previous step's arrays |
| `src/mc/smt_emit.rs` | change | both emitters render ValueAt as a named constant at the designated step (FieldAt pattern) |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | change | generated SMT runtimes: no template change expected beyond emitted property fns (verify) |
| `src/mc/ref_mc.rs`, `src/mc/ref_mc_exact.rs` | change | exact-mode monitor carries previous-sample var valuation; first-step skip for prev-bearing formulas |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | change | generated Rust test monitors: carried previous-sample state fields |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | change | C mirror (gcc -Wall clean) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | new subsection under section 5: `value_at` semantics table, vacuity rules, sample-0 handling; 9.9 SMT note (step-i-1 var references, no carry) |
| `docs/user/PROPERTIES.md` | change | operator reference entry for `value_at(now/prev)` (trigger forms noted as task 8D) |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment + summary-table row |
| `INEXPRESSIBLE.md` | change | C1 row: mark expressible, point at this task (per the file's maintenance rule) - ONLY after the rewrite lands and pins are green |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows (same-commit rule) + llm-budget bump if needed |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | five-surface parity pins for prev/now (PASS + FAIL shapes), sample-0 vacuity pin, next(prev(e)) identity pin, nesting-rejection negative control |
| `tests/smt_bounded_test.rs` | change | generated-backend legs for the new example |
| `tests/example_projects_test.rs` | change | raft_election_log leg re-pinned after the rewrite |
| `src/lang/validator.rs` (inline tests) | change | typing + nesting-rejection pins |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `crates/examples/raft_election_log/{pass,fail,fixed}.rfs` | change | witness retired, native `value_at(prev, …)` property |
| `crates/examples/raft_election_log/captures/*` | change | all captures re-pinned |
| `crates/examples/raft_election_log/README.md` | change | witness mentions removed/updated |
| `examples/valid/<new>.rfs` | new | a small standalone prev-demo spec (PASS under exact + smt-bounded) - the corpus discipline example for the operator |

## Planned actions

### 8C.1 - IR + parser + validator: the `value_at` node
Add `Expr::ValueAt { time, inner }` + `ValueAtTime { Now, Prev, Trigger, TriggerPrev }`
to the IR (hand-rolled JSON both directions - additive variant, non-breaking; printer
round-trip), the parse rule accepting `now`/`prev` only, and the validator typing arm +
no-nesting structural check. Inline pins: a prev expression types as its inner's type; a
nested value_at is rejected with a pinned diagnostic; trigger/trigger_prev do not parse
(yet). Rationale: land the complete IR shape first so 8D never touches it.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/ir.rs` | change | the node + enum + JSON + printer |
| `src/lang/parser.rs` | change | parse rule + keyword |
| `src/lang/validator.rs` | change | typing arm + nesting check + inline pins |

### 8C.2 - SMT: step-i-1 var references + vacuity clipping (the cheap half)
Convert `value_at(prev, e)` to `e` with variable references at step i-1 (mirror the
`Se::FieldAt` cross-step pattern); desugar `now`; implement the vacuity rules (universal
anchor 0 dropped; BE disjunct at absolute sample 0 renders false; next(prev(e)) identity).
All four SMT surfaces (in-process + both emitters + verify generated runtimes need no
template change). Parity-pinned against exact mode on PASS + FAIL shapes. Rationale: SMT
is where the encoding is provably cheap - do it first so the expensive half has a
reference to match.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | conversion + clipping flag |
| `src/mc/ref_mc_smt.rs` | change | se_to_z3 arm |
| `src/mc/smt_emit.rs` | change | both emitters' ValueAt rendering |
| `tests/ref_mc_smt_test.rs` | change | SMT-side parity pins |

### 8C.3 - Exact mode + generated monitors: carried previous-sample state (the expensive half)
Thread the previous sample's var valuation into the exact-mode property monitor (carried
state, updated per step; first-step skip for prev-bearing formulas) and render it in both
generated exact test monitors (Rust fields / C mirror, gcc -Wall clean). Parity-pinned
against mc-ref exact AND the SMT surfaces (five-surface agreement). Rationale: this is
the bulk of the effort and the parity-critical half.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs`, `src/mc/ref_mc_exact.rs` | change | carried state + first-step skip |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | change | Rust monitor rendering |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | change | C mirror |

### 8C.4 - Retire the C1 witness in raft_election_log + new corpus example
Rewrite all three spec variants (delete `append_advanced` + its set-actions, native
property), verify the append property passes in all variants and fail.rfs still fails
single_leader_per_term, re-pin every capture, update README/header comments. Add a small
standalone prev-demo valid example (PASS under exact + smt-bounded). Confirm the training
non-fencing (no regeneration needed) and record it. Rationale: the fix is only real when
the witness is gone from the corpus.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `crates/examples/raft_election_log/{pass,fail,fixed}.rfs` | change | native property, witness deleted |
| `crates/examples/raft_election_log/captures/*` | change | re-pinned |
| `crates/examples/raft_election_log/README.md` | change | witness mentions updated |
| `examples/valid/<new>.rfs` | new | prev-demo corpus example |
| `tests/example_projects_test.rs` | change | leg re-pinned |

### 8C.5 - Docs sync + inventory + full verification
SEMANTICS.md (value_at subsection + 9.9 note), PROPERTIES.md operator entry,
MODEL_CHECKING.md per-mode + summary row, INEXPRESSIBLE.md C1 row marked expressible
(pointing here). Inventory rows + audit EXACT. Full checklist green. Rationale: docs are
normative for the next session (8D) and the close-out.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md`, `docs/user/PROPERTIES.md`, `docs/user/MODEL_CHECKING.md` | change | V2 value_at semantics |
| `INEXPRESSIBLE.md` | change | C1 marked expressible |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows + budgets |

## Task deliverables
- `value_at(now, expr)` / `value_at(prev, expr)` parse, validate, and model-check with
  identical verdicts across all five surfaces (exact ref, smt-bounded ref, generated Rust
  SMT, generated C SMT, generated exact test monitors).
- The vacuity rules pinned: universal anchor-0 drop, BE disjunct-0 omission, the
  `next(value_at(prev,e)) == e` identity, sample-0 behavior.
- raft_election_log's `append_advanced` witness retired - the C1 invariant stated natively
  as `idx > value_at(prev, last_log_index)`; all captures re-pinned.
- A new valid corpus example demonstrating `prev`; INEXPRESSIBLE.md C1 row marked
  expressible; docs synchronized; inventory EXACT.

## Task exit criteria
- [ ] `value_at(prev, last_log_index)` in the raft_election_log property validates and model-checks: the append invariant PASSES in all three variants under exact AND smt-bounded (five-surface parity), and fail.rfs still fails single_leader_per_term with its pinned CE.
- [ ] `value_at(now, e)` behaves identically to bare `e` everywhere (pinned).
- [ ] Vacuity pins green: a prev-bearing property is not checked at sample 0 (universal); a BE triggered at sample 0 omits its first window position (no false FAIL); `next(value_at(prev, e))` checks `e` at the current sample (identity pinned).
- [ ] Nested `value_at` rejected with a pinned diagnostic; trigger/trigger_prev do not parse yet.
- [ ] New valid corpus example PASSes under exact + smt-bounded; corpus sweep clean.
- [ ] Docs synchronized (SEMANTICS/PROPERTIES/MODEL_CHECKING/INEXPRESSIBLE); `rfs-dev inventory audit` EXACT; full checklist green (`cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`, doc gates, generated-code suite).

## Non-goals
- No `trigger`/`trigger_prev` implementation (task 8D - the IR variants exist but are unparseable).
- No C5 work: `value_at` does not express unbounded history or guard-level access; cache_writeback's witness stays.
- No change to task 8B's payload-capture semantics (value_at is an independent expression operator; captures and value_at compose freely).
- No training-set regeneration (raft_election_log verified not fenced - re-verify at execution).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| C fused path needs prev accessors | The task's "Affected source files" listed `c/fsm.rs` for the Sample/prev work but did not call out that the FUSED signal-rendering entry (bind-bearing `input_is`) builds its own `Ctx` and must ALSO set up `prev_names` - without it a bind-bearing signal containing `value_at(prev, ...)` fails C codegen. The plain `VarExpr` arm already had it; the fused entry did not. |
| Generated SMT backends need the anchor-0 drop too | The task described the vacuity clipping for the in-process ref engine (`lo = if has_prev {1} else {0}`) but the generated Rust/C SMT runtimes' always-kind loop and assumption assertion ALSO start at 0 unconditionally - so they false-failed a prev-bearing property at sample 0 where the ref passed. Fixed by emitting `PROP_HAS_PREV`/`ASSUME_HAS_PREV` and starting both loops at `lo` in both generated backends (caught by the new sample-0 vacuity pin). |
| C production `rfs_commit` prev_vars was post-step | The generated C production step set the sample's `prev_vars` to `s.vars` (= `*new_vars`, the POST-step vars) instead of the pre-step `f->vars` - so C's `value_at(prev, var)` returned the already-updated value (the exact C1 failure mode), false-failing the append property and reporting "no progress" in the generated C test where Rust passed. Fixed to `f->vars`. |

### Changes in design decisions (optional)

## Other information
- The five-surface parity convention from task 8B applies: FAIL witnesses are
  solver-model-dependent across z3 versions, so pins assert exit parity + deterministic
  summary fragments (the task 3D exit-only convention), PASS outputs byte-compare.
- If the exact-mode carried-state approach proves awkward inside the MonitorPlan
  abstraction, the fallback is to evaluate prev-bearing properties outside the monitor
  loop (the engine checks them directly per sample with the parent configuration) - but
  try the carried state first; it is what the generated monitors need anyway.

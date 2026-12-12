# Phase 18, Task 8D.5 - Demo example + scoping negative controls + corpus sweep

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Fifth subtask of the 8D split; runs after 8D.4 (all five
> surfaces check the forms), BEFORE 8D.7 (docs + verification close-out).

## Goal
Add the corpus-discipline artifacts for `value_at(trigger, …)` / `value_at(
trigger_prev, …)`: a new VALID example where a payload must correlate with a STATE
VARIABLE at the trigger moment - expressible ONLY with value_at(trigger, …) (8B
captures payloads, not vars) - plus its FAIL twin pinned by a test leg, and the
scoping invalid examples. Then sweep the whole corpus to prove nothing moved.

## Context

### The demonstration example (what "it works" concretely means)
A machine that on `Evt(x)` records `counter` in state; the property says within N
steps an `Evt2(y)` must arrive with `y == x + counter-at-trigger`:
```
always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter)))
```
The machine stores the trigger-time counter (`set trig_counter = counter;` on the
Evt transition) and accepts ONLY the correctly-correlated Evt2 in its armed state -
any other input deadlocks, making the BE obligation unconfirmable (weak at trace
death, task 3A) rather than a violation. `counter` advances at the Evt2 step
(post-step), so `value_at(trigger, counter)` reads the TRIGGER sample's value, not
the current one - a now/post-step read would false-fail the PASS spec. This is the
corpus discipline artifact for 8D (like 8C's `59_value_at_prev.rfs`): it must PASS
under exact AND smt-bounded (five-surface parity via the existing leg patterns), and
its FAIL twin (the machine stores a stale/zero counter instead of the live one) must
produce a pinned violation.

Naming: the next free valid-example number (check `examples/valid/` - 8C took 59;
this is 60 or the next free slot, e.g. `60_value_at_trigger.rfs`). The FAIL twin does
NOT go into the corpus as a separate valid file - it is pinned by a test leg with an
inline spec (the 8B pattern: examples 56/57 are FAIL-with-pinned-CE valid-corpus
files only when they demonstrate a passing workflow; here the parent task specifies
"a new valid corpus example ... + its FAIL twin pinned" - follow the branch's
approach: the PASS spec is the corpus file, the FAIL twin lives in the test leg as an
inline spec string with a pinned summary fragment).

### The scoping negative controls (invalid corpus)
One invalid example per rejected shape from 8D.1's scoping rule - the validator
diagnostic is pinned by the existing invalid-corpus mechanism (`examples/invalid/*.rfs`
must fail validation; the file-driven suite asserts failure without test-code
changes): `value_at(trigger, …)` at bare top level, under a plain `always` without an
implication, inside an `until` operand, and under a top-level `next`. (The nesting
rejection is already covered by 8C's invalid example - do not duplicate it.)

### Corpus sweep + count pins
Adding one valid + N invalid examples moves the corpus-count pins exactly as 8B/8C
did: `src/codegen/test_plan.rs` (valid count), `tests/codegen_test.rs` (no_std sweep
count), `tests/info_format_test.rs` (corpus walk counts), `tests/backend_parity_test.
rs` (pass/fail split + a pinned entry for the new valid example: pass-complete +
state count). The sweep proves NO other spec's capture/state count moves - the
trigger-free byte-identity guarantee from 8D.3/8D.4 made corpus-level, not just
unit-level.

### Training fencing (convention)
Like all 8B/8C examples, the new demo is NOT training-fenced by convention - no
snippet/aggregate regeneration. Verify (grep `training/` for the example name / its
distinctive vars) and record the non-fencing in this task's status.

### Branch hint (temp_phase18_task_8D - analyzed, NOT a ready solution)
The branch did NOT do this subtask: its trigger specs exist only as inline test
strings in `tests/ref_mc_smt_test.rs` (SMT_TRIG_PASS_SRC / SMT_TRIG_FAIL_SRC - the
Idle/Armed trig_counter machine above, verbatim). Lift those two spec strings into
the corpus file + test leg rather than re-designing the machine; they are already
validated against the branch's engine semantics (which 8D.3/8D.4 must match).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.4. | generated monitors + five-surface parity | the demo is checked on all five surfaces - they must exist and agree first |
| 8D.1. | parser + validator scoping | the invalid examples' pinned diagnostics come from its scoping rule |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.7. | docs sync + full verification | documents the demo (PROPERTIES.md walkthrough, SEMANTICS.md worked example) and runs the final matrix including this task's pins |
| 9. | Training set sync | runs after; picks up the final example state (the demo is not fenced - verified here) |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/codegen/test_plan.rs` | change | corpus-count pin bump (valid +1) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/backend_parity_test.rs` | change | pinned entry for the new valid example (pass-complete + state count); pass/fail split bump |
| `tests/codegen_test.rs` | change | no_std sweep corpus count bump |
| `tests/info_format_test.rs` | change | corpus walk count bumps |
| `tests/ref_mc_smt_test.rs` or `tests/smt_bounded_test.rs` | change | the FAIL-twin leg (inline spec + pinned summary fragment, five-surface) if not already present from 8D.4's pins as a corpus-shaped leg |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/<NN>_value_at_trigger.rfs` | new | the trigger-correlation demo (PASS) - header comment explains why only value_at(trigger, …) expresses it |
| `examples/invalid/invalid_value_at_trigger_<shape>.rfs` (x4) | new | the scoping negative controls with pinned diagnostics |

## Planned actions

### 8D.5.1 - The valid demo example
Write `examples/valid/<NN>_value_at_trigger.rfs` (lift the branch's SMT_TRIG_PASS_SRC
machine, formatted as a corpus spec with a header comment: what it demonstrates, why
a now/post-step read false-fails, the weak-at-trace-death design of the armed state).
Verify PASS under mc-ref exact + smt-bounded by hand before pinning. Rationale: the
corpus is the user-facing proof - the spec must stand alone and teach.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `examples/valid/<NN>_value_at_trigger.rfs` | new | the demo spec |

### 8D.5.2 - The scoping invalid examples
Four invalid specs, one per rejected shape (bare top level / plain always / until
operand / top-level next), each failing validation with 8D.1's pinned diagnostic.
Rationale: the file-driven invalid suite asserts failure without test-code changes -
the scoping rule gets corpus-level coverage, not just inline pins.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `examples/invalid/invalid_value_at_trigger_*.rfs` (x4) | new | the negative controls |

### 8D.5.3 - Count pins + FAIL-twin leg + sweep
Bump the four corpus-count pins; add the pinned entry for the new valid example to
backend_parity_test (pass-complete + measured state count); ensure the FAIL twin is
pinned as a test leg (five-surface summary fragments); run the full suite and prove
zero other movement. Rationale: the sweep is the byte-identity guarantee at corpus
scale - any unexpected capture move is a regression in 8D.3/8D.4, not something to
re-pin silently.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/test_plan.rs`, `tests/codegen_test.rs`, `tests/info_format_test.rs`, `tests/backend_parity_test.rs` | change | count pins + the new pinned entry |
| `tests/ref_mc_smt_test.rs` / `tests/smt_bounded_test.rs` | change | the FAIL-twin leg if absent |

## Task deliverables
- A valid corpus example correlating a payload with a state variable at the trigger
  moment (expressible only via value_at(trigger, …)) - PASS on all five surfaces,
  pinned.
- Its FAIL twin pinned by a test leg (stale-counter defect -> genuine violation).
- Four scoping invalid examples with pinned diagnostics.
- Corpus sweep clean: every pre-existing capture/state count byte-identical; count
  pins bumped exactly for the new files.

## Task exit criteria
- [ ] The new valid example PASSes under mc-ref exact (pass-complete) AND smt-bounded (pass-within-bound), five-surface parity via the pinned legs.
- [ ] The FAIL twin produces a pinned violation on all five surfaces (exit parity + summary fragments).
- [ ] All four scoping invalid examples fail validation with the pinned diagnostic (file-driven suite, no test-code change).
- [ ] Corpus sweep: `cargo test --workspace --no-fail-fast` green with ONLY the intended count-pin movements; no pre-existing capture or state count changed.
- [ ] Training non-fencing verified (grep training/ for the demo's distinctive names - zero matches) and recorded.

## Non-goals
- No engine/codegen change - if the sweep exposes a divergence, it is a bug in 8D.3/
  8D.4: fix it there (record in that task's corrections) before re-running this task.
- No docs (8D.7), no training regeneration (convention: not fenced).
- No rewrite of any pre-existing example (the trigger forms are new capability - no
  witness retirement, unlike 8C's C1 fix; INEXPRESSIBLE.md gains no resolved row).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| spec-json model + committed-schema sync pulled forward from 8D.7 | The task file's affected-files list omitted `src/cli/info_format/mod.rs` and the committed `json_schema_ci` schema, on the 8D.1 premise that "no spec uses the trigger forms" so those surfaces had no test dependency. Adding the first trigger-using corpus spec (example 60) created exactly that dependency: `spec_json_walk_all_valid_examples` walks EVERY valid example against the spec-json model and went red on `value 'trigger' … not in enum { now, prev }`. Pulled the mechanical sync forward (model time enum `{now,prev}` -> all four designators + regenerated the committed schema, byte-identical otherwise), matching 8D.1's precedent of pulling forward mechanically-required grammar-model syncs. The genuine form-advertising user docs stay in 8D.7. |
| sweep-clean criterion for the new example's differential legs deferred to 8D.8 | The exit criterion "corpus sweep green with only intended count-pin movements" is met for every PRE-EXISTING example (none moved) but the NEW example 60's three mc-ref-vs-generated-MC differential legs (`ref_mc_diff_test` x2 + `ref_mc_sweep_test`) are red: `[60_value_at_trigger.rfs] states diverge gen=513 vs ref=4369`. Verdicts agree (both pass-complete) - no soundness bug; the divergence is mc-ref's trig_prev key over-encoding, which is precisely the already-planned 8D.8. Per the task file's "if the sweep exposes a divergence, fix it in the engine task" rule, those legs are expected-red until 8D.8 lands and are re-verified there. The backend_parity pin is taken from the generated MC (513), not mc-ref. |

### Changes in design decisions (optional)

## Other information
- Effort: SMALL-MODERATE - mostly authoring + pin bookkeeping; the machine design is
  inherited from the branch's validated spec strings.
- State-count expectation for the demo: keep it in the low hundreds (the branch's
  Idle/Armed machine with bit<8> counter/trig_counter/pending_x vars and a be[3]
  window is small - measure and pin the actual number, do not guess).

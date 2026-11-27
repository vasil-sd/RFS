# Phase 18, Task 5B - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Extend RFS so that a NAMED field in a formula pattern - `input_is(E(V(x)))` /
`output_has(O(W(x)))` - BINDS its payload value and makes it referenceable in the formula
body, exactly like a transition binding (`on E(V(x))` binds `x` for guards/assignments/emits).
Rationale: task 5's finding (2) - since task 3F, named fields in formula patterns are labeled
wildcards that bind NOTHING, so a payload value cannot be referenced in a property body; this
forced the witness-var workaround for ordering/arithmetic invariants (C1's log invariant via
`append_advanced`, C5's no-data-loss via `dirty_data_held`). Binding removes that crutch for
the common "correlate an input/output payload with a var or another payload at the same step"
case and makes formula patterns as expressive as transition patterns.

## Context
- **Current machinery (verified in source):**
  - Exact mode: `input_is`/`output_has` are per-sample BOOLEAN signals. `ref_mc.rs::input_matches`
    / `output_matches` decide the atom's truth (`PatternExpr::Bind {..} => true` - a bind is a
    wildcard, no capture). The monitor compiler (`codegen/monitor.rs`) decomposes each property
    into boolean-over-atoms signals (`SignalExpr::InputIs(EventPattern)` / `OutputHas(...)`); the
    decomposition's domain is "temporal-operator-free boolean over atoms" - there is NO value
    capture or shared environment today.
  - SMT mode: `smt_plan.rs` encodes `InputIs`/`OutputHas` atoms over per-step FREE payload-field
    z3 vars (one canonical input class = one event variant); the comment states "wildcard and
    bind pattern fields constrain nothing". A bind would need to ALIAS the payload-field var so
    the formula body can reference it by name.
  - Validator: `check_pattern_group` / `check_output_pattern_group` are no-ops for formulas (3F);
    task 4B added STRUCTURAL validation (group/variant existence, field count, literal fit) but
    deliberately kept binds as "labeled wildcards" (constrain nothing, not referenceable, no
    duplicate rejection). Transition-side binding management lives in `validate_event_pattern`
    (duplicate-name rejection + `env.bindings.insert`).
- **What this task changes:** it partially REVERSES 3F's "binds nothing" decision (a named field
  now binds) while KEEPING 4B's structural validation. It is a genuine FEATURE across the whole
  MC stack, so it must stay PARITY-PINNED across exact + smt-bounded + both generated SMT
  runtimes (the Phase 18 unification arc's invariant).
- **Scope decision (recorded here, confirmed by the plan-correction row):** implement VARIANT V1
  (same-step sharing, no temporal persistence) first. V2 (temporal persistence) is recorded as a
  follow-up, not part of this task. See the variant table in "Other information".

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3F | Remove obsolete validator/MC restrictions (V17 + S3) | established that formula binds are labeled wildcards - this task reverses the "binds nothing" half while keeping the structural-validation half |
| 4B | Patterns validation in formulae (P5) | added the structural validation this task builds on (a bind must still name a real field) |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` | change | type-check bound names in formula patterns, reject duplicate/conflicting bindings (mirror the transition-side rule); thread a binding environment through formula typing |
| `src/mc/ref_mc.rs` | change | capture bound values when an `input_is`/`output_has` atom matches; expose them to same-sample expression evaluation |
| `src/codegen/monitor.rs` | change | the signal evaluation must produce (bool, bindings) and share a per-sample binding environment across atoms (V1) |
| `src/mc/smt_plan.rs` | change | alias a bind's payload-field var to a named reference so the formula body can use it |
| `src/mc/smt_emit.rs` | change | both emitters render the named-reference aliasing |
| `src/codegen/backends/rust/mc.rs` | change | generated Rust SMT runtime: same binding semantics |
| `src/codegen/backends/c/mc.rs` | change | generated C SMT runtime: same binding semantics (gcc -Wall clean) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | parity pins: exact vs smt vs both generated backends agree on bound-field formulas (V1 shapes) |
| `src/lang/validator.rs` (inline tests) | change | positive pins (a bind is referenceable, same-step correlation works) + negative pins (conflicting duplicate binding rejected, temporal use of a bind rejected under V1) |
| `docs/llm/TEST_STRUCTURE.md` / `SRC_STRUCTURE.md` | change | inventory rows for new/changed fns (same-commit rule) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/user/PROPERTIES.md` | change | the pattern-language reference (from 8A) updated: a formula bind now CAPTURES a value (V1 same-step scope), not a labeled wildcard |
| `docs/user/LANGUAGE.md` | change | note that formula patterns bind like transitions (V1 scope) |
| `docs/SEMANTICS.md` | change | normative statement of the binding semantics + scope (same-step, no temporal persistence under V1) |

## Planned actions

### 5B.1 - Fix the semantics (V1) and record the decision
Adopt VARIANT V1 (same-step sharing, no temporal persistence): a name bound by an
`input_is`/`output_has` atom is captured when that atom matches at sample i and is referenceable
by other atoms/expressions at the SAME sample i only. Record the full variant comparison (V1/V2/V3)
and the multiple-atom conflict rules in "Other information" so the decision is analyzable.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5B.md` | change (append to Other information) | the variant table + multiple-atom rules as the execution record |

### 5B.2 - Validator: type-check + reject conflicting bindings in formulas
Thread a binding environment through formula typing. A named field in `input_is`/`output_has`
binds its field's type into the environment for the enclosing formula (same-step scope). Reject a
name bound twice to DIFFERENT fields/groups with the transition-side "duplicate pattern binding"
error; allow the same name bound to the SAME value. Keep 4B's structural validation intact.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | formula-binding environment + duplicate/conflict rejection + inline tests |

### 5B.3 - Exact mode: capture + share bindings per sample
Make the monitor signal evaluation produce (bool, bindings) and share one per-sample binding
environment across all atoms of a formula, so `input_is(E(V(x))) && output_has(O(W(x)))`
correlates x. A reference to a name whose establishing atom did not match makes the containing
expression FALSE at that sample (sound). No temporal persistence under V1.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | binding capture in input_matches/output_matches + same-sample environment |
| `src/codegen/monitor.rs` | change | signal evaluation carries bindings; per-sample shared environment |

### 5B.4 - SMT mode: alias bind fields to named references
In `smt_plan.rs`, a bind's payload-field var is aliased to a named reference the formula body can
use; both emitters render it; the in-process executor and BOTH generated SMT runtimes implement
the same semantics. Parity-pinned against exact mode.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | bind -> named payload-var alias |
| `src/mc/smt_emit.rs` | change | both emitters render the alias |
| `src/codegen/backends/rust/mc.rs` | change | generated Rust runtime binding semantics |
| `src/codegen/backends/c/mc.rs` | change | generated C runtime binding semantics (gcc -Wall clean) |

### 5B.5 - Parity pins + docs sync
Add parity tests (exact vs smt vs both generated backends agree on V1 bound-field formulas, incl.
the same-step correlation and the conflict rejection), flip any pin that asserted "binds nothing",
and sync PROPERTIES.md / LANGUAGE.md / SEMANTICS.md to the new binding semantics. Update the
inventories (same-commit rule).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change | parity pins for V1 binding shapes |
| `docs/user/PROPERTIES.md`, `docs/user/LANGUAGE.md`, `docs/SEMANTICS.md` | change | binding-semantics sync |
| `docs/llm/TEST_STRUCTURE.md`, `docs/llm/SRC_STRUCTURE.md` | change | inventory rows |

## Task deliverables
- Formula patterns bind named fields (V1 same-step scope) across exact + smt-bounded + both generated SMT runtimes, parity-pinned.
- Validator type-checks formula binds and rejects conflicting duplicates.
- Docs (PROPERTIES.md / LANGUAGE.md / SEMANTICS.md) state the binding semantics + scope.
- The variant comparison + multiple-atom rules recorded in this task file's "Other information".

## Task exit criteria
- [ ] `input_is(E(V(x))) && output_has(O(W(x)))` correlates x at the same step, verified parity-pinned across exact + smt + both generated backends.
- [ ] A conflicting duplicate binding (same name, different field/group) is a validation error mirroring the transition-side rule.
- [ ] A reference to a name whose establishing atom did not match makes the containing expression false at that sample (no false-pass).
- [ ] Temporal use of a bind (`next (x == ...)`) is REJECTED under V1 with a clear diagnostic (V2 is the follow-up).
- [ ] 4B's structural validation still holds (a bind must name a real field).
- [ ] Full checklist green: `cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`; `rfs-dev inventory audit` EXACT; doc gates green.

## Non-goals
- V2 temporal persistence (bindings carried across `next`/temporal operators into monitor state) - recorded as a follow-up, NOT implemented here.
- No change to TRANSITION bindings (already work); this task only extends FORMULA patterns to match.
- No production-codegen change (properties are not evaluated in production output).

## Other information
- **Semantic variants (the decision record):**

  | Variant | Binding scope | Expresses | Effort | Notes |
  |---|---|---|---|---|
  | V1 - same-step sharing | a name is captured when its atom matches at sample i; referenceable by other atoms/expressions at the SAME sample i only | `input_is(E(V(x))) && output_has(O(W(x)))` (correlate an input payload with an output/var at the same step); `input_is(E(V(x))) -> x == expected` | MODERATE-HIGH | breaks the pure-boolean signal decomposition (signals must carry bindings + a shared per-sample env); touches validator + exact monitor + smt_plan + 2 emitters + 2 generated runtimes + parity pins. REMOVED witness-var crutch for the common case. CHOSEN for this task. |
  | V2 - temporal persistence | bound names carried across `next`/temporal operators into the monitor's state | `always (input_is(E(V(x))) -> next (x == done))`, `bounded_eventually[N] (x == ...)` | HIGH | bindings become part of the monitor's carried state across all three engines; the boolean-over-atoms decomposition breaks more deeply. FOLLOW-UP, not this task. |
  | V3 - restricted guard-like use | a bound var may only appear in a same-sample boolean comparison against vars/literals (no temporal, no arithmetic reuse) | a strict subset of V1 | MODERATE | the cheapest sound subset; chosen only if V1's shared-environment threading proves too invasive. Fallback. |

- **Multiple `input_is`/`output_has` in one formula (the cases the task must specify):**
  - One name bound by two atoms to the SAME value -> OK (consistent; both atoms agree on x).
  - One name bound by two atoms to DIFFERENT fields/groups -> CONFLICT -> validation error
    mirroring the transition-side "duplicate pattern binding '<name>'" rejection (NOT last-wins,
    which would be silently surprising).
  - Two DIFFERENT names from the same atom -> both captured, both referenceable at that sample.
  - A reference to a name whose establishing atom did NOT match at a sample -> the containing
    boolean expression is FALSE at that sample (sound: never a false-pass; e.g.
    `input_is(E(V(x))) && x == 5` is false when the input is not E, regardless of x).
  - A bind used under a temporal operator (`next (x == ...)`) -> REJECTED under V1 with a clear
    diagnostic naming V2 as the follow-up (no silent mis-scoping).
- **Interaction with 3F/4B:** 3F made formula binds "labeled wildcards that constrain nothing";
  4B added structural validation but kept that rule. This task reverses the "constrain nothing /
  not referenceable" half (a bind now captures + is referenceable, same-step) and KEEPS 4B's
  structural validation (a bind must still name a real, type-compatible field). The transition-side
  binding management (duplicate-name + `env.bindings.insert`) is the model to mirror.
- **Risk:** the monitor compiler's boolean-over-atoms decomposition is load-bearing for the whole
  property subset; threading bindings through it is the main technical risk. Mitigation: implement
  V1 as a per-sample environment that defaults to empty (so every existing bind-free formula is
  byte-identical), and only populate it when a formula actually contains a named bind. If the
  threading proves too invasive, fall back to V3 (the restricted subset) and record the correction.

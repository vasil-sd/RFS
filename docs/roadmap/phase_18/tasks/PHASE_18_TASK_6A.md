# Phase 18, Task 6A - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Close the assignment width-check gap found by task 6 (finding 2): a `set` assignment is
today NEVER checked against the target variable's declared type - any value kind (plain
path, pattern binding, constant) of any width validates, and the engines then DISAGREE on
what happens (ref_mc + production store unmasked values, generated MC masks, SMT-bounded
panics). Fix per task 3L's explicitness principle: REJECT at validation with an error that
names the `bit<N>(…)` cast escape; constant values follow rule 4. Engines stay untouched
(the masking differences become unreachable on validated specs, so every generated artifact
stays byte-identical). Rationale: this is a silent parity break of the Phase 18
unification invariant (mc-ref vs generated binaries must agree) plus a hard crash in
SMT-bounded - both reachable from a spec that `rfs validate` accepts.

## Context
- **The gap, precisely.** `src/lang/validator.rs`, the transition-assignment loop (the
  `for a in &t.assignments` block inside the per-transition validation, ~line 244): it
  looks up the target variable (error only if UNKNOWN) and then calls
  `type_expr(&a.value, &env, &mut Vec::new())` - typing the value but DISCARDING the
  resulting type. There is no comparison of the value's type against the variable's
  declared type (`env.vars.get(&a.var)`). Consequences, all verified live at task 6:
  - `set y = x` with `y: bit<2>` and `x` a bit<3> pattern binding (or a plain bit<3> var)
    validates. The equal-width rule EXISTS for binary/arithmetic expressions
    (`binary_type` -> `arith_bit_type`, the "bitwidth mismatch: bit<a> vs bit<b>" error at
    validator.rs ~751) and for comparisons - but a BARE path value skips every one of those
    sites, so no check ever runs.
  - Rule 4 (task 3L's constant-conversion check, `fold::const_fit`) is applied at init,
    compare, arith and shift sites - but NOT at set sites: `set y:bit<2> = 5` validates
    today (positive out-of-range constant silently accepted).
- **Per-engine behavior on the same validated spec** (`module m { enum State {A,B} initial A
  event E(V(x: bit<3>)) var y: bit<2> init 0 transition A on E(V(x)) { next B; set y = x; }
  transition B on E(V(x)) { next A; } }`):
  - **ref_mc exact** (`src/mc/ref_mc_exact.rs::match_effects_all`, the assignment arm ~line
    174): `next_vars[pos] = v` - stores the value UNMASKED. A bit<3> payload (0..7) lands in
    a bit<2> var, so the BFS explores configurations with out-of-range var values that no
    other engine can reach.
  - **Generated MC Rust + C** (`src/codegen/backends/{rust,c}/mc.rs`): the rendered
    assignment masks to the declared width (`(((a as u128) … ) & ((1u128 << 2) - 1u128))`) -
    so they explore a DIFFERENT, smaller state space. Measured on task 6's first
    media_player draft: mc-ref `states=10312` vs generated `states=1616` (all other pins
    byte-identical) - a silent parity break of the unification invariant.
  - **Production Rust + C** (`src/codegen/backends/{rust,c}/fsm.rs`): variables render as
    u8/uint8_t and the assignment is `new_vars.y = tmp_y` / `tmp_vars.y = tmp_y` - UNMASKED,
    matching ref_mc's semantics (silently carries out-of-range values into production code).
  - **SMT-bounded** (`src/mc/smt_plan.rs` + `ref_mc_smt.rs`): PANICS - z3
    `Option::unwrap()` on None at z3-0.21.1 `ast/bool.rs:78` (the assignment expression is
    lowered at a width z3 rejects). A hard crash on a spec that validated.
- **Corpus pre-scan (done during task 6, temporary check then reverted):** with the
  intended check in place, ZERO committed specs fail - all 54 `examples/valid/*.rfs` and
  every `crates/examples/*/pass.rfs|fixed.rfs|full.rfs` validate cleanly. The fix is
  zero-impact on the existing corpus. `specgen` is safe by construction: it generates
  assignment values via `expr_of_type(rng, &v.ty, …)` (specgen.rs ~line 443) - always the
  variable's OWN type, so random specs never hit the new rejection.
- **The design decision (recommended, per task 3L's principle).** Task 3L established: no
  implicit conversions, no silent precision loss, all effects user-visible and controllable;
  the explicit `bit<N>(expr)` cast is the ONLY explicitness mechanism. Implicit truncation
  on assignment is exactly the class of silent conversion 3L eliminated for constants and
  binary ops - the assignment site was simply missed. Therefore: REJECT at validation.
  Alternative considered and rejected: mask everywhere (make ref_mc + production mask like
  the generated MC) - that would institutionalize silent truncation, contradict 3L, and
  still leave SMT's panic to fix separately. Rejecting at the front end kills all four
  engine failure modes at once with zero engine changes (and therefore zero movement of any
  byte-pinned generated artifact).
- **The exact rule to implement.** In the assignment loop, after `type_expr(&a.value, …)`
  succeeds with type `ty`, compare against the target's declared type `vty`
  (`env.vars.get(&a.var)`):
  - `Bit(n)` vs `Bit(m)`: OK iff `n == m`; else ERROR.
  - `Enum(a)` vs `Enum(b)`: OK iff `a == b`; else ERROR (cross-enum assignment is also
    untyped today - same gap class).
  - `Bool` vs `Bool`: OK; `Bool` vs anything else: ERROR.
  - `IntLit` (a constant expression) vs `Bit(n)`: rule 4 via `fold::fold_const` +
    `fold::const_fit(c, n, …)` - positive out-of-range = ERROR naming the cast escape;
    negative two's-complement-fitting (`abs(c) <= 2^(n-1)`) = WARNING "implicit conversion
    of negative constant to unsigned bit-vector" (value = two's complement), explicit cast
    suppresses it; negative not fitting = ERROR. `IntLit` vs `Bool`/`Enum`: ERROR.
  - Error text must name the cast escape, mirroring rule-4's existing messages, e.g.
    `set 'y': width mismatch: value is bit<3>, variable is bit<2> - use an explicit cast:
    set y = bit<2>(x)`. The warning path must surface through `module_warnings` (task 3L
    found the init-site warning was discarded by `validate_module` before it was routed
    there - do not repeat that).
- **Why engines stay untouched.** After the validator fix, every VALIDATED spec has
  equal-width (or rule-4-fitting) assignments, so: ref_mc's unmasked store and production's
  unmasked u8 store receive only in-range values (masking would be a no-op); the generated
  MC's mask is a no-op; SMT never sees a width mismatch. All four engines agree by
  construction on every valid spec, and NO generated artifact changes a byte (the masking
  code paths remain for invalid-but-parsed IR, which no CLI surface can reach after this
  fix). Optionally record in `docs/dev/mc_engine.md` that the residual engine-level
  differences are unreachable on validated input.
- **Repro specs (keep as the task's test fixtures; all validate at baseline):**
  - binding: `event E(V(x: bit<3>))`, `var y: bit<2> init 0`, `set y = x` -> must become an
    error.
  - binding-arith: same but `set y = x + 1` (the binary op types as bit<3>, the assignment
    is still mismatched) -> must become an error.
  - constant: `set y = 5` on `y: bit<2>` -> must become a rule-4 error naming the cast.
  - valid-cast control: `set y = bit<2>(x)` -> must stay VALID end-to-end (the Cast variant
    from task 3L already flows through parser/IR/printer/JSON/both codegen backends/SMT).
- **Docs to sync (machine-checked gates apply).** `docs/SEMANTICS.md` section 2.2 (the R1-R5
  rule set gains the assignment rule - state it as a standalone numbered rule next to the
  equal-width rule) and 2.4 (init semantics already carry rule 4; note assignments do too);
  `docs/user/LANGUAGE.md` section 9 (typing rules + the explicit-conversion subsection - add
  the assignment case with a worked example); `DESIGN.md` section 5.9 (supported-list /
  typing notes if they describe assignment typing); `docs/dev/validator.rs` fragment
  (the fatal-pass list gains the assignment-width check); `V1_R_R_AUDIT.md` if it carries a
  row for this class (mark closed). Run `cargo test --test dev_docs_test` +
  `cargo test --test docs_md_test` + `rfs-dev sync-check` + `rfs-dev inventory audit` to
  prove no stale reference survives.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3L. | Exact arithmetic/conversion semantics | supplies the rule-4 constant-fit machinery (`fold::const_fit`), the `bit<N>(…)` cast as the only explicitness mechanism, and the no-implicit-conversion principle this task extends to assignment sites |
| 6. | Other FSMs C9-C15 | found the gap (media_player draft: 10312 vs 1616 state-space divergence); its specs already work around it with equal-width assignments, so they need no change |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` | change | the assignment loop compares the value's type to the target var's declared type (Bit-n equality, Enum identity, Bool identity, IntLit via rule 4); error names the cast escape; the negative-constant warning routed through `module_warnings`; inline tests for every accept/reject class |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | 2.2 gains the assignment width rule as a standalone numbered rule; 2.4 notes assignments carry rule 4 like inits |
| `docs/user/LANGUAGE.md` | change | section 9 typing rules + explicit-conversion subsection: the assignment case with a worked example (`set y = bit<2>(x)`) |
| `DESIGN.md` | change | section 5.9 if it describes assignment typing (check first; skip if silent) |
| `docs/dev/validator.md` | change | the fatal-pass list gains the assignment-width check item |
| `V1_R_R_AUDIT.md` | change | mark the row for this class closed, if present |
| `docs/llm/SRC_STRUCTURE.md` / `TEST_STRUCTURE.md` | change | inventory rows for new/changed fns (same-commit rule) + llm-budget bumps if needed |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` (inline tests) | change | positive pins (equal-width path/binding/enum/bool assignments, rule-4-fitting constants, explicit-cast assignment) + negative pins (binding width mismatch, plain-var width mismatch, cross-enum, Bool-vs-Bit, out-of-range constant, non-fitting negative) + the negative-constant WARNING pin |
| `examples/invalid/<new>*.rfs` (+ `.rfs-validation.err`) | new | one per rejection class (workflow rule: invalid examples FIRST) - binding mismatch, plain-var mismatch, out-of-range constant |
| `examples/valid/<new>.rfs` | new | the discipline example: an explicit-cast assignment (`set y = bit<2>(x)`) that validates and model-checks to PASS under exact MC |

## Planned actions

### 6A.1 - Invalid + valid examples first
Write the invalid examples (one per rejection class, each with its pinned
`.rfs-validation.err`) and the valid explicit-cast example; confirm the invalid ones fail
with the NEW error text only after 6A.2 lands (at baseline they validate - that is the
gap). Rationale: the workflow rule - examples pin the contract before the code changes.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `examples/invalid/invalid_set_width_mismatch_binding.rfs` (+ `.err`) | new | `set y:bit<2> = x` (bit<3> binding) - the task-6 repro; pins the cast-naming error |
| `examples/invalid/invalid_set_width_mismatch_var.rfs` (+ `.err`) | new | plain var-to-var mismatch (no bindings) - proves the gap class is not binding-specific |
| `examples/invalid/invalid_set_out_of_range_constant.rfs` (+ `.err`) | new | `set y:bit<2> = 5` - rule 4 at set sites, distinct from the existing init-site pin |
| `examples/valid/<next>_cast_assignment.rfs` | new | explicit-cast assignment validates + PASS complete under mc-ref exact (the escape hatch works end-to-end) |

### 6A.2 - The validator check
Implement the type comparison in the assignment loop per the Context rule table; route the
negative-constant warning through `module_warnings`; add the inline test pins. Rationale:
one front-end change closes all four engine failure modes (ref_mc divergence, generated-MC
parity break, production silent truncation, SMT panic) with zero engine edits.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | the comparison + error/warning text + inline tests (accept/reject classes per Context) |

### 6A.3 - Docs sync + inventory + gates
Sync SEMANTICS.md 2.2/2.4, LANGUAGE.md 9, DESIGN.md 5.9 (if applicable), docs/dev/validator.md,
V1_R_R_AUDIT.md; add inventory rows; run the full gate set. Rationale: the typing rules are
machine-checked against the source (Phase 8 gates) - leaving them stale would re-introduce
the exact misrepresentation this task removes.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md`, `docs/user/LANGUAGE.md`, `DESIGN.md`, `docs/dev/validator.md`, `V1_R_R_AUDIT.md` | change | the assignment rule stated normatively + in the user docs, with the worked cast example |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows (same-commit rule) + budget bumps if the line counts move |

## Task deliverables
- Validation rejects every width-mismatched assignment (binding, plain var, cross-enum,
  Bool-vs-Bit) with an error naming the `bit<N>(…)` cast escape; constant assignments follow
  rule 4 (error / two's-complement warning / cast suppression).
- Invalid + valid examples pinning both directions; corpus sweep reports zero newly-failing
  committed specs.
- Docs state the assignment rule; inventories updated; all gates green.

## Task exit criteria
- [ ] `set y:bit<2> = x` (x bit<3>, binding OR plain var) is a validation error naming the cast escape; `set y = bit<2>(x)` validates and model-checks to PASS complete under mc-ref exact.
- [ ] `set y:bit<2> = 5` is a rule-4 error; `set y:bit<3> = -1` (two's-complement-fitting) is the WARNING with value 7; `set y:bit<2> = -1` (not fitting) is an error; explicit casts suppress both.
- [ ] Cross-enum and Bool-vs-Bit assignments are rejected; equal-width path/binding/enum/bool assignments still validate (no over-rejection).
- [ ] Corpus sweep: all 54 valid examples + every crates/examples spec still validate identically; the new invalid examples fail with the pinned text.
- [ ] Engines UNCHANGED: no `src/mc/*` or `src/codegen/**` edit; `cargo test-generated-code` byte-identical (no module moves).
- [ ] Docs synced (SEMANTICS 2.2/2.4, LANGUAGE 9, dev validator fragment); `cargo test --test dev_docs_test` + `docs_md_test` green; `rfs-dev sync-check` clean; `rfs-dev inventory audit` EXACT.
- [ ] Full checklist green: `cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`.

## Non-goals
- No engine changes (ref_mc masking, production masking, SMT lowering) - the masking
  differences become unreachable on validated specs; if a future task admits unvalidated IR
  into an engine surface, revisit then.
- No new cast syntax or mask-detection (task 3L's decision stands: `bit<N>(…)` is the only
  explicitness mechanism).
- No changes to transition PATTERN binding semantics (task 5B/8B territory) - this task
  only types the assignment VALUE against the target variable.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| - | - |

## Other information
- The temporary pre-scan check used during task 6 (iflet-chain comparison + `fold_const`/
  `const_fit` for the IntLit arm, discriminant equality for the Bool case) is a working
  sketch of 6A.2's core - it compiled clean and produced zero corpus hits; adapt it rather
  than re-deriving the type-comparison logic.
- Re-check at execution: whether `docs/dev/mc_engine.md`'s engine-description fragments
  claim anything about assignment masking that this task makes unreachable (a one-line note
  suffices if so).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| SMT Cast-arm width fix (pre-existing bug, found executing 6A) | The exit criterion "spec 55 model-checks under smt-bounded (all engines agree)" exposed a PRE-EXISTING bug in all three SMT engines' `Se::Cast` rendering: the arm rendered the inner with an expected-width override (which only affects constant literals) and then masked with a `bvand` at the CAST width - but a variable or binary inner renders at its OWN natural width, so `bit<4>(count)` with count: bit<8> bvanded an 8-bit value against a 4-bit mask -> z3 returned None -> panic (in-process at ref_mc_smt.rs:245; the same shape in both emitters would panic the generated runtimes). Spec 52_explicit_casts (task 3L) panics identically - it was never run under smt-bounded, so the bug stayed latent. Fixed all three arms to convert by actual rendered width: equal = identity, wider inner = `extract(width-1, 0)` truncation, narrower inner = `zero_ext(width - w1)` zero-extension (constants still render at the cast width via the expected override, so `bit<16>(300)` stays exact). Affected files gain `src/mc/ref_mc_smt.rs` + `src/mc/smt_emit.rs` (both Cast arms); new parity pin `tests/ref_mc_smt_test.rs::task6a_cast_assignments_pass_within_bound_all_engines` runs specs 52 + 55 on all three engines at every bound (exit + byte-identical stdout). Rationale: without this fix the 6A exit criteria are unreachable, and any future cast-bearing spec would crash smt-bounded. |
| ref_mc input-abstraction Cast arm (pre-existing parity gap, found executing 6A) | Spec 55's first mc-ref run reported states=9/transitions=8 while the generated MC engines reported states=33/transitions=232: ref_mc's `referenced_fields` had abstracted the `tick` payload field to a representative value because its `collect_paths` (ref_mc.rs:1558) did NOT recurse through `Expr::Cast` - `set low_bits = bit<2>(tick)` looked like an unused binding. plan.rs's twin `collect_paths` HAS the Cast arm (task 3L added it there only), so the generated engines enumerated all 8 tick values. Added the missing arm to ref_mc.rs; both engines now agree at 33/232 and the pin carries those values. Rationale: same root-cause family as the 6A gap - the two input-abstraction implementations had drifted; a cast-wrapped reference must count as a use in BOTH. |

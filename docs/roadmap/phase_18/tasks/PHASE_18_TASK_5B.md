# Phase 18, Task 5B - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Extend RFS so that a NAMED field in a formula `input_is(...)` pattern BINDS its payload
value and makes it referenceable in the formula body - SAME-SAMPLE ONLY (V1). Scoping is
**evaluation-order dominance**: a bound name is in scope at a position iff every
left-to-right short-circuit evaluation path that reaches that position has already
evaluated AND matched the binding atom. A name captured when its atom matches at sample i
is referenceable only in positions co-evaluated at sample i; temporal uses are rejected
and name task 8B (the cross-sample half, V2). Rationale: task 5's finding (2) - since
task 3F, named fields in formula patterns are labeled wildcards that bind NOTHING, so a
payload value cannot be referenced in a property body; this forced the witness-var
workaround for same-step payload correlation (the common case). V1 removes that crutch;
the cross-sample half (temporal persistence, `output_has` capture) is task 8B.

## Context
- **Current machinery (verified in source):**
  - Exact mode: `input_is`/`output_has` are per-sample BOOLEAN signals.
    `ref_mc.rs::input_matches` (~:679; `PatternExpr::Bind {..} => true` at ~:696/:737) and
    `output_matches` (~:719; Bind arm ~:1686) decide the atom's truth - a bind is a
    wildcard, no capture. BUT the binding plumbing already exists and is unused for
    properties: `EvalCtx.binds`/`bind_types` (~:343-354) are consulted by `eval_expr`'s
    Path arm (~:411) and typed by `expr_type` via `bind_types` (~:366); property
    evaluation just passes EMPTY maps (`Sample::eval_ctx` ~:600). `pattern_bindings`
    (~:1586 call site) is the transition-side capture model (name -> value + type from a
    matched pattern) to generalize for formula patterns. `eval_sig` (~:606) already
    evaluates And/Or left-to-right with short-circuit.
  - Monitor compiler (`codegen/monitor.rs`): decomposes formulas into boolean-over-atoms
    `SignalExpr` trees (`SignalAtom::InputIs(EventPattern)` / `OutputHas(...)` /
    `VarExpr(Expr)`). The decomposition is purely SYNTACTIC - it already accepts a
    formula whose expression references a non-module name (the failure was only at
    RENDER time, `gen_expr` "unknown identifier"). **No plan-structure change is needed
    for V1** - bind/use information is re-derived by the renderers from the patterns and
    expressions the tree already carries. (`monitor.rs` is deliberately NOT in the
    affected-files list.)
  - Generated exact test monitors: `backends/rust/fsm.rs::render_signal_expr` (~:1442)
    renders a signal as ONE boolean expression over `Sample`; called from
    `backends/rust/test.rs` (~:529, invariant re-check tests) and the C mirror
    (`backends/c/fsm.rs` ~:157, `c/test.rs` ~:382). A bound-name reference today dies in
    `gen_expr`. V1 renders bind-bearing signals as FUSED constructs (see 5B.3).
  - SMT mode: `smt_plan.rs::resolve_input_is` (~:1272; `Wildcard | Bind => {}` at ~:1297)
    encodes atoms over per-step FREE payload-field z3 vars (one canonical input class =
    one event variant). V1 needs a per-formula bind-ALIAS table (name -> same-step field
    var) built in evaluation order, constraint equalities for in-scope names, and
    `convert_expr` resolving bound-name Paths to the alias. All SAME-STEP: no cross-step
    reference, no carried state, no formula-size growth.
  - Validator: `check_pattern_group`/`check_output_pattern_group` (~:889/:900) run 4B's
    structural validation (`validate_pattern_structure` ~:398) with NO binding management;
    `Env.bindings` (~:30) + `resolve_path` (~:674) already resolve bound names in
    expression typing - formula typing must populate a formula-scoped environment.
  - Parser associativity (the dominance rule is defined over this concrete parse tree):
    `&&`/`||` are LEFT-associative (left-folding loops, `parser.rs` ~:1073/:1091); `->`
    is RIGHT-associative (single parse, no loop, ~:1418).
- **The design decision** (full record in "Other information"): evaluation-order
  dominance REPLACES both this task file's original shared-per-sample-environment +
  false-if-unestablished semantics and the V1/V2/V3 variant framing. V2 = task 8B.
- **What this task changes:** it partially REVERSES 3F's "binds nothing" decision (a named
  `input_is` field now captures or constrains) while KEEPING 4B's structural validation.
  It is a genuine FEATURE across the whole MC stack, so it must stay PARITY-PINNED across
  exact + smt-bounded + both generated SMT runtimes + both generated exact test monitors
  (the Phase 18 unification arc's invariant).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3F. | Remove obsolete validator/MC restrictions (V17 + S3) | established that formula binds are labeled wildcards - this task reverses the "binds nothing" half while keeping the structural-validation half |
| 4B. | Patterns validation in formulae (P5) | added the structural validation this task builds on (a bind must still name a real field) |
| 3L. | Exact arithmetic/conversion semantics | bound names type-check under the explicit no-implicit-conversion rules (equal widths, `bit<N>(…)` cast); the typing mirrors already take `bind_types` |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8B. | Cross-sample formula binding (V2) | removes this task's co-evaluation gate and adds monitor-carried captures + `output_has` capture; builds directly on this task's scoping/typing/constraint machinery |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` | change | evaluation-order-dominance scoping walk + V1 co-evaluation gate + type identity by name + `output_has` constrain-only rule + degenerate same-name warning; thread a formula-scoped binding environment through `type_formula` (populate `Env.bindings` for dominated subtrees) |
| `src/mc/ref_mc.rs` | change | generalize `pattern_bindings` to formula patterns; `eval_sig` threads a per-sample binding environment (And extends, Or/Not pass through); `input_matches`/`output_matches` take the environment - a Bind field CAPTURES when its name is absent and CONSTRAINS (field == captured value) when present |
| `src/codegen/backends/rust/fsm.rs` | change | `render_signal_expr` renders bind-bearing signals as fused constructs (match on the sample input with captured locals; constraint uses compare against the locals) |
| `src/codegen/backends/rust/test.rs` | change | invariant/obligation test rendering carries the fusion (the call site at ~:529) |
| `src/codegen/backends/c/fsm.rs` | change | C mirror of the fused rendering (gcc -Wall clean) |
| `src/codegen/backends/c/test.rs` | change | C test rendering carries the fusion (~:382 call site) |
| `src/mc/smt_plan.rs` | change | per-formula bind-alias table built in evaluation order during `convert_formula`; an in-scope Bind emits an equality constraint against the establishing atom's field var; `convert_expr` resolves bound-name Paths to same-step aliases |
| `src/mc/smt_emit.rs` | change | both emitters render the aliasing (same-step field-var references only) |
| `src/codegen/backends/rust/mc.rs` | change | generated Rust SMT runtime: same binding semantics |
| `src/codegen/backends/c/mc.rs` | change | generated C SMT runtime: same binding semantics (gcc -Wall clean) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/user/PROPERTIES.md` | change | the pattern-language section: a formula `input_is` bind now CAPTURES (evaluation-order dominance, same-sample scope), `output_has` constrains only, type identity by name, no rename syntax |
| `docs/user/LANGUAGE.md` | change | note that formula patterns bind like transitions (V1 scope + the gate) |
| `docs/SEMANTICS.md` | change | normative statement of the binding semantics: evaluation-order dominance, the V1 co-evaluation gate, constraint semantics, type identity |
| `docs/user/MODEL_CHECKING.md` | change | any "binds nothing" / labeled-wildcard claim (check 3J's residual-differences text) updated to the new semantics |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | parity pins: exact vs smt vs both generated SMT backends agree on V1 bound-field formulas (correlation, And-chain, guards-first, constraint forms) |
| generated-test-monitor suite (`tests/backend_parity_test.rs` or the codegen test suite that runs generated test artifacts) | change | fused-rendering pins: generated rust + c test monitors compile warning-free and EXECUTE bound formulas with the same verdict as mc-ref exact |
| `src/lang/validator.rs` (inline tests) | change | positive pins (every valid dominance form) + negative pins (use-before-bind, `bind \|\| use`, temporal use naming 8B, `output_has` capture naming 8B, type-identity violation) + the degenerate warning pin |
| `docs/llm/TEST_STRUCTURE.md` / `SRC_STRUCTURE.md` | change | inventory rows for new/changed fns (same-commit rule) |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/<new>.rfs` | new | the flagship same-step correlation (`input_is(E(V(x))) && output_has(O(W(x)))`) + an And-chain form with a guard conjunct between bind and use |
| `examples/invalid/<new>*.rfs` | new | one per rejection class: use-before-bind; `bind \|\| use`; temporal use (diagnostic names 8B); `output_has` capture (diagnostic names 8B); type-identity violation |

## Planned actions

### 5B.1 - Validator: evaluation-order-dominance scoping + V1 gate + type identity
Walk the formula AST in evaluation order maintaining the set of currently-bound names +
types. At an `input_is` pattern position: a named field whose name is NOT bound records a
fresh bind (the field's declared type); a named field whose name IS bound is a constraint
(check type identity by name). At an `output_has` pattern position: a named field MUST be
bound (constraint + type identity); an unbound name is a validation error naming task 8B.
At expression Path positions: resolve against the binding environment (populate
`Env.bindings` for the dominated subtree so `resolve_path`/`type_expr` type the use).
The V1 co-evaluation gate: a use of a bound name under a temporal-operator node
(`next`/`always`/`always[N]`/`bounded_eventually`/`eventually`/`until`) that does NOT also
dominate the establishing atom is rejected with a diagnostic naming task 8B. A bind
introduced INSIDE a temporal body never escapes it (inside-out is illegal in V1 and V2
alike). Degenerate case: the same name bound by one `input_is` and constrained by another
`input_is` of a DIFFERENT group with matching types is a WARNING ("at most one input fires
per sample; this conjunction can never hold"), not an error; differing types are the
type-identity ERROR. Keep 4B's structural validation intact.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | the dominance walk + gate + type identity + constrain-only rule + warning; inline tests for every valid/invalid form above |

### 5B.2 - Exact mode: capture + constraint per sample (`src/mc/ref_mc.rs`)
Generalize `pattern_bindings` from transitions to formula patterns (a pattern + an
`InputVal` -> name/value + name/type maps). `eval_sig` threads a per-sample binding
environment through its recursion: `And(a, b)` evaluates a (extending the environment with
any captures), returns false on short-circuit, else evaluates b with the extended
environment; `Or`/`Not` pass the environment through without retaining captures (no
accepted formula uses a name across an Or - dominance rejects it). `input_matches` /
`output_matches` take the environment: a Bind field whose name is absent CAPTURES (insert
the field value), whose name is present CONSTRAINS (field value == captured value).
`Sample::eval_ctx` stops passing empty maps - property expression evaluation resolves
bound names through `EvalCtx.binds`/`bind_types` (the existing plumbing at ~:343-354/:411).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | capture/constraint in the matchers + environment threading in `eval_sig` - plain left-to-right evaluation is sound by dominance (no two-pass collection) |

### 5B.3 - Generated exact test monitors: fused rendering (both backends)
A signal containing binds renders as ONE fused construct instead of separate boolean
atoms: Rust - `match s.input { Some(Input::E_V { x, .. }) => <rhs rendered with x as a
local>, _ => false }` for And-establishment, `!matched || <rhs>` for implication
establishment; constraint uses inside `output_has` render as field-equality comparisons
against the captured locals. C - the mirror if-chain / helper returning (matched,
captured), gcc -Wall clean. The renderer re-derives establisher/use sets by walking the
`SignalExpr` tree (patterns carry the named fields; `VarExpr`s carry the Path references)
- no `monitor.rs` change. Update the invariant/obligation test rendering call sites so
generated test artifacts EXECUTE bound formulas.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/rust/fsm.rs` | change | fused rendering in `render_signal_expr` |
| `src/codegen/backends/rust/test.rs` | change | test-rendering call sites carry the fusion |
| `src/codegen/backends/c/fsm.rs` | change | C fused rendering |
| `src/codegen/backends/c/test.rs` | change | C test-rendering call sites |

### 5B.4 - SMT mode: bind aliases + constraint equalities (same-step)
In `smt_plan.rs`, build a per-formula alias table (name -> the establishing atom's field
var at the current step) while converting the formula in evaluation order. An in-scope
Bind in a pattern emits an EQUALITY constraint between its field var and the aliased var
(replacing today's no-op `Bind => {}` for in-scope names). `convert_expr` resolves a
bound-name Path to the alias instead of looking it up as a module variable. All references
are SAME-STEP (the V1 gate guarantees it), so the emitters and both generated SMT runtimes
render existing per-step field vars - no cross-step reference, no carried state, no
formula-size growth. Soundness: every use is dominance-guarded by its establishing atom,
so when that atom is false at step i the containing subexpression is constant regardless
of what the alias denotes - naive aliasing is sound, no establishment gate needed.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/smt_plan.rs` | change | alias table + constraint emission + Path resolution |
| `src/mc/smt_emit.rs` | change | both emitters render the aliasing |
| `src/codegen/backends/rust/mc.rs` | change | generated Rust SMT runtime: same semantics |
| `src/codegen/backends/c/mc.rs` | change | generated C SMT runtime: same semantics (gcc -Wall clean) |

### 5B.5 - Parity pins + examples + docs sync + inventory
Add parity tests (exact vs smt vs both generated SMT backends agree on V1 bound-field
formulas: the flagship correlation, And-chain with guard, guards-first implication,
constraint use, the degenerate warning case) and generated-test-monitor execution pins
(rust + c artifacts run the same formulas with the same verdict). Add the new valid +
invalid examples (5B's "Other affected files"), sweep the corpus (`rfs validate` over all
committed specs - none uses formula binds today, so zero newly failing), flip any pin that
asserted "binds nothing" (search for 3F-era comments/tests treating formula Bind as a
plain wildcard), sync PROPERTIES.md / LANGUAGE.md / SEMANTICS.md / MODEL_CHECKING.md to the
new semantics, and update the inventories (same-commit rule).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change | parity pins for V1 binding shapes |
| generated-test-monitor suite | change | fused-rendering execution pins (both backends) |
| `examples/valid/<new>.rfs`, `examples/invalid/<new>*.rfs` | new | the discipline examples (one valid, five invalid per rejection class) |
| `docs/user/PROPERTIES.md`, `docs/user/LANGUAGE.md`, `docs/SEMANTICS.md`, `docs/user/MODEL_CHECKING.md` | change | binding-semantics sync |
| `docs/llm/TEST_STRUCTURE.md`, `docs/llm/SRC_STRUCTURE.md` | change | inventory rows |

## Task deliverables
- Formula `input_is` patterns bind named fields (V1 same-sample scope, evaluation-order
  dominance) across exact + smt-bounded + both generated SMT runtimes + both generated
  exact test monitors, parity-pinned.
- `output_has` patterns constrain already-bound names (type identity by name); capture is
  a validation error naming 8B.
- Validator implements dominance scoping, the V1 co-evaluation gate, type identity, and
  the degenerate same-name warning.
- New valid + invalid examples; docs state the binding semantics + scope; inventories
  updated.

## Task exit criteria
- [ ] `input_is(E(V(x))) && output_has(O(W(x)))` correlates x at the same step, verified parity-pinned across exact + smt-bounded + both generated SMT backends; the generated rust + c test monitors render it, compile warning-free, and execute it with the same verdict as mc-ref.
- [ ] Evaluation-order dominance: the valid forms validate AND check correctly - And chains (`bind && guard && use`, incl. the left-associative multi-conjunct parse), guards-first implications (`(guard && bind) -> use`), negated conjunctions (`!(bind && use)`), multiple binds in one chain (each scoping over the conjuncts to its right); the invalid forms are validation errors with actionable messages - use-before-bind, `bind || use`, a use outside any dominating position.
- [ ] The V1 co-evaluation gate: a temporal use of a bind (`input_is(E(V(x))) -> always (x == 5)`, `next (x == …)`, a use inside a `bounded_eventually` body not dominated by the bind) is REJECTED with a diagnostic naming task 8B; `always (input_is(E(V(x))) && x == 5)` (the temporal operator dominates both bind and use) still validates.
- [ ] `output_has`: an unbound name in an `output_has` pattern is a validation error naming 8B; a bound name constrains with type identity by name.
- [ ] Type identity by name holds at expression uses AND pattern-position constraints; a cross-width expression use requires the task-3L `bit<N>(…)` cast (no implicit adaptation).
- [ ] The degenerate same-name-different-group conjunction is a validator WARNING, not an error.
- [ ] 4B's structural validation still holds (a bind must name a real field; arity/unit-struct/fit unchanged).
- [ ] New valid + invalid examples added per the discipline; corpus sweep reports zero newly-failing specs.
- [ ] Full checklist green: `cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`; `rfs-dev inventory audit` EXACT; doc gates (`dev_docs_test`, `docs_md_test`) green.

## Non-goals
- Temporal persistence of bindings (a capture referenceable inside a temporal body whose establishing atom is OUTSIDE that body) - task 8B.
- `output_has` CAPTURE (which output instance of a vector captures - the determinism rule) - task 8B.
- No change to TRANSITION bindings (already work); this task only extends FORMULA patterns.
- No production-codegen change (properties are not evaluated in production output) - the generated TEST monitors ARE in scope (they evaluate properties).
- No `x as y` rename syntax (dropped by design decision - see "Other information").

## Other information

### The decision record (V1 semantics, agreed with the user 2026-11-29)

**Scope rule - evaluation-order dominance.** A bound name is in scope at a position iff
every left-to-right short-circuit evaluation path that reaches that position has already
evaluated AND matched the binding atom. The rule is defined over the concrete parse tree
(`&&`/`||` left-associative, `->` right-associative). Valid forms:

| Form | Why valid |
|---|---|
| `input_is(E(V(x))) && x == 5` | bind is the direct lhs; the use is reached only if the bind matched |
| `input_is(E(V(x))) && state == A && seq == x` | left-associative chain `((bind && sA) && sx)`; reaching the third conjunct requires the bind to have matched |
| `(state == A && input_is(E(V(x)))) -> x == 5` | guards-first: the consequent is evaluated only if the whole antecedent held, which requires the bind to have matched |
| `input_is(E(V(x))) && input_is(F(W(y))) && x == y` | each bind scopes over the conjuncts to its right (y captured by conjunct 2, used in conjunct 3) |
| `!(input_is(E(V(x))) && x == 5)` | the inner use is reached only if the bind matched; the Not just negates the result |
| `always (input_is(E(V(x))) && x == 5)` | the temporal operator dominates bind AND use alike - same-sample inside the body |

Invalid forms: `x == 5 && input_is(E(V(x)))` (use reached before the bind);
`input_is(E(V(x))) || x == 5` (the use is reached only when the bind FAILED); a use
outside any position dominated by the bind.

**The V1 co-evaluation gate.** A use of a bound name under a temporal-operator node that
does NOT also dominate the establishing atom is rejected (diagnostic names task 8B).
Equivalently: the bind and all its uses are co-evaluated at the same sample. This gate is
implemented as an independent check so that task 8B = deleting it, nothing else rewrites.

**Pattern-field semantics (two cases, complete).** A named field in a pattern position:
name NOT in scope -> fresh BIND (captures the field value when the atom matches); name IN
scope -> CONSTRAINT (the matching instance's field must equal the captured value; no new
capture). There is NO rename syntax (`x as y` was proposed and dropped - fresh capture is
already expressible by using a name not in scope, and the left token of `as` carried no
semantics under either reading).

**Capture restriction (V1): `input_is` only.** A sample carries exactly ONE input (capture
is unambiguous) but a VECTOR of outputs (which instance captures is undefined - deferred to
8B). So only `input_is` patterns introduce bindings in V1; `output_has` patterns constrain
already-bound names. Writing convention (documented): put the capturing `input_is` to the
LEFT of `output_has` uses in a conjunction - same-sample atoms, meaning is order-independent,
only the capture-left writing validates.

**Type identity by name.** Every use of a bound name (expression use or pattern-position
constraint) must have the SAME type as the bind-site field: `bit<N>` with equal N, the same
enum type, or bool. No implicit width adaptation - task 3L's no-implicit-conversion
principle applies to bound names exactly as to variables; a cross-width expression use
requires the explicit `bit<N>(…)` cast.

**Unambiguity is subsumed.** The separate "substitute the establishing atom with false and
check that no use remains" test is NOT an independent validator check: dominance guarantees
that when the atom fails, no use is evaluated, so the formula's value is determined without
x (And-chain -> false; Imply antecedent -> vacuously true). The substitution intuition is
kept as the DOCUMENTATION phrasing ("write it so that a failed input_is determines the whole
expression"), not as a second walk.

**Same-name rules.** Same name bound by one `input_is` and constrained by another
`input_is` of a different group: matching types -> WARNING (degenerate - at most one input
fires per sample, so the conjunction can never hold); differing types -> the type-identity
ERROR. (This replaces the original task file's "same value OK / different fields CONFLICT"
rule, which assumed two simultaneous captures that one-input-per-sample makes impossible.)

**Soundness argument (why plain left-to-right evaluation suffices).** In every accepted
formula, each use of x is evaluated only on paths where x's establishing atom matched, so x
always denotes the actual captured payload value; when the atom fails, no use is evaluated
and the boolean structure determines the result. No "undef" interpretation, no two-pass
binding collection, no establishment gate in SMT (naive same-step aliasing is sound because
every use is dominance-guarded). This is what makes V1 cheaper than the original
shared-environment design.

**Discarded alternatives (for analyzability).**
- The original task-file V1 (shared per-sample binding environment + "a reference to a name
  whose establishing atom did not match makes the containing boolean expression FALSE"):
  replaced - it required two-pass evaluation (short-circuit order would read x before
  capture in `x == 5 && input_is(E(V(x)))`) and an undef-under-negation interpretation that
  dominance makes unnecessary.
- V3 (restricted guard-like use, a strict subset of the original V1): dropped - dominance
  scoping is strictly more expressive than V3 and no harder to implement.
- `x as y` rename syntax: dropped (see pattern-field semantics).
- The separate substitution test: subsumed by dominance (see unambiguity).
- And-exception framing ("direct lhs, except And chains"): generalized into dominance itself
  - the exception was the symptom of the real rule.

**Variant table (updated).** V1 = this task (redefined as above). V2 = task 8B (temporal
persistence + `output_has` capture). V3 = dropped.

**Interactions to pin in tests.**
- 3C (on_error): on a fallback step the unmatched input is still consumed, so an
  `input_is` bind CAN establish on an on_error step - no special handling, but parity-pin it.
- 3M (sample 0): at sample 0 no input is consumed, so every `input_is` atom is false and a
  bind-dependent formula is false/vacuous exactly as today - the sample-0 assumption check
  composes unchanged; pin it.
- 3L: bound names in expressions follow the equal-width + cast rules; pin a cross-width use
  requiring `bit<N>(…)`.

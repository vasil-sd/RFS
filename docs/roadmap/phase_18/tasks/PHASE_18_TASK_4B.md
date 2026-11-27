# Phase 18, Task 4B - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Implement proposal **P5** from task 4A's Table 2: validate formula patterns
(`input_is(...)` / `output_has(...)`) with the SAME structural checks that transition
patterns (`on ...`) already get - group existence, variant existence (V7), field-count
match, unit/struct-shape match, and literal fit (V8a) - while PRESERVING the
labeled-wildcard/no-bind semantics introduced by task 3F (a named field in a formula
pattern constrains nothing and is not referenceable; no duplicate-name rejection). This
closes the `Group(_)` trap at validation (the P3 behavior, subsumed by P5) and eliminates
the whole silent-never-matches family in one move. Rationale: formula patterns are today
entirely unvalidated (`check_pattern_group` / `check_output_pattern_group` are no-ops), so
a structurally-bad pattern - unknown group/variant, wrong arity, non-fitting literal,
unit/struct mismatch - parses, validates, and then silently never matches in both MC modes.
That is the exact failure class behind task 4's B9 false deadlock (the `Group(_)` phantom),
generalized: the user gets no diagnostic at all. P5 turns every such case into an early,
actionable validation error identical to the transition-side one.

## Context
- **The current no-op (verified by reading `src/lang/validator.rs`):** `type_formula`
  (~line 772) routes `Formula::InputIs { pattern }` -> `check_pattern_group(pattern, env,
  true)` and `Formula::OutputHas { pattern }` -> `check_output_pattern_group(pattern, env)`;
  BOTH functions (~line 801) are `let _ = (...); Ok(())` - they check nothing. The comment
  on `check_pattern_group` records the task-3F decision that formula patterns introduce no
  usable bindings (a named field is a labeled wildcard; both MC backends render `Bind` as a
  no-constraint match). P5 keeps THAT part (no bindings) but adds the structural checks the
  comment's "by design absence" deliberately left out.
- **The transition-side checks to reuse (`validate_event_pattern`, ~line 361):** (1) unknown
  event group; (2) V7 - unknown event variant in group (this is what rejects `on Group(_)`
  today); (3) field-count mismatch ("variant has N fields, pattern has M"); (4) unit/struct
  shape mismatch ("variant is unit but pattern has fields" / vice versa); and per-field (5)
  `pattern_expr_compatible` (~line 431, the V8a fit rule): int literal must fit the field's
  bit width ("literal N does not fit bit<W>"), int cannot match bool/enum, bool only matches
  bool, an `Enum::Variant` path must name the field's enum type. The transition path ALSO does
  binding management (duplicate-name rejection + `env.bindings.insert`) interleaved with the
  per-field fit check - P5 must NOT do that for formulas.
- **The `_` case needs NO special-casing.** Applying V7 to formulas naturally rejects an
  undeclared `_` variant ("unknown event variant '_' in group '...'") and accepts a declared
  one: task 4A confirmed `event E(_)` is legal (generates input `Input::E__`) and is matched
  by both `on E(_)` and `input_is(E(_))`. So P5 simply runs the ordinary variant-existence
  check; it does not treat `_` as a wildcard at the VARIANT level (that would be proposal P2,
  which is NOT what this task implements - P5 rejects the phantom, it does not reinterpret it).
- **Validation is shared across every surface.** `validate_ir` / `validate_module` are called
  by `rfs validate`, `rfs mc-ref` (both exact and smt-bounded, via `mc_ref.rs` ~line 170),
  `rfs info`, `rfs test`, and `gen-spec`. P5 is therefore a single front-end change that applies
  uniformly to all MC modes - no per-engine work, no parity pins to add.
- **Blast radius (verified):** no spec in `examples/valid/`, `crates/examples/*/`, or the test
  suites uses a structurally-bad formula pattern - a grep for the phantom shape
  `(input_is|output_has)(Group(_))` returns nothing, and 4A's corpus survey found only bare
  groups, real unit variants, and arity-correct labeled-wildcard binds in formula patterns.
  The ONE existing pin that moves is `formula_pattern_structural_checks_absent_by_design`
  (validator.rs ~line 1414), which asserts the three shapes (unknown group `Nope(Q(_))`,
  arity mismatch `Recv(Ack(x, y))` where Ack has one field, non-fitting literal
  `Recv(Ack(300))` on a bit<8> field) all VALIDATE. P5 flips it to assert they are REJECTED.
- **Effort (from 4A's scale):** MODERATE - one validator file, reusing existing check logic,
  plus the test flip and new pins. No IR, parser, matcher, or engine change.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 4A. | Event and payload patterns (survey + proposals) | source of P5 (Table 2) and of Table 1's pattern-class map that this task's validation must cover; 4A also confirmed the `_`-variant edge case and that no corpus spec uses a structurally-bad formula pattern |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` | change | extract a shared structural-pattern check (group/variant/arity/unit-struct/fit, no bindings) used by BOTH `validate_event_pattern` (transitions) and the formula path; replace the `check_pattern_group` / `check_output_pattern_group` no-ops with calls to it; flip + extend the inline tests |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` inline tests | change | flip `formula_pattern_structural_checks_absent_by_design` to assert rejection; add positive pins (bare group, unit variant, wildcard field, named bind, fitting literal, valid enum path still validate) and negative pins (the `Group(_)` trap now rejected in formulas with the transition-side message; a declared `_` variant still accepted) |

## Planned actions

### 4B.1 - Extract the shared structural-pattern validator
Factor the structural checks out of `validate_event_pattern` into a helper that takes the
pattern + module and returns `Result<(), String>` doing, in order: group existence, V7
variant existence, field-count match, unit/struct-shape match, and per-field
`pattern_expr_compatible` fit - with NO `env` access (no binding insertion, no duplicate-name
rejection). `validate_event_pattern` then calls this helper FIRST and performs its existing
binding management (duplicate check + `env.bindings.insert`) SECOND, so the transition path's
error messages and their relative order are preserved exactly. Rationale: one implementation
of the structural rules serves both surfaces (the "reuse" P5 calls for), and keeping the
transition binding loop after the structural pass guarantees no transition-side pin moves.
Known subtlety to verify: today's transition loop interleaves duplicate-check + bind-insert +
fit-check per field, so a pattern carrying BOTH a duplicate bind name AND a later non-fitting
literal reports the duplicate first; after the split it would report the fit error first. No
existing test is expected to pin that doubly-invalid shape - confirm this during 4B.3/4B.4 (the
full `cargo test` + corpus sweep are the proof); if one does, keep the interleaved order for the
transition path specifically and let only the formula path use the pure structural helper.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | new `validate_pattern_structure(pattern, module)` helper; `validate_event_pattern` refactored to call it then bind - byte-identical transition errors (same messages, same first-error precedence for any pattern that is structurally valid) |

### 4B.2 - Route formula patterns through the structural check
Replace the bodies of `check_pattern_group` and `check_output_pattern_group` so each calls
the shared structural helper against the module's events / outputs respectively, and returns
its error verbatim. Named fields remain labeled wildcards: the helper's per-field fit check
already passes `PatternExpr::Bind` unconditionally (`pattern_expr_compatible` -> `Ok(())`),
and no duplicate-name or binding logic is added for formulas. Update the stale "by design
absence" comment to record that P5 closes the structural gap while keeping the no-bind rule.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | `check_pattern_group` / `check_output_pattern_group` now enforce group/variant/arity/unit-struct/fit for formulas; the no-bind (labeled-wildcard) semantics are preserved - a named field still constrains nothing |

### 4B.3 - Flip the absent-by-design pin + add two-directional coverage
Rename `formula_pattern_structural_checks_absent_by_design` to reflect the new behavior and
flip its three assertions from "validates" to "rejected with the transition-side message"
(unknown group, arity mismatch, non-fitting literal). Add NEGATIVE pins: `input_is(Group(_))`
and `output_has(Group(_))` are now rejected with "unknown event/output variant '_' in group
'...'" (the exact transition-side V7 text) when no `_` variant is declared; and a spec that
DECLARES `event E(_)` keeps `input_is(E(_))` validating (the 4A-confirmed edge case). Add
POSITIVE pins proving no over-rejection: bare group, a real unit variant, a struct pattern
with `_` wildcard fields, a struct pattern with named (labeled-wildcard) binds, a fitting
integer/boolean literal, and a valid `Enum::Variant` path all still validate. Rationale: P5
changes the accepted-syntax surface, so the suite must pin the new behavior in both directions
or a future regression (over-rejecting a legal pattern, or under-rejecting the trap) would be
invisible.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` inline tests | change | the flipped pin + the positive/negative coverage above - the durable record that formula patterns are now structurally validated exactly like transitions, minus bindings |

### 4B.4 - Corpus sweep + full checklist
Run `rfs validate` over every spec in `examples/valid/`, `crates/examples/*/`, and the test
fixtures to confirm NONE newly fails (the blast-radius claim in Context); if any does, it is a
structurally-bad formula pattern that must be fixed at the source (it was always a latent bug).
Then run the full checklist. Rationale: P5's whole value is "no valid spec breaks, every bad
pattern is caught" - the sweep is the proof of the first half.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (none expected) | - | if the sweep finds a structurally-bad formula pattern in a committed spec, that spec is fixed here and the fix recorded; otherwise no file changes beyond 4B.1-4B.3 |

## Task deliverables
- Formula `input_is` / `output_has` patterns are structurally validated exactly like transition
  patterns (group existence, V7 variant existence, field count, unit/struct shape, V8a literal
  fit), with the labeled-wildcard/no-bind rule preserved.
- The `Group(_)` trap is closed at validation: an undeclared `_` variant in a formula pattern is
  rejected with the transition-side message; a declared `_` variant is still accepted.
- `formula_pattern_structural_checks_absent_by_design` flipped; positive + negative pins added.
- No valid spec breaks (corpus sweep clean).

## Task exit criteria
- [ ] `rfs validate` on a spec with `input_is(Group(_))` (no `_` variant declared) reports "unknown event variant '_' in group 'Group'" (the transition-side V7 text); same for `output_has(Group(_))`; and `event E(_) ... input_is(E(_))` still validates (declared `_` variant accepted).
- [ ] Unknown group, field-count mismatch, unit/struct-shape mismatch, and non-fitting literal inside a formula `input_is` / `output_has` are all rejected with the SAME messages the transition side produces.
- [ ] Bare group, a real unit variant, a struct pattern with `_` wildcard fields, a struct pattern with named (labeled-wildcard) binds, a fitting integer/boolean literal, and a valid `Enum::Variant` path all STILL validate in formula patterns (no over-rejection).
- [ ] `formula_pattern_structural_checks_absent_by_design` is flipped to assert rejection; the new positive/negative pins are present and pass.
- [ ] Full checklist: `cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check` green, AND the corpus sweep (`rfs validate` over all committed specs) reports zero newly-failing specs - no existing pin moves except the one deliberately flipped test.

## Non-goals
- No matcher / MC-semantics change: P5 is validation-only. A structurally-valid pattern matches
  exactly as before in both engines; a structurally-bad pattern that used to silently never-match
  is now rejected early instead. No engine, IR, parser, or codegen file is touched.
- No implementation of proposal P2 (reinterpreting formula `Group(_)` as "any variant"): P5 closes
  the trap by REJECTION (the P3 behavior). If P2 is later scheduled, it would replace P5's rejection
  of the undeclared `_` with a reinterpretation - out of scope here.
- No documentation change: documenting the pattern language (bindings / constraints / wildcards,
  formula vs transition) is task 8A's extended scope (see the 8A correction), which runs after this.
- No per-engine parity work: validation is shared, so exact and smt-bounded both inherit P5 with
  no additional pins.

## Other information
(empty until execution appends notes.)

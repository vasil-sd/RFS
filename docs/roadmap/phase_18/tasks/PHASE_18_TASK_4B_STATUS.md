# Phase 18, Task 4B - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_4B.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| - | none - all changes are to existing files |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/lang/validator.rs` | changed | new shared helper `validate_pattern_structure(groups, kind, group_name, variant)` doing the structural checks (group existence, V7 variant existence, field-count match, unit/struct-shape match, per-field V8a literal fit) with NO binding management; `validate_event_pattern` refactored to call it first then do its existing binding management (duplicate-name + `env.bindings.insert`) - transition error messages and order preserved; `check_pattern_group` / `check_output_pattern_group` no-ops replaced with calls to the helper (events / outputs respectively); `type_formula` gains a `&Module` parameter threaded from `validate_module` so formula patterns can be checked against the declared groups. The flipped + new inline tests live in the same file |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/llm/SRC_STRUCTURE.md` | changed | new row for `validate_pattern_structure`; `validate_event_pattern`, `check_pattern_group`, `check_output_pattern_group`, `type_formula` rows updated (depends + description) to reflect the shared-helper refactor; llm-budget 1844 -> 1845 |
| `docs/llm/TEST_STRUCTURE.md` | changed | removed the stale `formula_pattern_structural_checks_absent_by_design` row; added four rows for the flipped + new tests; llm-budget 1507 -> 1510 |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/mc_walkthrough/captures/fail-rust.json` | changed | `peak_rss_kb` churn (2536 -> 2396) from the example suite re-running the walkthrough - a volatile runtime measurement, no semantic change; status/reason/label byte-identical |

## Changed functionality
- Formula pattern validation (`check_pattern_group` / `check_output_pattern_group`): an `input_is(...)` / `output_has(...)` pattern is now structurally validated EXACTLY like a transition `on ...` pattern - unknown group, unknown variant (V7), field-count mismatch, unit/struct-shape mismatch, and non-fitting literal (V8a) are all rejected up front with the transition-side messages. Previously these were no-ops and the pattern silently never matched in both MC modes.

## Removed functionality
- The "formula patterns are structurally unchecked by design" behavior (the task-3F no-op). A structurally-bad formula pattern that used to validate-and-vacuously-never-match is now a validation error. The labeled-wildcard/no-bind rule (task 3F) is PRESERVED - only the structural gap was closed.

## New functionality
- `validate_pattern_structure`: one structural-pattern check serving both surfaces (transitions add binding management on top; formulas introduce no bindings). This is what closes the `Group(_)` trap at validation - an undeclared `_` variant in a formula pattern is rejected with the exact transition-side V7 text, while a declared `_` variant (`event E(_)` -> `Input::E__`) is still accepted with no special-casing.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `src/lang/validator.rs::tests::formula_pattern_structural_checks_present` | changed (flipped) | the old `..._absent_by_design` pin, now asserting the three shapes (unknown group, arity mismatch, non-fitting literal) are REJECTED with the transition-side messages |
| `src/lang/validator.rs::tests::formula_group_underscore_trap_rejected_like_transition` | new | `input_is(Wake(_))` and `output_has(O(_))` with no declared `_` variant are rejected with the exact transition-side V7 text (event + output forms) |
| `src/lang/validator.rs::tests::formula_declared_underscore_variant_still_accepted` | new | a unit variant declared literally named `_` is still matchable in a formula - no `_` special-casing |
| `src/lang/validator.rs::tests::formula_pattern_valid_shapes_still_validate` | new | no over-rejection: bare group, real unit variant, `_` wildcard fields, named labeled-wildcard binds, a fitting literal, and a valid `Enum::Variant` path all still validate |

## Tests run status

| Name | Status |
|---|---|
| `cargo build` | OK |
| `cargo test` (all suites) | OK - every binary `ok`, 0 failed (lib 299 passed incl. the flipped + 4 new validator tests; the long example-validation/parity suites that pin "all specs keep validating identically" all pass) |
| `cargo clippy --all-targets` | OK - exit 0, zero warnings from task-4B code (the one validator.rs warning at the reachability loop is pre-existing) |
| `cargo fmt --check` | OK - clean (after reformatting the new helper + test asserts) |
| `rfs-dev inventory audit` | EXACT - SRC 1044 fns / 217 types, TEST 1162 fns / 35 types, zero per-file diffs |
| `rfs-dev sync-check` | OK - clean |
| `cargo test --test dev_docs_test --test docs_md_test` | OK - 9 + 5 passed / 0 failed (after the llm-budget bumps) |

Live verification before pinning (`./target/debug/rfs validate`):
- `input_is(Wake(_))` (no `_` variant) -> `module 'm' property 'p': unknown event variant '_' in group 'Wake'`, exit 1
- `event E(_) ... input_is(E(_))` (declared `_` variant) -> `valid`, exit 0
- `input_is(Wake)` (bare group) -> `valid`, exit 0

Corpus sweep (`rfs validate` over every committed `.rfs`): all 43 valid specs (examples/valid + crates/examples pass.rfs/full.rfs) still validate - zero newly failing. The only failures are the 17 deliberately-invalid specs in examples/invalid/ and the broken diagnosis fixtures, which were always meant to fail.

## Found problems/issues/mismatches
- `cargo fmt --check` initially failed on the new helper's `if let Some(PatternVariant::Struct { fields: pfields, .. })` line and two long test asserts (rustfmt wraps them). Fixed by running `cargo fmt`; only task-4B additions were reformatted.
- Adding the inventory rows pushed both structure files past their declared `llm-budget` headers (SRC 1844, TEST 1507); `dev_docs_test::sync_gate_passes_on_current_tree` caught it. Bumped to 1845 / 1510.
- The error-ordering subtlety flagged in the task (a transition pattern with BOTH a duplicate bind and a later non-fitting literal) did not materialize: no existing test pins that doubly-invalid shape, so the structural-then-binding split produced byte-identical transition errors - confirmed by the full suite passing.

## Other important findings/information
- P5 is validation-only and shared across every surface (`validate`, `mc-ref` exact + smt-bounded, `info`, `test`, `gen-spec` all call `validate_ir`/`validate_module`), so exact and smt-bounded both inherit the new checks with no per-engine parity work - confirmed by the full parity suite passing unchanged.
- The `Group(_)` trap is closed by REJECTION (the P3 behavior), not by P2's reinterpretation of `_` as any-variant: an undeclared `_` variant in a formula pattern is now an early validation error identical to the transition side, and a declared `_` variant is still matched. If P2 is later scheduled it would replace this rejection with a reinterpretation.

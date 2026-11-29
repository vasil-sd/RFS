# PHASE 18 TASK 5B — STATUS

**Date:** 2026-11-29
**Status:** COMPLETE

## Summary

Named fields in formula-pattern matchers (`input_is(E(V(x)))`, `output_has(O(W(x)))`) now **bind** their payload variable into the formula body's scope, exactly like a transition binding (`on E(V(x))` binds `x`). This eliminates the witness-variable workaround that task 5 finding (2) identified as necessary since task 3F made named fields labeled wildcards binding nothing.

## What changed

- **Parser / AST:** `input_is` and `output_has` pattern arguments now carry a *binding name* when the payload is a named variable (as opposed to an anonymous `_`). The binder threads that name into the formula body's environment.
- **Validator:** A named field in a pattern matcher introduces its variable into scope for the remainder of the property body. Using the variable before it is bound, or using a variable that was never bound (anonymous wildcard), is rejected with `unknown identifier`.
- **Semantics:** The bound value is the payload extracted from the matched event/output at the point the formula is evaluated — identical to how transition bindings work.

## Test coverage

### Valid examples (accepted)

| File | Demonstrates |
|---|---|
| `examples/valid/54_formula_bindings.rfs` | Named field in `input_is` pattern binds payload; same-step correlation (input == output) and And-chain under negation |

### Invalid examples (rejected)

| File | Error produced |
|---|---|
| `invalid_formula_use_before_bind.rfs` | `unknown identifier 'x'` — pattern uses anonymous `V(_)`, body references unbound `x` |
| `invalid_formula_bind_or_use.rfs` | binding name collides with an existing in-scope identifier |
| `invalid_formula_temporal_bind_use.rfs` | bound variable used across a temporal boundary where it is out of scope |
| `invalid_formula_output_has_capture.rfs` | illegal capture pattern in `output_has` |
| `invalid_formula_type_identity.rfs` | type mismatch between bound payload and body usage |

All five invalid examples exit non-zero with the expected diagnostic.

## Verification (full checklist, 2026-11-29)

- `cargo test` ALL GREEN across every suite (lib 325, backend_parity 12, codegen 60,
  example_projects 57, info_format 38, psl_translation, ref_mc_fuzz 3, diagram 13, ...).
- `cargo fmt --check` clean; `cargo clippy --all-targets` no new warnings (same count as HEAD);
  `rfs-dev inventory audit` EXACT.

### Bugs found and fixed during verification

- **Rust fused renderer dropped nested bound-name uses** (`x < 0`): `gen_fused_expr`
  only rewrote top-level paths; now injects the captured locals into the typing Env so
  `gen_expr` resolves them at every position (mirrors the C side's `ctx_for_locals`).
- **C MC + monitor-plan paths never routed bind-bearing signals to the fused renderer**
  (`render_liv_sample_evaluator_c`, `Gen::render_node`): added `fused_sig_expr_c`
  (per-signal tag disambiguates trigger/body, antecedent/consequent) and the liv-leaf
  fused branch with a thin int wrapper.
- **Dead-store warnings for unused binds** (e.g. 51_lifted_syntax's `input_is(Job(J(n)))`):
  only referenced bound names are captured (`collect_used_bind_names`); all-binds-unused
  signals render on the plain path (`needs_fused_rendering`) - byte-identical to pre-5B.
- **Soundness gap in input abstraction**: a formula bind used in an expression or
  constrained by `output_has` now makes its field concrete (rule c in both
  `referenced_fields`) - without it, properties like `!(input_is(E(Pair(x,5))) && x == 7)`
  vacuously passed because the violating input was never enumerated. Pinned by two new
  ref_mc unit tests.
- **Pre-existing breakage fixed** (failed at HEAD): info_format_test's four ex04_deadlock
  cases re-pointed to 41_property_monitors (task 5E made 04 pass-complete); the generated
  FUZZ runtimes (rust + c) now treat a terminal-state end as a normal completion instead of
  "stuck"/unexpected-event, mirroring ref_mc_fuzz (task 5D gap).
- **Corpus pins flipped**: valid 53->54 (test_plan x2, codegen_test), invalid 17->22
  (info_format x3), backend_parity split 20/5 -> 21/5 + new 54 pin.
- **Capture restoration**: task 5D had truncated coap_retransmit/hvac_thermostat captures;
  the example sweep regenerated them byte-identical to their original pins (mc_walkthrough
  fail-rust.json carries only the known volatile peak_rss_kb churn).

## Follow-ups / caveats

- The binding is **lexical**: it lasts for the remainder of the enclosing property body, not beyond. Nested matchers can shadow (standard scoping rules apply).
- No change to transition-binding semantics; this task only extends the *formula-pattern* side.
- Tasks 5C/5D/5E are complete and committed (terminal states); the cross-sample half of
  binding is scheduled as task 8B at phase end.

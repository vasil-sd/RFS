# Phase 18, Task 8D.4 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8D.4.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| (none) | all work landed in existing files |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/codegen/backends/rust/fsm.rs` | changed | 8D.4.1: per-node trig snapshot fields (provider-gated on `is_provider = trig_provider.is_none() && sig_uses_trigger(body)` for obligations, `mon_uses_trigger(inner)` for persistents) - `n{id}_trig_state` + one `n{id}_trig_<var>` per module var + the `n{id}_trig_prev_*` twins, neutral defaults never read; snapshot population from `s.to_state`/`s.vars` + `s.prev_state`/`s.prev_vars` (8C's Sample already carries those) in the trigger/activation branches; vacuity via `if idx != 0 { ... }` wrapping when the body uses trigger_prev (born satisfied - never starts a countdown / never activates); flowing `trig_provider: Option<usize>` threaded through the node renderer (a nested obligation under a persistent inherits the outer anchor via flowing name maps, else its own fields); new walkers `sig_uses_trigger` / `sig_uses_trigger_prev` / `mon_uses_trigger` / `mon_uses_trigger_prev` + `trig_names_for`; the signal renderers (`render_signal_expr` / `render_signal_fused`) gain two optional trig name-map parameters that resolve `value_at(trigger, <var>)` to the snapshot fields (mirroring 8C's prev accessors); the `Expr::ValueAt` Trigger/TriggerPrev arms replaced from the "not yet implemented (task 8D)" error. Clippy: removed a redundant explicit tuple annotation on the flowing-trig binding (very-complex-type). |
| `src/codegen/backends/c/fsm.rs` | changed | 8D.4.2: the C mirror - struct fields, trigger-branch population, body reads, fused-path trig setup; gcc -Wall clean (provider gating emits fields only for provider nodes, so no unused-field warnings). The C FUSED signal path (`render_fused_check_c`) gains the trig maps (the 8C fused-correction shape - without them a bind-bearing `input_is` with `value_at(trigger, ...)` in the same signal fails codegen). TASK CORRECTION: `fused_sig_expr_c`'s return-None condition dropped `&& trig_names.is_none()` - a trigger-ONLY signal (no binds/caps/stores) was entering the fused renderer and dying with "no binds to fuse"; it now falls through to the plain path (`gen_signal_c_capped`), which resolves trig names fine. Clippy: three cited `#[allow(clippy::too_many_arguments)]` on the functions the trig pair pushed over the 7-arg limit + four `unwrap_or_else(\|\| "A")` -> `unwrap_or("A")`. |
| `src/codegen/backends/rust/test.rs` | changed | invariant call sites pass empty trig contexts (`render_signal_expr(..., None, None)`) - invariants sit outside obligation bodies, a trigger reference there is unreachable (the validator rejects it). |
| `src/codegen/backends/c/test.rs` | change | C invariant call sites pass null trig contexts (`render_fused_check_c` / `render_signal_expr_c` with `None, None`). |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | verify-only (NO change) | 8D.4.3: the generated SMT runtimes need no template change beyond 8D.2's emitted fns/tables - master's mc.rs is BYTE-IDENTICAL to the branch's (which carries 8D.2's one-shot trigger_prev skip `if PROP_HAS_TRIGGER_PREV[p] continue;` + 8D.6's liv_sample_at prev threading). The new smt_bounded_test leg generates both backends on a trigger spec + a trigger-free control, compiles gcc -Wall clean, and confirms the `PROP_HAS_TRIGGER_PREV` template table is present in BOTH (template code, not emitted content). |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_8D.4.md` | changed | Task corrections: the C fused-path trigger-only-signal fix, the vacuity-spec wrap-around correction, the bounded no-violation exact-ref leg for the large PASS twin, and the clippy fixes. |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| (none) | - | no corpus examples (8D.5), no user docs (8D.7) per this task's non-goals |

## Changed functionality
- None for existing specs: trigger-free generated monitors stay BYTE-IDENTICAL to pre-8D (the trig fields are provider-gated on actual trigger usage - pinned by `task8d_trigger_free_generation_has_no_trig_fields`, and the full corpus byte-identity holds via `cargo test-generated-code` 1783/0). The generated SMT runtime templates are unchanged (mc.rs byte-identical to the branch).

## Removed functionality
- The `value_at(trigger, ...) / value_at(trigger_prev, ...) are not yet implemented (task 8D)` codegen error in both backends' signal renderers - the forms now render in the generated exact test monitors.

## New functionality
- `value_at(trigger, expr)` / `value_at(trigger_prev, expr)` render correctly in the GENERATED EXACT TEST MONITORS (both backends): provider-gated per-node trig snapshot fields populated at trigger/activation from 8C's carried previous-sample state, read by the body signal rendering via new trig name maps threaded through the plain AND fused signal paths; vacuity-at-trigger-0 via `if idx != 0` wrapping (born satisfied); nested obligations under a persistent inherit the outer anchor via flowing name maps. gcc -Wall clean on every trigger spec.
- Full FIVE-SURFACE parity pins: exact ref == smt-bounded ref == generated Rust SMT == generated C SMT == generated rust/c exact test monitors, for the trigger PASS + FAIL twins, vacuity-at-trigger-0, trigger-at-0 well-defined (+FAIL twin), persistent consequent (+FAIL twin), and prev/trigger composition.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/ref_mc_smt_test.rs::exact_ref_status` / `exact_ref_fail` / `exact_ref_no_violation` | new (helpers) | the exact-ref leg of the five-surface pins (verdict, FAIL detail, and bounded no-violation for large PASS specs that exceed the 1M-state cap). |
| `tests/ref_mc_smt_test.rs::testmon_binary` / `parse_testmon_outcomes` / `testmon_coverage_line` / `testmon_parity` | new (helpers) | generate + compile + run BOTH backends' exact test monitors for an inline spec and assert backend parity (success/failure agreement, identical per-test outcomes, byte-identical random-trace coverage line). |
| `tests/ref_mc_smt_test.rs::task8d_trigger_pass` / `_fail_stale_counter` / `_prev_vacuous_at_0` / `_at_0_well_defined` / `_prev_oneshot_skipped` / `_prev_trigger_compose` | changed | upgraded from three-surface (SMT-only) to full five-surface form: the exact-ref leg + the generated test-monitor backend-parity leg joined the existing SMT parity. |
| `tests/ref_mc_smt_test.rs::task8d_persistent_consequent` | new | item 5 - the persistent always-consequent reads the activation sample's post-step config at every later sample: PASS twin (==9, exact ref pass-complete) + FAIL twin (==8, fails at the trigger/activation sample itself, pinned label+step), five-surface. |
| `tests/ref_mc_smt_test.rs::task8d_trigger_free_generation_has_no_trig_fields` | new | provider-gating proof - a trigger-free spec's generated test monitor output carries NO trig snapshot fields (byte-identity at the codegen level). |
| `tests/smt_bounded_test.rs::smt_bounded_task8d_trigger_generated_backends` | new | 8D.4.3 leg - both generated SMT backends generate + compile gcc -Wall clean on a trigger spec and agree byte-for-byte; the trigger-free control confirms the `PROP_HAS_TRIGGER_PREV` template table is present in both (no template change beyond 8D.2's emitted content). |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --lib` (360) | OK - 0 failed |
| `cargo test --features smt --test ref_mc_smt_test` (47) | OK - 45 baseline + 2 new, 0 failed |
| `cargo test --features smt --test smt_bounded_test` (10) | OK - 9 baseline + 1 new, 0 failed |
| `cargo test --features smt --test codegen_test` (12) | OK - 0 failed |
| `cargo test --features smt --test backend_parity_test` (60) | OK - 0 failed |
| `cargo test-generated-code` (1783) | OK - byte-identity of all pre-existing modules, 0 failed |
| `cargo clippy --all-targets` | OK - real-warning set IDENTICAL to pristine master (no new warnings; the too-many-args N-values differ only because trig params were added to already-over-limit functions) |
| `cargo fmt --check` | OK |
| `cargo test --features smt --no-fail-fast` over all 27 non-example integration suites | OK - 384 passed / 0 failed (incl. ref_mc_smt_test 47, smt_bounded_test 10, codegen_test 12, backend_parity_test 60) |
| `example_projects_test` (the one excluded suite) | not re-run to completion - its slow coap_retransmit / hvac_thermostat exact-MC legs are pre-existing large-state-space runs untouched by this change; its byte-parity checks are IMPLIED green by `cargo test-generated-code` 1783/0 (every corpus module's generated code is byte-identical, so no example's cross-backend parity can move) and it ran green in the 8D.3 session on this same baseline |

## Found problems/issues/mismatches
- **The C fused path rejected trigger-only signals (codegen bug, found by the five-surface pin).** `fused_sig_expr_c` entered the fused renderer whenever `trig_names.is_some()`, even for a signal with no binds/caps/stores - the fused renderer then failed with "no binds to fuse". The Rust backend correctly fell through to the plain path for such signals. Fixed by dropping `&& trig_names.is_none()` from the return-None condition so trigger-only signals take the plain path (which resolves trig names); bind-bearing signals that also reference a trigger still take the fused path with the trig maps (the 8C fused-correction shape). Exposed by `task8d_trigger_prev_oneshot_skipped` (a one-shot BE whose body is `value_at(trigger_prev, counter) == 100` - no binds).
- **The vacuity-at-trigger-0 spec as originally written was NOT a valid five-surface parity pin.** The antecedent `counter == 7` re-holds after the bit<8> counter wraps mod 256 back to 7 (at sample 256), triggering a LATER instance whose trigger_prev reads a real (non-100) value - a genuine deep violation the complete exact ref finds (FAIL at step 258) but the bounded SMT surfaces (bounds 1/3/5) cannot see. Corrected to a state-based antecedent (`state == Start`, the machine leaves Start permanently) so the antecedent holds only at sample 0 on every path - all five surfaces then agree (PASS).
- **The trigger PASS twin's exact-ref leg cannot be pass-complete in-test.** The 256-valued payload x combined with the wrapping counter exceeds the default 1M-state cap (the BFS approaches it and is slow + memory-heavy). The meaningful parity is "no violation found", so the leg uses a bounded run (`exact_ref_no_violation`, 200k states) asserting no-violation - agreeing with the SMT PASS-within-bound.

## Other important findings/information
- **mc.rs verify-only confirmed**: master's generated SMT runtime templates are byte-identical to the branch's (which carries 8D.2's one-shot trigger_prev skip + 8D.6's prev threading) - no template change was needed beyond 8D.2's emitted fns/tables. The new smt_bounded_test leg makes this concrete and reproducible.
- **Generated test-monitor verdict semantics**: the per-test monitor binary's exit code reflects codegen-correctness + backend-parity, NOT the model-checking verdict - a FAIL spec with an IMMEDIATE violation (body false from sample 0, e.g. the one-shot trigger-at-0 ==8 twin) makes `positive_sequence_runs` fail in BOTH backends (every step records a violation), while a FAIL spec with a DELAYED violation (requires a specific input sequence) passes its planned tests. The five-surface pin therefore asserts backend PARITY (success/failure agreement + identical per-test outcomes), not "both pass" - the model-checking verdict parity is carried by the exact ref + three SMT engines.
- **Next executable subtask: 8D.5** (demo example + scoping negative controls + corpus sweep) - the trigger specs become corpus examples there and ride on backend_parity_test + the generated-code suite for the generated-monitor leg at corpus scale.

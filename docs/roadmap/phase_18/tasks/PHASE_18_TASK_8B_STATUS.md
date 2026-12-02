# Phase 18, Task 8B - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8B.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| (none) | all work landed in existing files |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/lang/validator.rs` | changed | 8B.2: V1 co-evaluation gate deleted (outside-in temporal uses validate), inside-out barrier kept, `output_has` constrain-only error removed (captures per the 8B.1 first-match rule), cross-sample type identity enforced; 8B.6: `BoundInfo.barriered` suppresses the degenerate cross-group warning for captures constrained at a later sample than established |
| `src/mc/ref_mc.rs` | changed | 8B.3: `Mon::Obligation`/`Mon::Delayed`/`Mon::Persistent` carry per-trigger capture snapshots (`bind_names`/`bind_field_types`/`bind_enum_variants`, filtered by body usage); `mon_key_node` encodes captures into the configuration key; 8B.6: none |
| `src/codegen/monitor.rs` | changed | 8B.3: `Mon::Persistent` added to the monitor IR with its step semantics (activate-on-trigger, inner steps only once activated, terminal failure) |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/rust/test.rs` | changed | 8B.4: per-node capture fields + snapshot methods, first-provider discipline, carried names pre-seeded so no atom re-provides them |
| `src/codegen/backends/c/fsm.rs`, `src/codegen/backends/c/test.rs` | changed | 8B.4: C mirror - fused check functions take the monitor state when they read/write captures; input capture switch + output capture loops (first match in emission order); gcc -Wall clean |
| `src/mc/plan.rs` | changed | 8B.4: `MonitorNodeState.cap_fields` + `activated_bits` config identity (captures filtered by body/subtree usage exactly like the reference key) - without this the generated MCs under-counted states vs the reference |
| `src/mc/smt_plan.rs` | changed | 8B.5: bind aliases as `Se::FieldAt`/`Se::FirstMatch` with canonical step expressions over anchor + conversion-assigned loop vars; temporal nodes carry outer aliases into bodies (outside-in) and discard inner extensions (inside-out); `SmtCaptureAtom` table; `SmtProp.top_loop_var`; 8B.6: `Sf::BoundedEventually.anchored`, `SmtProp.one_shot` |
| `src/mc/smt_emit.rs` | changed | 8B.5: both emitters render FieldAt/FirstMatch, capture tables, cross-step inline evaluation; routing fix (FULL-class always/eventually checked per-anchor through expr_p, not dummy expand bodies); 8B.6: anchored-BE rendering (bound=0 body-at-step / pending past horizon / OR + deadline-alive disjunct), FIELD_ENUM_N + PROP_ONESHOT tables, `sf_uses_alive` walker for the alive-parameter naming, C BoundedAlways usize::MAX horizon-only condition |
| `src/mc/ref_mc_smt.rs` | changed | 8B.5: `sf_to_z3` threads (step, anchor, env); per-step capture storage as a reverse-order ite chain (first match wins); 8B.6: enum domain constraint (`fld < N` only when N < 2^w - phantom-value exclusion), one-shot anchor clamp |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | changed | 8B.5: generated SMT runtimes build cap_steps/fires_steps/oe_steps; 8B.6: enum domain constraint loops, one-shot clamps (C gcc -Wall clean) |
| `src/mc/ref_mc_exact.rs`, `src/mc/ref_mc_fuzz.rs` | changed | 8B.3/8B.4: monitor-state plumbing follow-through (snapshot fields in the shared step machinery) |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/SEMANTICS.md` | changed | 5.1 atoms table: input_is cross-sample referenceability + output_has first-match capture; 5.5: persistent-consequent one-shot rule + trigger-time capture paragraph; 9.9: formula-pattern binding paragraph (trigger-step aliasing, first-match capture storage), anchored-BE weak-at-trace-death encoding, enum domain constraint |
| `docs/user/PROPERTIES.md` | changed | section 3 atoms table updated; section 12 intro + named-binds row rewritten for V2 (outside-in flow, inside-out barrier, output capture determinism); 11.6 witness-var example annotated: NOT superseded (pre-step variable capture) - the cross-sample class is, with the INEXPRESSIBLE.md pointer |
| `docs/user/MODEL_CHECKING.md` | changed | What-it-checks paragraph (tasks 5B/8B binding semantics), V17 bullet marked fully lifted, summary-table row updated |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | changed | inventory rows for every new/changed fn/type (same-commit rule); llm-budgets bumped (SRC 1899->1957, TEST 1577->1602); 4 stale rows removed (retired 5B gate tests + deleted helper + split matcher) |
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_8B.md` | changed | Task corrections: the six execution findings (three pre-existing SMT gaps, PSL evaluator weak-at-death gap, C usize::MAX latent, warning false-positive) + the C1/C5 SKIP decision |
| `INEXPRESSIBLE.md` (project root) | new | user-requested catalogue of properties/assumptions not expressible as RFS formulae - C1 (pre-step valuation gap, 4 failed variants, `prev()` proposal) + C5 (unbounded-history + guard-irreducible witness); the durable record behind the C1/C5 rewrite SKIP decision |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `examples/valid/56_formula_output_capture.rfs`, `57_formula_temporal_bind_use.rfs` | new | 8B.4-era discipline examples (output capture + next-body use; input capture + next-body use) - both FAIL with pinned CEs |
| `examples/valid/58_formula_cross_sample_correlation.rfs` | new | the flagship correlation: Evt(x,y) followed within 5 steps by Evt2(y,x) - pass-complete (512 states) |
| `examples/invalid/invalid_formula_inside_out_escape.rfs`, `invalid_formula_temporal_use_before_trigger.rfs`, `invalid_formula_cross_sample_type_mismatch.rfs` | new | the three negative controls with pinned diagnostics |
| `examples/invalid/invalid_formula_output_has_capture.rfs`, `invalid_formula_temporal_bind_use.rfs` | removed | now VALID under V2 - retired from the invalid corpus |
| `tests/backend_parity_test.rs` | changed | Pinned entries for 56/57 (session 1) + 58 (pass-complete, 512 states); pass/fail split 22/7 -> 23/7 |
| `tests/ref_mc_smt_test.rs` | changed | the seven-item 8B.6 parity pin list (task8b6_* tests) across ref exact + ref SMT + both generated SMT runtimes |
| `tests/smt_bounded_test.rs` | changed | 8B.5 capture legs (examples 56/57 + same-step correlation + until/BE with captures, both generated backends byte-identical) |
| `tests/psl_translation_test.rs` | changed | V2 semantics in the independent evaluator (first-match capture with rollback, trigger-time snapshots into next/obligation bodies, first-provider discipline) + weak-at-trace-death fix for BE deadlines past the trace end |
| `src/codegen/test_plan.rs`, `tests/codegen_test.rs`, `tests/info_format_test.rs` | changed | corpus-count pins (57->58 valid, 23->26 invalid) |
| `crates/examples/mc_walkthrough/captures/fail-rust.json` | changed | re-pinned capture after the monitor-size statistic parity fix (capture_bits now uses the establishing field's type width) |

## Changed functionality
- Formula-pattern binding is now CROSS-SAMPLE (V2): a name captured by an `input_is` atom at sample i is referenceable inside temporal-operator bodies the atom dominates; the use refers to the trigger-time value. The V1 co-evaluation gate that rejected exactly these forms is deleted.
- `output_has` patterns CAPTURE: a not-yet-bound named field takes the first matching output's value in emission order (the 8B.1 determinism rule); the atom's truth condition is unchanged by the capture.
- The degenerate same-name-different-group warning no longer fires for cross-sample constraints (barriered bindings).
- SMT-bounded mode: anchored `bounded_eventually[N]` obligations are weak at trace death (deadline-alive disjunct); enum payload fields are domain-constrained to their variant set (phantom-value exclusion); top-level implications with temporal consequents are one-shot (anchor {0}), matching exact mode.
- The independent PSL translation evaluator honors weak-at-trace-death for BE obligations (deadlines past the trace end are unconfirmable).

## Removed functionality
- The V1 co-evaluation gate's rejection of temporal uses of bound names (now legal outside-in).
- The `output_has` constrain-only validation error (unbound names now capture).
- Two invalid-corpus examples that became valid under V2.

## New functionality
- Cross-sample correlation properties: `input_is(Evt(Payload(x,y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y,x))))` validates and model-checks on all five surfaces (exact, smt-bounded ref, generated Rust/C SMT, generated exact test monitors).
- Per-trigger capture snapshots in exact-mode monitor states (Obligation/Delayed/Persistent) with configuration-key encoding.
- Carried captures in the generated exact test monitors (both backends, gcc -Wall clean).
- Trigger-step aliasing + first-match output capture storage in the SMT encoding (all four engines).
- The seven-item parity pin list (flagship PASS/FAIL, trace-death weak pair, sample-0 bind-dependent assumption error, on_error-step capture, enum-capture display, persistent-consequent pair, negative controls).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/ref_mc_smt_test.rs::task8b6_*` (7 tests) | new | the seven-item parity + pin list across ref exact + all three SMT engines |
| `tests/smt_bounded_test.rs::smt_bounded_task8b_temporal_captures`, `smt_bounded_task8b_full_class_captures` | new | 8B.5 generated-backend capture legs (byte-identical, gcc -Wall clean) |
| `src/lang/validator.rs` inline tests (task8b_*) | new | gate-deletion positive pins, inside-out negative pin, output-capture acceptance, cross-sample type identity, degenerate-warning barrier suppression |
| `src/mc/ref_mc.rs` inline tests (task8b_*) | new | per-trigger fresh snapshots, trigger-time value use, next-form one-step carry, persistent consequent, enum capture + key round-trip, sample-0 vacuity, first-match emission order |
| `tests/psl_translation_test.rs` evaluator | changed | V2 semantics + weak-at-trace-death (pre-existing gap fixed) |
| `src/lang/validator.rs::tests::task5b_output_has_unbound_name_names_8b`, `task5b_temporal_use_of_outer_bind_names_8b` | removed | the V1 gate they pinned is deleted |

## Tests run status

| Name | Status |
|---|---|
| `cargo build --features smt` | OK |
| `cargo test` (root, all integration suites) | OK - lib 345, backend_parity 12, codegen_test 60, info_format 38, dev_docs 9, docs_md 5, psl_translation 1, example_corpus + remaining suites all green |
| `cargo test --features smt --test ref_mc_smt_test` (35) | OK |
| `cargo test --features smt --test smt_bounded_test` (8) | OK |
| `cargo clippy --all-targets` | OK - 0 errors, no new warnings |
| `cargo fmt --check` | OK |
| `cargo test-generated-code` (1774) | OK |
| `rfs-dev inventory audit` | EXACT - SRC 1146 fns / 227 types, TEST 1254 fns / 35 types, zero per-file diffs |

## Found problems/issues/mismatches
- Three PRE-EXISTING SMT-mode gaps on HEAD, all fixed and parity-pinned by this task: (1) anchored `bounded_eventually[N]` obligations false-FAILED when their window crossed path death (no deadline-alive disjunct); (2) enum payload fields admitted PHANTOM values (width values naming no variant), dodging capture equalities and panicking the witness display; (3) top-level implications with temporal consequents were REACTIVE in SMT mode but ONE-SHOT in exact mode.
- A pre-existing gap in the independent PSL translation evaluator: BE deadlines clipped to the trace end CONFIRMED violations that are unconfirmable (weak at trace death) - exposed by example 58's seeded trace, fixed.
- A pre-existing latent gcc -Wall warning: the C renderer formatted an unbounded always' bound (usize::MAX) as a decimal literal overflowing `unsigned` - first exercised by the persistent-always specs, fixed with a horizon-only loop condition.
- The domain-constraint literal must be emitted only when N < 2^w: for power-of-two enums the literal N does not fit in the field width and truncates to 0 (`fld < 0` UNSAT -> vacuous PASS) - found while pinning, fixed in all four engines.
- 5B's degenerate cross-group warning false-positived on the flagship pattern (cross-sample constraint is not a same-sample degeneracy) - fixed with the barriered flag.

## Other important findings/information
- The C1/C5 witness-var rewrite was decided AGAINST at execution: both witnesses capture pre-step VARIABLE values (or unbounded-history facts) that payload-only trigger-time binding cannot express; the analysis + `prev(expr)` extension proposal live in `INEXPRESSIBLE.md` (project root) as the durable input for future language-design decisions.
- The generated exact test-monitor legs for the parity list ride on corpus examples 56/57/58 via backend_parity_test + the generated-code suite; the non-example shapes (dead-path pair, on_error capture, enum capture, persistent pair) are pinned across ref exact + all three SMT engines.
- Witness payload values in FAIL outputs are solver-model-dependent (in-process z3 4.8 vs generated z3 5.3 pick different models); pins therefore assert exit parity + the deterministic summary fragments, per the task 3D exit-only convention.

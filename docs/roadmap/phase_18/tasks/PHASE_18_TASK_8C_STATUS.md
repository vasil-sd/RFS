# Phase 18, Task 8C - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8C.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| (none) | all work landed in existing files |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/lang/ir.rs` | changed | 8C.1: `Expr::ValueAt { time, inner }` + `enum ValueAtTime { Now, Prev, Trigger, TriggerPrev }` (all four variants - task 8D needs no IR change); hand-rolled JSON both directions (additive variant, non-breaking); printer round-trip |
| `src/lang/parser.rs` | changed | 8C.1: `value_at(now\|prev, expr)` parse rule + keyword; `trigger`/`trigger_prev` do not parse yet (8D) |
| `src/lang/validator.rs` | changed | 8C.1: typing arm (`value_at(time,e)` has `e`'s type), no-nesting structural check, formula-position restriction (rejected in guards/sets/inits/emit args via `expr_uses_value_at`); `expr_uses_value_at_prev` vacuity walker; four inline pins |
| `src/mc/smt_plan.rs` | changed | 8C.2: `Se::ValueAtPrev` conversion (inner's var refs pointed at step i-1 - a plain index, no carry/quantifiers); `now` desugars to the bare expr; `has_prev` flag via `formula_has_unshifted_prev` (a prev under `next` is shifted, not unshifted-at-the-anchor) |
| `src/mc/ref_mc_smt.rs` | changed | 8C.2: `se_to_z3` ValueAtPrev arm renders the inner against step-1's var/state arrays; universal anchor loop starts at `lo = if has_prev {1} else {0}` (anchor-0 drop) |
| `src/mc/smt_emit.rs` | changed | 8C.2: both emitters render ValueAtPrev as a named constant at the designated step (FieldAt pattern); emit `PROP_HAS_PREV` + `ASSUME_HAS_PREV` tables; removed dead `sf_uses_next` (clippy) |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | changed | 8C.2: generated SMT runtimes - the always-kind anchor loop + the assumption per-sample assertion start at `lo` for prev-bearing formulas (mirrors the in-process ref engine); gcc -Wall clean |
| `src/mc/ref_mc.rs`, `src/mc/ref_mc_exact.rs` | changed | 8C.3: exact-mode monitor carries the previous sample's var valuation (`prev_state`/`prev_vars`, saturating to the initial config at sample 0); first-step skip for prev-bearing formulas; `neutral_val` + `sig_uses_prev` helpers |
| `src/codegen/backends/rust/fsm.rs`, `src/codegen/backends/c/fsm.rs` | changed | 8C.3: generated `Sample`/`rfs_sample_t` carry `prev_state`/`prev_vars`; `signal_expr_ctx` prev accessors; **C fused path gained the prev accessors** (a bind-bearing signal with value_at(prev) failed codegen without them); **C production `rfs_commit` prev_vars fixed from post-step (`s.vars`) to pre-step (`f->vars`)** |
| `src/codegen/backends/rust/test.rs`, `src/codegen/backends/c/test.rs` | changed | 8C.3: generated test-harness invariant loops thread the previous sample's valuation (Rust required-fields + C positional initializers) |
| `src/codegen/monitor.rs` | changed | 8C.3: shared monitor compiler - `sig_uses_prev` + `RangeCheck.has_prev` (the anchor-0 drop flag) |
| `src/codegen/test_plan.rs`, `tests/common/prod_driver.rs` | changed | corpus-count pin 58->59; generated Sample initializers gain prev fields + the probe loop threads prev |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/SEMANTICS.md` | changed | new 5.6 `value_at(time, expr)` subsection (semantics table for all four designators, no-nesting + temporal-free restrictions, the sample-0 vacuity rules per enclosing construct); 9.9 SMT encoding note (step-i-1 var references, no carry; anchor-0 drop + BE disjunct-0 omission) |
| `docs/user/PROPERTIES.md` | changed | section 4 operator entry for `value_at(now/prev)` (expression-level, distinct from the temporal operators); new 11.8 worked walkthrough on raft_election_log's C1 invariant with the sample-0 vacuity + pre-step-referent subtleties |
| `docs/user/MODEL_CHECKING.md` | changed | SMT-bounded what-it-checks paragraph (value_at support + anchor-0 drop); summary-table row (exact carried-valuation vs smt step-i-1 references, five-surface parity) |
| `INEXPRESSIBLE.md` (project root) | changed | C1 row marked RESOLVED/expressible - points at task 8C, records the native `idx > value_at(prev, last_log_index)` form and the witness retirement |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | changed | inventory rows for every new fn/type/test (same-commit rule); llm-budgets bumped (SRC 1957->1970, TEST 1602->1615); stale `sf_uses_next` row removed |
| `A_P_CLASSIFICATION.md` (project root) | changed | the P2-output-triggered `append_advanced` citation annotated as retired by task 8C (the witness var is deleted) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `examples/valid/59_value_at_prev.rfs` | new | the corpus prev-demo: a counter that advances by exactly one from its pre-step value on every increment, stated natively with `value_at(prev, count)` - pass-complete under exact + smt-bounded |
| `crates/examples/raft_election_log/{pass,fail,fixed}.rfs` | changed | the `append_advanced` witness var + both set-actions deleted; the append invariant stated natively as `idx > value_at(prev, last_log_index)`; header comments updated |
| `crates/examples/raft_election_log/captures/*` | changed | all captures re-pinned (state space halved 8064->4096 with the witness gone) |
| `crates/examples/raft_election_log/README.md` | changed | witness mentions replaced with the native value_at(prev) description |
| `tests/ref_mc_smt_test.rs` | changed | four five-surface parity pins: prev PASS (sample-0 vacuity), prev FAIL, now identity, next(prev) shifted-not-vacuous |
| `tests/smt_bounded_test.rs` | changed | generated-backend leg for example 59 (both SMT backends byte-identical, pass-within-bound) |
| `tests/backend_parity_test.rs` | changed | example 59 exact-mode pin (pass-complete, 256 states); pass/fail split 23/7 -> 24/7 |
| `tests/codegen_test.rs` | changed | no_std sweep corpus count 58->59 |
| `tests/psl_translation_test.rs` | changed | the independent evaluator's `eval_expr` gains a ValueAt arm (now = bare; prev/trigger read the adjacent sample via pointer-located index) - no PSL spec exercises it yet, so it only needs to be well-defined |

## Changed functionality
- `value_at(now, expr)` / `value_at(prev, expr)` parse, validate, and model-check with identical verdicts across all five surfaces (exact ref, smt-bounded ref, generated Rust SMT, generated C SMT, generated exact test monitors).
- The sample-0 vacuity rules are pinned: a prev-bearing universal check drops anchor 0; a BE body disjunct at absolute sample 0 is omitted; `next (value_at(prev, e))` is shifted (never vacuous at the top-level anchor) and reads the pre-step value.
- The raft_election_log `append_advanced` witness is retired - the C1 invariant is native (`idx > value_at(prev, last_log_index)`); all captures re-pinned.

## Removed functionality
- The `append_advanced` witness variable and its two set-actions in all three raft_election_log variants.
- The dead `sf_uses_next` emitter helper (clippy dead-code).

## New functionality
- The `value_at(time, expr)` expression operator with the `now` and `prev` designators (the IR carries all four; `trigger`/`trigger_prev` are task 8D).
- A corpus demo of the operator (`examples/valid/59_value_at_prev.rfs`).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/ref_mc_smt_test.rs::task8c_value_at_prev_pass_vacuity` / `_fail` / `_now_identity` / `task8c_next_prev_identity` | new | the four five-surface parity pins (PASS vacuity, FAIL pre-step read, now identity, next(prev) shifted) |
| `tests/smt_bounded_test.rs::smt_bounded_task8c_value_at_prev_corpus` | new | example 59 under both generated SMT backends (byte-identical, pass-within-bound) |
| `src/lang/validator.rs` inline tests (task8c_*) | pre-existing | typing + no-nesting + trigger-not-parseable + formula-position-rejection pins (landed with the validator work before this session's close-out) |

## Tests run status

| Name | Status |
|---|---|
| `cargo build --features smt` | OK |
| `cargo test` (root, all integration suites) | OK - lib 349, backend_parity 12, codegen_test 60, dev_docs 9, example_projects 67 (incl. the re-pinned raft_election_log leg), all green |
| `cargo test --features smt --test ref_mc_smt_test` (39) | OK - incl. the four new value_at pins |
| `cargo test --features smt --test smt_bounded_test` (9) | OK - incl. the example-59 corpus leg |
| `cargo test --features smt` (ref_mc_sweep/diff/diag) | OK |
| `cargo clippy --all-targets` | OK - 0 errors, no new warnings (dead `sf_uses_next` removed) |
| `cargo fmt --check` | OK |
| `cargo test-generated-code` (1783) | OK - incl. example 59's module |
| `rfs-dev inventory audit` | EXACT - SRC 1153 fns / 228 types, TEST 1263 fns / 35 types, zero per-file diffs |

## Found problems/issues/mismatches
- **C fused-path prev accessors missing (codegen error).** A bind-bearing signal containing `value_at(prev, ...)` failed C codegen with "value_at(prev) rendered without prev accessors": the plain `VarExpr` arm set up `prev_names` but the FUSED entry (used when a signal has a bind-bearing `input_is`) did not. Fixed by adding the prev-accessor setup to the C fused entry, mirroring the Rust fused path.
- **Generated SMT backends did not drop anchor 0 for prev-bearing universals.** The in-process ref engine starts the universal anchor loop at `lo = if has_prev {1} else {0}`, but the generated Rust/C SMT runtimes started unconditionally at 0 - so a prev-bearing property false-FAILED at sample 0 (reading a saturating prev) where the ref engine correctly passed. Caught by the new sample-0 vacuity pin. Fixed by emitting `PROP_HAS_PREV`/`ASSUME_HAS_PREV` and starting both the always-kind loop and the assumption assertion at `lo` in both generated backends.
- **C production `rfs_commit` read prev_vars from the POST-step valuation.** The sample's `prev_vars` was set to `s.vars` (= `*new_vars`, the post-step vars) instead of the pre-step `f->vars`. So C's `value_at(prev, var)` returned the already-updated value - exactly the C1 failure mode - making the append property false-fail and the generated C test report "positive sequence made no progress" where Rust passed. Fixed to `f->vars` (still the old valuation at that point in `rfs_commit`).
- **Corpus-count pins drifted** with the new example 59: test_plan (58->59), codegen_test no_std sweep (58->59), backend_parity pass/fail split (23/7 -> 24/7). All updated.

## Other important findings/information
- The five-surface parity convention from task 8B applies: FAIL witnesses are solver-model-dependent across z3 versions, so the SMT pins assert exit parity + deterministic summary fragments; PASS outputs byte-compare.
- Training non-fencing re-verified at execution: no `raft_election_log`/`append_advanced`/`last_log_index` match in any `training/<cat>/rfs_training.jsonl` or snippet, so NO snippet/aggregate regeneration was needed (the 8B task file's "4 categories" claim was an overestimate).
- BUILD.md's root-package test-count paragraph is pre-existingly stale (it reads "247 lib" vs the actual 349; not updated across recent Phase 18 tasks) - out of task 8C's affected-docs scope, deferred to the phase close-out (task 10).

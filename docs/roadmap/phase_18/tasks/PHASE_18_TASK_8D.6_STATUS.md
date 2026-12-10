# Phase 18, Task 8D.6 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8D.6.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| `tests/value_at_prev_test.rs` | the comprehensive value_at(prev/now) pattern-class suite (22 tests): PASS patterns (bit-counter increment, bool rising edge, enum self-loop, now-identity vs bare expr, next net-shift-0 tautology, sample-0 vacuity, two-var correlation, bitwise invariant, prev-read comparison, bounded_eventually body, until body, output-anchored check, assumption pruning, implication anchor-0 drop), FAIL patterns (increment-by-two with CE confirmation through verify_counterexample, now-vs-prev distinguishing fail, edge-via-wrong-input fail) and validator negative controls (nested value_at, guard, assignment, initializer, emit argument) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/mc/ref_mc_fuzz.rs` | changed | site 1: `step_fsm` threads the pre-step configuration into the fuzz sample (`prev_state: Some(fsm.state), prev_vars: Some(fsm.vars.clone())` at sample construction - before they are updated); the "fuzz mode does not thread" comment deleted; sample 0 stays None (no previous sample) |
| `tests/common/prod_driver.rs` | changed | site 2: the C probe section threads `prev_st`/`prev_v` from the trace's initial configuration into s0 and every step sample, updating after each step (word for word the Rust driver and the c/test.rs invariant templates); site 3: the C sample-level driver saturates prev to `(prev, v)` like its Rust twin - the two twins now agree on what prev is |
| `src/codegen/backends/c/mc.rs` | changed | site 4: `liv_sample_at` zero-fills the struct first (`*out = (rfs_sample_t){0};`) then sets prev to the source configuration for pos > 0 - removes the uninitialized-stack-struct read (UB); pos 0's zero fill IS the neutral valuation, word for word the Rust lasso replay |
| `src/mc/ref_mc.rs` | changed | site 5: `step_trace` carries `prev_state`/`prev_vars` into every replayed CE sample (sample 0 unchanged) and `verify_deadlock` threads the source configuration into the assumption-pruning successor sample; new inline pin `step_trace_threads_prev_valuation`. Site 6 (found while writing the suite, correction 8D.6.6): the simple-implication arm of `compile_check` hardcoded `has_prev: false` - a prev directly in the antecedent or consequent kept anchor 0 active and false-failed at step 0 on the neutral read; now computed as `sig_uses_prev(&l) || sig_uses_prev(&r)` like the And/Or arms |
| `src/cli/info_format/ebnf_grammar.rs` | changed | the grammar model gains the `value_at(now\|prev, expr)` primary-expression rule with now/prev terminals (the committed model predated 8C's keywords - closes the stale-grammar-model cluster) |
| `src/cli/info_format/mod.rs` | changed | the spec-json model gains the value_at expr variant (time enum now/prev + inner expr ref) |
| `ide/textmate/rfs.json` | changed | the TextMate grammar matches `value_at` (support.function.sample) and `now`/`prev` (keyword.other.sample) - IDE keyword-coverage test green again |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/roadmap/phase_18/PHASE_18_PLAN.md` | changed | plan-corrections row for 8D.6 (same-commit rule) |
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_8D.6.md` | new | the task file itself + its correction row recording the sixth surface (implication has_prev) and the new suite |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | changed | the committed spec-json schema gains the value_at variant (time enum now/prev + expr) so the CI schema-validation covers 8C's IR node |

## Changed functionality
- `value_at(prev, …)` evaluates against the true previous sample's post-step valuation on EVERY exact-mode surface: ref fuzz engine, C production-driver probe, C sample-level driver, C SMT-bounded lasso-witness explanation, CE-verification replay, deadlock-CE assumption pruning. The two observed divergences (ref-fuzz false violation at step 2 of `59_value_at_prev.rfs`; rust/c driver probe disagreement M2 OK vs M2 FAIL) are closed.
- A prev directly in the antecedent or consequent of a simple implication now drops anchor 0 (`has_prev` computed over both sides) - previously such a property false-failed at step 0 whenever the neutral read (first enum variant / zero / false) made the antecedent true and the consequent an `input_is`.

## Removed functionality
- The "fuzz mode does not thread the previous valuation" behavior (ref fuzz now threads prev like every other exact-mode surface).
- The uninitialized-stack-struct read in the C lasso-witness explanation (UB removed by the zero-fill).

## New functionality
- A comprehensive value_at(prev/now) pattern-class suite pinning the operator's semantics across PASS / FAIL / validator-rejection classes, including CE confirmation of a prev-bearing violation through `verify_counterexample`.
- Grammar-model coverage of `value_at(now|prev)` in the EBNF model, the spec-json schema/model, and the TextMate grammar (the stale-grammar-model cluster closed).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/value_at_prev_test.rs` (22 tests) | new | the pattern-class suite above - the durable pin for every fixed surface (latent sites 3/4/5 included via the CE-confirmation and assumption-pruning legs) |
| `src/mc/ref_mc.rs` inline test `step_trace_threads_prev_valuation` | new | a two-step trace replayed through step_trace has samples[1].prev_vars equal to the initial vars and samples[1].prev_state equal to the initial state |
| `tests/prod_parity_test.rs`, `tests/ref_mc_fuzz_test.rs` | verify-only | the suites ARE the pins - both go green on `59_value_at_prev.rfs` with no change (production_drivers_byte_identical_all_valid_examples; fuzz_default_flags_byte_parity + fuzz_flag_combinations_byte_parity) |

## Tests run status

| Name | Status |
|---|---|
| `cargo build --workspace` | OK |
| `cargo test --workspace --no-fail-fast` (72 binaries) | OK - all green: value_at_prev_test 22/22, ref_mc_fuzz_test 3/3, prod_parity_test 1/1, info_format_test 38/38 (the four stale-grammar-model failures fixed), utils_test 38/38 (IDE keyword coverage green), frontend_test 114/114 |
| `cargo test --features smt --test ref_mc_smt_test` (39) | OK - after removing the stray PROP_HAS_TRIGGER_PREV fragment (see Found problems) |
| `cargo test --features smt --test smt_bounded_test` (9) | OK - same fix |
| `cargo test --workspace --features smt --no-fail-fast` (72 binaries) | OK - all green |
| `cargo test --test diagram_render_parity_test` (13) | OK - after the session's mmdc/puppeteer environment repair (see Other findings) |
| `cargo clippy --all-targets` | OK - 0 errors, documented warning baseline unchanged |
| `cargo fmt --check` | OK |

## Found problems/issues/mismatches
- **Stray Task-8D fragment in the generated C SMT template (found at this session's verification, fixed before close-out).** The 8D.6 commit carried one line of task 8D's uncommitted WIP into `c/mc.rs`: `if (PROP_HAS_TRIGGER_PREV[p]) continue;` inside the one-shot-BE arm of the generated `run_smt`, with no declaration or emission of `PROP_HAS_TRIGGER_PREV` anywhere on master (that array belongs to 8D's SMT subtask). Every generated C SMT binary failed gcc with `'PROP_HAS_TRIGGER_PREV' undeclared` - ref_mc_smt_test 32 failures + smt_bounded_test 9 failures under `--features smt`. It was invisible at the original close-out because that verification ran plain `cargo test --workspace` (no `--features smt`), which never compiles the generated C SMT runtime. Fixed by deleting the stray comment + line: this restores byte-identical generated C for every current spec (none uses value_at(trigger, …) yet - the parser does not accept the keywords), and the line returns with 8D's SMT subtask together with the array emission.
- **The coap_retransmit exact-mode OOM did NOT reproduce** in this container's full-suite runs. It is the reason that example was quarantined on the `temp_phase18_task_8D` branch (see its DBG.md: glibc allocator returns NULL for a 12 KB request with no failing syscall, ~38 min into `rfs mc-ref fail.rfs`, RSS ~1 GB of a 96 GiB cgroup). Environment/memory-pressure dependent, not deterministic - recorded for the future investigation task; the example stays in the suite on master.

## Other important findings/information
- The site-6 implication has_prev gap was invisible to the corpus: `59_value_at_prev.rfs` anchors its prev read under `input_is(Inc)`, which is false at sample 0, so the stale anchor never fired; only a prev in the antecedent of a simple implication with initial state = first variant (= the neutral read) exposes it.
- Session environment repairs (not code): mmdc 12.2.0 installed npm-globally under `/opt/unsloth-studio-app/node/bin` (not on the default PATH - export it or set RFS_MERMAID); chrome-headless-shell 158.0.8127.88 added to the persistent `/workspace/host/.cache/puppeteer` cache (direct zip download + python3 zipfile extraction - no `unzip` in this env, and npm's allow-scripts policy blocks puppeteer's postinstall downloader); the eight chrome shared libraries (libnspr4, libnss3, libatk1.0-0t64, libatk-bridge2.0-0t64, libxcomposite1, libxdamage1, libatspi2.0-0t64) extracted from debs into `/usr/lib/x86_64-linux-gnu` via `apt-get download` + `dpkg -x` because the container's apt state is broken by pre-existing libc6-dbg/libdebuginfod version mismatches (`apt install` refuses to resolve).
- The `temp_phase18_task_8D` branch carries a near-complete 8D.1+8D.2+8D.3 implementation (parser/validator scoping, SMT anchor-step rendering + vacuity, exact-mode trigger snapshots + generated monitors) plus the coap_retransmit quarantine - analyzed as hints for the 8D subtask split, NOT as a ready solution: its `mon_key_node`/`mon_from_key` trig-word push/read asymmetry (always pushed, read only when pending) corrupts monitor reconstruction from a key for non-pending obligations with sibling nodes, and its regenerated captures show exact-mode state-count drift on eight trigger-free specs (e.g. tcp_full_states 30 -> 37 states) that must be root-caused before any branch capture is trusted.

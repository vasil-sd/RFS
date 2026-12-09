# Phase 18, Task 8D.6 - Fix the exact-mode `value_at(prev)` divergence

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Inserted into task 8D's execution at the user's request (2026-12-04):
> before 8D.3 (the exact-mode trigger half) starts, the PRE-EXISTING exact-mode
> divergence that 8C left behind must be closed, so that 8D.3's five-surface parity is
> verified against a fully green baseline instead of an inherited red one.

## Goal
Close every exact-mode surface where `value_at(prev, …)` is mis-evaluated because the
previous sample's valuation is not threaded into the sample the monitor sees. Task 8C
landed the operator with the reference exact BFS (`ref_mc_exact.rs`) and the generated
production runtimes (`{rust,c}/fsm.rs` `rfs_commit`) threading prev correctly, but FIVE
other exact-mode surfaces were left reading a zero-filled or uninitialized previous
valuation - two of them observable today as cross-backend divergences on the 8C corpus
demo `examples/valid/59_value_at_prev.rfs`, three latent (unreachable by the current
corpus, wrong the moment a spec exercises them). Fix all five; the two observed parity
suites go green; no other test moves.

## Context

### The semantics being broken (8C's rule, quoted from `ref_mc.rs`)
`value_at(prev, e)` evaluates `e` against the PREVIOUS sample's post-step valuation (= the
current sample's pre-step valuation). At sample 0 there is no previous sample - the
reference is VACUOUS and the enclosing construct handles it (universal checks drop anchor
0 via their `idx >= 1` guard / anchor-0 exclusion), so the evaluator renders a NEUTRAL
value of the inner's type (`neutral_val`: bit -> 0, bool -> false, enum -> first variant)
to keep the term well-typed. Every surface that steps a monitor at sample k > 0 MUST
carry the pre-step configuration in the sample; any surface that leaves it absent makes
`value_at(prev, e)` silently read zero/false/first-variant at EVERY step - which is
exactly "the value two steps ago" for a monotonically advancing counter, and produces a
false FAIL at step 2 of `59_value_at_prev.rfs` (`count == value_at(prev, count) + 1`
becomes `i == 0 + 1`: true at i = 1, false at i = 2).

### The five broken surfaces (all verified live during diagnosis)
1. **ref fuzz engine** - `src/mc/ref_mc_fuzz.rs::step_fsm` (~line 198): builds the step
   sample with `prev_state: None, prev_vars: None` and a comment "fuzz mode does not
   thread the previous valuation". Consequence: in ref fuzz runs `value_at(prev, e)` is
   the neutral value at every step. OBSERVED: `ref_mc_fuzz_test::fuzz_default_flags_byte_parity`
   and `::fuzz_flag_combinations_byte_parity` fail on `59_value_at_prev.rfs` - ref reports
   `run 0 property violation: advances_by_one / violation step: 2 / vars at violation step:
   Vars { count: 2 }` while BOTH generated fuzz binaries (which drive `fsm_step` ->
   `rfs_commit`, which threads prev) report the clean summary
   `model-check summary: runs=20 bound=5 completed=20 unexpected=0 assumption_stops=0 property_violations=0`.
   The generated runtimes are RIGHT; ref is wrong. Fix: thread the pre-step configuration
   - at sample construction time `fsm.state`/`fsm.vars` are still the old valuation (they
   are updated at the end of `step_fsm`), so `prev_state: Some(fsm.state),
   prev_vars: Some(fsm.vars.clone())` mirrors `rfs_commit` word for word. Sample 0 stays
   None (no previous sample - unchanged).
2. **C production-driver probe section** - `tests/common/prod_driver.rs` (~lines 649/653):
   the post-run probe replays the committed trace through FRESH property monitors, but
   constructs `rfs_sample_t` with only SIX of its eight fields:
   `rfs_sample_t s0 = { 0, 0, 0, f.trace.initial_state, f.trace.initial_state, f.trace.initial_vars };`
   and `rfs_sample_t s = { &st->input, st->outputs, st->n_outputs, st->from, st->to, st->vars };`.
   C zero-fills the missing `prev_state`/`prev_vars`, so the probe reads
   `value_at(prev, count)` as 0 at every step. OBSERVED: `prod_parity_test::production_drivers_byte_identical_all_valid_examples`
   fails on `59_value_at_prev.rfs` - the RUST driver's probe (which threads
   `prev_st`/`prev_v` exactly like the invariant-check templates in `c/test.rs`) prints
   `M2 OK`, the C driver's prints `M2 FAIL advances_by_one step=2 trig=-1`. Fix: thread
   `state_t prev_st = f.trace.initial_state; vars_t prev_v = f.trace.initial_vars;` and
   pass both into every probe sample, updating `prev_st = st->to; prev_v = st->vars;`
   after each step - the identical pattern the Rust driver and the `c/test.rs`
   invariant templates already use.
3. **C sample-level driver** - `tests/common/prod_driver.rs` (~line 910): the raw-sample-line
   driver builds `rfs_sample_t s = { 0, 0, 0, prev, st, v };` - again six fields, prev
   zero-filled. The RUST twin of this driver SATURATES prev to `(prev_state, current vars)`
   with a documented comment ("no spec driven by this sample-level driver uses
   value_at(prev), so the carried valuation is never read; it only needs to be a
   well-formed Vars to compile"). Latent today (specs 43/44/45 carry no value_at), but the
   two twins disagree on what prev IS - fix by mirroring the Rust saturation:
   `{ 0, 0, 0, prev, st, v, prev, v }`.
4. **C SMT-bounded lasso-witness explanation** - `src/codegen/backends/c/mc.rs::liv_sample_at`
   (~line 1390): rebuilds the sample at each witness position but NEVER sets
   `prev_state`/`prev_vars`; its callers declare `rfs_sample_t s;` UNINITIALIZED on the
   stack (the two explanation loops ~lines 1820/1832). Any leaf containing
   `value_at(prev, …)` evaluated during a lasso-witness explanation reads STACK GARBAGE -
   undefined behavior plus a wrong explanation. Latent today (no corpus liveness property
   contains value_at(prev); `59_value_at_prev.rfs` is pure safety and never reaches the
   explanation path). Fix: zero the whole struct at the top of `liv_sample_at`
   (`*out = (rfs_sample_t){0};`) then set prev per branch - pos 0 keeps the zero fill,
   which IS the neutral valuation (bit -> 0, bool -> false, enum -> first variant = index
   0: word for word `neutral_val`); pos > 0 sets `out->prev_state = node->state;
   out->prev_vars = node->vars;` - the source configuration, exactly what the Rust lasso
   replay (`ref_mc_exact.rs::sample_at`, ~line 1251) threads.
5. **CE verification replay + deadlock-CE pruning** - `src/mc/ref_mc.rs`: two sites in the
   counterexample-verification API (`verify_counterexample` and its helpers).
   (a) `step_trace` (~lines 3947-4011) replays a generated engine's CE trace into samples
   with `prev_state: None, prev_vars: None`; `property_confirms_at` and `verify_lasso`
   then step monitors / evaluate leaves over those samples - so a VALID CE for a failing
   value_at(prev) property would not confirm (the monitor sees neutral zeros instead of
   the real previous valuations) and ref would reject the generated engine's own witness.
   Fix: when pushing each replayed sample, `state`/`vars` are still the pre-step values
   (updated after the push), so set `prev_state: Some(state), prev_vars: Some(vars.clone())`;
   sample 0 stays None. (b) The deadlock-CE check (~line 4530) steps ASSUMPTION monitors
   over a successor sample built with prev = None; an assumption containing
   value_at(prev) would be pruned on the neutral reading instead of the real one. Fix:
   `prev_state: Some(si), prev_vars: Some(vals.clone())` (the source configuration).

### The surfaces that are ALREADY correct (verified - do not touch)
- `ref_mc_exact.rs`: the main exact BFS threads prev at every successor site (~lines 501,
  912, 1256, 1496); sample-0 sites correctly use None.
- `{rust,c}/fsm.rs` generated production runtimes: `fsm_new` saturates prev to the initial
  configuration at sample 0; `rfs_commit` sets `prev = (s.from, f->vars)` - the pre-step
  valuation, read before `f->vars` is updated.
- `c/test.rs` invariant-check templates: thread `prev_st`/`prev_v` per step.
- `c/mc.rs` SMT-bounded search (`mc_step_successor`, the leaf-evaluation site ~line 1335,
  the position-0 label site ~line 1590): all set prev explicitly.
- The validator REJECTS value_at in variable initializers, transition guards, set
  assignments and emit arguments - so every `EvalCtx { prev_state: None, … }` built for
  those evaluations is unreachable by a prev-bearing expression and needs no change.

### Out of scope (other red tests on the same baseline - NOT this task)
- The stale IDE-grammar model / spec-json walker failures (`info_format_test` x4,
  `utils_test::ide_grammar_valid_json_and_covers_all_keywords`): the committed grammar
  model predates 8C's `now`/`value_at` keywords. That is a docs-model sync, handled by
  8D.5's docs sweep (or its own correction task) - not an exact-mode divergence.
- The mmdc/puppeteer environment failures (`diagram_render_parity_test` x1,
  `utils_test` x2): the known TOOLCHAIN.md §4 sandbox gap, unrelated to model checking.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8C. | `value_at(now/prev, expr)` | the operator this task repairs: its corpus demo `59_value_at_prev.rfs` is the live repro for both observed divergences, and its carried-previous-sample design (Sample.prev_state/prev_vars + neutral-at-sample-0) is the contract every fixed surface must honor |
| 8D. | `value_at(trigger/trigger_prev, expr)` | parent task; this correction runs BETWEEN 8D.2 and 8D.3 so the expensive half starts on a green baseline |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.3-8D.5 | exact-mode trigger half, demo, docs | run after this task; their five-surface parity verification no longer has to isolate inherited red from new red |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/mc/ref_mc_fuzz.rs` | change | step_fsm threads the pre-step configuration into the sample (site 1) |
| `tests/common/prod_driver.rs` | change | C probe section threads prev_st/prev_v (site 2); C sample-level driver mirrors the Rust saturation (site 3) |
| `src/codegen/backends/c/mc.rs` | change | liv_sample_at zero-fills the struct and sets prev per branch (site 4) |
| `src/mc/ref_mc.rs` | change | step_trace threads prev into replayed CE samples; deadlock-CE check threads the source configuration (site 5a/5b); one inline regression pin for step_trace threading |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/roadmap/phase_18/PHASE_18_PLAN.md` | change | plan-corrections row for 8D.6 (same-commit rule) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/prod_parity_test.rs` | verify-only | goes green on `59_value_at_prev.rfs` (no change - the suite IS the pin) |
| `tests/ref_mc_fuzz_test.rs` | verify-only | both fuzz parity tests go green (no change - the suites ARE the pins) |
| `src/mc/ref_mc.rs` (inline tests) | change | one new pin: step_trace carries the pre-step valuation into every replayed sample |
| `tests/value_at_prev_test.rs` | new | comprehensive value_at(prev/now) pattern-class suite (22 tests): PASS patterns (bit-counter increment, bool rising edge, enum self-loop, now-identity vs bare expr, next net-shift-0 tautology, sample-0 vacuity, two-var correlation, bitwise invariant, prev-read comparison, bounded_eventually body, until body, output-anchored check, assumption pruning, implication anchor-0 drop), FAIL patterns (increment-by-two with CE confirmation through verify_counterexample, now-vs-prev distinguishing fail, edge-via-wrong-input fail) and validator negative controls (nested value_at, guard, assignment, initializer, emit argument) |

## Planned actions

### 8D.6.1 - Thread prev in the ref fuzz engine (site 1)
`step_fsm`: `prev_state: Some(fsm.state), prev_vars: Some(fsm.vars.clone())` with a comment
citing this task; delete the "fuzz mode does not thread" comment. Rationale: kills both
observed fuzz divergences at the source.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc_fuzz.rs` | change | the one-sample-construction fix |

### 8D.6.2 - Thread prev in the C test-harness drivers (sites 2+3)
C probe section: declare `prev_st`/`prev_v` from the trace's initial configuration, pass
them into s0 and every step sample, update after each step (mirror the Rust driver and
the c/test.rs invariant templates). C sample-level driver: saturate prev to
`(prev, v)` like its Rust twin. Rationale: kills the observed rust/c driver divergence;
keeps the two sample-level twins agreeing on what prev is.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/common/prod_driver.rs` | change | both C driver templates |

### 8D.6.3 - Set prev in the C lasso-witness explanation (site 4)
`liv_sample_at`: `*out = (rfs_sample_t){0};` first; pos 0 keeps the zero fill (= neutral);
pos > 0 sets prev to the source node's configuration. Rationale: removes the uninitialized
read (UB) and makes the C explanation match the Rust lasso replay word for word.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/c/mc.rs` | change | liv_sample_at only - gcc -Wall clean, no other generated byte moves (the function body is the only text change) |

### 8D.6.4 - Thread prev in CE verification (site 5) + regression pin
`step_trace`: every pushed sample carries `prev_state: Some(state), prev_vars:
Some(vars.clone())` (sample 0 unchanged). Deadlock-CE check: the successor sample carries
`prev_state: Some(si), prev_vars: Some(vals.clone())`. New inline test in ref_mc.rs's
tests module: a two-step trace replayed through step_trace has samples[1].prev_vars equal
to the initial vars and samples[1].prev_state equal to the initial state. Rationale:
ref must confirm the generated engines' own value_at(prev) witnesses, not reject them on
a neutral reading.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | step_trace + deadlock-CE site + the inline pin |

### 8D.6.5 - Verification
Run the three cluster-B tests to green, then the FULL suite with --no-fail-fast: exactly
the pre-existing Cluster A (grammar model) and Cluster C (mmdc environment) failures may
remain; nothing else moves. Rationale: the fix is behavior-changing only for specs that
contain value_at(prev) - the corpus has exactly one such spec (59), so any other test
moving is a regression.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (none) | verify-only | prod_parity_test, ref_mc_fuzz_test, full suite |

## Task deliverables
- `value_at(prev, …)` evaluates against the true previous sample's post-step valuation on
  EVERY exact-mode surface: ref exact BFS, ref fuzz, CE verification replay, deadlock-CE
  pruning, both generated production runtimes, both C test-harness drivers, the C
  lasso-witness explanation.
- The two observed divergences closed: `production_drivers_byte_identical_all_valid_examples`
  and both `ref_mc_fuzz_test` parity tests green on `59_value_at_prev.rfs`.
- No uninitialized read remains in generated C (`liv_sample_at` zero-fills).

## Task exit criteria
- [ ] `cargo test --features smt --test prod_parity_test` green (the rust/c driver stdout is byte-identical on every valid example, incl. 59).
- [ ] `cargo test --features smt --test ref_mc_fuzz_test` green (ref fuzz == both generated fuzz binaries on every eligible example + random specs).
- [ ] Full suite: only the pre-existing Cluster A (stale grammar model) and Cluster C (mmdc environment) failures remain; zero new failures.
- [ ] The new step_trace threading pin passes; gcc -Wall clean on the regenerated C artifacts.

## Non-goals
- No change to 8C's semantics (prev = previous sample's post-step valuation; vacuous at
  sample 0; neutral rendering when unthreaded stays the evaluator's contract for sample 0
  only).
- No trigger/trigger_prev work (that is 8D.3 - this task deliberately does not touch the
  `ValueAtTime::Trigger | TriggerPrev` arms).
- No IDE-grammar-model or spec-json-walker sync (Cluster A - 8D.5's docs sweep or its own
correction task).
- No mmdc/puppeteer environment repair (Cluster C - TOOLCHAIN.md §4).
- No new corpus examples: the latent sites (3, 4, 5) are verified by construction
  (word-for-word mirrors of the reference renderings) + full-suite no-regression; corpus
  coverage for liveness+prev and CE-verification+prev arrives with 8D.4's demo work if at
  all.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| 8D.6.6 | Sixth broken surface found while writing the comprehensive value_at(prev/now) test suite: the SIMPLE-IMPLICATION arm of `compile_check` in `ref_mc.rs` hardcoded `has_prev: false` for `Mon::Check { expr: Sig::Implies(l, r), .. }`, on the (wrong) assumption that a prev inside either side would sit under a temporal operator with its own node. A prev can sit DIRECTLY in the antecedent or consequent (`always (value_at(prev, s) == s -> input_is(E))`): both sides are temporal-operator-free, so neither has its own node, and anchor 0 stayed active - false-failing at step 0 whenever the neutral read (first enum variant / zero / false) makes the antecedent true and the consequent an `input_is` (always false at sample 0). The generated monitors (`codegen/monitor.rs`) and SMT (`smt_plan.rs::formula_has_unshifted_prev`) both compute has_prev over both sides, so this was a ref-only parity break. Fix: `has_prev = sig_uses_prev(&l) || sig_uses_prev(&r)` (the And/Or arms' pattern). Pinned by `value_at_prev_test::prev_in_simple_implication_drops_anchor_zero`. | 

### Changes in design decisions (optional)

## Other information
- Diagnosis evidence (recorded at task creation, 2026-12-04): rust driver probe prints
  `M2 OK`, C driver probe prints `M2 FAIL advances_by_one step=2 trig=-1` on the same
  200-step LCG script; ref fuzz prints `run 0 property violation: advances_by_one /
  violation step: 2 / vars at violation step: Vars { count: 2 }` while both generated
  fuzz binaries print the clean zero-violation summary. Both false FAILs share the
  signature "true at step 1, false at step 2" because a zero-filled prev makes
  `count == value_at(prev, count) + 1` read as `i == 0 + 1`.
- The fix is deliberately SURFACE-LOCAL: no evaluator change, no IR change, no change to
  any surface that already threads prev. Every changed line either adds the two missing
  fields to a sample construction or deletes an uninitialized read.
- Ordering note: this task runs while 8D.1/8D.2's changes are still uncommitted in the
  working tree (task 8D commits as a unit at its own close-out); the cluster-B tests are
  red on the clean baseline too, so the fix is verifiable independently of 8D's WIP.

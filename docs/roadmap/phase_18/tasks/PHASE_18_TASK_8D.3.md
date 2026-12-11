# Phase 18, Task 8D.3 - Exact mode (ref engine): trigger snapshots + vacuity + gated configuration keys

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Third subtask of the 8D split; runs after 8D.2 (the SMT
> reference semantics), BEFORE 8D.4 (generated monitors). This is the EXPENSIVE
> half's first piece: the in-process exact BFS + monitor machinery.

## Goal
Make `value_at(trigger, expr)` / `value_at(trigger_prev, expr)` evaluate correctly in
the reference exact engine (`ref_mc.rs` + `ref_mc_exact.rs`): extend the obligation /
persistent-always monitor states with TRIGGER-SAMPLE configuration snapshots (state
index + full var valuation), snapshot them when the trigger fires (reusing 8C's
carried previous-sample state for trigger_prev), implement the vacuous-at-trigger-0
rule, and encode the snapshots into the BFS configuration key - GATED on actual
trigger usage so that every trigger-free monitor keeps a byte-identical key and NO
existing capture moves.

## Context

### The semantics (must match 8D.2's SMT rendering surface for surface)
- `value_at(trigger, e)` in an obligation body reads the configuration of the TRIGGER
  SAMPLE - the sample where the antecedent held (the anchor). In exact mode the
  monitor steps sample by sample: when the trigger signal holds at sample i, the
  monitor snapshots `(to_state, vars)` of that sample (the POST-step configuration -
  word for word what the SMT anchor-step arrays `s_all[i]`/`v_all[i]` hold).
- `value_at(trigger_prev, e)` reads the configuration BEFORE the trigger sample. The
  key reuse: 8C's carried previous-sample state (`Sample.prev_state`/
  `prev_vars`, threaded by every exact-mode surface after 8D.6) IS exactly the
  pre-trigger valuation at the moment the trigger fires - so when the antecedent
  holds at sample i, the monitor snapshots current vars (trigger) AND its carried
  previous vars (trigger_prev). At a trigger on sample 0 there is no previous sample
  (`prev_state == None`) - see the vacuity rule.
- **Vacuous-at-trigger-0**: an obligation instance triggered at sample 0 whose body
  references trigger_prev is VACUOUSLY SATISFIED - it never starts a countdown /
  starts already cleared (born satisfied). Do NOT saturate to sample 0's vars (that
  would read the trigger sample's own valuation - semantically `now`). A
  trigger-at-0 + `trigger` reference is WELL-DEFINED (reads the initial
  configuration) - no vacuity.
- **Persistent consequents** (`A -> always(B)`, Mon::Persistent): activation at
  sample i snapshots `(to_state, vars)` (trigger) + carried prev (trigger_prev);
  the inner subtree steps with those snapshots flowing at every later sample. An
  activation at sample 0 with a trigger_prev reference anywhere in the consequent is
  vacuously satisfied (never activates). A NESTED obligation under a persistent
  inherits the outer anchor for trigger references (the SMT rendering threads the
  same anchor through an always body) - the flowing snapshots win over the nested
  node's own.
- **prev/now inside bodies** keep 8C semantics (body-sample-relative) - unchanged.

### What exists to reuse (verified in source)
- `EvalCtx` (`src/mc/ref_mc.rs`) already carries `prev_state`/`prev_vars` (8C) - add
  `trig_state: Option<Val>`, `trig_vars: Option<HashMap<String, Val>>`,
  `trig_prev_state`, `trig_prev_vars`. The `Expr::ValueAt` arm of `eval_expr`
  currently errors on Trigger/TriggerPrev ("not yet implemented (task 8D)") - replace
  with: Trigger -> evaluate inner in a sub-context over the trig snapshot (missing
  snapshot = unreachable, the validator's scoping rule rejects it outside obligation
  bodies - error loudly if hit); TriggerPrev -> evaluate inner over the trig_prev
  snapshot, or a NEUTRAL value of the inner's type when absent (trigger fired at
  sample 0 - the enclosing instance is vacuously satisfied, only the type must be
  right; mirrors the SMT anchor-0 rendering and 8C's neutral_val contract).
- `Sample` gains an `eval_ctx_trig(module, trig_cfg, trig_prev_cfg)` builder (the
  plain `eval_ctx` stays for non-obligation evaluations - guards/sets/inits never see
  trigger snapshots; the validator rejects value_at there anyway).
- `eval_sig_b` (the binding-threading signal evaluation, task 5B) threads the two
  snapshot options through every arm (Var/Not/And/Or/Implies + InputIs/OutputHas
  ignore them).
- **Monitor states**: `Mon::Obligation` / `Mon::Persistent` gain `has_trigger_prev:
  bool` (computed at compile time via a new `sig_uses_trigger_prev` walker over the
  body - mirrors 8C's `sig_uses_prev`; for Persistent, over the whole inner subtree
  via a `mon_uses_trigger_prev` recursion). `MonSt::Obligation` / `MonSt::Persistent`
  gain `trig_cfg: Option<(usize, Vec<Val>)>` + `trig_prev_cfg: Option<(usize,
  Vec<Val>)>` (state index + var valuation in declaration order - the same shape
  8B's capture machinery already carries for payload fields).
- **Snapshotting** (`mon_step_env`): when an obligation's trigger holds at sample s
  and it is not yet pending: snapshot `own_trig = Some((sample.to_state,
  sample.vars.clone()))` and `own_prev = sample.prev_state.zip(sample.vars... )`
  (careful: prev_vars, not vars) - under an enclosing persistent the FLOWING
  snapshots win (`trig_cfg.or(own)`), else the own ones. Gate the whole start on
  `!(has_trigger_prev && eff_prev.is_none())` (the vacuity rule). The bound-0 arm
  (body-at-trigger-sample) gets the same gate + snapshots. Persistent activation:
  identical pattern; the inner subtree steps with the activation's snapshots flowing.
- **Configuration key** (`mon_key_node` / `mon_from_key`): THIS IS WHERE THE BRANCH
  FAILED - read the two bug records below before writing this part.

### The branch's two root-caused bugs (temp_phase18_task_8D - do NOT repeat)
The branch implemented this subtask and its monitor stepping is sound, but its key
encoding broke the project's byte-identity discipline in two ways:
- **Bug A - unconditional trig-key words explode trigger-free state spaces.** The
  branch's `mon_key_node` pushes the trig snapshot words for EVERY obligation /
  persistent node with bound >= 1, regardless of whether the body references
  trigger/trigger_prev. Consequence (measured live): pending obligations that master
  merges (same pending/remaining/capture) now split by their trigger-time var
  valuation - tcp_full_states 30 -> 37 states, game_ai_fsm 265 -> 5287, vehicle_
  power_modes 1696 -> 36605 (~20x), and eight other examples' byte-pinned captures
  moved. The fix: GATE the push on trigger usage - `sig_uses_trigger(body)` (a new
  walker: true when the body contains ANY value_at(trigger,...) or
  value_at(trigger_prev,...); for Persistent, `mon_uses_trigger(inner)` over the
  whole subtree). Trigger-free monitors then contribute NO trig words - their keys
  stay byte-identical to pre-8D and every existing capture stays put. (The branch's
  own generated-monitor half already does exactly this gating via
  `is_provider = trig_provider.is_none() && Self::sig_uses_trigger(body)` - the ref
  engine must match it, or ref-vs-generated state counts diverge.)
- **Bug B - push/read asymmetry corrupts key reconstruction.** The branch pushes the
  trig words unconditionally but `mon_from_key` reads them ONLY when pending /
  activated - for a non-pending obligation with sibling nodes after it in the same
  monitor, the reader is left two words behind and reconstructs garbage (affects
  verify_deadlock + CE-verification paths that rebuild monitor state from a key).
  The fix: make push and read SYMMETRIC under the gate - when the node is trigger-
  using, ALWAYS push a presence tag word (0 absent / 1 present) followed by the
  snapshot words iff present, and ALWAYS read the tag then conditionally the words.
  When the node is NOT trigger-using, push nothing and read nothing (byte-identity).
  Round-trip pin: a pending trigger-using obligation's key reconstructs to an equal
  key (extend the existing 8B capture round-trip test pattern).

### Vacuity + composition pins (inline, in ref_mc.rs's tests module)
The branch's six inline tests are the right pin set (reuse their shapes):
trigger-reads-antecedent-sample (PASS: E(2) triggers with counter=5, F(7) satisfies
y == x + 5 against the snapshot; FAIL twin: F(6) fails at the deadline - a now/post-
step read would see the advanced counter and false-fail the PASS case),
trigger_prev-reads-pre-trigger-sample (PASS + a wrong-value FAIL twin),
trigger_prev-vacuous-at-trigger-0 (antecedent holds only at sample 0; a saturating
read would false-fail at the deadline), trigger-at-0-well-defined (one-shot BE reads
the initial config; ==7 PASS, ==8 FAIL twin - if trigger-at-0 were wrongly vacuous
the twin would pass), prev-now-composition-in-body (constant counter: trigger and
prev agree one step after the trigger), persistent-consequent-trigger-snapshot
(activation sample's post-step config is what the body reads at every later sample;
FAIL twin demanding a different value fails at the trigger sample itself).

### Parity convention (from 8B/8C)
Five surfaces: exact ref, smt-bounded ref, generated Rust SMT, generated C SMT,
generated exact test monitors. This task lands the EXACT REF surface; the five-
surface parity pins re-land in 8D.4 once the generated monitors exist. FAIL
witnesses are solver-model-dependent across z3 versions - SMT-side pins assert exit
parity + deterministic summary fragments; PASS outputs byte-compare.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.1. | parser + validator scoping | the forms validate; "outside an obligation body" is unreachable in the evaluator (the Trigger arm's missing-snapshot error is a loud invariant, not a live path) |
| 8D.2. | SMT anchor-step rendering | the reference semantics this task must match surface for surface (anchor reads, anchor-1 reads, vacuity gates, persistent inheritance) |
| 8C. | `value_at(now/prev, expr)` | the carried previous-sample state (`Sample.prev_state`/`prev_vars`) that trigger_prev snapshots reuse; the neutral_val contract at missing samples |
| 8B. | Cross-sample formula binding (V2) | the per-trigger capture snapshot machinery this task extends from payload fields to full var valuations; the mon_key/mon_from_key encoding discipline (captures filtered by body usage) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.4. | generated exact test monitors | must render the same snapshot semantics in per-test monitor state; five-surface parity pins land there |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/mc/ref_mc.rs` | change | EvalCtx trig fields + eval_expr arms; Sample::eval_ctx_trig; eval_sig_b threading; Mon/MonSt has_trigger_prev + trig_cfg/trig_prev_cfg; sig_uses_trigger / sig_uses_trigger_prev / mon_uses_trigger / mon_uses_trigger_prev walkers; compile_check flag computation; mon_step_env snapshotting + vacuity gates + flowing inheritance; GATED + SYMMETRIC mon_key_node/mon_from_key trig words; six inline pins |
| `src/mc/ref_mc_exact.rs` | change | follow-through only: the new EvalCtx None fields at its sample-construction sites (guards/emits/inits - trigger-free by construction) + mon_key call-site signature if it changes |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/mc/ref_mc.rs` (inline tests) | change | the six pin shapes above + the key round-trip pin for a trigger-using obligation |

## Planned actions

### 8D.3.1 - Evaluation context: trig fields + eval_expr arms
Add the four EvalCtx fields, the Trigger/TriggerPrev eval_expr arms (sub-context over
the snapshot; neutral at missing trig_prev; loud error at missing trig), and
Sample::eval_ctx_trig. Rationale: the evaluator is the single point where a trigger
reference resolves - get the contract (snapshot vs neutral vs error) right before
any monitor carries snapshots.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | EvalCtx + eval_expr + Sample builder |

### 8D.3.2 - Monitor states: flags + snapshots + stepping
The has_trigger_prev compile-time flags (walkers + compile_check), the MonSt trig_
cfg/trig_prev_cfg fields, mon_init defaults, and mon_step_env: snapshotting at
trigger/activation with the flowing-inheritance rule, the vacuity gates (bound-0 arm,
pending-start arm, persistent activation arm), body evaluation over the snapshots,
snapshot clearing on obligation satisfaction. Rationale: the carried state IS the
semantics - this is where 8B's capture pattern generalizes from payload fields to
full var valuations.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | Mon/MonSt/compile_check/mon_step_env |

### 8D.3.3 - Configuration key: gated + symmetric trig words
The sig_uses_trigger / mon_uses_trigger walkers; mon_key_node pushes the presence-tag
+ snapshot words ONLY for trigger-using nodes (always, pending or not); mon_from_key
reads them back symmetrically; non-trigger-using nodes contribute nothing (byte-
identity). Rationale: Bug A + Bug B - the branch's unconditional/asymmetric encoding
exploded trigger-free state spaces ~20x and corrupted key reconstruction; the gate
restores byte-identical keys for every existing spec, the symmetry keeps
verify_deadlock/CE-replay sound.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | the walkers + both key functions |

### 8D.3.4 - Follow-through + inline pins
The ref_mc_exact.rs None-field follow-through (every EvalCtx construction site), and
the six pin shapes + the key round-trip pin. Rationale: pins lock the semantics
before 8D.4 builds the generated twins against them.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc_exact.rs` | change | None fields at trigger-free evaluation sites |
| `src/mc/ref_mc.rs` (inline tests) | change | the pins |

## Task deliverables
- `value_at(trigger, …)` / `value_at(trigger_prev, …)` evaluate correctly in mc-ref
  exact: trigger reads the antecedent sample's post-step configuration, trigger_prev
  reads the pre-trigger configuration, trigger-at-0 is well-defined,
  trigger_prev-at-0 instances are vacuously satisfied, persistent consequents +
  nested inheritance work.
- Trigger-free monitors keep byte-identical configuration keys - NO existing capture
  or state count moves anywhere in the corpus.
- Six inline pins + key round-trip pin green.

## Task exit criteria
- [ ] The six inline pin shapes pass (trigger PASS/FAIL, trigger_prev PASS/FAIL, vacuous-at-trigger-0, trigger-at-0 well-defined + FAIL twin, prev-now composition, persistent consequent + FAIL twin).
- [ ] Byte-identity: `cargo test --workspace --no-fail-fast` fully green with ZERO capture/state-count movement (spot-check tcp_full_states = 30 states, game_ai_fsm = 265, vehicle_power_modes = 1696 - the branch's drift must NOT appear).
- [ ] A trigger-using pending obligation's configuration key round-trips losslessly (mon_from_key(mon_key(st)) keys equal); a non-pending trigger-using obligation with a sibling node after it reconstructs correctly (the Bug B shape).
- [ ] mc-ref exact on a validating trigger spec no longer reports "not yet implemented" - it model-checks (PASS or FAIL per the pins).
- [ ] `cargo clippy --all-targets` no new warnings; `cargo fmt --check` clean.

## Non-goals
- No generated-monitor work (8D.4) - the generated exact test monitors still reject trigger forms until then.
- No SMT change (8D.2 landed), no parser/validator change (8D.1 landed).
- No corpus examples (8D.5), no docs (8D.7).
- No change to 8B's capture semantics or 8C's prev semantics - the trig snapshots are additive carried state.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| smt_plan.rs EvalCtx follow-through site | A fifth `EvalCtx` construction site exists beyond the task file's affected-files list: the task-3H init-folding context in `src/mc/smt_plan.rs` (constant-expression var-init evaluation). Adding the four `trig_*` fields to `EvalCtx` mechanically requires None at that site (init folding is trigger-free by construction - the validator rejects value_at in initializers). One-line follow-through, no behavior change. |
| Bug B pin constructed directly, not via a formula | The exit-criterion shape "a non-pending trigger-using obligation with a sibling node after it" is unreachable through formula compilation on master: `is_temporal_free` descends through every temporal operator and is therefore structurally always true, so compile_check's And/Or arms always take the single-Sig branch and error ("and child must be temporal-operator-free") whenever a child contains a temporal operator - such properties are skipped as outside the monitor subset, and Mon::And/Mon::Or are unreachable from top-level formulas (pre-existing limitation; no corpus spec exercises it - every corpus `&&` is signal-level inside always/BE bodies). The pin builds the shape directly as `Mon::And(vec![compiled reactive obligation, compiled check])`; the key machinery handles Mon::And generically, so the gated/symmetric encoding is tested exactly as required. Fixing the And/Or compilation would start checking currently-skipped properties and could move verdicts/captures - out of this task's byte-identity scope; recorded in the status file for a future task. |
| Clippy: two cited allows + one collapsed if | The first pass added five new warnings vs master (3x doc list item on the has_trigger_prev field docs, 1x collapsible if in the bound-0 vacuity gate, 1x too many arguments (9/7) on mon_step_env). Fixed to keep the warning set identical to master: `#[allow(clippy::doc_lazy_continuation)]` on the field, the bound-0 gate collapsed into a single `if !gate && !eval_sig_b(...)` (short-circuit order preserved - no behavior change), and a cited `#[allow(clippy::too_many_arguments)]` on mon_step_env (the two snapshot parameters are one logical pair). |

### Changes in design decisions (optional)

## Other information
- Effort: MODERATE-HIGH - the bulk of 8D. The branch did it in one WIP chunk (~756
  lines in ref_mc.rs) and got the stepping right but the key encoding wrong; with
  the two bug records above as design requirements, expect the stepping to be a
  straightforward generalization of 8B's capture pattern.
- If extending MonSt::Obligation's snapshot proves invasive, the fallback (from the
  parent task file) is a separate carried word-pair in the obligation state - but try
  the snapshot extension first; it is the 8B pattern and what the generated monitors
  need anyway.
- The `sig_uses_trigger` walker must count BOTH designators (a body using only
  `trigger` still needs the trig_cfg snapshot in the key - two pending obligations
  differing only in trigger-sample valuation must not merge); `has_trigger_prev`
  counts only trigger_prev (the vacuity flag). Two distinct walkers, do not conflate.

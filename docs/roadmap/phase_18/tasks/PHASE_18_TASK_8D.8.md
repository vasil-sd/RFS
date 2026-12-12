# Phase 18, Task 8D.8 - State-space explosion fix (trigger_prev key over-encoding)

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Inserted subtask of the 8D split (2026-12-12), scheduled AFTER
> 8D.5 (which adds the corpus demo this task re-pins) and BEFORE 8D.7 (docs +
> verification close-out). It fixes a soundness-preserving but efficiency-breaking
> over-encoding found while preparing 8D.5.

## Goal
Stop the exact-mode BFS configuration key from encoding the full pre-trigger
variable valuation (`trig_prev_cfg`) into the key for obligation bodies that use
`value_at(trigger, …)` but NOT `value_at(trigger_prev, …)`. Today such a body's
key carries an arbitrary pre-trigger state (e.g. an unconstrained payload var),
splitting every pending obligation by 2^w and exploding trigger-only state spaces
~2^w-fold - the bit<8> demo machine OOMs after ~71 minutes, while the identical
bit<4> machine completes in ~2 s at 4369 states. The fix gates the `trig_prev`
snapshot words on actual `trigger_prev` usage (symmetrically in key push AND read),
restores the five-surface `value_at(trigger/trigger_prev, …)` parity tests to full
pass-complete bit<8> runs (they were demoted to bounded 200k-state runs as a
workaround), and adds wall-clock + state-count guards so a regression fails in
seconds instead of hanging for an hour.

## Context

### The over-encoding (root cause, found preparing 8D.5)
The demo property is `always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter)))` - it reads ONLY `value_at(trigger, counter)`, never `trigger_prev`. Yet its exact-mode state space explodes with the variable width. Two sites combine to cause it:

1. **The trigger-firing branch** (`src/mc/ref_mc.rs`, `mon_step_env`, the `!*pending && a` arm for `bound >= 1`) unconditionally snapshots BOTH configurations at trigger time:
   ```rust
   let own_trig = Some((sample.to_state, sample.vars.clone()));
   let eff_trig = trig_cfg.as_ref().cloned().or(own_trig);
   let own_prev = sample.prev_state.zip(sample.prev_vars.clone());
   let eff_prev = trig_prev_cfg.as_ref().cloned().or(own_prev);
   if !(*has_trigger_prev && eff_prev.is_none()) {
       *pending = true;
       *remaining = *bound;
       *trigger_step = s as i64;
       *capture = Some((env, envt));
       *st_trig = eff_trig;        // trigger-sample config (needed when trigger is read)
       *st_trig_prev = eff_prev;   // pre-trigger config - set EVEN IF the body never reads trigger_prev
   }
   ```
   `st_trig_prev` is the configuration that TOOK the trigger step. In the demo that is an `Idle(c, t, p)` config whose `p` (the previous `pending_x`) is arbitrary - not determined by the post-trigger `Armed(c, c, x)` config the BFS is currently at.

2. **The key encoder** (`mon_key_node`, the `MonSt::Obligation` / `bound >= 1` arm) pushes BOTH snapshot word-groups whenever the body uses *either* designator:
   ```rust
   if sig_uses_trigger(body) {          // true for value_at(trigger, …) - counts BOTH designators
       push_trig_cfg_words(trig_cfg, module, out);
       push_trig_cfg_words(trig_prev_cfg, module, out);   // <-- encodes the arbitrary pre-trigger p
   }
   ```
   `sig_uses_trigger` is deliberately the "either designator" walker (8D.3), so a trigger-ONLY body still pushes the `trig_prev` words. Each distinct pre-trigger `p` yields a distinct key word, so the pending-obligation states split by 2^w.

**Why it is sound but wasteful:** encoding more state than the body reads never merges two configs that behave differently (no under-approximation), so verdicts are correct - it only fails to merge configs that behave identically (the unread `trig_prev` snapshot cannot affect any future transition or body evaluation). The cost is pure state-space inflation: ~2^w-fold for a trigger-only body with one unconstrained pre-trigger var.

**Why `trig_cfg` must stay fully encoded:** the trigger-sample configuration is genuinely carried state - by the time the body is evaluated (one or more steps later) the machine has advanced, so the trigger sample's valuation is NOT a function of the current config. It must be keyed whenever `trigger` is read. Only `trig_prev_cfg` is conditionally needed (only when `trigger_prev` is read).

### The OOM example (the initial spec that led here)
This is the bit<8> form of the 8D demo machine (verbatim from the branch's validated `SMT_TRIG_PASS_SRC`, which 8D.2/8D.4 lifted into `tests/ref_mc_smt_test.rs`). Preparing 8D.5, running `rfs mc-ref --mode exact` on it OOMed:

```rust
module value_at_trigger_demo {
  enum State { Idle, Armed }
  initial Idle

  event Evt(V(x: bit<8>))
  event Evt2(W(y: bit<8>))

  var counter: bit<8> init 5
  var trig_counter: bit<8> init 0
  var pending_x: bit<8> init 0

  transition Idle on Evt(V(x)) {
    next Armed;
    set trig_counter = counter;
    set pending_x = x;
  }
  transition Armed on Evt2(W(y)) where y == pending_x + trig_counter {
    next Idle;
    set counter = counter + 1;
  }

  prop correlate : always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter))) ;
}
```

Observed: `rfs mc-ref --mode exact` on this spec ran **71 minutes** then died with `memory allocation of 212 bytes failed` (process OOM). The reachable base configuration space is only ~131k (Idle(c, c-1, p) + Armed(c, c, x)); the explosion is entirely the `trig_prev_cfg` key words carrying the arbitrary pre-trigger `p`, inflating the pending-obligation states to ~17 M. The identical machine at **bit<4>** completes in **~2 s at 4369 states** (pass-complete) - confirming explosion, not an infinite loop (the reduce-the-bits diagnostic).

### Measured reference points (re-verify at execution)
| Width | exact MC result | Time |
|---|---|---|
| bit<8> (pre-fix) | OOM (`memory allocation of 212 bytes failed`) | ~71 min |
| bit<4> (pre-fix) | pass-complete, states=4369, transitions=8224, max_depth=33 | ~2 s |

Post-fix expectation: the bit<8> machine completes pass-complete in a tractable state count (the pending states no longer split by the unread pre-trigger `p`; expect on the order of the ~131k base space plus the genuinely-carried `trig_cfg` variants - MEASURE and pin, do not guess). The bit<4> count drops from 4369 toward the ~750 base space.

### What already exists to reuse
- `sig_uses_trigger_prev` / `mon_uses_trigger_prev` walkers (8D.3) - the "trigger_prev only" predicates the new key gate needs. No new walker required.
- `has_trigger_prev` on `Mon::Obligation` / `Mon::Persistent` (8D.3) - already equals `sig_uses_trigger_prev(body)` for obligations; the snapshot-assignment gate can reuse it.
- The five-surface parity test specs `SMT_TRIG_PASS_SRC` / `SMT_TRIG_FAIL_SRC` / `SMT_TRIGPREV_*` / `SMT_TRIG_AT0_*` / `SMT_PREV_TRIG_COMPOSE_SRC` / `SMT_TRIG_PERSIST_*` in `tests/ref_mc_smt_test.rs` (bit<8>, from 8D.2/8D.4) - these are the specs to restore to full pass-complete runs.
- The `exact_ref_no_violation(src, cap)` helper (8D.4) - the bounded-run workaround to be replaced by a full pass-complete exact-ref leg for the PASS twins.

### Design decision: gate on usage, not on a width heuristic
The fix is a **key-encoding gate**, not a state-space abstraction or a width cap. Rationale: (a) it is sound by construction (drops only unread state from the key); (b) it preserves byte-identity for every trigger-free monitor AND every trigger_prev-using monitor (both still encode exactly what they did); (c) it is the minimal change that removes the observed explosion; (d) a width cap or abstraction would change verdicts/state counts for legitimate large specs and hide the real bug. The optional further tightening of `trig_cfg` to only the vars actually read via `trigger` is a NON-GOAL here (it is also over-encoding in general, but it did not cause the OOM and tracking per-var trigger reads is more invasive) - recorded for a future task.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.5. | demo example + scoping negative controls + corpus sweep | adds the corpus demo (example 60) at bit<4> with a pinned state count that this task re-pins after the fix; the sweep baseline this task must not disturb beyond the intended re-pin |
| 8D.3. | exact-mode trigger snapshots + gated configuration keys | introduced the `mon_key_node` trig-word push and the `sig_uses_trigger*` walkers this task re-gates; its Bug-B push/read symmetry rule binds this fix |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.7. | docs sync + inventory + full verification | documents the final (post-fix) semantics and runs the full matrix including this task's restored bit<8> pass-complete pins + the new time/memory guards |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/mc/ref_mc.rs` | change | `mon_key_node`: push `trig_prev_cfg` words under a `sig_uses_trigger_prev(body)` gate (separate from the `trig_cfg` / `sig_uses_trigger` gate); `mon_from_key`: read them back symmetrically under the same gate (Bug-B rule); trigger-firing branch: gate `*st_trig_prev = eff_prev` on `*has_trigger_prev` to avoid cloning unread state |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | restore the trigger PASS twins' exact-ref leg from bounded `exact_ref_no_violation(200k)` to a FULL pass-complete run (bit<8>); add a state-count assertion + wall-clock timeout guard to every trigger/trigger_prev parity test so an explosion fails fast; re-pin any summary fragment that moves |
| `tests/backend_parity_test.rs` | change | re-pin the corpus demo (example 60) state count after the fix (and if reverted to bit<8>, update the pinned entry accordingly) |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `examples/valid/60_value_at_trigger.rfs` | change (optional) | revert the demo from bit<4> to bit<8] now that the explosion is fixed (stronger wrapping coverage); if kept at bit<4>, re-pin its state count - decide at execution and record |

## Planned actions

### 8D.8.1 - Gate the trig_prev key words on actual trigger_prev usage
In `mon_key_node`'s obligation arm, split the combined gate: keep `push_trig_cfg_words(trig_cfg, …)` under `sig_uses_trigger(body)`, but move `push_trig_cfg_words(trig_prev_cfg, …)` under a NEW `sig_uses_trigger_prev(body)` gate. Apply the identical split to the `MonSt::Persistent` arm (gate its `trig_prev_cfg` push on `mon_uses_trigger_prev(ispec)`). In `mon_from_key`, read the `trig_prev` words back under the SAME gate so push/read stay symmetric (the 8D.3 Bug-B rule - an asymmetric read reconstructs garbage for a non-pending trigger-using node with siblings after it). In the trigger-firing branch, gate `*st_trig_prev = eff_prev` on `*has_trigger_prev` so an unread pre-trigger snapshot is neither cloned nor carried. Rationale: this is the minimal sound fix - it drops only state the body never reads from the key, preserving byte-identity for trigger-free and trigger_prev-using monitors while removing the 2^w inflation for trigger-only bodies.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/mc/ref_mc.rs` | change | the three gate sites above (key push, key read, snapshot assignment) - symmetric under the new `sig_uses_trigger_prev` / `mon_uses_trigger_prev` gates |

### 8D.8.2 - Restore the trigger parity tests to full pass-complete bit<8> + add explosion guards
Change the trigger PASS twins' exact-ref leg from the bounded `exact_ref_no_violation(src, 200_000)` workaround to a FULL pass-complete exact-ref run (the explosion is fixed, so bit<8> now completes). Add TWO regression guards to every `value_at(trigger/trigger_prev, …)` parity test: (a) a STATE-COUNT assertion - after a pass-complete run, assert the reported state count is below a reasonable cap (measure the post-fix bit<8> count and set the cap a generous multiple above it, e.g. 10x, so legitimate growth is allowed but a 2^w explosion is caught); (b) a WALL-CLOCK timeout - wrap the exact-ref invocation so a run exceeding a bound (e.g. 60-120 s) fails the test immediately instead of hanging for an hour (the pre-fix bit<8> run took ~71 min). Rationale: the user requirement - a state-space-explosion regression must be detected in seconds/minutes, not by waiting an hour for an OOM. The bit<8> pass-complete run IS the regression test: if the over-encoding returns, the state count blows past the cap (or the run times out) and the test fails fast.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change | full pass-complete exact-ref leg for the trigger PASS twins; state-count cap assertion + wall-clock timeout guard on every trigger/trigger_prev parity test; re-pin moved summary fragments |

### 8D.8.3 - Re-pin the corpus demo + verify no other movement
Re-measure the corpus demo (example 60) under the fixed engine and re-pin its `backend_parity_test` state count (and revert it to bit<8> if that is the chosen final form - record the decision). Run the full workspace matrix (plain AND `--features smt`) and confirm the ONLY movements are the intended re-pins: no pre-existing capture or state count moves (the fix is byte-identity-preserving for every spec that does not use a trigger-only body, and no pre-existing corpus spec uses the trigger forms). Rationale: proves the fix is surgical - it changes only the trigger-only state spaces it was meant to shrink.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/backend_parity_test.rs` | change | re-pin example 60's state count (and width if reverted to bit<8>) |
| `examples/valid/60_value_at_trigger.rfs` | change (optional) | revert to bit<8> if that is the chosen final form |

## Task deliverables
- The exact-mode key encodes `trig_prev_cfg` ONLY for bodies that read `trigger_prev` (symmetric push/read), so trigger-only obligation bodies no longer inflate the state space by the unread pre-trigger valuation.
- The five-surface `value_at(trigger/trigger_prev, …)` parity tests run the PASS twins to FULL pass-complete at bit<8> (no bounded workaround) and carry a state-count cap + wall-clock timeout guard that fail fast on any explosion regression.
- The corpus demo re-pinned (and reverted to bit<8> if chosen); full matrix green with only the intended movements.

## Task exit criteria
- [ ] `rfs mc-ref --mode exact` on the bit<8> OOM example above completes pass-complete in a tractable state count (measured + recorded; no OOM, no ~71-min run).
- [ ] Trigger-only bodies (use `trigger`, not `trigger_prev`) produce a smaller exact-mode state space than pre-fix, with identical verdicts (the demo PASSes complete; its FAIL twin still fails at the pinned step).
- [ ] trigger_prev-using bodies are UNCHANGED: their keys still encode the pre-trigger snapshot (byte-identity for those specs), and the vacuity-at-trigger-0 pins still hold.
- [ ] Trigger-free monitors remain byte-identical (no pre-existing corpus capture or state count moves - full matrix green except the intended re-pins).
- [ ] Every trigger/trigger_prev parity test asserts a state-count cap AND enforces a wall-clock timeout; a deliberate re-introduction of the over-encoding makes at least one such test fail within the timeout (not after an hour).
- [ ] `cargo test` + `--features smt` matrices green; `cargo clippy --all-targets` no new warnings; `cargo fmt --check` clean; `rfs-dev inventory audit` EXACT (same-commit rule for any new fn/type).

## Non-goals
- No change to the trigger/trigger_prev SEMANTICS (vacuity, scoping, snapshot contents) - this is a key-encoding efficiency fix only; every verdict is preserved.
- No tightening of `trig_cfg` to only the vars read via `trigger` (also over-encoding in general, but not the cause of this OOM; more invasive - recorded for a future task).
- No state-space abstraction, symmetry reduction, or width cap (those would change verdicts/counts for legitimate large specs and mask the real bug).
- No docs (8D.7) - though 8D.7's SEMANTICS.md 9.9 SMT/exact encoding note should mention the usage-gated key once this lands.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| Example 60 stays at bit<4> (not reverted to bit<8>) | The planned action's optional revert was executed and then REVERTED after measurement: at bit<8> the machine is 131073 states / ~17 min in-process debug, which breaks the differential sweeps' measured 60 s budgets non-deterministically - `ref_mc_sweep_test` runs the generated-MC binaries under par=16 contention (the bit<8> binary timed out at 60 s there after running 17.6 s solo) and `ref_mc_diff_test`'s ref_cfg() carries a 60 s timeout that a 16-min ref run cannot meet. Both budgets were calibrated for second-scale examples; the sweep's INTRACTABLE_EXACT_MC class is "never completes" (1.34e9 configs / OOM-killed), which this machine is not - mislabeling it would be wrong. Decision: keep bit<4> (513 states, 0.26 s ref run - comfortably inside both budgets) and carry the FULL bit<8> pass-complete regression pin in `task8d_trigger_pass`'s guarded exact-ref leg instead (SMT_TRIG_PASS_SRC is exactly the bit<8> machine). The example's width note + the backend_parity pin comment record this. Rationale: deterministic green beats a wider corpus demo whose coverage is already pinned at bit<8> in the parity suite. |
| Guard bounds calibrated per option (a) - user-chosen 2026-12-12 | The task file's illustrative "e.g. 60-120 s" wall-clock bound is infeasible for an in-process DEBUG run: the post-fix bit<8> exact-ref leg measures ~990 s (~16.5 min) solo (ref_mc runs at ~13 us/step vs the generated MC's 0.26 us/step - a 50x per-step cost from monitor evaluation + Vec<u64> key hashing). Calibrated bounds, all recorded in the test: big PASS twin - hard cap max_states=1_000_000 (~7.6x the measured 131073), soft cap 500_000 (~3.8x, asserted after PassComplete so a completed-but-inflated run is caught too), wall-clock timeout_sec=2000 (~2x the measured run, well under the pre-fix ~71-min OOM - a re-introduced over-encoding fails on one of the three in minutes, not after an hour). Small trigger/trigger_prev specs (measured <= ~300 states each) - same 1M hard cap, soft cap 10_000 (~40x), timeout_sec=300 (they complete in <1 s; 300 s is five orders of magnitude of headroom). Both guards are native engine features (RefConfig.max_states/timeout_sec; St::Timeout -> UnknownStateLimit with timeout_secs recorded) - no new engine code. |

### Changes in design decisions (optional)
- None beyond the two corrections above: the key-gate split itself landed exactly as planned (six sites, symmetric push/read, snapshot assignment gated on has_trigger_prev); no semantics/vacuity/scoping rule changed.

## Other information
- Effort: SMALL-MODERATE - one gate split across three symmetric sites + test-leg restoration + guards; no new walker, no IR/semantics change.
- The reduce-the-bits diagnostic that localized this (bit<4> completes, bit<8> OOMs) is the same technique to re-apply if any future trigger spec unexpectedly explodes: drop the width and watch whether the count scales as 2^w (over-encoding) or completes (genuine large space).
- If gating `*st_trig_prev` on `*has_trigger_prev` changes any trigger_prev-using pin's behavior, that is a bug in this fix (those must stay byte-identical) - re-check the vacuity + composition pins before accepting.

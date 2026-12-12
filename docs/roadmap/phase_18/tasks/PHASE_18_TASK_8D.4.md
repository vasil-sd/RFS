# Phase 18, Task 8D.4 - Generated exact test monitors + SMT runtime verification: five-surface parity

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Fourth subtask of the 8D split; runs after 8D.3 (the exact-ref
> reference semantics), BEFORE 8D.5 (corpus demo). This is the EXPENSIVE half's
> second piece: the generated-code surfaces.

## Goal
Render `value_at(trigger, expr)` / `value_at(trigger_prev, expr)` in the GENERATED
EXACT TEST MONITORS (Rust + C per-test monitor structs, gcc -Wall clean) and verify
the generated SMT runtimes need no template change beyond 8D.2's emitted fns/tables.
Then land the full FIVE-SURFACE parity pins: exact ref vs smt-bounded ref vs
generated Rust SMT vs generated C SMT vs generated rust/c exact test monitors - PASS
+ FAIL twins, vacuity-at-trigger-0, trigger-at-0 well-defined, persistent
consequents, prev/trigger composition.

## Context

### The five surfaces and what each needs
1. **exact ref** (8D.3 landed) - the reference: monitor-carried trig_cfg/
   trig_prev_cfg snapshots, vacuity gates, gated key encoding.
2. **smt-bounded ref + both generated SMT runtimes** (8D.2 landed) - anchor-step /
   anchor-1 var references + vacuity; verify in THIS task that the generated runtime
   templates still need no change beyond the emitted property fns + the
   PROP_HAS_TRIGGER_PREV table (generate + compile both backends on a trigger spec;
   diff the runtime scaffolding against a trigger-free generation).
3. **generated Rust exact test monitor** (`src/codegen/backends/rust/fsm.rs` +
   `test.rs`) - the per-test monitor struct gains, PER TRIGGER-USING OBLIGATION /
   PERSISTENT NODE: `n{id}_trig_state: State` + one `n{id}_trig_<var>` field per
   module var + `n{id}_trig_prev_state` + `n{id}_trig_prev_<var>` fields, populated
   when the trigger matches (`self.n{id}_trig_state = s.to_state; self.n{id}_trig_
   <var> = s.vars.<var>; ...` and the prev twins from `s.prev_state`/`s.prev_vars`
   - 8C's Sample already carries those), read by the body signal rendering. GATED on
   `is_provider = trig_provider.is_none() && Self::sig_uses_trigger(body)` (the
   branch's exact discipline - a node under an enclosing persistent inherits the
   outer anchor via flowing name maps instead of carrying its own fields; non-
   provider nodes render byte-identical to pre-8D). The vacuity gate: when the body
   uses trigger_prev, wrap the snapshot+start in `if idx != 0 { ... }` (an instance
   triggered at sample 0 is born satisfied - never starts a countdown; the bound-0
   arm gets the same gate around its same-sample check). The signal renderers
   (`render_signal_expr` / `render_signal_fused` and their C twins) gain two
   optional name-map parameters (trig names, trig_prev names) that resolve
   `value_at(trigger, <var>)` to the snapshot fields - mirroring how 8C's prev
   accessors and 8B's capture name maps already thread through.
4. **generated C exact test monitor** (`src/codegen/backends/c/fsm.rs` + `test.rs`) -
   the mirror: struct fields, population in the trigger branch, body reads; gcc -Wall
   clean bar (no unused fields - emit them only for provider nodes, exactly as Rust).
   The C FUSED signal path (bind-bearing input_is) must get the trig name maps too -
   8C's correction record shows the fused entry builds its own Ctx and silently drops
   accessor setup otherwise (the "C fused path needs prev accessors" finding).
5. **invariant/test-harness call sites** (`{rust,c}/test.rs` render_invariant_test*) -
   invariants sit OUTSIDE obligation bodies: pass None/empty trig contexts (a trigger
   reference there is unreachable - the validator rejects it); pin that a trigger-
   free invariant generation is byte-identical to pre-8D.

### What exists to reuse (verified in source)
- 8C's generated `Sample`/`rfs_sample_t` already carry `prev_state`/`prev_vars`
  (populated by `fsm_new` saturation + `rfs_commit` pre-step read; the C production
  post-step bug was fixed in 8C) - the trig_prev snapshot reads exactly those.
- 8B's per-node capture fields + snapshot methods + first-provider discipline in both
  backends - the trig fields follow the identical pattern (per-node, provider-gated,
  snapshot-at-trigger, read-by-body).
- 8C's `signal_expr_ctx` prev accessors (Rust) and the C fused-path prev setup - the
  trig accessors are the same mechanism with different name maps.
- The branch's implementation of this subtask is complete and correctly gated
  (`is_provider = trig_provider.is_none() && Self::sig_uses_trigger(body)` at the
  obligation arm, `mon_uses_trigger(inner)` at the persistent arm; flowing
  `trig_provider: Option<usize>` parameter through the node renderer; vacuity via
  `if idx != 0` wrapping; neutral field defaults that are never read). Reuse the
  design; re-derive against current master (the branch's ref-engine key bugs do NOT
  affect this half - its codegen gating was already right).

### The parity pins (five surfaces, from the parent task + branch)
1. **Trigger PASS twin**: a machine that on Evt(x) stores the trigger-time counter
   and accepts only correctly-correlated Evt2(y == x + counter-at-trigger) -
   pass-complete on all five surfaces. A now/post-step read would false-fail (the
   counter advances at the Evt2 step) - the pin discriminates.
2. **Trigger FAIL twin** (stale-counter defect: the machine stores 0 instead of the
   live counter) - a genuine violation; exit parity + deterministic summary
   fragments across surfaces (solver-model-dependent witnesses are NOT byte-
   compared).
3. **Vacuity-at-trigger-0**: antecedent holds only at sample 0, body references
   trigger_prev - PASS at every bound on all five surfaces (a saturating read would
   false-fail).
4. **Trigger-at-0 well-defined**: one-shot BE `be[2](value_at(trigger, counter) ==
   init)` PASS + `== other` FAIL twin.
5. **Persistent consequent**: `A -> always(value_at(trigger, c) == activation-value)`
   - the body reads the activation sample's post-step config at every later sample
   (a now-read would false-fail from the next step on); FAIL twin demanding a
   different value fails at the trigger sample itself.
6. **prev/trigger composition**: constant counter - `value_at(trigger, c) ==
   value_at(prev, c)` one step after the trigger (8C semantics undisturbed).
7. **Negative controls** (validator, already pinned in 8D.1 - re-assert at suite
   level): scoping rejections + nesting rejection still fire.

### Parity convention (from 8B/8C)
FAIL witnesses are solver-model-dependent across z3 versions - pins assert exit
parity + deterministic summary fragments; PASS outputs byte-compare. The generated
exact test monitors run under `cargo test-generated-code`-style harnesses via the
existing smt_bounded_test / ref_mc_smt_test leg patterns (both backends, byte-
identical stdout, gcc -Wall clean).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.3. | exact-ref trigger snapshots | the reference semantics the generated monitors must match; its inline pins define the expected verdicts |
| 8D.2. | SMT anchor-step rendering | the four SMT surfaces already check the forms - this task verifies their generated-runtime templates are complete and joins them into the five-surface pins |
| 8C. | `value_at(now/prev, expr)` | the Sample prev fields the trig_prev snapshots read; the fused-path accessor pattern (incl. the C fused correction) |
| 8B. | Cross-sample formula binding (V2) | the per-node capture/provider discipline the trig fields mirror; the five-surface pin infrastructure |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.5. | demo example + corpus sweep | the corpus demo is checked on all five surfaces - they must exist first |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/codegen/backends/rust/fsm.rs` | change | per-node trig snapshot fields (provider-gated), population in trigger branches, vacuity `idx != 0` gates, signal-renderer trig name maps (plain + fused paths) |
| `src/codegen/backends/rust/test.rs` | change | invariant call sites pass empty trig contexts; obligation/next test renderers gain the carry |
| `src/codegen/backends/c/fsm.rs` | change | C mirror: struct fields, population, body reads, fused-path trig setup (gcc -Wall clean) |
| `src/codegen/backends/c/test.rs` | change | C invariant call sites pass null trig contexts |
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | verify-only | generated SMT runtimes: confirm no template change beyond 8D.2's emitted fns/tables (generate + compile + diff) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | the five-surface parity pins (items 1-6 above) - upgrade 8D.2's SMT-only pins to full five-surface form |
| `tests/smt_bounded_test.rs` | change | generated-backend legs for the trigger specs (both SMT backends byte-identical, gcc -Wall clean) + generated exact test-monitor legs |

## Planned actions

### 8D.4.1 - Rust generated monitor: trig fields + rendering
The provider-gated per-node fields, snapshot population, vacuity gates, and the
signal-renderer name maps (plain + fused). Rationale: the Rust backend is the
reference for the C mirror - land it first, pin it, then mirror.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/rust/fsm.rs` | change | fields + population + rendering |
| `src/codegen/backends/rust/test.rs` | change | call-site contexts |

### 8D.4.2 - C generated monitor: the mirror
The identical discipline in C (struct fields, trigger-branch population, body reads,
fused-path setup); gcc -Wall clean (no unused-field warnings - provider gating makes
this automatic). Rationale: backend parity is a project invariant; the C fused-path
correction from 8C shows exactly how this half fails silently when an entry point is
missed.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/c/fsm.rs` | change | the mirror |
| `src/codegen/backends/c/test.rs` | change | call-site contexts |

### 8D.4.3 - SMT runtime verification
Generate + compile both generated SMT backends on a trigger spec; diff the runtime
templates against a trigger-free generation to prove no template change beyond 8D.2's
emitted content. Rationale: closes the "verify, as in 8C" item from the parent task -
a stray template reference is exactly how 8D.6 shipped its broken line.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/codegen/backends/rust/mc.rs`, `src/codegen/backends/c/mc.rs` | verify-only (change only if a gap is found) | template completeness proof |

### 8D.4.4 - Five-surface parity pins
Upgrade 8D.2's SMT-only pins to full five-surface form (items 1-6) + the generated
exact test-monitor legs. Rationale: the parity pins are the task's exit evidence -
one failing surface must be visible as a red pin, not a silent divergence.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change | five-surface pins |
| `tests/smt_bounded_test.rs` | change | generated-backend legs |

## Task deliverables
- All five surfaces check `value_at(trigger, …)` / `value_at(trigger_prev, …)` with
  identical verdicts (the parity pin set green).
- Generated exact test monitors carry provider-gated trig snapshots in both backends,
  gcc -Wall clean; trigger-free generations stay byte-identical to pre-8D.
- Generated SMT runtime templates verified complete (no stray references).

## Task exit criteria
- [ ] Five-surface parity pins green: trigger PASS + FAIL twins, vacuity-at-trigger-0, trigger-at-0 well-defined (+FAIL twin), persistent consequent (+FAIL twin), prev/trigger composition - exact ref == smt ref == generated Rust SMT == generated C SMT == generated rust/c exact test monitors (exit parity + summary fragments for FAILs, byte-compare for PASSes).
- [ ] Generated C compiles gcc -Wall clean on every trigger spec; a trigger-free spec's generated monitor output is byte-identical to pre-8D (provider gating proof).
- [ ] The C fused signal path resolves trigger references (a bind-bearing input_is with value_at(trigger, …) in the same signal codegens + passes - the 8C fused-correction shape).
- [ ] `cargo test --workspace --features smt --no-fail-fast` fully green; `cargo test-generated-code` green (byte-identity of all pre-existing modules - no corpus spec uses the forms yet, so nothing moves).

## Non-goals
- No exact-ref change (8D.3 landed) - if a parity pin exposes a ref-engine bug, fix it here and record it in this task's corrections (the pins are the contract).
- No corpus examples (8D.5), no docs (8D.7).
- No IR/parser/validator/SMT-plan change.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| C fused-path trigger-only-signal fix | `fused_sig_expr_c`'s return-None condition dropped `&& trig_names.is_none()`: a trigger-ONLY signal (no binds/caps/stores) was entering the fused renderer and dying with "no binds to fuse"; it now falls through to the plain path (`gen_signal_c_capped`), which resolves trig names. Bind-bearing signals that also reference a trigger still take the fused path with the trig maps (the 8C fused-correction shape). Found by `task8d_trigger_prev_oneshot_skipped`. |
| Vacuity-spec wrap-around correction | `SMT_TRIGPREV_VACUOUS_SRC`'s antecedent changed from `counter == 7` to `state == Start` (the machine leaves Start permanently): a counter-based antecedent re-holds after the bit<8> wraps mod 256 back to 7 (sample 256), triggering a later instance with a REAL trigger_prev read - a genuine deep violation the complete exact ref finds (FAIL step 258) but the bounded SMT surfaces cannot see. State-based keeps the antecedent sample-0-only on every path so all five surfaces agree. |
| Bounded no-violation exact-ref leg for the large PASS twin | The trigger PASS twin's 256-valued x combined with the wrapping counter exceeds the default 1M-state cap, so a complete exact-ref run is impractical in-test; the leg uses `exact_ref_no_violation` (bounded 200k states) asserting no-violation - the meaningful parity agreeing with the SMT PASS-within-bound. |
| Clippy baseline preservation | Three cited `#[allow(clippy::too_many_arguments)]` on the C functions the trig pair pushed over the 7-arg limit (`render_signal_expr_c`, `render_fused_check_c`, `gen_signal_c_capped`); removed a redundant explicit tuple annotation on the flowing-trig binding (very-complex-type); four `unwrap_or_else(\|\| "A")` -> `unwrap_or("A")`. Net: the real-warning set is identical to pristine master. |

### Changes in design decisions (optional)

## Other information
- Effort: MODERATE - mechanical mirroring of an established pattern (8B captures, 8C
  prev accessors) across four files; the branch did it in ~680 lines of codegen diff.
  The risk is entry-point omission (the C fused path), not design.
- Provider-gating discipline: a node carries trig fields IFF no enclosing persistent
  supplies flowing snapshots AND its body/subtree uses trigger. Under an enclosing
  persistent, the nested node's body resolves trigger references against the OUTER
  activation's snapshots (flowing name maps) - exactly as the SMT rendering threads
  the anchor variable through an always body. Getting this inheritance wrong is the
  most likely parity break; pin a nested-obligation-under-persistent case if time
  allows (record it in corrections if deferred to 8D.5's demo).

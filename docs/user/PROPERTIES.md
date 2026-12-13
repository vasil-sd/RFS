# RFS Property Language Reference

Reference for the PSL-like property language: what you can assert about your
machine (`prop`), what you can require of the environment (`assume`), and how
the toolchain enforces each kind. Normative semantics:
[docs/SEMANTICS.md sections 4-8](../SEMANTICS.md). Syntax primer:
[LANGUAGE.md](LANGUAGE.md).

**Table of contents**

1. [Properties vs assumptions](#1-properties-vs-assumptions)
2. [Sampling: what a property observes](#2-sampling-what-a-property-observes)
3. [Atoms](#3-atoms)
4. [Operators, one by one](#4-operators-one-by-one)
5. [Bounded eventually: the obligation model](#5-bounded-eventually-the-obligation-model)
6. [Liveness: eventually and until (MC-only)](#6-liveness-eventually-and-until-mc-only)
7. [The monitor subset and skip reasons](#7-the-monitor-subset-and-skip-reasons)
8. [Assumptions and handler policies](#8-assumptions-and-handler-policies)
9. [Strong vs weak liveness, and fairness](#9-strong-vs-weak-liveness-and-fairness)
10. [Worked examples: specs 13, 15, 16, 42](#10-worked-examples-specs-13-15-16-42)
11. [Temporal operators, visualized](#11-temporal-operators-visualized)
12. [Pattern language reference: bindings, constraints, wildcards](#12-pattern-language-reference-bindings-constraints-wildcards)

## 1. Properties vs assumptions

```rfs
prop no_bad : always (state != Bad) ;
assume env_tick : always (bounded_eventually[5] (input_is(Tick))) ;
```

- A **property** is a SYSTEM obligation: the machine must keep it true on
  every run. A violated property fails the model check and (when monitors are
  enabled) fails the step in generated code.
- An **assumption** is an ENVIRONMENT guarantee: it constrains which input
  sequences are considered. In model checking, a successor that violates an
  active assumption is PRUNED from exploration; in generated code it is routed
  through the assumption handler (section 8). Both use the SAME language.

## 2. Sampling: what a property observes

A run is observed as a SEQUENCE OF SAMPLES:

```text
sample 0:  state = initial, vars = initial values, input = NONE, outputs = []
sample k:  the transition just taken (k >= 1):
           input consumed, outputs emitted, from_state, to_state,
           vars = POST-step valuation
```

Consequences every operator relies on:

- Expression atoms are evaluated at POST-STEP values: `state` is the TARGET
  state of the step, variables the NEW values (at sample 0: the initial
  configuration).
- `input_is(...)` / `output_has(...)` refer to the TRANSITION JUST TAKEN -
  both are FALSE at sample 0.
- Monitors are stepped at sample 0 (construction) and after every step, so a
  property can already be violated at sample 0 (an invariant on the initial
  state).

```mermaid
flowchart LR
    S0[sample 0: initial config, no input] --> S1[sample 1: first transition]
    S1 --> S2[sample 2: second transition]
    S2 --> S3[sample 3: ...]
```

## 3. Atoms

| Atom | True at sample s iff |
|---|---|
| `<boolean expression>` | the expression is true on s's post-step values (`state`, variables) |
| `input_is(EventPattern)` | the input consumed at s matches the pattern (false at s=0). Same pattern forms as transition patterns, but a named field BINDS its payload value into the formula body's scope - evaluation-order dominance: a use is legal only where every left-to-right path reaching it has already matched the binding atom; `_` binds nothing. Since Phase 18 task 8B the capture is also referenceable at LATER samples inside temporal bodies the atom dominates (`next`, `always`, `bounded_eventually[N]`, ...) - the use refers to the trigger-time value, not the later sample's |
| `output_has(OutputPattern)` | AT LEAST ONE output emitted at s matches (false at s=0). A named field CONSTRAINS an already-bound name (type identity by name); a not-yet-bound name CAPTURES the first matching output's field value in emission order (Phase 18 task 8B - naming a field never changes the atom's truth value) |

```rfs
prop syn_ack : always (input_is(Recv(Syn)) -> output_has(Send(SynAck))) ;
```

## 4. Operators, one by one

Boolean connectives `!`, `&&`, `||`, `->` are truth-functional per sample.
Precedence corner case (implemented): `a || b -> c` parses as `a || (b -> c)`
- parenthesize implications for clarity.

| Operator | Meaning (one line) | Tiny example |
|---|---|---|
| `next (f)` | `f` must hold one sample later; top-level `next` is vacuous at sample 0 | `always (input_is(Go) -> next (state == B))` - after every Go, the NEXT sample is in B |
| `always (f)` | `f` holds at EVERY sample from 0 on (unbounded safety) | `always (state != Bad)` |
| `always[N] (f)` | `f` holds at samples `0 ..= N-1`, then no more checks (`N >= 1`; `always[0]` is a validation error) | `always[4] (state != Error)` - the first 4 samples are safe |
| `bounded_eventually[N] (f)` | OBLIGATION: once triggered, `f` must hold within N samples (section 5) | `always (input_is(Start) -> bounded_eventually[3] (output_has(Finished)))` |
| `eventually (f)` | LIVENESS (MC-only): `f` holds at SOME position of the path | `eventually (state == Done)` |
| `p until q` | WEAK until (MC-only): `q` holds at some position with `p` holding before it - OR `q` never holds and `p` holds forever | `(window <= 4) until (state == Done)` |

Restrictions:

- `next` requires a temporal-operator-free body.
- `always[N]` is allowed only at top level or under boolean connectives -
  never under another temporal operator.
- `bounded_eventually[N]` bodies must be temporal-operator-free; the operator
  may not be negated and may not nest under another `bounded_eventually` or
  under `next` (restrictions R1-R4, section 7).

### `value_at(time, expr)` - read a variable at another sample

Unlike the temporal operators above (which take a FORMULA and shift WHEN it is
checked), `value_at` is an EXPRESSION operator: it takes an expression and
evaluates it at a designated sample, returning that sample's value for use in
the CURRENT sample's comparison. It has its inner expression's type (bool,
bit<N>, enum) and appears anywhere an expression may - inside atoms, comparisons,
arithmetic.

| `time` | the expression is evaluated at |
|---|---|
| `now` | the current sample's post-step value - identical to writing the bare expression (a symmetry no-op) |
| `prev` | the PREVIOUS sample's post-step value (= the current sample's pre-step value) |
| `trigger` | the enclosing obligation's TRIGGER SAMPLE - the sample where the antecedent held (`A -> be[N](B)`), the activation sample (`A -> always(B)`), or sample 0 for a top-level one-shot BE |
| `trigger_prev` | the sample BEFORE the trigger sample (vacuously satisfied instance if the trigger is at sample 0) |

The trigger forms are legal ONLY inside an obligation body where a trigger
sample exists - a bounded-eventually consequent of an implication, a persistent
always consequent, or a top-level one-shot BE. Bare top level, plain `always`
bodies without an implication, `until` operands, and positions under `next`
have no trigger sample: the validator rejects a reference there (SEMANTICS 5.6
carries the full rule). They compose freely with payload capture: a capture
reads a PAYLOAD field at the trigger sample, `value_at(trigger, ...)` reads a
STATE variable there.

Why it exists: property bodies read variables at the current sample's POST-step
value. To compare a payload against a variable's value from BEFORE the current
step ("did this append advance the log index beyond what it was?"), you need the
pre-step referent - that is `prev`. Example:

```rfs
// every emitted AppendEntry advanced last_log_index beyond its PRE-step value
prop log_append_only_advances :
  always (output_has(AppendEntry) -> input_is(AppendOk(A(idx))) && idx > value_at(prev, last_log_index)) ;
```

A post-step read of `last_log_index` would return the very value being compared,
so only `prev` states this invariant. See `examples/valid/59_value_at_prev.rfs`
and the worked walkthrough in section 11.

Rules:
- **No nested `value_at`** inside the expression - each is a single-step reference.
- **Temporal operators cannot appear inside** the expression (they are formula
  constructors, not expressions).
- **Sample 0 is vacuous for `prev`**: there is no previous sample, so a
  prev-bearing universal check is simply not performed at sample 0 (it can only
  miss a violation there, never false-fail). Under `next`, the check moves to
  sample s+1 >= 1, so `next (value_at(prev, e))` is never vacuous.
- `value_at` is a formula-language operator: it is rejected in transition guards,
  assignments, initializers, and emit arguments.

## 5. Bounded eventually: the obligation model

`bounded_eventually[N] (f)` is a countdown OBLIGATION:

- **Top level** (no enclosing temporal operator): pending from sample 0 - `f`
  must hold at some sample in `[0, N-1]`; if never, the violation is CONFIRMED
  at sample N-1. For N = 0 the body must hold at sample 0 itself.
- **As the consequent of `p -> bounded_eventually[N] (f)`**: for every anchor
  sample i where `p(i)` holds, `f` must hold within `[i, i+N-1]`; confirmed at
  i+N-1 if it never does. A re-trigger while pending is IGNORED (the pending
  obligation has the earliest deadline). At TOP LEVEL this implication is
  ONE-SHOT: only `p(0)` can start the countdown.
- **Inside `always`/`always[N]` bodies**: the reactive "whenever p, then f
  within N" form - anchors at every sample of that range.

The exact stepping algorithm (both backends render this):

```text
a = in_range(s) && eval(trigger at s)
b = eval(body at s)
if not pending and a:      pending = true; remaining = N; trigger_step = s
if pending:
    if b:                  pending = false
    else:                  remaining -= 1
                           if remaining == 0: VIOLATION confirmed at sample s
```

Worked countdown (N = 3, trigger at i, body never holds): remaining 3->2 at
s=i, 2->1 at s=i+1, 1->0 at s=i+2 - violation CONFIRMED at i+2.

```mermaid
stateDiagram-v2
    [*] --> Idle : not pending
    Idle --> Pending : trigger fires (remaining = N)
    Pending --> Idle : body holds (obligation cleared)
    Pending --> Pending : body fails, remaining -= 1
    Pending --> Violated : remaining reaches 0
    Violated --> [*]
```

## 6. Liveness: eventually and until (MC-only)

```rfs
prop terminates : eventually (state == Done) ;
prop bound_until_done : (next_seq - acked <= 4) until (state == Done) ;
```

- `eventually (p)` is STRONG liveness: p must hold at SOME position of EVERY
  infinite path from the initial configuration.
- RFS `until` IS **weak** until: `p until q` holds if q eventually holds with
  p before it, OR q never holds and p holds forever. Strong until is
  expressible as `p until q && eventually q`; there is no separate operator.
- Precedence: `!` binds tighter than `until`; `&&`/`||`/`->` bind looser -
  compound operands need parentheses: `(a && b) until c`.
- A top-level liveness property may combine obligations with boolean
  operators at the top level; obligation operands must be BOOLEAN formulas.
  Deeper nesting produces a codegen diagnostic (never a parse error) and the
  property is SKIPPED - the binary still compiles and runs without it.
- Liveness formulas are NOT monitorable: production/test codegen skips them
  with the identical warning in every backend; only the model checker checks
  them. A liveness violation is reported as a LASSO (prefix + cycle) - see
  [MODEL_CHECKING.md](MODEL_CHECKING.md#counterexamples).
- **Under smt-bounded:** every temporal form above is checkable under
  `--mode smt-bounded` - `next` and one-shot `bounded_eventually[N]` in the
  default class (weak at trace death, matching exact mode), and the FULL class
  (`until`, nested temporals) behind `--full-properties`. What still differs
  from exact mode: [MODEL_CHECKING.md section 10](MODEL_CHECKING.md#10-smt-bounded-vs-exact-mode-residual-differences).

## 7. The monitor subset and skip reasons

Every IN-SUBSET property/assumption compiles to an ONLINE MONITOR: a small
per-label state machine stepped once per sample, in BOTH backends.

- In `test` and `mc` artifacts monitors are ALWAYS active.
- In PRODUCTION artifacts they are gated on debug builds (`#[cfg(debug_assertions)]`
  in Rust, `-DRFS_PROPERTY_MONITORS` in C) - zero cost in release.

Formulas outside the subset still parse and validate, but codegen in EVERY
backend emits the identical warning and generates no monitor for that label:

```text
property '<name>' is outside the monitor subset; skipped
```

The restrictions (R1-R4):

- **R1:** no `bounded_eventually` under negation.
- **R2:** a `bounded_eventually[N] b` node requires `b` temporal-operator-free
  and may appear at top level or inside an `always`/`always[N]` body - except
  under another `bounded_eventually`, not under `next`. Its trigger is the
  implication antecedent when it is directly the consequent of `->`, else true.
- **R3:** `always[N]` only at top level or under boolean connectives.
- **R4:** `next` allowed anywhere safety is allowed, except inside a
  bounded-eventually body.

### What `rfs info` reports

`rfs info` shows each property/assumption with its monitor status. Real output
for [examples/valid/43_sliding_window.rfs](../../examples/valid/43_sliding_window.rfs):

```text
  properties:
    window_bound: always (((next_seq - acked) <= 4)) - monitored
    terminates: eventually ((state == Done)) - skipped: liveness operators (eventually/until) are outside the monitor subset
    bounded_until_done: ((next_seq - acked) <= 4) until (state == Done) - skipped: liveness operators (eventually/until) are outside the monitor subset
  assumptions:
    env_tick: always (bounded_eventually[5] (input_is(Tick))) - monitored
```

```mermaid
flowchart TD
    F[prop or assume formula] --> Q{inside monitor subset R1-R4 and no eventually/until?}
    Q -->|yes| M[online monitor generated, both backends]
    Q -->|no| W[warning: outside the monitor subset; skipped - no monitor]
    M --> T[test/mc artifacts: always active]
    M --> P[production artifacts: debug builds only]
```

## 8. Assumptions and handler policies

Assumption monitors are ALWAYS ACTIVE in generated code (never build-gated,
unlike property monitors). A confirmed assumption violation at a step is routed
through the ASSUMPTION HANDLER, which returns a policy:

| Policy | Effect |
|---|---|
| `Continue` | the step proceeds as if nothing happened (violation recorded in statistics/traces) |
| `Stop` | the step returns an assumption-violation error (`StepError::AssumptionViolation { label }` / C `RFS_ASSUMPTION_VIOLATION`); state is NOT updated |
| `Panic` | the program panics/aborts with the label |

- The plain production entry point `Fsm::step(input)` uses the PANIC handler;
  `Fsm::step_with_handler(input, handler)` lets callers choose. The C backend
  mirrors this with a function-pointer handler (default aborts).
- **Sample-0 rule:** if an active assumption is already violated at the
  initial configuration, the CONSTRUCTOR panics (production and MC binaries
  alike) - assumptions must hold initially by design.
- **Selection:** `--assumes all|none|labels` (default `all`) picks which
  assumptions are active; unknown labels in the list are SILENTLY DROPPED. In
  exact MC, an assumption violation on a successor PRUNES that successor -
  checked BEFORE property violations (a successor violating both is pruned,
  not reported). `--assumes none` explores everything.
- **Out-of-subset assumptions** (containing `eventually`/`until`, or breaking
  R1-R4) generate NO monitor and are skipped with the identical warning -
  they are NOT enforced anywhere; express environment liveness guarantees in
  bounded form if you need them checked.

## 9. Strong vs weak liveness, and fairness

- **Strong liveness** (`eventually p`): p must occur on every infinite path - a
  scheduler that starves p forever is a counterexample.
- **Weak until** (`p until q`): the "q never holds but p holds forever"
  branch means weak until does NOT force progress toward q; combine with
  `eventually q` to require it.
- **Fairness:**
  - Deterministic mode (default): environment fairness by construction - every
    input is explored adversarially and there is no scheduler nondeterminism,
    so NO fairness filter applies; every reachable cycle is a valid
    counterexample candidate.
  - `--nondet` mode: STRONG TRANSITION FAIRNESS. A bad cycle is a valid
    counterexample only if EVERY transition enabled at some state of the cycle
    is taken on the cycle (each cycle state must have exactly one explored
    successor, fully expanded in truncated mode).
- `--nondet` itself: every enabled transition becomes a separate successor
  (all matches, in firing order) instead of first-match-wins - use it to check
  properties against ALL resolutions of overlapping guards. See
  [FAQ.md](FAQ.md#nondeterministic-mc-vs-deterministic-production).

## 10. Worked examples: specs 13, 15, 16, 42

All four are in `examples/valid/`; every result below is the ACTUAL output of
`rfs mc-ref <spec>` (exact mode) in this repository.

### 13 - safety + next
[13_properties_safety.rfs](../../examples/valid/13_properties_safety.rfs):

```rfs
prop no_bad : always (state != Bad) ;
prop returns_good : always (input_is(ToGood) -> next (state == Good)) ;
```

`no_bad` is a plain invariant; `returns_good` says "the sample AFTER every
ToGood is in Good". Exact MC explores the input `ToBad` from the initial state
and reports the FIRST confirmed violation:

```text
FAIL
model-check summary: status=fail states=1 transitions=2 max_depth=0 reason=property-violation label=no_bad step=1
  unexpected terminations: 0
  monitor size: 1 bits
  memory estimate: 33 bytes
property violation: no_bad
  violation step: 1
  vars at violation step: Vars
counterexample trace:
  initial state=State::Good vars=Vars
  step 0 input=Input::ToBad outputs=[] from=State::Good to=State::Bad vars=Vars
```

(Exit code 1. The machine is genuinely bad - `ToBad` is a legal input with no
guard, so the invariant cannot hold; see [FAQ.md](FAQ.md) for how assumptions
and guards change this.)

### 15 - bounded eventually as an implication consequent
[15_bounded_eventually.rfs](../../examples/valid/15_bounded_eventually.rfs):

```rfs
prop start_finish : always (input_is(Start) -> bounded_eventually[3] (output_has(Finished))) ;
```

"Whenever Start is consumed, Finished is emitted within 3 samples." The
`always` makes this the REACTIVE form: every Start re-arms the obligation.
The property holds, and exact MC PASSES - because `Complete` is declared a
terminal state (task 5D), so reaching it is a normal end, not a deadlock:

```text
PASS (complete)
model-check summary: status=pass-complete states=3 transitions=2 max_depth=2
  unexpected terminations: 2
```

Before task 5D this spec deadlocked at `Complete` (a no-exit state), the most
common "my spec works but MC fails" case - see
[FAQ.md](FAQ.md#why-does-my-working-spec-fail-mc-with-deadlock). Declaring the
sink `terminal` is now the preferred fix over adding absorbing self-loops.

### 16 - next
[16_next_property.rfs](../../examples/valid/16_next_property.rfs):

```rfs
prop goes_to_b : always (input_is(Go) -> next (state == B)) ;
```

One-sample delay: after every Go, the next sample is in B. Holds here; exact
MC PASSES because `B` is declared a terminal state (task 5D) - reaching it is a
normal end, not a deadlock:

```text
PASS (complete)
model-check summary: status=pass-complete states=2 transitions=1 max_depth=1
  unexpected terminations: 0
  monitor size: 1 bits
```

### 42 - concurrent bounded obligations + assumption
[42_bounded_liveness_protocol.rfs](../../examples/valid/42_bounded_liveness_protocol.rfs)
is the Phase 3 showcase: a retry protocol with an environment assumption and
two obligations that can be PENDING AT THE SAME TIME:

```rfs
assume env_tick : always (bounded_eventually[4] (input_is(Tick))) ;
prop start_responds : always (input_is(Start) -> bounded_eventually[5] (output_has(Sent) || input_is(Ack))) ;
prop retry_responds : always (state == Sending && output_has(Sent) -> bounded_eventually[8] (output_has(Sent) || input_is(Ack))) ;
```

- `env_tick`: a Tick arrives within every 5 samples (the environment keeps
  time).
- `start_responds`: a Start is answered by the immediate Sent emission or an
  Ack within 5 samples.
- `retry_responds`: a retry (Sent while Sending) is followed by another Sent or
  an Ack within 8 samples - bounds chosen consistent with `env_tick` and the
  timer, so both obligations can be pending concurrently without spurious
  violations.

Exact MC on the spec:

```text
PASS (complete)
model-check summary: status=pass-complete states=2051 transitions=2051 max_depth=1026
  unexpected terminations: 1027
```

`Done` is declared a terminal state (task 5D), so reaching it is a normal end,
not a deadlock - no self-loop arms are needed. The monitors themselves (packed
monitor state in the configuration encoding) are exercised by the generated
test/mc artifacts and the differential suites. Before task 5D this spec
deadlocked at `Done`; declaring it `terminal` is what makes it pass complete.

For trace-by-trace visualizations of these operators - hold cases AND violation
cases on a discrete time axis - see [section 11](#11-temporal-operators-visualized).

## 11. Temporal operators, visualized

This section builds intuition for the temporal operators the way the classic
LTL teaching material does: a formula on top, a discrete time axis below,
per-sample truth values, and clearly marked regions where the formula HOLDS and
where it is VIOLATED. The core idea being taught: **temporal operators are
statements about WINDOWS of the trace, not about single states.**

Rendering note: binary images are prohibited in this documentation set, so each
visualization is an annotated ASCII timeline in a code fence - a header row of
sample indices `t0..tN`, one row per relevant proposition/state/atom with T/F
marks, and a final row marking the formula's verdict per sample. Every VIOLATION
timeline below is backed by a REAL `rfs mc-ref` counterexample (quoted verbatim,
re-verified byte-for-byte against a fresh run of the referenced spec); every
HOLD timeline is constructed from the spec's transition table and marked as an
illustrative walk-through, because mc-ref only prints FAIL traces.

**The teaching set** (selected so that each example covers a temporal concept no
other selected example covers):

| # | Example | Formula (abridged) | Concept it uniquely teaches |
|---|---------|--------------------|------------------------------|
| 11.1 | [coap_retransmit](../../crates/examples/coap_retransmit/README.md) `ack_or_abort` | `always (state == AwaitingAck -> bounded_eventually[16] (...))` | the REACTIVE bounded obligation: re-armed at every anchor sample, earliest deadline wins |
| 11.2 | [coap_retransmit](../../crates/examples/coap_retransmit/README.md) `env_timeout` | `assume always (bounded_eventually[3] (input_is(Timeout)))` | the assumption/property distinction made visual: what an assumption PRUNES vs what a property CHECKS |
| 11.3 | [vending_machine](../../crates/examples/vending_machine/README.md) `jam_resets_to_idle` | `always (input_is(Jam) -> next (state == Idle))` | the `next`-form step semantic, including WEAK-AT-TRACE-DEATH |
| 11.4 | [vending_machine](../../crates/examples/vending_machine/README.md) `no_dispense_underpaid` | `always (output_has(Dispense) -> money >= price)` | the `output_has` anchoring atom: a property anchored on what the machine EMITTED |
| 11.5 | [uav_flight_modes](../../crates/examples/uav_flight_modes/README.md) `geofence_held` | `always (input_is(GeoBreach) -> state == Rtl \|\| state == Failsafe)` | the `input_is` anchoring atom + the POST-TRANSITION sampling rule made concrete |
| 11.6 | [watchdog_reset](../../crates/examples/watchdog_reset/README.md) `window_enforced` | `always (input_is(Feed) && last_feed_rem > 5 -> state == WindowViolation)` | the WITNESS variable: making an otherwise-unobservable pre-step fact checkable |
| 11.7 | [spec 43](../../examples/valid/43_sliding_window.rfs) `bounded_until_done` + a scratch one-shot spec | `(next_seq - acked <= 4) until (state == Done)`; `bounded_eventually[4] (state == Done)` at top level | weak `until` (MC-only liveness, the two hold branches) and the ONE-SHOT top-level obligation (no corpus spec uses it - a genuine coverage gap) |
| 11.8 | [raft_election_log](../../crates/examples/raft_election_log/README.md) `log_append_only_advances` | `always (output_has(AppendEntry) -> input_is(AppendOk(A(idx))) && idx > value_at(prev, last_log_index))` | the `value_at(prev)` pre-step referent: payload vs prior state |
| 11.9 | [spec 60](../../examples/valid/60_value_at_trigger.rfs) `correlate` + a scratch stale-counter twin | `always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter)))` | the `value_at(trigger)` trigger-sample referent: payload vs STATE variable at the moment the obligation fires |

Operator coverage across the set: `always` (11.1-11.6), `next` (11.3),
`bounded_eventually[N]` reactive (11.1, 11.2) and one-shot (11.7), `until`
(11.7), the `input_is` / `output_has` anchoring atoms (11.2, 11.4, 11.5, 11.6),
assumptions as a first-class citizen (11.2), and the `value_at` expression
operator - `prev` (11.8) and `trigger` (11.9).

### 11.1 coap_retransmit `ack_or_abort` - the reactive bounded obligation

[coap_retransmit/pass.rfs](../../crates/examples/coap_retransmit/pass.rfs):

```rfs
prop ack_or_abort : always (state == AwaitingAck -> bounded_eventually[16] (state == Idle || state == Aborted)) ;
```

Read it as: **at every sample where the machine is waiting for an ACK, an
obligation is armed that expires 16 samples later** - by then the exchange must
have ended (Idle after an ACK, or Aborted after the retry cap). The `always`
makes this the REACTIVE form (section 5): every AwaitingAck sample re-arms the
countdown. A re-trigger while an obligation is already pending is IGNORED - the
pending obligation keeps its earliest deadline. The body is temporal-operator-
free, as R2 requires.

**HOLD case** (illustrative walk-through from the transition table - a successful
exchange with two retransmissions):

```text
sample:         t0        t1         t2         t3         t4
input:          -         Request    Timeout    Timeout    Ack(token match)
state (after):  Idle      AwaitingAck AwaitingAck AwaitingAck Idle
retries:        0         1          2          3          3
trigger (AwaitingAck): F       T          T          T          F
obligation:     -         armed @t1, deadline t16  pending    pending    CLEARED at t4
formula:        HOLD      HOLD       HOLD       HOLD       HOLD
```

Walk: at `t0` the machine is Idle - trigger false, nothing to check. At `t1`
Request is consumed and the machine enters AwaitingAck with retries=1 - trigger
TRUE, obligation armed with deadline `t1+15 = t16`. At `t2`/`t3` the Timeout
retransmissions keep it in AwaitingAck - body false, countdown running (far from
the deadline). At `t4` the matching Ack arrives and the machine returns to Idle
- body TRUE, obligation cleared 12 samples before its deadline. Every other
sample has trigger false, so the implication holds vacuously there.

Real output of `rfs mc-ref pass.rfs` (exact mode; byte-identical to a fresh run):

```text
PASS (complete)
model-check summary: status=pass-complete states=13058 transitions=3355906 max_depth=12
  unexpected terminations: 3342848
  first unexpected: config 0 input index 256
  monitor size: 9 bits
  memory estimate: 457030 bytes
```

**VIOLATION case** (REAL pinned counterexample -
[fail.rfs](../../crates/examples/coap_retransmit/fail.rfs) removes the retry cap,
so a lost ACK loops forever):

```text
sample:         t0        t1         t2   ...   t15        t16
input:          -         Request    Timeout ...  Request    Request
state (after):  Idle      AwaitingAck Await... AwaitAck     AwaitAck
retries:        0         1          2   ...   6          6
trigger:        F         T          T   ...   T          T
obligation:     -         armed @t1, deadline t16  pending ... CONFIRMED at t16
formula:        HOLD      HOLD       HOLD ...  HOLD       VIOLATED
```

Walk: the obligation arms at `t1` (first AwaitingAck sample) with deadline
`t16`. The environment never sends a matching Ack - only Timeouts (retransmit,
countdown continues) and mismatched Requests (RESET, still AwaitingAck). At
`t16` the body is still false when the deadline arrives - violation CONFIRMED.
Note `retries` at the violation step: 6 - the counter grew but never reached the
cap that would have aborted the exchange, because the cap transition was removed.

Real output of `rfs mc-ref fail.rfs` (pinned in
`crates/examples/coap_retransmit/captures/mcref-fail.txt`, re-verified against a
fresh run):

```text
FAIL
model-check summary: status=fail states=56064 transitions=12763649 max_depth=15 reason=property-violation label=ack_or_abort step=16
  unexpected terminations: 12713985
  first unexpected: config 0 input index 256
  monitor size: 9 bits
  memory estimate: 1962240 bytes
property violation: ack_or_abort
  trigger step: 1
  vars at trigger step: Vars { token: 0, retries: 1 }
  violation step: 16
  vars at violation step: Vars { token: 0, retries: 6 }
counterexample trace:
  initial state=State::Idle vars=Vars { token: 0, retries: 0 }
  step 0 input=Input::Request_T { token: 0 } outputs=[Output::SendCon] from=State::Idle to=State::AwaitingAck vars=Vars { token: 0, retries: 1 }
  step 1 input=Input::Timeout outputs=[Output::SendCon] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 2 }
  step 2 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 2 }
  step 3 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 2 }
  step 4 input=Input::Timeout outputs=[Output::SendCon] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 3 }
  step 5 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 3 }
  step 6 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 3 }
  step 7 input=Input::Timeout outputs=[Output::SendCon] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 4 }
  step 8 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 4 }
  step 9 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 4 }
  step 10 input=Input::Timeout outputs=[Output::SendCon] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 5 }
  step 11 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 5 }
  step 12 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 5 }
  step 13 input=Input::Timeout outputs=[Output::SendCon] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 6 }
  step 14 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 6 }
  step 15 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 6 }
```

The fix restores the cap transition (`Timeout where retries >= 4 -> Aborted`);
`rfs mc-ref fixed.rfs` returns to `PASS (complete)` with the identical summary
line as the pass run above.

### 11.2 coap_retransmit `env_timeout` - what an assumption prunes

The same spec carries the environment contract:

```rfs
assume env_timeout : always (bounded_eventually[3] (input_is(Timeout))) ;
```

"A Timeout arrives within every 3 samples." An assumption is NOT a claim about
the machine - it is a restriction on which input sequences are CONSIDERED. In
model checking, a successor that violates an active assumption is PRUNED from
exploration (never reported as a violation); in generated code it is routed
through the assumption handler (section 8). Same language as properties,
different role - section 1's distinction made visual.

**SATISFYING trace** (illustrative - Timeouts arrive inside every window):

```text
sample:         t0        t1        t2        t3        t4        t5
input:          -         Request   Timeout   Ack       Timeout   Request
samples since last Timeout:  -        1         0(reset) 1         0(reset) 1
window (deadline 3):         ok       ok        ok       ok        ok       ok
assumption:     HOLD      HOLD      HOLD      HOLD      HOLD      HOLD
```

**PRUNED trace** (illustrative - four non-Timeout inputs in a row):

```text
sample:         t0        t1        t2        t3        t4
input:          -         Request   Request   Request   Request
samples since last Timeout:  -        1         2         3(deadline) 4 > deadline
assumption:     HOLD      HOLD      HOLD      HOLD      PRUNED (with assumption)
                                                        VIOLATED (without it)
```

With the assumption active, the t4 successor simply does not exist in the
explored state space. The real contrast - run the SAME spec with and without
the assumption:

```text
# rfs mc-ref pass.rfs            (default: --assumes all)
PASS (complete)
model-check summary: status=pass-complete states=13058 transitions=3355906 max_depth=12
  unexpected terminations: 3342848
  first unexpected: config 0 input index 256
  monitor size: 9 bits
  memory estimate: 457030 bytes

# rfs mc-ref pass.rfs --assumes none
FAIL
model-check summary: status=fail states=15105 transitions=3618818 max_depth=15 reason=property-violation label=ack_or_abort step=16
  unexpected terminations: 3604737
  first unexpected: config 0 input index 256
  monitor size: 6 bits
  memory estimate: 528675 bytes
property violation: ack_or_abort
  trigger step: 1
  vars at trigger step: Vars { token: 0, retries: 1 }
  violation step: 16
  vars at violation step: Vars { token: 0, retries: 1 }
counterexample trace:
  initial state=State::Idle vars=Vars { token: 0, retries: 0 }
  step 0 input=Input::Request_T { token: 0 } outputs=[Output::SendCon] from=State::Idle to=State::AwaitingAck vars=Vars { token: 0, retries: 1 }
  step 1 input=Input::Request_T { token: 1 } outputs=[Output::SendReset] from=State::AwaitingAck to=State::AwaitingAck vars=Vars { token: 0, retries: 1 }
  ... (mismatched Requests forever - Timeout is starved)
```

Read the two reports together: without the assumption, the environment may send
mismatched Requests forever and never a Timeout - `retries` stays frozen at 1
(no retransmission ever happens), the exchange sits in AwaitingAck past its
deadline, and `ack_or_abort` fails at step 16. The machine did nothing wrong;
the starving environment is exactly what the assumption excludes. That is the
whole point of the property/assumption split: **the assumption does not make
the machine better - it removes impossible environments from consideration.**

### 11.3 vending_machine `jam_resets_to_idle` - the next form, weak at trace death

[vending_machine/pass.rfs](../../crates/examples/vending_machine/pass.rfs):

```rfs
prop jam_resets_to_idle : always (input_is(Jam) -> next (state == Idle)) ;
```

"The sample AFTER every Jam is in Idle." `next` shifts the check one sample to
the right: at a sample that consumes a Jam, the obligation is not about THIS
sample's state but about the NEXT one. The structural reason it holds here:
Jam fires only from Dispensing and lands in the Jam state, whose ONLY exit is
`Reset -> Idle`. So after a Jam sample the next input is either Reset (next
sample: Idle - obligation met) or something unhandled (the path TERMINATES -
there is no next sample).

**HOLD case, branch 1** (illustrative - the reset path):

```text
sample:         t0          t1        t2
input:          -           Jam       Reset
state (after):  Dispensing  Jam       Idle
input_is(Jam):  F           T         F
next-obligation:-           armed @t1 CLEARED at t2 (Idle)
formula:        HOLD        HOLD      HOLD
```

**HOLD case, branch 2 - WEAK AT TRACE DEATH** (illustrative - an unhandled input
after the Jam):

```text
sample:         t0          t1           t2
input:          -           Jam          Coin (unhandled in Jam)
state (after):  Dispensing  Jam          (path terminates - no successor)
input_is(Jam):  F           T            -
next-obligation:-           armed @t1    VACUOUS (no next sample exists)
formula:        HOLD        HOLD         HOLD
```

This is the weak-at-trace-death behavior of `next` (SEMANTICS section 8.3):
an obligation whose check point lies past the end of a dead path cannot fail.
It is exactly the form that FALSE-FAILED under smt-bounded before task 3A's
liveness gate (an intervening unhandled input froze the Jam configuration and
the old engine checked `next(state == Idle)` against the frozen artifact).

Real output of `rfs mc-ref pass.rfs` (byte-identical to a fresh run):

```text
PASS (complete)
model-check summary: status=pass-complete states=6465 transitions=239467 max_depth=15
  unexpected terminations: 219548
  first unexpected: config 0 input index 64
  monitor size: 1 bits
  memory estimate: 232740 bytes
```

**VIOLATION case** (REAL - a scratch teaching spec fenced here, where Jam's only
exit goes to Stuck instead of Idle):

```rfs
module jam_next_bad {
  enum State { Idle, Jam, Stuck }
  initial Idle

  event Jam
  event Reset

  prop jam_resets_to_idle : always (input_is(Jam) -> next (state == Idle)) ;

  transition Idle on Jam { next Jam; }
  # DEFECT: Jam's only exit goes to Stuck, not Idle.
  transition Jam on Reset { next Stuck; }
}
```

```text
sample:         t0        t1        t2
input:          -         Jam       Reset
state (after):  Idle      Jam       Stuck
input_is(Jam):  F         T         F
next-obligation:-         armed @t1 VIOLATED at t2 (Stuck, not Idle)
formula:        HOLD      HOLD      VIOLATED
```

Real output of `rfs mc-ref` on that spec (pinned verbatim):

```text
FAIL
model-check summary: status=fail states=2 transitions=2 max_depth=1 reason=property-violation label=jam_resets_to_idle step=2
  unexpected terminations: 2
  first unexpected: config 0 input index 1
  monitor size: 1 bits
  memory estimate: 66 bytes
property violation: jam_resets_to_idle
  violation step: 2
  vars at violation step: Vars
counterexample trace:
  initial state=State::Idle vars=Vars
  step 0 input=Input::Jam outputs=[] from=State::Idle to=State::Jam vars=Vars
  step 1 input=Input::Reset outputs=[] from=State::Jam to=State::Stuck vars=Vars
```

### 11.4 vending_machine `no_dispense_underpaid` - the output_has anchor

The same spec anchors a property on what the machine EMITTED rather than what
it received:

```rfs
prop no_dispense_underpaid : always (output_has(Dispense) -> money >= price) ;
```

`output_has(Dispense)` is true at a sample iff AT LEAST ONE output emitted on
the transition just taken matches the pattern - `Dispense` is a unit output, so
this simply means "a Dispense went out this step". The implication then checks
the POST-step values: after the dispense step, the held money must cover the
price.

**HOLD case** (illustrative - full payment, then dispense):

```text
sample:         t0        t1          t2           t3
input:          -         Coin(50)    Select       DispenseCmd
state (after):  Idle      CoinInserted ProductSelected Dispensing
money:          0         50          50           50
output_has(Dispense): F     F           F            T
formula:        HOLD      HOLD        HOLD           HOLD (50 >= 50)
```

**VIOLATION case** (REAL pinned counterexample -
[fail.rfs](../../crates/examples/vending_machine/fail.rfs) removes the
full-payment guard, so a product is dispensed on partial payment):

```text
sample:         t0        t1          t2           t3
input:          -         Coin(0)    Select       DispenseCmd
state (after):  Idle      CoinInserted ProductSelected Dispensing
money:          0         0           0            0
output_has(Dispense): F     F           F            T
formula:        HOLD      HOLD        HOLD           VIOLATED (0 >= 50 is false)
```

Real output of `rfs mc-ref fail.rfs` (pinned in
`crates/examples/vending_machine/captures/mcref-fail.txt`, re-verified against a
fresh run):

```text
FAIL
model-check summary: status=fail states=129 transitions=4226 max_depth=2 reason=property-violation label=no_dispense_underpaid step=3
  unexpected terminations: 455
  first unexpected: config 0 input index 64
  monitor size: 0 bits
  memory estimate: 4644 bytes
property violation: no_dispense_underpaid
  violation step: 3
  vars at violation step: Vars { money: 0, price: 50, stock: 3, owed: 14, change_out: 14 }
counterexample trace:
  initial state=State::Idle vars=Vars { money: 0, price: 50, stock: 3, owed: 0, change_out: 0 }
  step 0 input=Input::Coin_C { amt: 0 } outputs=[] from=State::Idle to=State::CoinInserted vars=Vars { money: 0, price: 50, stock: 3, owed: 0, change_out: 0 }
  step 1 input=Input::Select outputs=[] from=State::CoinInserted to=State::ProductSelected vars=Vars { money: 0, price: 50, stock: 3, owed: 0, change_out: 0 }
  step 2 input=Input::DispenseCmd outputs=[Output::Dispense] from=State::ProductSelected to=State::Dispensing vars=Vars { money: 0, price: 50, stock: 3, owed: 14, change_out: 14 }
```

Two things to notice in the report. First, the violation is anchored on the
EMITTING step (step 2 emits Dispense; the check runs at that same sample with
post-step values). Second, `owed: 14` - the dispense computed `money - price =
0 - 50`, which wraps to 14 in bit<6> unsigned arithmetic. The guard's absence
lets the machine dispense for free AND record a nonsense debt; the property
catches the first half, and the sibling invariant `correct_change`
(`output_has(ReturnChange) -> change_out == owed`) would catch the second.

### 11.5 uav_flight_modes `geofence_held` - input_is anchoring + post-transition sampling

[uav_flight_modes/pass.rfs](../../crates/examples/uav_flight_modes/pass.rfs):

```rfs
prop geofence_held : always (input_is(GeoBreach) -> state == Rtl || state == Failsafe) ;
```

This makes the POST-TRANSITION sampling rule (section 2) concrete. At a sample
that consumes GeoBreach, `state` is already the TARGET state of that step - so
the property says "the very transition that reacts to a geofence breach lands
in Rtl or Failsafe", not "at some later point the machine will be in Rtl".
Every GeoBreach arm in the spec (`Takeoff/Hover/Mission on GeoBreach -> Rtl`,
`Rtl on GeoBreach -> Rtl`) satisfies that by construction.

**HOLD case** (illustrative - a breach while hovering):

```text
sample:         t0          t1            t2
input:          -           GeoBreach     HomeReached
state (after):  Hover       Rtl           Landing
input_is(GeoBreach): F        T             F
formula:        HOLD        HOLD (Rtl)    HOLD
```

**VIOLATION case** (REAL - a scratch teaching spec fenced here, where the breach
is ignored while hovering):

```rfs
module geofence_bad {
  enum State { Hover, Rtl, Failsafe }
  initial Hover

  event GeoBreach
  event Land

  prop geofence_held : always (input_is(GeoBreach) -> state == Rtl || state == Failsafe) ;

  # DEFECT: the breach is ignored while hovering.
  transition Hover on GeoBreach { next Hover; }
  transition Hover on Land { next Rtl; }
  transition Rtl on GeoBreach { next Rtl; }
}
```

```text
sample:         t0          t1
input:          -           GeoBreach
state (after):  Hover       Hover
input_is(GeoBreach): F        T
formula:        HOLD        VIOLATED (Hover is neither Rtl nor Failsafe)
```

Real output of `rfs mc-ref` on that spec (pinned verbatim):

```text
FAIL
model-check summary: status=fail states=1 transitions=1 max_depth=0 reason=property-violation label=geofence_held step=1
  unexpected terminations: 0
  monitor size: 0 bits
  memory estimate: 33 bytes
property violation: geofence_held
  violation step: 1
  vars at violation step: Vars
counterexample trace:
  initial state=State::Hover vars=Vars
  step 0 input=Input::GeoBreach outputs=[] from=State::Hover to=State::Hover vars=Vars
```

The counterexample is a single step: the breach is consumed, the machine stays
in Hover, and the post-step check fails immediately. Contrast with 11.3's
`next` form - there the check point is one sample LATER; here it is the SAME
sample as the anchoring input.

### 11.6 watchdog_reset `window_enforced` - the witness variable

[watchdog_reset/pass.rfs](../../crates/examples/watchdog_reset/pass.rfs):

```rfs
prop window_enforced : always (input_is(Feed) && last_feed_rem > 5 -> state == WindowViolation) ;
```

The watchdog re-arms its countdown to 8 on every accepted feed; a feed that
arrives with more than 5 ticks still remaining is TOO EARLY and must fault. The
difficulty: after the transition runs, `remaining` has already been overwritten
by the re-arm - "the feed was too early" would be unobservable. The spec solves
this with a WITNESS variable:

```rfs
var last_feed_rem: bit<8> init 8   # the countdown captured at the last Feed (before any re-arm)
```

The too-early arm captures `last_feed_rem = remaining` BEFORE faulting; the
in-window arm captures it before re-arming. The property then reads the witness
at the post-step sample: a Feed whose captured countdown was above 5 must have
landed in WindowViolation.

**Status after Phase 18 task 8B (cross-sample binding):** this witness idiom is
NOT superseded by formula binding - it captures a VARIABLE's pre-step value
(`remaining` before the re-arm overwrites it), and formula binding captures
PAYLOAD fields only, never variables. What task 8B DID retire is the CROSS-SAMPLE
witness workaround: ordering invariants that correlate one sample's payload with
a later sample's ("an Evt(x,y) must be followed by an Evt2(y,x)") are now native
bound formulas - see [58_formula_cross_sample_correlation.rfs](../../examples/valid/58_formula_cross_sample_correlation.rfs).
The pre-step-variable class (this example, plus the C1/C5 catalogue entries in
`INEXPRESSIBLE.md`) still needs a witness variable; a `prev(expr)` past operator
is the recorded extension proposal that would retire it.

**HOLD case, branch 1** (illustrative - a too-early feed faults):

```text
sample:         t0          t1          t2
input:          -           Tick        Feed
remaining (pre-step): 8       7          7  (> 5: too early)
last_feed_rem:    8           8          7  (captured pre-arm)
state (after):  Running     Running     WindowViolation
antecedent (Feed && last_feed_rem > 5): F      F          T
formula:        HOLD        HOLD        HOLD (WindowViolation)
```

**HOLD case, branch 2** (illustrative - an in-window feed re-arms without faulting):

```text
sample:         t0   ...   t6          t7
input:          -    ...   Tick        Feed
remaining (pre-step): 8   ...   5          5  (<= 5: in window)
last_feed_rem:    8   ...   8          5  (captured pre-arm)
state (after):  Running ...  Running    Running
antecedent:       F   ...   F          F  (5 > 5 is false - antecedent never true)
formula:        HOLD  ...   HOLD       HOLD (vacuously)
```

**VIOLATION case** (REAL pinned counterexample -
[fail.rfs](../../crates/examples/watchdog_reset/fail.rfs) widens the window
guard, so a too-early feed is petted through instead of faulting):

```text
sample:         t0          t1          t2
input:          -           Tick        Feed
remaining (pre-step): 8       7          7  (> 7 is false: accepted!)
last_feed_rem:    8           8          7  (captured - the witness still records it)
state (after):  Running     Running     Running
antecedent (Feed && last_feed_rem > 5): F      F          T
formula:        HOLD        HOLD        VIOLATED (Running, not WindowViolation)
```

The witness is what makes the violation PROVABLE at all: without `last_feed_rem`,
the post-step sample would show `remaining = 8` (freshly re-armed) and there
would be no trace that the feed arrived too early.

Real output of `rfs mc-ref fail.rfs` (pinned in
`crates/examples/watchdog_reset/captures/mcref-fail.txt`, re-verified against a
fresh run):

```text
FAIL
model-check summary: status=fail states=67 transitions=69 max_depth=2 reason=property-violation label=window_enforced step=2
  unexpected terminations: 192
  first unexpected: config 0 input index 66
  monitor size: 0 bits
  memory estimate: 2345 bytes
property violation: window_enforced
  violation step: 2
  vars at violation step: Vars { remaining: 8, vdd: 33, last_feed_rem: 7 }
counterexample trace:
  initial state=State::Running vars=Vars { remaining: 8, vdd: 33, last_feed_rem: 8 }
  step 0 input=Input::Tick outputs=[] from=State::Running to=State::Running vars=Vars { remaining: 7, vdd: 33, last_feed_rem: 8 }
  step 1 input=Input::Feed outputs=[] from=State::Running to=State::Running vars=Vars { remaining: 8, vdd: 33, last_feed_rem: 7 }
```

### 11.7 spec 43 `bounded_until_done` + the one-shot obligation - until and top-level bounded_eventually

[43_sliding_window.rfs](../../examples/valid/43_sliding_window.rfs) carries the
corpus's only `until` property:

```rfs
prop bounded_until_done : (next_seq - acked <= 4) until (state == Done) ;
```

RFS `until` is WEAK until (section 6): it holds on a path if EITHER (a) the
right side (`state == Done`) eventually holds and the left side (the window
bound) held at every sample before it - OR (b) the right side never holds and
the left side holds forever. It is MC-only liveness: monitors skip it with the
identical warning in every backend (section 7), only the model checker checks
it, and a violation is reported as a LASSO (prefix + cycle).

**HOLD case, branch (a)** (illustrative from spec 43's transition table - the
protocol completes):

```text
sample:         t0     t1     t2    ...   tN      tN+1
state:          Idle   Active Active ...  Active  Done
window (next_seq - acked): 0     1     2    ...   <=4     -
p = window <= 4:           T     T     T    ...   T       (q holds here)
q = state == Done:         F     F     F    ...   F       T
until:              HOLD   HOLD  HOLD   ...  HOLD    CLEARED via branch (a)
```

**HOLD case, branch (b)** (illustrative - the protocol never finishes but the
window bound holds on every sample of the infinite path): weak until does NOT
force progress toward Done; that is what the sibling `terminates :
eventually (state == Done)` property adds.

Real output of `rfs mc-ref 43_sliding_window.rfs` (byte-identical to a fresh
run):

```text
PASS (complete)
model-check summary: status=pass-complete states=90 transitions=178 max_depth=21
  unexpected terminations: 0
  monitor size: 4 bits
  memory estimate: 3060 bytes
```

**VIOLATION case for until** (REAL - a scratch teaching spec fenced here, where
the machine leaves Work and loops in Idle forever: p stops holding while q never
does):

```rfs
module until_fail {
  enum State { Work, Idle, Never }
  initial Work

  event Pause

  prop work_until_done : (state == Work) until (state == Never) ;

  transition Work on Pause { next Idle; }
  # DEFECT: an idle loop - p stops holding, q never does.
  transition Idle on Pause { next Idle; }
}
```

```text
sample:         t0      t1      t2      t3 ...
state:          Work    Idle    Idle    Idle ...
p = state == Work:   T       F       F       F ...
q = state == Never:  F       F       F       F ...
until:            HOLD    VIOLATED (lasso from t1: p failed, q never held)
```

Real output of `rfs mc-ref` on that spec (pinned verbatim):

```text
FAIL
model-check summary: status=fail states=2 transitions=2 max_depth=1 reason=liveness-violation label=work_until_done step=1
  unexpected terminations: 0
  monitor size: 0 bits
  memory estimate: 66 bytes
liveness violation: work_until_done
  formula: state == Work until state == Never
  violation step: 1
  cycle length: 1
  note: until left fails at step 1 without right holding
counterexample trace:
  initial state=State::Work vars=Vars
  step 0 input=Input::Pause outputs=[] from=State::Work to=State::Idle vars=Vars
  step 1 input=Input::Pause outputs=[] from=State::Idle to=State::Idle vars=Vars
```

The report names the lasso directly: violation at step 1, cycle length 1 (the
Idle self-loop), and the note explains WHICH until branch failed - the left side
stopped holding without the right side ever holding. A passing twin of the same
shape (`Work --Finish--> Done`, `Done` declared terminal) returns
`PASS (complete)` with the identical summary shape.

**The one-shot top-level obligation.** No spec in the corpus uses a
top-level `bounded_eventually[N]` WITHOUT an enclosing `always` - the one-shot
form of section 5 (pending from sample 0; only `p(0)` can start the countdown).
Two scratch teaching specs fenced here close that gap.

HOLD (`oneshot_pass`):

```rfs
module oneshot_pass {
  enum State { Wait, Done }
  initial Wait
  terminal Done

  event Finish

  prop must_finish : bounded_eventually[4] (state == Done) ;

  transition Wait on Finish { next Done; }
}
```

```text
sample:         t0      t1
state:          Wait    Done
body (Done):    F       T -> obligation CLEARED at t1, well before deadline t3
formula:        HOLD    HOLD
```

Real output of `rfs mc-ref` on that spec (pinned verbatim):

```text
PASS (complete)
model-check summary: status=pass-complete states=2 transitions=1 max_depth=1
  unexpected terminations: 0
  monitor size: 4 bits
  memory estimate: 66 bytes
```

VIOLATE (`oneshot_fail` - a stall loop keeps the machine in Wait forever):

```rfs
module oneshot_fail {
  enum State { Wait }
  initial Wait

  event Stall

  prop must_finish : bounded_eventually[4] (state != Wait) ;

  # DEFECT: a stall loop keeps the machine in Wait forever.
  transition Wait on Stall { next Wait; }
}
```

```text
sample:         t0      t1      t2      t3
state:          Wait    Wait    Wait    Wait
body (!Wait):   F       F       F       F -> deadline passes, CONFIRMED at t3 (= N-1)
formula:        HOLD    HOLD    HOLD    VIOLATED
```

Real output of `rfs mc-ref` on that spec (pinned verbatim):

```text
FAIL
model-check summary: status=fail states=3 transitions=3 max_depth=2 reason=property-violation label=must_finish step=3
  unexpected terminations: 0
  monitor size: 4 bits
  memory estimate: 99 bytes
property violation: must_finish
  trigger step: 0
  vars at trigger step: Vars
  violation step: 3
  vars at violation step: Vars
counterexample trace:
  initial state=State::Wait vars=Vars
  step 0 input=Input::Stall outputs=[] from=State::Wait to=State::Wait vars=Vars
  step 1 input=Input::Stall outputs=[] from=State::Wait to=State::Wait vars=Vars
  step 2 input=Input::Stall outputs=[] from=State::Wait to=State::Wait vars=Vars
```

The report shows the one-shot shape exactly: `trigger step: 0` (the obligation
armed at sample 0, not at some later anchor) and `violation step: 3` (confirmed
at N-1 = 4-1). Compare with 11.1's reactive form, where the trigger step is the
first AwaitingAck sample (step 1) and re-arming can happen at every subsequent
anchor.

### 11.8 raft_election_log `log_append_only_advances` - value_at(prev) and the pre-step referent

This is the operator's flagship use: comparing a payload against a variable's
value from BEFORE the current step. The Raft leader emits `AppendEntry` exactly
on the transition `Leader on AppendOk(A(idx)) where idx > last_log_index`, and
that same transition sets `last_log_index = idx`. So at the sample that emits
`AppendEntry`, the POST-step `last_log_index` already equals `idx` - a post-step
read returns the very value being compared, and every formulation that compares
the payload to a post-step variable false-fails on legitimate appends (the four
failed variants are catalogued in `INEXPRESSIBLE.md`, row C1).

The invariant needs the PRE-step value of `last_log_index` - the index as it was
BEFORE this append. That is exactly `value_at(prev, last_log_index)`:

```rfs
prop log_append_only_advances :
  always (output_has(AppendEntry) -> input_is(AppendOk(A(idx))) && idx > value_at(prev, last_log_index)) ;
```

Reading it sample by sample: at a sample s that emits `AppendEntry`, the
antecedent binds `idx` from the `AppendOk` payload, and the consequent requires
`idx` to exceed `last_log_index` as it was at sample s-1 (the pre-step value).
A genuine forward advance has `idx > last_log_index(s-1)`; a stale or duplicate
append (`idx <= last_log_index(s-1)`) that wrongly emitted `AppendEntry`
violates the property. Before this operator the spec carried a witness variable
`append_advanced` (set true on the advancing transition, false on the stale one)
and stated `always (output_has(AppendEntry) -> append_advanced)` - an invariant
about a bookkeeping flag rather than the actual index comparison. The witness is
now retired; the property is native.

Two subtleties worth internalizing:
- **Sample 0 is vacuous.** There is no sample -1, so `value_at(prev, ...)` has
  nothing to read at the initial sample. A prev-bearing universal check is simply
  not performed there - it can only miss a violation at sample 0, never
  false-fail. (An `AppendEntry` cannot be emitted at sample 0 anyway: no input is
  consumed there, so `output_has(AppendEntry)` is false and the implication holds
  vacuously.)
- **The comparison is against the pre-step value, not the payload's own step.**
  `idx > value_at(prev, last_log_index)` asks "is this append's index greater than
  where the log was one step ago?" - a cross-sample correlation that no same-step
  formula can state. This is the general "payload vs prior state" pattern (sequence-
  number monotonicity, counter non-regression, protocol progress checks).

The full example project is `crates/examples/raft_election_log` (pass/fail/fixed
variants); a minimal standalone demo of the operator is
`examples/valid/59_value_at_prev.rfs`.

### 11.9 spec 60 `correlate` - value_at(trigger) and the trigger-sample referent

The trigger designator's flagship use: correlating a payload with a STATE
VARIABLE at the moment an obligation fires. The demo machine
([spec 60](../../examples/valid/60_value_at_trigger.rfs)) arms on `Evt(x)` -
storing the live counter in `trig_counter` and the payload in `pending_x` - and
accepts back to Idle only a correctly correlated `Evt2(y)`:

```rfs
prop correlate : always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter))) ;
```

Read it as: **when the machine arms on `Evt(x)`, an obligation is armed that
expires 3 samples later** - by then an `Evt2(y)` must have arrived with
`y == x + counter-AT-TRIGGER`: the counter as it was when the machine ARMED,
not the counter at the checking sample. The counter advances only on the Evt2
step (post-step), so a now/post-step read of `counter` would see the already-
incremented value and false-fail this PASS spec; only the trigger-sample
referent holds. This is expressible ONLY with `value_at(trigger, ...)`: task
8B's payload capture reads PAYLOAD fields at the trigger sample, never state
variables.

**HOLD case** (illustrative walk-through from the transition table - a correct
correlation with x=3, counter=5):

```text
sample:         t0        t1          t2           t3
input:          -         Evt(x=3)    Evt2(y=8)    -
state (after):  Idle      Armed       Idle         -
counter:        5         5           6            -
trig_counter:   0         5           5            -
antecedent:     F         T           F            -
trigger sample: -         * @t1       -            -
body (window):  -         F (input is Evt)  T (8 == 3 + 5)  -
obligation:     -         armed @t1, deadline t4   CLEARED at t2  -
formula:        HOLD      HOLD        HOLD         HOLD
```

Walk: at `t0` no input is consumed - antecedent false, nothing to check. At
`t1` Evt(x=3) is consumed and the machine arms with trig_counter=5 - trigger
TRUE, obligation armed with window `[t1, t4)`. The body is checked at the
trigger sample itself: the input there is Evt, not Evt2, so the body is false
and the countdown runs (remaining 3 -> 2). At `t2` the correlated Evt2(y=8)
arrives - 8 == 3 + counter-at-trigger(5) - the machine accepts it (its guard
checks y against pending_x + trig_counter, the same correlation) and the body
is TRUE: obligation cleared one sample before its deadline. Any OTHER input at
`t2` would deadlock the machine in Armed - the trace dies before the deadline
and the obligation is weakly satisfied (task 3A), which is what makes the
machine PASS complete.

Real output of `rfs mc-ref --mode exact examples/valid/60_value_at_trigger.rfs`
(byte-identical to a fresh run):

```text
PASS (complete)
model-check summary: status=pass-complete states=513 transitions=4368 max_depth=32
  unexpected terminations: 12048
  first unexpected: config 0 input index 16
  monitor size: 7 bits
  memory estimate: 17955 bytes
```

**VIOLATION case** (REAL pinned counterexample - the stale-counter twin, which
is `SMT_TRIG_FAIL_SRC` in `tests/ref_mc_smt_test.rs`, stores `trig_counter = 0`
instead of the live counter, so the machine accepts `Evt2(y = x)` while the
property demands `y == x + counter-at-trigger (= x + 5)`):

```rfs
// scratch twin of spec 60 - only the arming transition differs:
transition Idle on Evt(V(x)) {
  next Armed;
  set trig_counter = 0;        // stale: the live counter is 5
  set pending_x = x;
}
```

```text
sample:         t0        t1          t2           t3
input:          -         Evt(x=0)    Evt2(y=0)    Evt(x=0)
state (after):  Idle      Armed       Idle         Armed
counter:        5         5           6            6
trig_counter:   0         0           0            0
antecedent:     F         T           F            T
trigger sample: -         * @t1       -            * @t3 (new instance)
body (window):  -         F (input is Evt)  F (0 != 0 + 5)  F (input is Evt)
obligation:     -         armed @t1, deadline t4   pending    CONFIRMED at t3
formula:        HOLD      HOLD        HOLD         VIOLATED
```

Walk: at `t1` the machine arms with the STALE trig_counter=0. At `t2` the
machine's own guard accepts Evt2(y=0) (0 == pending_x + trig_counter = 0 + 0),
but the property's body demands y == x + counter-at-trigger = 0 + 5 - false.
At `t3` a fresh Evt re-arms; the window `[t1, t4)` has now expired without the
body ever holding - violation confirmed at its last position. The machine and
the property disagree on what "correlated" means: exactly the defect the
trigger-sample referent exists to catch.

Real output of `rfs mc-ref --mode exact` on the twin (byte-identical to a fresh
run):

```text
FAIL
model-check summary: status=fail states=513 transitions=513 max_depth=2 reason=property-violation label=correlate step=3
  unexpected terminations: 131072
  first unexpected: config 0 input index 256
  monitor size: 11 bits
  memory estimate: 18981 bytes
property violation: correlate
  trigger step: 1
  vars at trigger step: Vars { counter: 5, trig_counter: 0, pending_x: 0 }
  violation step: 3
  vars at violation step: Vars { counter: 6, trig_counter: 0, pending_x: 0 }
counterexample trace:
  initial state=State::Idle vars=Vars { counter: 5, trig_counter: 0, pending_x: 0 }
  step 0 input=Input::Evt_V { x: 0 } outputs=[] from=State::Idle to=State::Armed vars=Vars { counter: 5, trig_counter: 0, pending_x: 0 }
  step 1 input=Input::Evt2_W { y: 0 } outputs=[] from=State::Armed to=State::Idle vars=Vars { counter: 6, trig_counter: 0, pending_x: 0 }
  step 2 input=Input::Evt_V { x: 0 } outputs=[] from=State::Idle to=State::Armed vars=Vars { counter: 6, trig_counter: 0, pending_x: 0 }
```

(The trace's `step k` produces sample t(k+1): trigger step 1 is the Evt at
trace step 0; violation step 3 is the Evt at trace step 2 - the window's last
position. The five-surface parity of this exact pin, including the FAIL twin's
pinned label, is `task8d_trigger_pass` / `task8d_trigger_fail_stale_counter` in
`tests/ref_mc_smt_test.rs`.)

## 12. Pattern language reference: bindings, constraints, wildcards

Event and output patterns are the vocabulary that `input_is(...)` /
`output_has(...)` (formula surface) and `on ...` (transition surface) share.
ONE grammar serves both surfaces - `group_pattern` -> `pattern_field_list` ->
`pattern_field` - and the matchers agree field-for-field. This section is the
complete reference: every pattern class, what it MATCHES, and - the part a user
cannot infer from the syntax alone - what a NAMED field does on each surface:
binds a usable variable (transition), captures the payload value (formula
`input_is` - same-sample under evaluation-order dominance, and at later samples
inside temporal bodies the atom dominates since Phase 18 task 8B), or constrains
an already-bound name / captures the first matching output's value (formula
`output_has`).

**The post-4B validation rule first:** since Phase 18 task 4B, a formula pattern
is validated EXACTLY like an `on`-pattern - unknown group or variant, wrong
field count, unit/struct shape mismatch, and a non-fitting literal are all
rejected up front with the same error texts on both surfaces. Before 4B, formula
patterns were entirely unvalidated and a structurally-bad pattern would parse,
validate, and then silently NEVER match (the failure class behind the `Group(_)`
false-deadlock incident). The structural rules are now shared; what still differs
between the surfaces is ONLY what a named field does - the table below.

| Pattern name | Examples | Explanation with detailed information |
|---|---|---|
| Bare group `Group` | `input_is(Wake)` / `on Wake` (e.g. [03_timeout_retry.rfs](../../examples/valid/03_timeout_retry.rfs) `on Send`, `on Ack`, `on Tick`; hundreds of formula uses across the corpus) | Matches **every** variant of the group - no variant name, no fields: the group identity is the only constraint. This is THE payload-agnostic form and it works identically on both surfaces. If you want "any input of this event", this is the idiom - do NOT write `Group(_)` for it (see the last row). |
| Unit variant `Group(V)` | `input_is(Recv(Syn))` / `on Recv(Syn)` ([04_tcp_handshake_like.rfs](../../examples/valid/04_tcp_handshake_like.rfs), [41_property_monitors.rfs](../../examples/valid/41_property_monitors.rfs)) | Matches only the unit variant named V - a specific payload-less variant. The matcher compares the variant name exactly. |
| Struct, `_` wildcard fields `Group(V(_, ...))` | `input_is(E(V(_, _, 1, _)))` (test-suite form; transitions use the same field grammar) | Matches struct variant V with the `_` positions unconstrained - `_` means "any value here". Name the variant, wildcard the fields you do not care about: the constrained-any-value tier between a bare group and a fully-specified pattern. |
| Struct, named binds `Group(V(x, y))` | transition: `on Temp(T(n))`, `on Wake(W(src))` (the dominant payload form); formula: `input_is(Job(J(n)))` ([51_lifted_syntax.rfs](../../examples/valid/51_lifted_syntax.rfs)), `input_is(M06(M(t)))` ([cnc_tool_change](../../crates/examples/cnc_tool_change/README.md)) | A bare identifier in field position. **Transition surface:** the name BINDS a usable variable - `on Temp(T(n))` makes `n` hold that field's value, referenceable in the guard (`where n > 30`), in `set` assignments, and in `emit` payloads. **Formula `input_is` surface (since task 5B, cross-sample since task 8B):** the SAME name CAPTURES the field value into the formula body's scope - under evaluation-order dominance: a use is legal only at a position every left-to-right short-circuit path reaches after the binding atom has matched (`input_is(Job(J(n))) && n == 5` validates; `n == 5 && input_is(Job(J(n)))` and `input_is(Job(J(n))) || n == 5` do not). Since task 8B the capture is ALSO referenceable at LATER samples inside temporal-operator bodies (`next`, `always`, `always[N]`, `bounded_eventually[N]`, `eventually`, `until`) that the establishing atom DOMINATES - outside-in flow: the use refers to the TRIGGER-TIME value (the payload at the sample where the atom matched), and a bind introduced INSIDE a temporal body never escapes it (inside-out barrier: `bounded_eventually[5](input_is(E(V(x))) && x == 5) -> x == 7` is rejected). Type identity by name applies across samples: every use must have the bind-site field's type, or require the explicit `bit<N>(...)` cast. **Formula `output_has` surface (capture since task 8B):** a named field CONSTRAINS an already-bound name (the matching output's field must equal the captured value); a not-yet-bound name CAPTURES the field value of the FIRST output in the sample's emission order that matches the pattern - the atom's truth condition is unchanged by the capture (`output_has(P(x))` holds exactly when `output_has(P(_))` does), and the captured value is referenceable at later samples under the same outside-in rule. |
| Struct, integer / boolean literal constraints `Group(V(5))`, `Group(V(_, false))` | `input_is(E(V(1, _)))`, `input_is(Go(F(_, false)))` (test-suite forms) | Constrains a numeric or boolean field to an exact value. The V8a fit rule applies on BOTH surfaces since 4B: the literal must fit the field's bit width - `input_is(E(V(5)))` on a `bit<2>` field is rejected with `field 'a': literal 5 does not fit bit<2>`, exactly as the transition-side check says it. An integer literal cannot match a bool or enum field, and vice versa. |
| Struct, `Enum::Variant` path constraints `Group(V(Color::Red))` | `output_has(Painted(P(Color::Red)))`, `input_is(Go(G(Color::Green)))` (test-suite forms) | A qualified `Type::Variant` path constrains an enum field to that variant WITHOUT binding it - the matcher compares the whole qualified value. Names the variant rather than its declaration-order index, which is what witness display prints too. |
| Struct, named `name: <pattern>` fields `Group(V(x: 5))`, `Group(V(x: _))` | no corpus or test use found - documented for completeness | The grammar's `:` arm binds a name AND constrains it to `<pattern>` (which may itself be `_`, an int/bool literal, or an enum path) in one token. The only form that both names and constrains a field; in practice subsumed by a separate bind plus a literal constraint. |
| Struct, empty field list `Group(V())` | `output_has(O0(S0()))` ([specgen_mutation_loop](../../crates/examples/specgen_mutation_loop/README.md), all specgen-generated) | A struct variant with zero fields; matches only variant V. Degenerate - equivalent to a unit match on V. |
| The `Group(_)` trap - now rejected | `input_is(E(_))` where no `_` variant is declared | In FORMULAS, `_` in VARIANT position used to parse as a unit-variant name literally named `_` - the matcher then looked for a variant named `_`, found none, and NEVER matched: under a requiring assumption that was an unsatisfiable obligation (a false deadlock), under a property a vacuous truth. TRANSITIONS always rejected the same form at validation (`unknown event variant '_' in group '...'`). Since task 4B the formula surface runs the SAME check, so `input_is(E(_))` is now a validation error on BOTH surfaces unless a `_` variant is genuinely declared - and `event E(_)` IS legal (it generates input `Input::E__`) and is then matched by both `on E(_)` and `input_is(E(_))`. The trap is closed by rejection, not reinterpretation. |

**The one-sentence summary of the two surfaces:** transitions bind named fields
into usable variables; formula `input_is` captures them for same-sample use under
evaluation-order dominance; formula `output_has` constrains with them but cannot
capture. Everything else - the pattern classes, the matchers, and (since 4B) the
structural validation - is shared.

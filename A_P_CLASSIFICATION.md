# RFS `assume` / `property` Usage Classification

> **Purpose.** A corpus-wide survey of every `prop … : … ;` and `assume … : … ;`
> declaration in the RFS example set, classified by *formula shape*. The goal is to
> expose which temporal/logical patterns spec authors actually reach for, so that
> (a) RFS language-design decisions are grounded in real usage rather than aspiration,
> and (b) **Phase 18 task 8B** (cross-sample formula-pattern binding, V2) can be scoped
> against the exact shapes that need it.
>
> **Method.** All `*.rfs` files under the project root were scanned (build `target/`
> trees excluded). Every `prop`/`assume` declaration was extracted — including
> multi-line formulas, terminated at the first top-level `;` — and each formula was
> assigned to exactly one class by a structural classifier that inspects (1) the
> top-level temporal operator, (2) whether the body is an implication and, if so, the
> *guard* kind (state / input / output / variable-boolean) and the *consequent*
> modality (same-step boolean / `next` / `bounded_eventually[N]` / `eventually`).
> Normative semantics are taken from [`docs/user/PROPERTIES.md`](docs/user/PROPERTIES.md)
> (§3 atoms, §4 operators, §5 obligation model, §6 liveness, §7 monitor subset R1–R4,
> §8 assumptions).

## 0. Corpus statistics

| Metric | Value |
|---|---|
| `.rfs` files scanned (excl. `target/`) | 494 |
| Files containing ≥ 1 `prop` or `assume` | 302 |
| `prop` declarations (total) | **526** |
| `prop` distinct formula texts | 236 |
| `assume` declarations (total) | **53** |
| `assume` distinct formula texts | 12 |
| Properties inside the monitor subset (codegen-able) | 506 |
| Properties MC-only (`eventually` / `until` / negated-`be`) | 20 |

**Guard-type distribution** across the 394 implication properties:

| Guard kind | Count |
|---|---|
| `state == S` (state equality) | 159 |
| `input_is(E)` | 110 |
| `output_has(O)` | 101 |
| variable / boolean condition | 19 |
| `input_is(E) && state == S` | 10 |
| `output_has(O) && state == S` | 1 |

**Consequent modality** across those same implications:

| Consequent | Count |
|---|---|
| same-step boolean (state / var / output) | 269 |
| `next (…)` | 41 |
| `bounded_eventually[N] (…)` / `eventually (…)` | 90 |

**Payload-correlation potential.** 38 properties use a *payload* pattern
(`input_is(E(…))` / `output_has(O(…))` with a named field). Of those, **17 are
cross-sample** (the payload sits under or across a temporal operator) — these are the
direct targets of task 8B; the remaining 21 are same-step and already served by task 5B.

---

## 1. PROPERTIES — class list

Each property formula belongs to exactly one of the 15 classes below. The *formula
pattern* is a template (`S` = state, `E`/`O` = event/output, `<bool>` = any
same-step boolean, `N` = bound). The rationale ties each class to RFS language design
and to task 8B.

| Class | Formula pattern | Occurrences · description + rationale |
|---|---|---|
| **State-guarded invariant**<br>`P1-state-invariant` | `always (state == S -> <bool>)` | 112 decls / 39 distinct<br>**Description.** The single most common property idiom (112 decls / 39 distinct). A condition on variables — or a negated output — that must hold *whenever the machine occupies state S*, checked at the same step on post-step values. Canonical forms: `state == Closed -> !tcb` (no connection object once closed), `state == Charging -> cell_v <= 42`, `state == Established -> tcb`.<br><br>**Rationale.** This is the workhorse *invariant-of-state* assertion and the baseline every other class builds on. The guard is a plain state equality, so the online monitor only tracks the current state — no payload, no carried value, fully inside the monitor subset (R1–R4 clean). **Task 8B relevance: none directly** — these never reference an `input_is`/`output_has` payload, so cross-sample binding adds nothing; they are the regression baseline that any formula extension must keep compiling and evaluating identically. |
| **Variable-guarded invariant**<br>`P1b-var-invariant` | `always (<var-cond> -> <bool>)` | 15 decls / 5 distinct<br>**Description.** Same shape as P1 but the guard is a condition on *variables* (arithmetic/boolean), not the FSM state: `line_state == 0 -> !dirty_data_held`, `batt <= 5 -> state == Failsafe \|\| state == Disarmed \|\| state == Landing`, `nozzle_t >= 30 -> state == Runaway` (15 decls / 5 distinct).<br><br>**Rationale.** This is the **witness-variable / arithmetic-invariant** pattern that task 5B's context flagged (C1's log invariant via `append_advanced`, C5's no-data-loss via `dirty_data_held`). A variable is maintained in lockstep with the data so an invariant that cannot be stated directly over payloads *can* be stated over a mirror var. **Task 8B relevance: HIGH** — the moment such an invariant needs to reference a *payload captured from an earlier input/output* rather than a hand-maintained mirror, V2 cross-sample binding lets the witness var be deleted entirely. This class is a prime 8B beneficiary. |
| **Output-triggered invariant**<br>`P2-output-triggered` | `always (output_has(O) -> <bool \| state>)` | 101 decls / 33 distinct<br>**Description.** When output `O` is emitted at a step, a same-step condition must hold — usually "the machine is in state S" or "var v has value k": `output_has(Dispense) -> authorized == true`, `output_has(SendUpdate) -> state == Established`, `output_has(WindowUpd) -> state != Idle && state != Closed` (101 decls / 33 distinct — the second-largest class).<br><br>**Rationale.** Encodes an *emission precondition*: "you may only emit O under condition C". The guard is an output pattern; the consequent is same-step, so it is monitorable. **Task 8B relevance: MEDIUM-HIGH** — today a named field in `output_has` only *constrains* an already-bound name (no capture). A property like "when I emit `Response(id)`, that id equals the id of the `Request` that triggered it" must correlate an **output payload with an earlier input payload across samples** — impossible without a witness var today, and exactly what 8B's `output_has` *capture* plus cross-sample binding enables. |
| **Bounded response / obligation**<br>`P3-bounded-response` | `always (<guard> -> bounded_eventually[N] (<goal>))` | 84 decls / 54 distinct<br>**Description.** The reactive liveness idiom (84 decls / 58 distinct). Whenever the guard — a state, an input, or a conjunction — holds at sample i, the goal must hold within N samples: `input_is(Start) -> bounded_eventually[3] (output_has(Finished))`, `state == SynSent -> bounded_eventually[10] (state != SynSent)`, `input_is(Ack) && state == HalfClosedLocal -> bounded_eventually[8] (state == Closed)`.<br><br>**Rationale.** This *is* the obligation model of PROPERTIES.md §5 — the countdown monitor, and the dominant **monitorable** liveness form (unlike `eventually`/`until`). Its prevalence over unbounded liveness (84 vs 17) shows users reach for a concrete deadline because it is checkable in generated code. **Task 8B relevance: HIGHEST** — the motivating 8B example is precisely this shape with a payload: `input_is(E(V(x))) -> bounded_eventually[5](input_is(E2(V2(x))))`. Today the body cannot reference `x` across the temporal barrier (5B's co-evaluation gate rejects it), forcing witness vars; 8B deletes that gate for outside-in dominance. This class is where 8B's value concentrates. |
| **Input-triggered same-step check**<br>`P4-input-triggered` | `always (input_is(E) -> <bool \| state \| output>)` | 41 decls / 13 distinct<br>**Description.** On consuming input `E`, a condition must hold at the *same* step — most often "the machine moves to / is in state S" or "output O is also emitted": `input_is(Recv(Syn)) -> output_has(Send(SynAck))`, `input_is(RstStream) -> state == Closed`, `input_is(Wake) -> state == Active` (41 decls / 13 distinct).<br><br>**Rationale.** Encodes *transition correctness* and same-step input→output correlation (the request/response handshake). This is the class task **5B** (same-sample binding under evaluation-order dominance) directly serves — correlating an input's payload with a var or another payload at the same step. **Task 8B relevance: MEDIUM** — same-step correlation is already solved by 5B; 8B extends it only when the correlation must reach *across* a temporal operator (e.g. `input_is(E(V(x))) -> next (x == …)`), which currently lands in P5. |
| **Next-step check**<br>`P5-next-step` | `always (<guard> -> next (<bool>))` | 41 decls / 13 distinct<br>**Description.** When the guard holds at sample i, the condition must hold at sample i+1. The guard is usually a state or an input: `state == Closed -> next (state == Closed)` (closed is absorbing), `input_is(ToGood) -> next (state == Good)`, `state == Green -> next (state != Red)` (41 decls / 13 distinct).<br><br>**Rationale.** `next` expresses "the effect of this step is visible one sample later" — essential because atoms evaluate at *post-step* values, so a transition's destination state is only observable via `next`. It is the most common way to assert a specific transition. `next` requires a temporal-operator-free body (PROPERTIES.md §4). **Task 8B relevance: HIGH** — `input_is(E(V(x))) -> next (<use of x>)` is a cross-sample binding use (capture at i, use at i+1) that 5B's gate rejects and 8B admits; several input-guarded P5 formulas are latent 8B targets. |
| **Unconditional invariant**<br>`P6-unconditional-invariant` | `always (<bool>)` | 87 decls / 46 distinct<br>**Description.** A global condition over state/vars that must hold at *every* sample, with no guard (87 decls / 46 distinct): `state != Bad`, `active_grants <= 1`, `!(heater_on && compressor_on)`, `(state == Empty && count == 0) \|\| (state == One && count == 1) \|\| …`.<br><br>**Rationale.** The simplest safety invariant — a system-wide constraint (mutual exclusion, range bounds, state-exhaustiveness). These anchor the monitor at sample 0: the initial configuration must already satisfy them. **Task 8B relevance: LOW** — no payloads, no temporal nesting; unaffected by binding changes. They define the baseline safety that the liveness classes (P3/P7) build on. |
| **Unconditional bounded liveness (as a property)**<br>`P6b-uncond-bounded-liveness` | `always (bounded_eventually[N] (<goal>))` | 9 decls / 7 distinct<br>**Description.** A free-running periodic obligation declared as a **PROP** rather than an assume: the goal must occur within N samples on every window, with no trigger guard (9 decls / 7 distinct): `always (bounded_eventually[32] (state == L0 \|\| state == Disabled))`. Most instances sit in training/invalid snippets plus one PCIe fail variant.<br><br>**Rationale.** Semantically the same *shape* as assumption A1 but asserted as a system property — the **machine itself** must reach the goal periodically, not the environment. Its rarity exposes an ambiguity: is a periodic "must reach S" a property of the machine or a guarantee about its inputs? The corpus answers "usually an assume"; when written as a prop it asserts self-driven progress. **Task 8B relevance: LOW** (no payload correlation), but it is a candidate for dedicated `periodic[N](goal)` sugar to disambiguate from A1. |
| **Unbounded liveness**<br>`P7-liveness` | `eventually (<goal>)` | 17 decls / 10 distinct<br>**Description.** The goal must hold at *some* future sample on every infinite path (17 decls / 10 distinct): `eventually (state == Done)`, `eventually (req & 2 == 0)` (every request bit is eventually cleared), `eventually (state != Incomplete)`.<br><br>**Rationale.** Strong liveness (PROPERTIES.md §6/§9) — **MC-only, not monitorable**: codegen skips it with a warning and a violation is reported as a lasso (prefix + cycle). Its scarcity versus P3 (17 vs 84) confirms users prefer bounded liveness because it is checkable in generated code and carries a concrete deadline. **Task 8B relevance: LOW-MEDIUM** — an `eventually` body is temporal, so a payload use inside would be cross-sample; no current example does this, but 8B must admit `eventually (…x…)` with an outside-in capture consistently with `bounded_eventually`. |
| **Bounded window invariant**<br>`P8-bounded-window` | `always[N] (<bool>)` | 4 decls / 3 distinct<br>**Description.** The condition must hold for the *first N samples only*, then checking stops (4 decls / 3 distinct): `always[10] (retries <= 5)`, `always[4] (state != Error)`. One instance is `always[0] (state == A)` — a **validation error** (`always[N]` requires N ≥ 1).<br><br>**Rationale.** A *startup / warm-up window* invariant: safe during initialization, unconstrained afterwards. `always[N]` is top-level-only or under boolean connectives (R3), never nested under another temporal operator; the `always[0]` rejection is a deliberate validation rule with its own invalid example. **Task 8B relevance: LOW** — no payloads in current uses, but 8B must preserve R3's placement restriction when it opens temporal bodies to binding. |
| **Until (weak)**<br>`P9-until` | `<A> until <B>` | 2 decls / 2 distinct<br>**Description.** Weak until — A holds continuously until B becomes true (or B never does and A holds forever) (2 decls / 2 distinct): `(next_seq - acked <= 4) until (state == Done)` (the window stays bounded until completion).<br><br>**Rationale.** MC-only liveness (PROPERTIES.md §6); not monitorable. Weak until does **not** force progress to B — combine with `eventually B` for strong until. It is the only binary temporal operator and the least used, both instances expressing "invariant holds until a terminal state". **Task 8B relevance: LOW-MEDIUM** — an until body is temporal, so payload uses inside would be cross-sample; none exist yet, but 8B should admit outside-in captures into until bodies for uniformity with the other temporal operators. |
| **Plain boolean / constant property**<br>`P10-plain-boolean` | `<bool>  (no temporal operator)` | 4 decls / 4 distinct<br>**Description.** A bare boolean expression with no temporal wrapper, checked at every sample (4 decls / 4 distinct): a genuine invariant `state == Idle \|\| state == Busy \|\| state == Done`, constant-arithmetic precision checks `200 * 200 == 40000` and `200 & 15 == 8`, and a degenerate `true && false`.<br><br>**Rationale.** Per PROPERTIES.md §3/§4 (the task-3G "S4" lift), a bare boolean top-level property is implicitly checked at every sample — equivalent to `always (<bool>)`. The constant-arithmetic cases are precision/canonicalization tests, not real invariants. **Task 8B relevance: none** — with no temporal operator there is no cross-sample scope, so binding is irrelevant. |
| **Top-level next**<br>`P11-next-top` | `next (<bool>)` | 2 decls / 2 distinct<br>**Description.** The whole property is deferred by one sample — vacuous at sample 0, checked from sample 1 on (2 decls / 2 distinct): `next (count <= 255)`, `next (bounded_eventually[3] (state == A))`.<br><br>**Rationale.** Per PROPERTIES.md §4, top-level `next` is "vacuous at sample 0" — it exempts the initial configuration from the check, used when an invariant only becomes meaningful after the first step. Rare; the second instance nests `bounded_eventually` under `next`, sitting at the edge of R4. **Task 8B relevance: LOW** — a payload use inside the next body would be cross-sample; none exist yet. |
| **Negated bounded liveness**<br>`P12-neg-bounded` | `!bounded_eventually[N] (<bad>)` | 1 decls / 1 distinct<br>**Description.** The bad condition must NOT occur within N samples — safety-by-absence (1 decl / 1 distinct): `!bounded_eventually[3] (state == B)` (B is unreachable within 3 steps).<br><br>**Rationale.** The lone instance. PROPERTIES.md **R1 forbids `bounded_eventually` under negation in the monitor subset**, so this is MC-only (skipped by codegen). It is the dual of P3 and shows users *do* want to assert "X does not happen soon", but the online monitor cannot express it. **Task 8B relevance: LOW** — no payload; 8B should keep R1's negation restriction intact. |
| **One-shot obligation (bare, no `always`)**<br>`P13-one-shot-obligation` | `<guard> -> bounded_eventually[N] (<goal>)` | 6 decls / 4 distinct<br>**Description.** An implication with a `bounded_eventually` consequent but **no top-level `always` wrapper** (6 decls / 4 distinct), all from the `specgen_mutation_loop` synthetic harness: `input_is(E0(U1)) -> bounded_eventually[5] (output_has(O0(S0())))`.<br><br>**Rationale.** Exposes a real semantics footgun: per PROPERTIES.md §5, a *bare* top-level `p -> be[N](f)` is **one-shot** — only the guard at sample 0 can start the countdown — which is almost never what a spec author intends (they usually want the reactive `always (p -> be[N](f))`). The specgen harness writes them bare, likely as a generation artifact. **Design recommendation:** emit a validation warning ("bare bounded-eventually implication is one-shot; did you mean `always(…)`?") or adopt implicit-`always` for implications. **Task 8B relevance: MEDIUM** — these are exactly the payload-correlation obligations 8B targets; the one-shot vs reactive distinction must be preserved when binding is added. |

---

## 2. PROPERTIES — formula list

All **236 distinct** property formulas found in the corpus, grouped by class (most
frequent first within a class). `×N` is the number of declarations sharing that exact
formula text; *where seen* gives one representative `file:line` (with a count of any
additional sites). Descriptions are generated from the parsed structure.

| Formula | Class | ×count | Description | Where seen |
|---|---|---|---|---|
| `always (state == Closed -> !tcb)` | `P1-state-invariant` | 5× | In state `Closed`, require `!tcb` at the same step. | `examples/valid/tla_adapted/32_tcp_endpoint_tla.rfs:118` (+4 more) |
| `always (state == Established -> tcb)` | `P1-state-invariant` | 5× | In state `Established`, require `tcb` at the same step. | `examples/valid/tla_adapted/32_tcp_endpoint_tla.rfs:119` (+4 more) |
| `always (state == AwaitPubrec -> have_last)` | `P1-state-invariant` | 4× | In state `AwaitPubrec`, require `have_last` at the same step. | `crates/examples/mqtt_qos_session/fail.rfs:36` (+3 more) |
| `always (state == Done -> rcvd == 2)` | `P1-state-invariant` | 4× | In state `Done`, require `rcvd == 2` at the same step. | `examples/valid/tla_adapted/36_echo_node_tla.rfs:46` (+3 more) |
| `always (state == Done -> true)` | `P1-state-invariant` | 4× | In state `Done`, require `true` at the same step. | `examples/valid/tla_adapted/33_german_transfer_tla.rfs:42` (+3 more) |
| `always (state != Established -> !output_has(SendAppData))` | `P1-state-invariant` | 3× | In state `Established`, require `!output_has(SendAppData)` at the same step. | `crates/examples/tls13_handshake/fail.rfs:19` (+2 more) |
| `always (state == AllRed -> !ns_green && !ew_green)` | `P1-state-invariant` | 3× | In state `AllRed`, require `!ns_green && !ew_green` at the same step. | `crates/examples/traffic_light_ctrl/fail.rfs:41` (+2 more) |
| `always (state == Balancing -> cell_delta <= 10)` | `P1-state-invariant` | 3× | In state `Balancing`, require `cell_delta <= 10` at the same step. | `crates/examples/bms_protection/fail.rfs:43` (+2 more) |
| `always (state == Charging -> cell_v <= 42)` | `P1-state-invariant` | 3× | In state `Charging`, require `cell_v <= 42` at the same step. | `crates/examples/bms_protection/fail.rfs:37` (+2 more) |
| `always (state == Committed -> decision)` | `P1-state-invariant` | 3× | In state `Committed`, require `decision` at the same step. | `crates/examples/two_phase_commit/fail.rfs:29` (+2 more) |
| `always (state == Cooling -> room_temp > setpoint)` | `P1-state-invariant` | 3× | In state `Cooling`, require `room_temp > setpoint` at the same step. | `crates/examples/hvac_thermostat/fail.rfs:44` (+2 more) |
| `always (state == Default -> addr == 0)` | `P1-state-invariant` | 3× | In state `Default`, require `addr == 0` at the same step. | `crates/examples/usb_device_link/fail.rfs:32` (+2 more) |
| `always (state == Defrost -> input_is(FrostDetect))` | `P1-state-invariant` | 3× | In state `Defrost`, require `input_is(FrostDetect)` at the same step. | `crates/examples/hvac_thermostat/fail.rfs:46` (+2 more) |
| `always (state == Discharging -> cell_v >= 30)` | `P1-state-invariant` | 3× | In state `Discharging`, require `cell_v >= 30` at the same step. | `crates/examples/bms_protection/fail.rfs:39` (+2 more) |
| `always (state == Established -> cancelled == 0)` | `P1-state-invariant` | 3× | In state `Established`, require `cancelled == 0` at the same step. | `crates/examples/sip_call_signaling/fail.rfs:22` (+2 more) |
| `always (state == Fault -> !output_has(PhaseCmd))` | `P1-state-invariant` | 3× | In state `Fault`, require `!output_has(PhaseCmd)` at the same step. | `crates/examples/blc_motor_foc/fail.rfs:44` (+2 more) |
| `always (state == Forwarding -> role == 0)` | `P1-state-invariant` | 3× | In state `Forwarding`, require `role == 0` at the same step. | `crates/examples/stp_port_states/fail.rfs:17` (+2 more) |
| `always (state == Heating -> room_temp < setpoint)` | `P1-state-invariant` | 3× | In state `Heating`, require `room_temp < setpoint` at the same step. | `crates/examples/hvac_thermostat/fail.rfs:42` (+2 more) |
| `always (state == Idle -> active_grants == 0)` | `P1-state-invariant` | 3× | In state `Idle`, require `active_grants == 0` at the same step. | `crates/examples/bus_arbiter/fail.rfs:26` (+2 more) |
| `always (state == Idle -> card_present == false)` | `P1-state-invariant` | 3× | In state `Idle`, require `card_present == false` at the same step. | `crates/examples/atm_transaction/fail.rfs:35` (+2 more) |
| `always (state == Idle -> loads_in == 0)` | `P1-state-invariant` | 3× | In state `Idle`, require `loads_in == 0` at the same step. | `crates/examples/plc_conveyor_seq/fail.rfs:32` (+2 more) |
| `always (state == Init -> !output_has(SendRequest))` | `P1-state-invariant` | 3× | In state `Init`, require `!output_has(SendRequest)` at the same step. | `crates/examples/dhcp_client/fail.rfs:13` (+2 more) |
| `always (state == Islanded -> !relay_closed)` | `P1-state-invariant` | 3× | In state `Islanded`, require `!relay_closed` at the same step. | `crates/examples/solar_inverter/fail.rfs:45` (+2 more) |
| `always (state == Islanded -> confirmed)` | `P1-state-invariant` | 3× | In state `Islanded`, require `confirmed` at the same step. | `crates/examples/solar_inverter/fail.rfs:43` (+2 more) |
| `always (state == L0 -> link_speed > 0)` | `P1-state-invariant` | 3× | In state `L0`, require `link_speed > 0` at the same step. | `crates/examples/pcie_ltssm/fail.rfs:36` (+2 more) |
| `always (state == Leader -> votes >= 3)` | `P1-state-invariant` | 3× | In state `Leader`, require `votes >= 3` at the same step. | `crates/examples/raft_election_log/fail.rfs:36` (+2 more) |
| `always (state == Lockout -> pin_retries >= 3)` | `P1-state-invariant` | 3× | In state `Lockout`, require `pin_retries >= 3` at the same step. | `crates/examples/atm_transaction/fail.rfs:33` (+2 more) |
| `always (state == LoggedOut -> !have_session)` | `P1-state-invariant` | 3× | In state `LoggedOut`, require `!have_session` at the same step. | `crates/examples/iscsi_login/fail.rfs:30` (+2 more) |
| `always (state == Open -> !output_has(AllowRequest))` | `P1-state-invariant` | 3× | In state `Open`, require `!output_has(AllowRequest)` at the same step. | `crates/examples/circuit_breaker/fail.rfs:31` (+2 more) |
| `always (state == PitchControl -> output_has(PitchCmd))` | `P1-state-invariant` | 3× | In state `PitchControl`, require `output_has(PitchCmd)` at the same step. | `crates/examples/wind_turbine_ctrl/fail.rfs:36` (+2 more) |
| `always (state == Running -> align_done)` | `P1-state-invariant` | 3× | In state `Running`, require `align_done` at the same step. | `crates/examples/blc_motor_foc/fail.rfs:47` (+2 more) |
| `always (state == Data -> input_is(ArbWin))` | `P1-state-invariant` | 2× | In state `Data`, require `input_is(ArbWin)` at the same step. | `examples/valid/49_can_arbitration.rfs:45` (+1 more) |
| `always (state == ErrorActive -> error_counter >= 16)` | `P1-state-invariant` | 2× | In state `ErrorActive`, require `error_counter >= 16` at the same step. | `examples/valid/49_can_arbitration.rfs:48` (+1 more) |
| `always (state == ErrorPassive -> error_counter >= 8 && error_counter < 16)` | `P1-state-invariant` | 2× | In state `ErrorPassive`, require `error_counter >= 8 && error_counter < 16` at the same step. | `examples/valid/49_can_arbitration.rfs:51` (+1 more) |
| `always (state == StatusStage -> data_left == 0)` | `P1-state-invariant` | 2× | In state `StatusStage`, require `data_left == 0` at the same step. | `examples/valid/48_usb_control_transfer.rfs:57` (+1 more) |
| `always (state != TimeWait -> tw == 0)` | `P1-state-invariant` | 1× | In state `TimeWait`, require `tw == 0` at the same step. | `crates/examples/tcp_full_states/full.rfs:30` |
| `always (state == Closed -> ack_received == true)` | `P1-state-invariant` | 1× | In state `Closed`, require `ack_received == true` at the same step. | `examples/valid/41_property_monitors.rfs:36` |
| `always (state == Idle -> busy_ticks == 0)` | `P1-state-invariant` | 1× | In state `Idle`, require `busy_ticks == 0` at the same step. | `examples/valid/46_version_header.rfs:26` |
| `always (state == Idle -> up_calls & (bit<8>(1) << pos) == 0 && down_calls & (bit<8>(1) << pos) == 0)` | `P1-state-invariant` | 1× | In state `Idle`, require `up_calls & (bit<8>(1) << pos) == 0 && down_calls & (bit<8>(1) << pos) == 0` at the same step. | `examples/valid/45_elevator.rfs:48` |
| `200 & 15 == 8` | `P10-plain-boolean` | 1× | Bare boolean with no temporal operator - checked at every sample: `200 & 15 == 8`. | `examples/valid/52_explicit_casts.rfs:41` |
| `200 * 200 == 40000` | `P10-plain-boolean` | 1× | Bare boolean with no temporal operator - checked at every sample: `200 * 200 == 40000`. | `examples/valid/52_explicit_casts.rfs:38` |
| `state == Idle \|\| state == Busy \|\| state == Done` | `P10-plain-boolean` | 1× | Bare boolean with no temporal operator - checked at every sample: `state == Idle \|\| state == Busy \|\| state == Done`. | `examples/valid/51_lifted_syntax.rfs:29` |
| `true && false` | `P10-plain-boolean` | 1× | Bare boolean with no temporal operator - checked at every sample: `true && false`. | `crates/examples/specgen_mutation_loop/work/mut.rfs:63` |
| `next (bounded_eventually[3] (state == A))` | `P11-next-top` | 1× | Top-level `next`: from sample 1 on (vacuous at sample 0), require `bounded_eventually[3] (state == A)`. | `training/properties_temporal_logic/snippets/valid/snippet_0005.rfs:10` |
| `next (count <= 255)` | `P11-next-top` | 1× | Top-level `next`: from sample 1 on (vacuous at sample 0), require `count <= 255`. | `examples/valid/51_lifted_syntax.rfs:30` |
| `!bounded_eventually[3] (state == B)` | `P12-neg-bounded` | 1× | `state == B` must NOT occur within 3 samples (safety-by-absence). | `training/properties_temporal_logic/snippets/valid/snippet_0005.rfs:9` |
| `input_is(E0(U1)) -> bounded_eventually[3] (output_has(O0(S0())))` | `P13-one-shot-obligation` | 2× | One-shot obligation with NO `always` wrapper: `input_is(E0(U1))` -> `output_has(O0(S0()))` within 3 (only sample 0 can start the countdown). | `crates/examples/specgen_mutation_loop/work/base.rfs:68` (+1 more) |
| `input_is(E0(U1)) -> bounded_eventually[5] (output_has(O0(S0())))` | `P13-one-shot-obligation` | 2× | One-shot obligation with NO `always` wrapper: `input_is(E0(U1))` -> `output_has(O0(S0()))` within 5 (only sample 0 can start the countdown). | `crates/examples/specgen_mutation_loop/work/base.rfs:67` (+1 more) |
| `input_is(ER0(U1)) -> bounded_eventually[3] (output_has(O0(S0())))` | `P13-one-shot-obligation` | 1× | One-shot obligation with NO `always` wrapper: `input_is(ER0(U1))` -> `output_has(O0(S0()))` within 3 (only sample 0 can start the countdown). | `crates/examples/specgen_mutation_loop/work/mut.rfs:62` |
| `input_is(ER0(U1)) -> bounded_eventually[5] (output_has(O0(S0())))` | `P13-one-shot-obligation` | 1× | One-shot obligation with NO `always` wrapper: `input_is(ER0(U1))` -> `output_has(O0(S0()))` within 5 (only sample 0 can start the countdown). | `crates/examples/specgen_mutation_loop/work/mut.rfs:61` |
| `always (batt <= 5 -> state == Failsafe \|\| state == Disarmed \|\| state == Landing)` | `P1b-var-invariant` | 3× | When `batt <= 5` (a variable/arithmetic guard, not the FSM state), require `state == Failsafe \|\| state == Disarmed \|\| state == Landing`. | `crates/examples/uav_flight_modes/fail.rfs:36` (+2 more) |
| `always (line_state == 0 -> !dirty_data_held)` | `P1b-var-invariant` | 3× | When `line_state == 0` (a variable/arithmetic guard, not the FSM state), require `!dirty_data_held`. | `crates/examples/cache_writeback/fail.rfs:29` (+2 more) |
| `always (nozzle_t >= 30 -> state == Runaway)` | `P1b-var-invariant` | 3× | When `nozzle_t >= 30` (a variable/arithmetic guard, not the FSM state), require `state == Runaway`. | `crates/examples/printer_thermal/fail.rfs:29` (+2 more) |
| `always (rails_on == true -> state == Run)` | `P1b-var-invariant` | 3× | When `rails_on == true` (a variable/arithmetic guard, not the FSM state), require `state == Run`. | `crates/examples/vehicle_power_modes/fail.rfs:23` (+2 more) |
| `always (spin > 0 -> door_locked)` | `P1b-var-invariant` | 3× | When `spin > 0` (a variable/arithmetic guard, not the FSM state), require `door_locked`. | `crates/examples/washing_machine/fail.rfs:37` (+2 more) |
| `always (output_has(WindowUpd) -> state != Idle && state != Closed)` | `P2-output-triggered` | 5× | When output `WindowUpd` is emitted, require `state != Idle && state != Closed` at the same step. | `crates/examples/mc_property_violation_fail/47_http2_stream_rst_fail.rfs:52` (+4 more) |
| `always (output_has(SendIo) -> state == Enabled)` | `P2-output-triggered` | 4× | When output `SendIo` is emitted, require `state == Enabled` at the same step. | `crates/examples/nvme_controller/fail.rfs:30` (+3 more) |
| `always (output_has(ServeAnswer) -> ttl > 0)` | `P2-output-triggered` | 4× | When output `ServeAnswer` is emitted, require `ttl > 0` at the same step. | `crates/examples/dns_resolver/fail.rfs:11` (+3 more) |
| `always ((output_has(GrantTgt) \|\| output_has(GrantSt) \|\| output_has(GrantAccess)) -> !replayed)` | `P2-output-triggered` | 3× | When output `GrantTgt` is emitted, require `!replayed` at the same step. | `crates/examples/kerberos_auth/fail.rfs:46` (+2 more) |
| `always (output_has(AProcessCmd) -> b_mode == 0)` | `P2-output-triggered` | 3× | When output `AProcessCmd` is emitted, require `b_mode == 0` at the same step. | `crates/examples/plc_conveyor_seq/fail.rfs:28` (+2 more) |
| `always (output_has(AppendEntry) -> append_advanced)` | `P2-output-triggered` | 3× | When output `AppendEntry` is emitted, require `append_advanced` at the same step. **Retired by task 8C** - the witness var is deleted and the invariant stated natively as `idx > value_at(prev, last_log_index)`. | `crates/examples/raft_election_log/fail.rfs:38` (+2 more) (pre-8C) |
| `always (output_has(ArmCmd) -> gps_sats >= 5)` | `P2-output-triggered` | 3× | When output `ArmCmd` is emitted, require `gps_sats >= 5` at the same step. | `crates/examples/uav_flight_modes/fail.rfs:30` (+2 more) |
| `always (output_has(AssertReset) -> remaining == 1 \|\| vdd < 28)` | `P2-output-triggered` | 3× | When output `AssertReset` is emitted, require `remaining == 1 \|\| vdd < 28` at the same step. | `crates/examples/watchdog_reset/fail.rfs:25` (+2 more) |
| `always (output_has(BProcessCmd) -> c_mode == 0)` | `P2-output-triggered` | 3× | When output `BProcessCmd` is emitted, require `c_mode == 0` at the same step. | `crates/examples/plc_conveyor_seq/fail.rfs:30` (+2 more) |
| `always (output_has(Dispense) -> authorized == true)` | `P2-output-triggered` | 3× | When output `Dispense` is emitted, require `authorized == true` at the same step. | `crates/examples/atm_transaction/fail.rfs:31` (+2 more) |
| `always (output_has(Dispense) -> money >= price)` | `P2-output-triggered` | 3× | When output `Dispense` is emitted, require `money >= price` at the same step. | `crates/examples/vending_machine/fail.rfs:39` (+2 more) |
| `always (output_has(Dispense) -> stock > 0)` | `P2-output-triggered` | 3× | When output `Dispense` is emitted, require `stock > 0` at the same step. | `crates/examples/vending_machine/fail.rfs:45` (+2 more) |
| `always (output_has(DoorUnlock) -> spin == 0 && water == 0)` | `P2-output-triggered` | 3× | When output `DoorUnlock` is emitted, require `spin == 0 && water == 0` at the same step. | `crates/examples/washing_machine/fail.rfs:35` (+2 more) |
| `always (output_has(EmitByte) -> frame_complete)` | `P2-output-triggered` | 3× | When output `EmitByte` is emitted, require `frame_complete` at the same step. | `crates/examples/uart_i2c_line/fail.rfs:31` (+2 more) |
| `always (output_has(ForwardData) -> auth == Auth::Authenticated)` | `P2-output-triggered` | 3× | When output `ForwardData` is emitted, require `auth == Auth::Authenticated` at the same step. | `crates/examples/ppp_lcp_ipcp/fail.rfs:35` (+2 more) |
| `always (output_has(ForwardPacket) -> state == Resolved)` | `P2-output-triggered` | 3× | When output `ForwardPacket` is emitted, require `state == Resolved` at the same step. | `crates/examples/arp_resolution/fail.rfs:19` (+2 more) |
| `always (output_has(FramingErr) -> !output_has(EmitByte))` | `P2-output-triggered` | 3× | When output `FramingErr` is emitted, require `!output_has(EmitByte)` at the same step. | `crates/examples/uart_i2c_line/fail.rfs:33` (+2 more) |
| `always (output_has(GrantSt) -> tgt_expiry > clock)` | `P2-output-triggered` | 3× | When output `GrantSt` is emitted, require `tgt_expiry > clock` at the same step. | `crates/examples/kerberos_auth/fail.rfs:43` (+2 more) |
| `always (output_has(InverterEnable) -> grid_ok && relay_closed)` | `P2-output-triggered` | 3× | When output `InverterEnable` is emitted, require `grid_ok && relay_closed` at the same step. | `crates/examples/solar_inverter/fail.rfs:41` (+2 more) |
| `always (output_has(MotionCmd) -> nozzle_t < 30)` | `P2-output-triggered` | 3× | When output `MotionCmd` is emitted, require `nozzle_t < 30` at the same step. | `crates/examples/printer_thermal/fail.rfs:31` (+2 more) |
| `always (output_has(Refund) -> money == 0)` | `P2-output-triggered` | 3× | When output `Refund` is emitted, require `money == 0` at the same step. | `crates/examples/vending_machine/fail.rfs:43` (+2 more) |
| `always (output_has(ReturnChange) -> change_out == owed)` | `P2-output-triggered` | 3× | When output `ReturnChange` is emitted, require `change_out == owed` at the same step. | `crates/examples/vending_machine/fail.rfs:41` (+2 more) |
| `always (output_has(SendCommand) -> state == Active \|\| state == Partial)` | `P2-output-triggered` | 3× | When output `SendCommand` is emitted, require `state == Active \|\| state == Partial` at the same step. | `crates/examples/sata_link_power/fail.rfs:24` (+2 more) |
| `always (output_has(SendData) -> state != Suspended)` | `P2-output-triggered` | 3× | When output `SendData` is emitted, require `state != Suspended` at the same step. | `crates/examples/usb_device_link/fail.rfs:30` (+2 more) |
| `always (output_has(SendData) -> state == L0)` | `P2-output-triggered` | 3× | When output `SendData` is emitted, require `state == L0` at the same step. | `crates/examples/pcie_ltssm/fail.rfs:34` (+2 more) |
| `always (output_has(SendIo) -> state == Operational)` | `P2-output-triggered` | 3× | When output `SendIo` is emitted, require `state == Operational` at the same step. | `crates/examples/iscsi_login/fail.rfs:28` (+2 more) |
| `always (output_has(SendIpcpReq) -> lcp_open)` | `P2-output-triggered` | 3× | When output `SendIpcpReq` is emitted, require `lcp_open` at the same step. | `crates/examples/ppp_lcp_ipcp/fail.rfs:33` (+2 more) |
| `always (output_has(SendNotify) -> subscribed)` | `P2-output-triggered` | 3× | When output `SendNotify` is emitted, require `subscribed` at the same step. | `crates/examples/bt_gatt_session/fail.rfs:32` (+2 more) |
| `always (output_has(SendUpdate) -> state == Established)` | `P2-output-triggered` | 3× | When output `SendUpdate` is emitted, require `state == Established` at the same step. | `crates/examples/bgp_fsm/fail.rfs:26` (+2 more) |
| `always (output_has(SendWriteRsp) -> mapped)` | `P2-output-triggered` | 3× | When output `SendWriteRsp` is emitted, require `mapped` at the same step. | `crates/examples/bt_gatt_session/fail.rfs:34` (+2 more) |
| `always (output_has(ServeRead) -> line_state != 0)` | `P2-output-triggered` | 3× | When output `ServeRead` is emitted, require `line_state != 0` at the same step. | `crates/examples/cache_writeback/fail.rfs:31` (+2 more) |
| `always (output_has(SpindleOn) -> tool_count <= 1)` | `P2-output-triggered` | 3× | When output `SpindleOn` is emitted, require `tool_count <= 1` at the same step. | `crates/examples/cnc_tool_change/fail.rfs:28` (+2 more) |
| `always (output_has(Response) -> state == Waiting)` | `P2-output-triggered` | 1× | When output `Response` is emitted, require `state == Waiting` at the same step. | `training/properties_temporal_logic/snippets/invalid/snippet_0016.rfs:1` |
| `always (state == SynSent -> bounded_eventually[10] (state != SynSent))` | `P3-bounded-response` | 8× | Whenever `state == SynSent`, `state != SynSent` must occur within 10 samples (bounded_eventually). | `crates/examples/mc_deadlock_fail/04_tcp_handshake_like.rfs:29` (+7 more) |
| `always (input_is(Ack) && state == HalfClosedLocal -> bounded_eventually[8] (state == Closed))` | `P3-bounded-response` | 5× | Whenever `input_is(Ack) && state == HalfClosedLocal`, `state == Closed` must occur within 8 samples (bounded_eventually). | `crates/examples/mc_property_violation_fail/47_http2_stream_rst_fail.rfs:56` (+4 more) |
| `always (input_is(Start) -> bounded_eventually[3] (output_has(Finished)))` | `P3-bounded-response` | 4× | Whenever `input_is(Start)`, `output_has(Finished)` must occur within 3 samples (bounded_eventually). | `examples/valid/15_bounded_eventually.rfs:15` (+3 more) |
| `always (input_is(Command(SendData)) -> bounded_eventually[4] (output_has(GiveUp) \|\| state == Done))` | `P3-bounded-response` | 3× | Whenever `input_is(Command(SendData))`, `output_has(GiveUp) \|\| state == Done` must occur within 4 samples (bounded_eventually). | `training/examples_explain/snippets/valid/snippet_0006.rfs:43` (+2 more) |
| `always (state == AwaitingAck -> bounded_eventually[16] (state == Idle \|\| state == Aborted))` | `P3-bounded-response` | 3× | Whenever `state == AwaitingAck`, `state == Idle \|\| state == Aborted` must occur within 16 samples (bounded_eventually). | `crates/examples/coap_retransmit/fail.rfs:25` (+2 more) |
| `always (state == Prepared -> bounded_eventually[8] (state == Committed \|\| state == Aborted))` | `P3-bounded-response` | 3× | Whenever `state == Prepared`, `state == Committed \|\| state == Aborted` must occur within 8 samples (bounded_eventually). | `crates/examples/two_phase_commit/fail.rfs:31` (+2 more) |
| `always (state == ShuttingDown -> bounded_eventually[16] (state == Reset))` | `P3-bounded-response` | 3× | Whenever `state == ShuttingDown`, `state == Reset` must occur within 16 samples (bounded_eventually). | `crates/examples/nvme_controller/fail.rfs:32` (+2 more) |
| `always (state == Sleep -> bounded_eventually[8] (state == On \|\| state == Hibernate))` | `P3-bounded-response` | 3× | Whenever `state == Sleep`, `state == On \|\| state == Hibernate` must occur within 8 samples (bounded_eventually). | `crates/examples/vehicle_power_modes/fail.rfs:26` (+2 more) |
| `always (state == TimeWait -> bounded_eventually[10] (state == Closed))` | `P3-bounded-response` | 3× | Whenever `state == TimeWait`, `state == Closed` must occur within 10 samples (bounded_eventually). | `crates/examples/tcp_full_states/fail.rfs:28` (+2 more) |
| `always (input_is(AckOk) && state == Ack -> bounded_eventually[4] (state == Idle))` | `P3-bounded-response` | 2× | Whenever `input_is(AckOk) && state == Ack`, `state == Idle` must occur within 4 samples (bounded_eventually). | `examples/valid/49_can_arbitration.rfs:61` (+1 more) |
| `always (input_is(Send) -> bounded_eventually[2] (input_is(Ack)))` | `P3-bounded-response` | 2× | Whenever `input_is(Send)`, `input_is(Ack)` must occur within 2 samples (bounded_eventually). | `crates/examples/json_schema_ci/fail.rfs:28` (+1 more) |
| `always (input_is(Setup) -> bounded_eventually[16] (state == StatusStage \|\| state == Stalled))` | `P3-bounded-response` | 2× | Whenever `input_is(Setup)`, `state == StatusStage \|\| state == Stalled` must occur within 16 samples (bounded_eventually). | `examples/valid/48_usb_control_transfer.rfs:66` (+1 more) |
| `always (state == TimeWait -> bounded_eventually[3] (state == Closed))` | `P3-bounded-response` | 2× | Whenever `state == TimeWait`, `state == Closed` must occur within 3 samples (bounded_eventually). | `training/tla_adaptation/snippets/invalid/snippet_0001.rfs:2` (+1 more) |
| `always ( input_is(Req) -> bounded_eventually[5] (input_is(Ack) \|\| output_has(GiveUp)) )` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `input_is(Ack) \|\| output_has(GiveUp)` must occur within 5 samples (bounded_eventually). | `training/properties_temporal_logic/snippets/invalid/snippet_0014.rfs:1` |
| `always (input_is(Begin) -> bounded_eventually[5] (output_has(Running)))` | `P3-bounded-response` | 1× | Whenever `input_is(Begin)`, `output_has(Running)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0007.rfs:1` |
| `always (input_is(Cmd) -> bounded_eventually[5] (output_has(Zero)))` | `P3-bounded-response` | 1× | Whenever `input_is(Cmd)`, `output_has(Zero)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0008.rfs:1` |
| `always (input_is(Command(ActiveOpen)) -> bounded_eventually[5] (output_has(Send(Syn))))` | `P3-bounded-response` | 1× | Whenever `input_is(Command(ActiveOpen))`, `output_has(Send(Syn))` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0009.rfs:1` |
| `always (input_is(Command(SendData)) -> bounded_eventually[5] (output_has(GiveUp) \|\| state == Done))` | `P3-bounded-response` | 1× | Whenever `input_is(Command(SendData))`, `output_has(GiveUp) \|\| state == Done` must occur within 5 samples (bounded_eventually). | `examples/valid/tla_adapted/33_german_transfer_tla.rfs:46` |
| `always (input_is(Command(SendData)) -> bounded_eventually[5] (output_has(GiveUp)))` | `P3-bounded-response` | 1× | Whenever `input_is(Command(SendData))`, `output_has(GiveUp)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0010.rfs:1` |
| `always (input_is(E) -> bounded_eventually[5] (output_has(Low)))` | `P3-bounded-response` | 1× | Whenever `input_is(E)`, `output_has(Low)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0011.rfs:1` |
| `always (input_is(E) -> bounded_eventually[5] (output_has(O)))` | `P3-bounded-response` | 1× | Whenever `input_is(E)`, `output_has(O)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0012.rfs:1` |
| `always (input_is(Enable) -> bounded_eventually[5] (output_has(On)))` | `P3-bounded-response` | 1× | Whenever `input_is(Enable)`, `output_has(On)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0013.rfs:1` |
| `always (input_is(Go) -> bounded_eventually[3] (state == B))` | `P3-bounded-response` | 1× | Whenever `input_is(Go)`, `state == B` must occur within 3 samples (bounded_eventually). | `training/properties_temporal_logic/snippets/valid/snippet_0005.rfs:8` |
| `always (input_is(Go) -> bounded_eventually[5] (output_has(Action(Go))))` | `P3-bounded-response` | 1× | Whenever `input_is(Go)`, `output_has(Action(Go))` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0014.rfs:1` |
| `always (input_is(Inc) -> bounded_eventually[5] (output_has(InRange)))` | `P3-bounded-response` | 1× | Whenever `input_is(Inc)`, `output_has(InRange)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0015.rfs:1` |
| `always (input_is(Inc) -> bounded_eventually[5] (output_has(Reached)))` | `P3-bounded-response` | 1× | Whenever `input_is(Inc)`, `output_has(Reached)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0016.rfs:1` |
| `always (input_is(Left) -> bounded_eventually[5] (output_has(Wide)))` | `P3-bounded-response` | 1× | Whenever `input_is(Left)`, `output_has(Wide)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0017.rfs:1` |
| `always (input_is(Msg(A)) -> bounded_eventually[5] (output_has(SawA)))` | `P3-bounded-response` | 1× | Whenever `input_is(Msg(A))`, `output_has(SawA)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0018.rfs:1` |
| `always (input_is(Msg) -> bounded_eventually[5] (output_has(SendM(ToA))))` | `P3-bounded-response` | 1× | Whenever `input_is(Msg)`, `output_has(SendM(ToA))` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0019.rfs:1` |
| `always (input_is(Ok) -> bounded_eventually[5] (output_has(Reply)))` | `P3-bounded-response` | 1× | Whenever `input_is(Ok)`, `output_has(Reply)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0020.rfs:1` |
| `always (input_is(Packet) -> bounded_eventually[5] (output_has(Small)))` | `P3-bounded-response` | 1× | Whenever `input_is(Packet)`, `output_has(Small)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0021.rfs:1` |
| `always (input_is(Ping) -> bounded_eventually[5] (output_has(PongOut)))` | `P3-bounded-response` | 1× | Whenever `input_is(Ping)`, `output_has(PongOut)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0022.rfs:1` |
| `always (input_is(Put) -> bounded_eventually[5] (output_has(BufferFull)))` | `P3-bounded-response` | 1× | Whenever `input_is(Put)`, `output_has(BufferFull)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0023.rfs:1` |
| `always (input_is(Recv(Syn)) -> bounded_eventually[5] (output_has(Send(SynAck))))` | `P3-bounded-response` | 1× | Whenever `input_is(Recv(Syn))`, `output_has(Send(SynAck))` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0024.rfs:1` |
| `always (input_is(Req) -> bounded_eventually[2] (input_is(Ack)))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `input_is(Ack)` must occur within 2 samples (bounded_eventually). | `training/model_checking/snippets/invalid/snippet_0011.rfs:1` |
| `always (input_is(Req) -> bounded_eventually[3] (output_has(Ack)))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `output_has(Ack)` must occur within 3 samples (bounded_eventually). | `training/properties_temporal_logic/snippets/valid/snippet_0001.rfs:14` |
| `always (input_is(Req) -> bounded_eventually[3] (state == Idle))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `state == Idle` must occur within 3 samples (bounded_eventually). | `training/model_checking_properties/snippets/valid/snippet_0030.rfs:12` |
| `always (input_is(Req) -> bounded_eventually[5] (output_has(Resp)))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `output_has(Resp)` must occur within 5 samples (bounded_eventually). | `training/model_checking/snippets/invalid/snippet_0015.rfs:1` |
| `always (input_is(Req) -> bounded_eventually[5] (output_has(SendResp)))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `output_has(SendResp)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0025.rfs:1` |
| `always (input_is(Req) -> bounded_eventually[5] (state == Idle))` | `P3-bounded-response` | 1× | Whenever `input_is(Req)`, `state == Idle` must occur within 5 samples (bounded_eventually). | `training/properties_temporal_logic/snippets/invalid/snippet_0017.rfs:1` |
| `always (input_is(Request(North)) -> bounded_eventually[5] (output_has(Permit(North))))` | `P3-bounded-response` | 1× | Whenever `input_is(Request(North))`, `output_has(Permit(North))` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0026.rfs:1` |
| `always (input_is(Send(Fin)) -> bounded_eventually[5] (input_is(Recv(Ack))))` | `P3-bounded-response` | 1× | Whenever `input_is(Send(Fin))`, `input_is(Recv(Ack))` must occur within 5 samples (bounded_eventually). | `examples/valid/41_property_monitors.rfs:42` |
| `always (input_is(Send) -> bounded_eventually[5] (output_has(Retry)))` | `P3-bounded-response` | 1× | Whenever `input_is(Send)`, `output_has(Retry)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0027.rfs:1` |
| `always (input_is(Set1) -> bounded_eventually[5] (output_has(Ok)))` | `P3-bounded-response` | 1× | Whenever `input_is(Set1)`, `output_has(Ok)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0028.rfs:1` |
| `always (input_is(Start) -> bounded_eventually[5] (output_has(Expired)))` | `P3-bounded-response` | 1× | Whenever `input_is(Start)`, `output_has(Expired)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0029.rfs:1` |
| `always (input_is(Start) -> bounded_eventually[5] (output_has(Finished)))` | `P3-bounded-response` | 1× | Whenever `input_is(Start)`, `output_has(Finished)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0030.rfs:1` |
| `always (input_is(Start) -> bounded_eventually[5] (output_has(Sent) \|\| input_is(Ack)))` | `P3-bounded-response` | 1× | Whenever `input_is(Start)`, `output_has(Sent) \|\| input_is(Ack)` must occur within 5 samples (bounded_eventually). | `examples/valid/42_bounded_liveness_protocol.rfs:44` |
| `always (input_is(Tick) -> bounded_eventually[5] (output_has(Changed)))` | `P3-bounded-response` | 1× | Whenever `input_is(Tick)`, `output_has(Changed)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0031.rfs:1` |
| `always (input_is(ToGreen) -> bounded_eventually[5] (output_has(IsGreen)))` | `P3-bounded-response` | 1× | Whenever `input_is(ToGreen)`, `output_has(IsGreen)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0032.rfs:1` |
| `always (input_is(Update) -> bounded_eventually[5] (output_has(Match)))` | `P3-bounded-response` | 1× | Whenever `input_is(Update)`, `output_has(Match)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0033.rfs:1` |
| `always (input_is(Work) -> bounded_eventually[5] (output_has(Done)))` | `P3-bounded-response` | 1× | Whenever `input_is(Work)`, `output_has(Done)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/invalid/snippet_0034.rfs:1` |
| `always (req & 2 != 0 -> bounded_eventually[25] (req & 2 == 0))` | `P3-bounded-response` | 1× | Whenever `req & 2 != 0`, `req & 2 == 0` must occur within 25 samples (bounded_eventually). | `examples/valid/44_token_ring.rfs:47` |
| `always (state == Busy -> bounded_eventually[5] (output_has(Done)))` | `P3-bounded-response` | 1× | Whenever `state == Busy`, `output_has(Done)` must occur within 5 samples (bounded_eventually). | `training/model_checking_properties/snippets/valid/snippet_0038.rfs:18` |
| `always (state == Sending && output_has(Sent) -> bounded_eventually[8] (output_has(Sent) \|\| input_is(Ack)))` | `P3-bounded-response` | 1× | Whenever `state == Sending && output_has(Sent)`, `output_has(Sent) \|\| input_is(Ack)` must occur within 8 samples (bounded_eventually). | `examples/valid/42_bounded_liveness_protocol.rfs:49` |
| `always (input_is(Recv(Syn)) -> output_has(Send(SynAck)))` | `P4-input-triggered` | 9× | On input `Recv`, require `output_has(Send(SynAck))` at the same step (transition / payload correlation). | `crates/examples/mc_deadlock_fail/04_tcp_handshake_like.rfs:28` (+8 more) |
| `always (input_is(RstStream) -> state == Closed)` | `P4-input-triggered` | 5× | On input `RstStream`, require `state == Closed` at the same step (transition / payload correlation). | `crates/examples/mc_property_violation_fail/47_http2_stream_rst_fail.rfs:49` (+4 more) |
| `always (input_is(Ping) -> output_has(PongOut))` | `P4-input-triggered` | 4× | On input `Ping`, require `output_has(PongOut)` at the same step (transition / payload correlation). | `examples/valid/24_event_no_payload_properties.rfs:10` (+3 more) |
| `always (input_is(Emergency) -> state == Flasher && !ns_green && !ew_green)` | `P4-input-triggered` | 3× | On input `Emergency`, require `state == Flasher && !ns_green && !ew_green` at the same step (transition / payload correlation). | `crates/examples/traffic_light_ctrl/fail.rfs:36` (+2 more) |
| `always (input_is(Feed) && last_feed_rem > 5 -> state == WindowViolation)` | `P4-input-triggered` | 3× | On input `Feed`, require `state == WindowViolation` at the same step (transition / payload correlation). | `crates/examples/watchdog_reset/fail.rfs:28` (+2 more) |
| `always (input_is(GeoBreach) -> state == Rtl \|\| state == Failsafe)` | `P4-input-triggered` | 3× | On input `GeoBreach`, require `state == Rtl \|\| state == Failsafe` at the same step (transition / payload correlation). | `crates/examples/uav_flight_modes/fail.rfs:33` (+2 more) |
| `always (input_is(M06(M(t))) -> state == MoveTo)` | `P4-input-triggered` | 3× | On input `M06`, require `state == MoveTo` at the same step (transition / payload correlation). | `crates/examples/cnc_tool_change/fail.rfs:33` (+2 more) |
| `always (input_is(Wake) -> state == Active)` | `P4-input-triggered` | 3× | On input `Wake`, require `state == Active` at the same step (transition / payload correlation). | `crates/examples/sata_link_power/fail.rfs:26` (+2 more) |
| `always (input_is(Recover) -> error_counter == 0)` | `P4-input-triggered` | 2× | On input `Recover`, require `error_counter == 0` at the same step (transition / payload correlation). | `examples/valid/49_can_arbitration.rfs:57` (+1 more) |
| `always (input_is(Setup) -> state == SetupSent)` | `P4-input-triggered` | 2× | On input `Setup`, require `state == SetupSent` at the same step (transition / payload correlation). | `examples/valid/48_usb_control_transfer.rfs:54` (+1 more) |
| `always (input_is(TxReq) -> state == Arbitration)` | `P4-input-triggered` | 2× | On input `TxReq`, require `state == Arbitration` at the same step (transition / payload correlation). | `examples/valid/49_can_arbitration.rfs:54` (+1 more) |
| `always (input_is(Net(Syn)) -> output_has(Send(SynAck)))` | `P4-input-triggered` | 1× | On input `Net`, require `output_has(Send(SynAck))` at the same step (transition / payload correlation). | `training/tla_adaptation/snippets/invalid/snippet_0008.rfs:3` |
| `always (input_is(Req(Payload(x))) -> output_has(Resp(Value(x))))` | `P4-input-triggered` | 1× | On input `Req`, require `output_has(Resp(Value(x)))` at the same step (transition / payload correlation). | `examples/valid/54_formula_bindings.rfs:15` |
| `always (state == Closed -> next (state == Closed))` | `P5-next-step` | 8× | When `state == Closed`, the NEXT sample must satisfy `state == Closed`. | `crates/examples/mc_property_violation_fail/47_http2_stream_rst_fail.rfs:46` (+7 more) |
| `always (input_is(ToGood) -> next (state == Good))` | `P5-next-step` | 6× | When `input_is(ToGood)`, the NEXT sample must satisfy `state == Good`. | `examples/valid/13_properties_safety.rfs:20` (+5 more) |
| `always (state == Green -> next (state != Red))` | `P5-next-step` | 5× | When `state == Green`, the NEXT sample must satisfy `state != Red`. | `examples/valid/tla_adapted/31_traffic_light_tla.rfs:28` (+4 more) |
| `always (input_is(Go) -> next (state == B))` | `P5-next-step` | 4× | When `input_is(Go)`, the NEXT sample must satisfy `state == B`. | `examples/valid/16_next_property.rfs:9` (+3 more) |
| `always ((oc_fault \|\| ot_fault) -> next ((oc_fault \|\| ot_fault) \|\| input_is(Reset)))` | `P5-next-step` | 3× | When `oc_fault \|\| ot_fault`, the NEXT sample must satisfy `(oc_fault \|\| ot_fault) \|\| input_is(Reset)`. | `crates/examples/blc_motor_foc/fail.rfs:42` (+2 more) |
| `always (input_is(Temp(T(n))) && state == Paused -> next (print_pos == pos_at_pause))` | `P5-next-step` | 3× | When `input_is(Temp(T(n))) && state == Paused`, the NEXT sample must satisfy `print_pos == pos_at_pause`. | `crates/examples/printer_thermal/fail.rfs:35` (+2 more) |
| `always (state == CutOut -> next (input_is(Repermit) \|\| state == CutOut))` | `P5-next-step` | 3× | When `state == CutOut`, the NEXT sample must satisfy `input_is(Repermit) \|\| state == CutOut`. | `crates/examples/wind_turbine_ctrl/fail.rfs:38` (+2 more) |
| `always (state == Protection -> next (input_is(CoolDown) \|\| state == Protection))` | `P5-next-step` | 3× | When `state == Protection`, the NEXT sample must satisfy `input_is(CoolDown) \|\| state == Protection`. | `crates/examples/bms_protection/fail.rfs:41` (+2 more) |
| `always (state == Error -> next (state == Error))` | `P5-next-step` | 2× | When `state == Error`, the NEXT sample must satisfy `state == Error`. | `examples/valid/48_usb_control_transfer.rfs:60` (+1 more) |
| `always (input_is(Emergency) -> next (state == NSGreen))` | `P5-next-step` | 1× | When `input_is(Emergency)`, the NEXT sample must satisfy `state == NSGreen`. | `crates/examples/traffic_light_ctrl/pass.rfs:46` |
| `always (input_is(Jam) -> next (state == Idle))` | `P5-next-step` | 1× | When `input_is(Jam)`, the NEXT sample must satisfy `state == Idle`. | `crates/examples/vending_machine/pass.rfs:53` |
| `always (input_is(Job(J(n))) -> next (count == count_before + 1))` | `P5-next-step` | 1× | When `input_is(Job(J(n)))`, the NEXT sample must satisfy `count == count_before + 1`. | `examples/valid/51_lifted_syntax.rfs:31` |
| `always (input_is(Recv(Ack)) -> next (ack_received == true))` | `P5-next-step` | 1× | When `input_is(Recv(Ack))`, the NEXT sample must satisfy `ack_received == true`. | `examples/valid/41_property_monitors.rfs:39` |
| `always (state != Bad)` | `P6-unconditional-invariant` | 7× | At every sample, require `state != Bad` (no guard). | `examples/valid/13_properties_safety.rfs:19` (+6 more) |
| `always ( (state == Empty && count == 0) \|\| (state == One && count == 1) \|\| (state == Full && count == 2) )` | `P6-unconditional-invariant` | 5× | At every sample, require `(state == Empty && count == 0) \|\| (state == One && count == 1) \|\| (state == Full && count == 2)` (no guard). | `examples/valid/tla_adapted/35_bounded_buffer_tla.rfs:38` (+4 more) |
| `always (!was_dup)` | `P6-unconditional-invariant` | 4× | At every sample, require `!was_dup` (no guard). | `crates/examples/mqtt_qos_session/fail.rfs:34` (+3 more) |
| `always (state == NorthUsing \|\| state == SouthUsing \|\| state == Idle)` | `P6-unconditional-invariant` | 4× | At every sample, require `state == NorthUsing \|\| state == SouthUsing \|\| state == Idle` (no guard). | `examples/valid/tla_adapted/34_single_lane_bridge_tla.rfs:34` (+3 more) |
| `always (!(heater_on && compressor_on))` | `P6-unconditional-invariant` | 3× | At every sample, require `!(heater_on && compressor_on)` (no guard). | `crates/examples/hvac_thermostat/fail.rfs:40` (+2 more) |
| `always (!(ns_green && ew_green))` | `P6-unconditional-invariant` | 3× | At every sample, require `!(ns_green && ew_green)` (no guard). | `crates/examples/traffic_light_ctrl/fail.rfs:34` (+2 more) |
| `always (!(we_master == 1 && peer_master == 1))` | `P6-unconditional-invariant` | 3× | At every sample, require `!(we_master == 1 && peer_master == 1)` (no guard). | `crates/examples/ospf_neighbor/fail.rfs:20` (+2 more) |
| `always (active_grants <= 1)` | `P6-unconditional-invariant` | 3× | At every sample, require `active_grants <= 1` (no guard). | `crates/examples/bus_arbiter/fail.rfs:24` (+2 more) |
| `always (axis_x < 30)` | `P6-unconditional-invariant` | 3× | At every sample, require `axis_x < 30` (no guard). | `crates/examples/cnc_tool_change/fail.rfs:35` (+2 more) |
| `always (logins <= 1)` | `P6-unconditional-invariant` | 3× | At every sample, require `logins <= 1` (no guard). | `crates/examples/fibrechannel_login/fail.rfs:25` (+2 more) |
| `always (probes <= 1)` | `P6-unconditional-invariant` | 3× | At every sample, require `probes <= 1` (no guard). | `crates/examples/circuit_breaker/fail.rfs:33` (+2 more) |
| `always (rotor_rpm <= 20)` | `P6-unconditional-invariant` | 3× | At every sample, require `rotor_rpm <= 20` (no guard). | `crates/examples/wind_turbine_ctrl/fail.rfs:34` (+2 more) |
| `always (spin <= 100)` | `P6-unconditional-invariant` | 3× | At every sample, require `spin <= 100` (no guard). | `crates/examples/washing_machine/fail.rfs:39` (+2 more) |
| `always (state == A \|\| state == B)` | `P6-unconditional-invariant` | 3× | At every sample, require `state == A \|\| state == B` (no guard). | `examples/valid/37_assumption_demo.rfs:10` (+2 more) |
| `always (tokens <= capacity)` | `P6-unconditional-invariant` | 3× | At every sample, require `tokens <= capacity` (no guard). | `crates/examples/token_bucket_limiter/fail.rfs:26` (+2 more) |
| `always (state != Dead)` | `P6-unconditional-invariant` | 2× | At every sample, require `state != Dead` (no guard). | `training/model_checking/snippets/invalid/snippet_0012.rfs:1` (+1 more) |
| `always (state == Off \|\| state == On)` | `P6-unconditional-invariant` | 2× | At every sample, require `state == Off \|\| state == On` (no guard). | `training/design/snippets/invalid/snippet_0004.rfs:1` (+1 more) |
| `always (true)` | `P6-unconditional-invariant` | 2× | At every sample, require `true` (no guard). | `training/model_checking/snippets/invalid/snippet_0016.rfs:1` (+1 more) |
| `always (!(a_active && b_active))` | `P6-unconditional-invariant` | 1× | At every sample, require `!(a_active && b_active)` (no guard). | `training/properties_temporal_logic/snippets/invalid/snippet_0013.rfs:1` |
| `always (!(input_is(Req(Payload(x))) && x < 0))` | `P6-unconditional-invariant` | 1× | At every sample, require `!(input_is(Req(Payload(x))) && x < 0)` (no guard). | `examples/valid/54_formula_bindings.rfs:19` |
| `always ((state == Empty && count == 0) \|\| (state == One && count == 1) \|\| (state == Full && count == 2))` | `P6-unconditional-invariant` | 1× | At every sample, require `(state == Empty && count == 0) \|\| (state == One && count == 1) \|\| (state == Full && count == 2)` (no guard). | `training/tla_adaptation/snippets/valid/snippet_0001.rfs:13` |
| `always ((state == Empty && count == 0) \|\| (state == One && count == 1))` | `P6-unconditional-invariant` | 1× | At every sample, require `(state == Empty && count == 0) \|\| (state == One && count == 1)` (no guard). | `training/tla_adaptation/snippets/invalid/snippet_0011.rfs:1` |
| `always (always[2] (state == A))` | `P6-unconditional-invariant` | 1× | At every sample, require `always[2] (state == A)` (no guard). | `training/properties_temporal_logic/snippets/valid/snippet_0005.rfs:11` |
| `always (b == 50000)` | `P6-unconditional-invariant` | 1× | At every sample, require `b == 50000` (no guard). | `examples/valid/50_wide_ops.rfs:34` |
| `always (backoff >= 1 && backoff <= 4)` | `P6-unconditional-invariant` | 1× | At every sample, require `backoff >= 1 && backoff <= 4` (no guard). | `crates/examples/quic_loss_recovery/full.rfs:24` |
| `always (count == 0 \|\| count == 1 \|\| count == 2)` | `P6-unconditional-invariant` | 1× | At every sample, require `count == 0 \|\| count == 1 \|\| count == 2` (no guard). | `training/tla_adaptation/snippets/invalid/snippet_0009.rfs:1` |
| `always (eventually (state == Done))` | `P6-unconditional-invariant` | 1× | At every sample, require `eventually (state == Done)` (no guard). | `training/properties_temporal_logic/snippets/valid/snippet_0003.rfs:7` |
| `always (mode1 == Mode::Idle \|\| mode2 == Mode::Idle)` | `P6-unconditional-invariant` | 1× | At every sample, require `mode1 == Mode::Idle \|\| mode2 == Mode::Idle` (no guard). | `training/properties_temporal_logic/snippets/invalid/snippet_0015.rfs:1` |
| `always (next_seq - acked <= 4)` | `P6-unconditional-invariant` | 1× | At every sample, require `next_seq - acked <= 4` (no guard). | `examples/valid/43_sliding_window.rfs:27` |
| `always (nibble <= 15)` | `P6-unconditional-invariant` | 1× | At every sample, require `nibble <= 15` (no guard). | `examples/valid/52_explicit_casts.rfs:43` |
| `always (req & (bit<8>(1) << holder) == 0)` | `P6-unconditional-invariant` | 1× | At every sample, require `req & (bit<8>(1) << holder) == 0` (no guard). | `examples/valid/44_token_ring.rfs:38` |
| `always (state != Error)` | `P6-unconditional-invariant` | 1× | At every sample, require `state != Error` (no guard). | `training/model_checking/snippets/invalid/snippet_0013.rfs:1` |
| `always (state == A)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == A` (no guard). | `training/model_checking/snippets/invalid/snippet_0010.rfs:7` |
| `always (state == Closed \|\| state == Listen \|\| state == SynSent \|\| state == SynReceived \|\| state == Established \|\| state == FinWait1 \|\| state == CloseWait \|\| state == LastAck \|\| state == TimeWait)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Closed \|\| state == Listen \|\| state == SynSent \|\| state == SynReceived \|\| state == Established \|\| state == FinWait1 \|\| state == CloseWait \|\| state == LastAck \|\| state == TimeWait` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0039.rfs:1` |
| `always (state == Empty \|\| state == One \|\| state == Full)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Empty \|\| state == One \|\| state == Full` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0040.rfs:1` |
| `always (state == Idle \|\| state == NorthUsing \|\| state == SouthUsing)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == NorthUsing \|\| state == SouthUsing` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0041.rfs:1` |
| `always (state == Idle \|\| state == Sending)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == Sending` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0042.rfs:1` |
| `always (state == Idle \|\| state == SynSent \|\| state == Established)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == SynSent \|\| state == Established` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0043.rfs:1` |
| `always (state == Idle \|\| state == Waiting \|\| state == Complete)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == Waiting \|\| state == Complete` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0044.rfs:1` |
| `always (state == Idle \|\| state == Waiting)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == Waiting` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0045.rfs:1` |
| `always (state == Idle \|\| state == WaitingAck \|\| state == Done)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Idle \|\| state == WaitingAck \|\| state == Done` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0046.rfs:1` |
| `always (state == Off)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Off` (no guard). | `training/model_checking/snippets/invalid/snippet_0014.rfs:1` |
| `always (state == Ready \|\| state == Waiting)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Ready \|\| state == Waiting` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0047.rfs:1` |
| `always (state == Red \|\| state == Green \|\| state == Yellow)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == Red \|\| state == Green \|\| state == Yellow` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0048.rfs:1` |
| `always (state == WaitingFirst \|\| state == WaitingSecond \|\| state == Done)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == WaitingFirst \|\| state == WaitingSecond \|\| state == Done` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0049.rfs:1` |
| `always (state == X \|\| state == Y)` | `P6-unconditional-invariant` | 1× | At every sample, require `state == X \|\| state == Y` (no guard). | `training/model_checking_properties/snippets/invalid/snippet_0050.rfs:1` |
| `always (bounded_eventually[32] (state == L0 \|\| state == Disabled))` | `P6b-uncond-bounded-liveness` | 3× | Unconditional bounded liveness as a PROP: `state == L0 \|\| state == Disabled` must occur within 32 samples, on every window (no trigger guard). | `crates/examples/pcie_ltssm/fail.rfs:38` (+2 more) |
| `always (bounded_eventually[5] (state == A))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == A` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0001.rfs:1` |
| `always (bounded_eventually[5] (state == B))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == B` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0002.rfs:1` |
| `always (bounded_eventually[5] (state == Bad))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == Bad` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0003.rfs:1` |
| `always (bounded_eventually[5] (state == Running))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == Running` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0004.rfs:1` |
| `always (bounded_eventually[5] (state == S))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == S` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0005.rfs:1` |
| `always (bounded_eventually[5] (state == Y))` | `P6b-uncond-bounded-liveness` | 1× | Unconditional bounded liveness as a PROP: `state == Y` must occur within 5 samples, on every window (no trigger guard). | `training/model_checking_properties/snippets/invalid/snippet_0006.rfs:1` |
| `eventually (state == Done)` | `P7-liveness` | 6× | `state == Done` must hold at some future sample (unbounded liveness, MC-only). | `crates/examples/quic_loss_recovery/fail.rfs:18` (+5 more) |
| `eventually (state != Incomplete)` | `P7-liveness` | 3× | `state != Incomplete` must hold at some future sample (unbounded liveness, MC-only). | `crates/examples/arp_resolution/fail.rfs:20` (+2 more) |
| `eventually (down_calls & 8 == 0)` | `P7-liveness` | 1× | `down_calls & 8 == 0` must hold at some future sample (unbounded liveness, MC-only). | `examples/valid/45_elevator.rfs:52` |
| `eventually (req & 2 == 0)` | `P7-liveness` | 1× | `req & 2 == 0` must hold at some future sample (unbounded liveness, MC-only). | `examples/valid/44_token_ring.rfs:41` |
| `eventually (req & 4 == 0)` | `P7-liveness` | 1× | `req & 4 == 0` must hold at some future sample (unbounded liveness, MC-only). | `examples/valid/44_token_ring.rfs:42` |
| `eventually (req & 8 == 0)` | `P7-liveness` | 1× | `req & 8 == 0` must hold at some future sample (unbounded liveness, MC-only). | `examples/valid/44_token_ring.rfs:43` |
| `eventually (state == B)` | `P7-liveness` | 1× | `state == B` must hold at some future sample (unbounded liveness, MC-only). | `training/model_checking_properties/snippets/valid/snippet_0027.rfs:9` |
| `eventually (up_calls & 4 == 0)` | `P7-liveness` | 1× | `up_calls & 4 == 0` must hold at some future sample (unbounded liveness, MC-only). | `examples/valid/45_elevator.rfs:51` |
| `eventually (x)` | `P7-liveness` | 1× | `x` must hold at some future sample (unbounded liveness, MC-only). | `training/properties_temporal_logic/snippets/invalid/snippet_0011.rfs:8` |
| `eventually state == Done` | `P7-liveness` | 1× | `eventually state == Done` must hold at some future sample (unbounded liveness, MC-only). | `training/properties_temporal_logic/snippets/invalid/snippet_0012.rfs:8` |
| `always[0] (state == A)` | `P8-bounded-window` | 2× | For the first 0 samples only, require `state == A`.  ⚠ `always[0]` is a validation error (N must be ≥ 1). | `crates/examples/json_schema_ci/invalid_always_zero_bound.rfs:8` (+1 more) |
| `always[10] (retries <= 5)` | `P8-bounded-window` | 1× | For the first 10 samples only, require `retries <= 5`. | `examples/valid/41_property_monitors.rfs:45` |
| `always[4] (state != Error)` | `P8-bounded-window` | 1× | For the first 4 samples only, require `state != Error`. | `training/properties_temporal_logic/snippets/valid/snippet_0004.rfs:15` |
| `(next_seq - acked <= 4) until (state == Done)` | `P9-until` | 1× | `next_seq - acked <= 4` holds continuously until `state == Done` (weak until, MC-only). | `examples/valid/43_sliding_window.rfs:33` |
| `sent - acked <= 3 until (state == Done)` | `P9-until` | 1× | `sent - acked <= 3` holds continuously until `state == Done` (weak until, MC-only). | `training/properties_temporal_logic/snippets/valid/snippet_0002.rfs:21` |

---

## 3. ASSUMPTIONS — class list

Assumptions use the same language as properties but constrain the *environment* rather
than the system (PROPERTIES.md §1, §8). Only 3 shapes occur in the corpus.

| Class | Formula pattern | Occurrences · description + rationale |
|---|---|---|
| **Environment liveness (periodic)**<br>`A1-env-liveness` | `always (bounded_eventually[N] (input_is(E)))` | 39 decls / 6 distinct<br>**Description.** The dominant assumption (39 decls / 6 distinct). The environment guarantees input `E` arrives within N samples, on every window — a periodic tick/timeout/stimulus guarantee: `always (bounded_eventually[5] (input_is(Tick)))`, `…[3] (input_is(Timeout))`, `…[8] (input_is(Wake(W(src))))`.<br><br>**Rationale.** This *is* the assumption idiom — modeling a clock, a timeout, or a guaranteed stimulus. Fully monitorable; in exact MC a successor violating it is **pruned**, in generated code it routes through the assumption handler (Continue/Stop/Panic). Its near-total uniformity (always the same shape) suggests a dedicated `tick[N](E)` / `periodic[N](E)` sugar would improve readability and catch misuse. **Task 8B relevance: LOW** — the body is just `input_is(E)` with no payload reference; 8B's `output_has` capture does not touch assumptions (they constrain inputs). |
| **State-guarded environment liveness**<br>`A2-state-guarded-env-liveness` | `always (<state-cond> -> bounded_eventually[N] (input_is(E)))` | 12 decls / 4 distinct<br>**Description.** While the machine is in a particular state (or set of states), the environment guarantees input `E` within N samples (12 decls / 4 distinct): `state == HalfClosedLocal -> bounded_eventually[7] (input_is(EndStream))`, `(state == SetupSent \|\| state == DataStage) -> bounded_eventually[4] (input_is(Data) \|\| input_is(Stall))`, `state == Ack -> bounded_eventually[3] (input_is(BusIdle))`.<br><br>**Rationale.** A *conditional fairness/liveness* guarantee — "if you are waiting in state S, the environment will send E within N". This is how protocols model "the peer responds while I am in the waiting state". It is the reactive form of A1 and shows assumptions **do** use (state-based) guards, mirroring P3's structure. **Task 8B relevance: LOW** — no payload correlation in current uses. |
| **Environment safety (absence)**<br>`A3-env-safety-absence` | `always (!input_is(E))` | 2 decls / 2 distinct<br>**Description.** The environment guarantees input `E` NEVER occurs (2 decls / 2 distinct): `always (!input_is(Bad))`, `always (!input_is(Malformed))`.<br><br>**Rationale.** A *safety* assumption — restricting the input alphabet to well-formed stimuli (the "well-formed environment" idealization). It is the dual of A1 and the simplest assumption; in MC it prunes any successor that consumes E. **Task 8B relevance: none** — no temporal operator, no payload. |

---

## 4. ASSUMPTIONS — formula list

All **12 distinct** assumption formulas found in the corpus.

| Formula | Class | ×count | Description | Where seen |
|---|---|---|---|---|
| `always (bounded_eventually[5] (input_is(Tick)))` | `A1-env-liveness` | 25× | Environment guarantee: input `Tick` arrives within 5 samples, on every window (periodic liveness). | `crates/examples/mc_deadlock_fail/04_tcp_handshake_like.rfs:30` (+24 more) |
| `always (bounded_eventually[2] (input_is(Tick)))` | `A1-env-liveness` | 4× | Environment guarantee: input `Tick` arrives within 2 samples, on every window (periodic liveness). | `crates/examples/nvme_controller/fail.rfs:36` (+3 more) |
| `always (bounded_eventually[3] (input_is(Tick)))` | `A1-env-liveness` | 3× | Environment guarantee: input `Tick` arrives within 3 samples, on every window (periodic liveness). | `crates/examples/tcp_full_states/fail.rfs:33` (+2 more) |
| `always (bounded_eventually[3] (input_is(Timeout)))` | `A1-env-liveness` | 3× | Environment guarantee: input `Timeout` arrives within 3 samples, on every window (periodic liveness). | `crates/examples/coap_retransmit/fail.rfs:28` (+2 more) |
| `always (bounded_eventually[8] (input_is(Wake(W(src)))))` | `A1-env-liveness` | 3× | Environment guarantee: input `Wake` arrives within 8 samples, on every window (periodic liveness). | `crates/examples/vehicle_power_modes/fail.rfs:28` (+2 more) |
| `always (bounded_eventually[4] (input_is(Tick)))` | `A1-env-liveness` | 1× | Environment guarantee: input `Tick` arrives within 4 samples, on every window (periodic liveness). | `examples/valid/42_bounded_liveness_protocol.rfs:40` |
| `always (state == HalfClosedLocal -> bounded_eventually[7] (input_is(EndStream)))` | `A2-state-guarded-env-liveness` | 5× | Environment guarantee: while in `HalfClosedLocal`, input `EndStream` arrives within 7 samples. | `crates/examples/mc_property_violation_fail/47_http2_stream_rst_fail.rfs:43` (+4 more) |
| `always (state == Prepared -> bounded_eventually[6] (input_is(CommitDecision) \|\| input_is(AbortDecision)))` | `A2-state-guarded-env-liveness` | 3× | Environment guarantee: while in `Prepared`, input `CommitDecision` arrives within 6 samples. | `crates/examples/two_phase_commit/fail.rfs:33` (+2 more) |
| `always ((state == SetupSent \|\| state == DataStage) -> bounded_eventually[4] (input_is(Data) \|\| input_is(Stall)))` | `A2-state-guarded-env-liveness` | 2× | Environment guarantee: while in `SetupSent`, input `Data` arrives within 4 samples. | `examples/valid/48_usb_control_transfer.rfs:51` (+1 more) |
| `always (state == Ack -> bounded_eventually[3] (input_is(BusIdle)))` | `A2-state-guarded-env-liveness` | 2× | Environment guarantee: while in `Ack`, input `BusIdle` arrives within 3 samples. | `examples/valid/49_can_arbitration.rfs:42` (+1 more) |
| `always (!input_is(Bad))` | `A3-env-safety-absence` | 1× | Environment guarantee: input `Bad` NEVER occurs (safety assumption). | `examples/valid/37_assumption_demo.rfs:9` |
| `always (!input_is(Malformed))` | `A3-env-safety-absence` | 1× | Environment guarantee: input `Malformed` NEVER occurs (safety assumption). | `training/model_checking/snippets/invalid/snippet_0007.rfs:2` |

---

## 5. Cross-cutting design observations (for RFS + task 8B)

1. **Bounded liveness dominates unbounded.** Bounded forms (`P3` 84 + `A1` 39 + `A2` 12
   = 135) outnumber unbounded `eventually`/`until` (`P7` 17 + `P9` 2 = 19) by ~7:1.
   Authors overwhelmingly prefer a *checkable* deadline over an idealized liveness
   claim, because bounded forms compile to online monitors while unbounded ones are
   MC-only and skipped in codegen. **Design implication:** keep `bounded_eventually[N]`
   first-class and monitorable; treat `eventually`/`until` as a clearly-marked MC-only
   extension (as PROPERTIES.md §6 already does).

2. **The guard × consequent matrix is sparse and predictable.** Guards are almost always
   a single kind (state 159, input 110, output 101); mixed guards are rare (11 total).
   Consequents are overwhelmingly same-step booleans (269), then `next` (41), then
   bounded/eventually (90). The empty cells (e.g. `output_has → next`, `var → eventually`)
   are not gaps to fill eagerly — they simply do not arise. **Design implication:**
   optimize the monitor compiler for the dense cells; do not over-generalize the rare ones.

3. **The witness-variable workaround is pervasive and 8B removes it.** Classes `P1b`
   (var-guarded invariants), `P2` (output-triggered), and `P3` (bounded response) are
   exactly where authors today maintain a mirror variable to correlate a payload they
   cannot otherwise reference. The 17 cross-sample payload formulas (§0) are the direct
   8B targets: 8B's outside-in dominance + `output_has` capture lets these drop the
   witness var. **Design implication:** 8B's value is concentrated in P2/P3/P5 with
   payload guards; P1/P6 (state/boolean only) are the regression baseline that must not
   change.

4. **The one-shot trap (`P13`) is a footgun.** A bare `p -> bounded_eventually[N](f)`
   with no `always` wrapper is *one-shot* (only sample 0 can trigger it) per PROPERTIES.md
   §5 — almost certainly not the author's intent. All 6 corpus instances come from a
   synthetic mutation harness, but a hand-written spec could hit this silently.
   **Design implication:** add a validation warning ("bare bounded-eventually implication
   is one-shot; did you mean `always(…)`?") or adopt implicit-`always` for implications.

5. **Assumptions are 99% periodic input liveness.** `A1`+`A2` = 51 of 53 assumptions are
   `bounded_eventually[N](input_is(E))`, with or without a state guard. **Design
   implication:** a `tick[N](E)` / `periodic[N](E)` sugar (and a guarded variant) would
   cover the near-uniform case and make the two genuine safety assumptions (`A3`) stand out.

6. **`always[0]` rejection is a good rule to keep.** The single `always[0]` instance is a
   dedicated *invalid* example; a zero-length window is meaningless. Preserve the
   `N ≥ 1` validation (PROPERTIES.md §4) as 8B opens temporal bodies to binding.

7. **Monitorability split must stay stable under 8B.** 506 properties are monitorable,
   20 are MC-only (`P7`/`P9`/`P12`). Adding cross-sample binding (8B) must not move any
   formula across this line: a bound name used inside `bounded_eventually`/`next` keeps
   the formula in the monitor subset, while `eventually`/`until`/negated-`be` stay
   MC-only. The R1–R4 restrictions (no `be` under negation, `always[N]` placement, `next`
   body freedom) are the invariants 8B must preserve.

---

*Generated from a structural scan of all 494 `.rfs` files (302 with declarations).
Classifier: top-level temporal operator → implication guard kind × consequent modality.
Semantics per `docs/user/PROPERTIES.md`; binding scope per Phase 18 tasks 5B/8B.*

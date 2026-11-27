# circuit_breaker - Circuit breaker resilience FSM

## What it demonstrates
- A circuit-breaker resilience machine: closed (requests flow) -> open (on a failure
  threshold, requests are blocked) -> half-open (after a cooldown, a single probe is
  admitted) -> closed (on a successful probe) or back to open (on a failed probe). The
  safety core is the **open-state gate**: while the breaker is open, no request is allowed
  through - only `BlockRequest` is emitted. RFS features: a threshold + timer machine with
  guarded transitions and explicit priorities, an output-anchored safety invariant (no
  `AllowRequest` while open), and a bounded-probe invariant (half-open admits at most one
  probe before a decision).
- The automaton is drawn from the standard circuit-breaker resilience pattern (the
  closed/open/half-open states of libraries such as Hystrix/Resilience4j). Rationale: a
  clean threshold + timer resilience machine - "no request while open", "half-open admits a
  bounded number of probes", and "the breaker closes only on a successful probe" (no
  flapping without evidence).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Closed
    Closed --> Closed : Request\nemit AllowRequest
    Closed --> Closed : Success (failures = 0)
    Closed --> Closed : Failure, failures + 1 < 3 (failures += 1)
    Closed --> Open : Failure, failures + 1 >= 3 (cooldown = 4)
    Open --> Open : Request\nemit BlockRequest
    Open --> Open : Tick, cooldown > 0 (cooldown -= 1)
    Open --> HalfOpen : Tick, cooldown == 0 (probes = 0)
    HalfOpen --> HalfOpen : Request, probes == 0\nemit ProbeRequest (probes = 1)
    HalfOpen --> HalfOpen : Request, probes > 0\nemit BlockRequest
    HalfOpen --> Closed : Success (failures = 0)
    HalfOpen --> Open : Failure (cooldown = 4)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 3 states, 4 events, 3 outputs,
the three variables, and the two monitored properties. Rationale: the analysis gate
that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (18 states): `no_request_while_open` holds -
while the breaker is open every request is blocked, nothing is allowed through - and
`half_open_single_probe` holds (half-open admits at most one probe before a success/failure
decides it, so the breaker cannot flap without evidence). The negative variant `fail.rfs`
removes the open-state gate so requests are allowed through while open - a pinned
**property-violation** CE on `no_request_while_open` at step 4 (three failures trip the
breaker open, then a Request emits AllowRequest while Open); `fixed.rfs` re-adds the gate
and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a resilience breaker
with threshold + cooldown arithmetic compiles to shippable service-mesh / gateway code in
both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (open-state gate removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/circuit_breaker
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test circuit_breaker   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=18`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_request_while_open step=4`;
  the CE shows three failures tripping the breaker open, then a Request emitting AllowRequest
  while Open - a request that passed through an open breaker. The fix re-adds the gate and
  re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

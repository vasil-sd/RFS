# pcie_ltssm - PCIe link training state machine (LTSSM)

## What it demonstrates
- The PCIe Link Training and Status State Machine (LTSSM): Detect -> Polling ->
  Configuration -> L0, with Recovery and L1 low-power states. The link exchanges
  training-sequence ordered sets (TS1/TS2) to negotiate speed and width, then carries data
  TLPs only in L0. The safety core is the **L0-only data gate**: a data TLP flows only while
  the link is in L0 - never during Detect/Polling/Configuration/Recovery or the low-power
  states. RFS features: a real, well-specified digital protocol FSM with training-sequence
  counting (guarded transitions + explicit priorities), a no-data-outside-L0 invariant, a
  valid-speed-once-up invariant, and a bounded-liveness "no stuck training" property.
- The automaton is drawn from the PCIe Base Specification's LTSSM (the Detect/Polling/
  Configuration/L0/Recovery/L1 states and the TS1/TS2 training handshake). Rationale: a real,
  well-specified digital protocol FSM - "no data in recovery" (generalised to no data outside
  L0), "the negotiated speed is valid once in L0", and "the link reaches L0 or disables
  cleanly" (no stuck training).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Detect
    Detect --> Polling : Ts1 (ts_count = 0)\nemit SendTs1
    Detect --> Disabled : Error\nemit DisableLink
    Polling --> Polling : Ts2, ts_count < 7 (ts_count += 1)\nemit SendTs2
    Polling --> Configuration : Ts2, ts_count >= 7 (ts_count = 0)
    Configuration --> L0 : SpeedChange(s > 0) (link_speed = s)
    L0 --> L0 : DataTLP\nemit SendData
    L0 --> Recovery : Error (ts_count = 0)
    L0 --> L1 : EnterLowPower
    Recovery --> Recovery : Ts2, ts_count < 3 (ts_count += 1)\nemit SendTs2
    Recovery --> L0 : Ts2, ts_count >= 3 (ts_count = 0)
    L1 --> Recovery : Wake (ts_count = 0)
    L1 --> Disabled : Error\nemit DisableLink
    Disabled --> Detect : Ts1 (hot-reset / re-detect)\nemit SendTs1
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 7 states, 7 events, 4 outputs,
the two variables, and the three monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (158 states): `data_only_in_l0` holds - a data
TLP flows only while the link is in L0, never during Recovery or any other non-L0 state -
`valid_speed_in_l0` holds (a valid speed is negotiated once the link is up), and
`reaches_l0_or_disabled` holds (the link reaches L0 or disables cleanly within a bounded
number of steps - no stuck training). The negative variant `fail.rfs` removes the L0-only
data gate so a data TLP flows during Recovery - a pinned **property-violation** CE on
`data_only_in_l0` at step 12 (the link trains to L0, errors into Recovery, then a DataTLP
emits SendData while in Recovery); `fixed.rfs` re-adds the gate and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a link-training state
machine with training-sequence counting compiles to shippable PCIe controller firmware in
both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (L0-only data gate removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/pcie_ltssm
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test pcie_ltssm   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=158`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=data_only_in_l0 step=12`; the CE
  shows the link training to L0, erroring into Recovery, then a DataTLP emitting SendData
  while in Recovery - data flowing during link retraining. The fix re-adds the L0-only gate
  and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

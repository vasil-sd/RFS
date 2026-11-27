# bus_arbiter - Bus arbiter / interrupt grant FSM

## What it demonstrates
- A bus arbiter / interrupt-grant machine with priority arbitration across requestors:
  request -> grant -> service -> deassert. The safety core is the **single-grant guard**: at
  most one grant is active at any time - a second requestor cannot be granted while another
  holds the bus. RFS features: a canonical mutual-exclusion machine with a grant counter,
  guarded transitions for the single-grant and release cases, and the key invariant "at most
  one grant is active at any time" pinned by the `active_grants` counter, plus "the grant is
  released when the granted requestor deasserts".
- The automaton is drawn from the standard bus-arbitration / interrupt-grant protocol (the
  request/grant/service/deassert handshake and the single-grant mutual exclusion). Rationale:
  a canonical arbiter safety + liveness pair - "at most one grant is active at any time" (the
  key mutual-exclusion invariant) and clean grant release on deassert.

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Service : Request(i)\nemit Grant(i) (grant_index = i, active_grants = 1)
    Service --> Service : Request(i != grant_index) (ignored - single grant)
    Service --> Idle : Deassert(i == grant_index) (active_grants = 0)
    Service --> Service : Deassert(i != grant_index) (ignored)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 2 states, 2 events, 1 output,
the two variables, and the two monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (8 states): `at_most_one_grant` holds - at most
one grant is active at any time, a second requestor cannot be granted while another holds the
bus - and `grant_released_on_deassert` holds (the grant is released when the granted requestor
deasserts, so Idle means no active grant). The negative variant `fail.rfs` removes the
single-grant guard so a second requestor is granted at the same time - a pinned
**property-violation** CE on `at_most_one_grant` at step 2 (Request(i=0) grants requestor 0,
then Request(i=1) grants requestor 1 as well, so two grants are active at once); `fixed.rfs`
re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a bus arbiter with
single-grant mutual exclusion compiles to shippable SoC interconnect / interrupt-controller
firmware in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (single-grant guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/bus_arbiter
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test bus_arbiter   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=8`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=at_most_one_grant step=2`; the CE
  shows Request(i=0) granting requestor 0, then Request(i=1) granting requestor 1 as well (two
  grants active at once) - a double grant. The fix re-adds the single-grant guard and re-runs
  to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

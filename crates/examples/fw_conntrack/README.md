# fw_conntrack - Stateful firewall connection-tracking FSM

## What it demonstrates
- A stateful firewall connection-tracking entry - the per-connection state machine of
  netfilter/nftables conntrack. A flow starts NEW (only the outbound direction may use
  it), becomes ESTABLISHED after the first outbound packet, may spawn a RELATED
  connection (e.g. an ICMP error referencing the parent), and is REAPED when its idle
  timeout elapses. The safety core is the **direction guard**: an outside-initiated reply
  to a NEW flow is dropped - this is what makes stateful filtering safe (no inbound packet
  can open or answer a connection the host did not start). RFS features: a per-entry
  state machine with tuple payloads on the packet events, guarded transitions and explicit
  priorities, an output/state-anchored safety invariant (no `Established` without an
  outbound packet first), and an assumption-free bounded-liveness property (a NEW entry
  always resolves).
- The automaton is drawn from the Linux kernel's conntrack subsystem (the
  `IP_CT_NEW` / `IP_CT_ESTABLISHED` / `IP_CT_RELATED` / `IP_CT_INVALID` connection states
  and the per-entry timeout reaping). Rationale: stateful-firewall semantics - "no outside
  reply to NEW", "RELATED connections are tracked to their parent", and "idle connections
  are reaped by timeout".

## The machine
```mermaid
stateDiagram-v2
    [*] --> New
    New --> Established : OutPacket (idle = 15, outbound_seen = true)\nemit AllowOut
    New --> Invalid : InReply\nemit DropPacket
    New --> Invalid : InNewFlow / RelatedEvt\nemit DropPacket
    New --> New : Tick, idle > 0 (idle -= 1)
    New --> Reaped : Tick, idle == 0\nemit ReapEntry
    Established --> Established : OutPacket / InReply (idle = 15)\nemit AllowOut / AllowReply
    Established --> Related : RelatedEvt (idle = 15)\nemit TrackRelated
    Established --> Invalid : InNewFlow\nemit DropPacket
    Established --> Reaped : Tick, idle == 0\nemit ReapEntry
    Related --> Related : OutPacket / InReply / RelatedEvt (idle = 15)
    Related --> Reaped : Tick, idle == 0\nemit ReapEntry
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 5 states, 5 events, 5 outputs, the
two variables, and the three monitored properties. Rationale: the analysis gate that runs
before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (82 states): `no_outside_reply_to_new` holds -
an ESTABLISHED flow always saw an outbound packet first, so no outside-initiated reply can
establish a NEW flow; `related_tracked_to_parent` holds (a RELATED connection exists only
for an established, outbound-first parent); and `new_flow_resolves` holds assumption-free
(every input from New either leaves it or decrements the idle countdown toward reaping, so
a NEW entry always resolves within 17 samples). The negative variant `fail.rfs` removes the
direction guard so an outside-initiated reply ESTABLISHES the NEW flow - a pinned
**property-violation** CE on `no_outside_reply_to_new` at step 1 (a single InReply moves the
entry New -> Established with outbound_seen still false); `fixed.rfs` re-adds the guard and
re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a per-entry
stateful-filtering machine with tuple payloads compiles to shippable firewall / NAT-gateway
code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (direction guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/fw_conntrack
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test fw_conntrack   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=82`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_outside_reply_to_new step=1`;
  the CE shows a single outside InReply establishing the NEW flow (outbound_seen still
  false) - an inbound packet opening a connection the host never started. The fix re-adds
  the direction guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

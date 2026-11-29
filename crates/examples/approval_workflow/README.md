# approval_workflow - Approval / business-process workflow FSM

## What it demonstrates
- An approval / business-process workflow state machine: Draft -> Submitted -> InReview ->
  Approved or Rejected, with Escalated on an SLA breach and Executed as the single terminal
  outcome. The safety core is the **approval gate**: a workflow may be executed only after
  it has been approved - executing a draft that was never approved (or one still in review)
  is the defect this machine must rule out. RFS features: a business-process machine with
  an SLA timer and a bounded delegation depth, guarded transitions and explicit priorities,
  an output-anchored ordering-safety invariant (no `ExecuteCmd` without an approval), and
  escalation/depth invariants.
- The automaton is drawn from the standard approval / business-process workflow (draft /
  submitted / in-review / approved / rejected / escalated / executed with delegation and
  SLA timers). Rationale: business-process invariants + timers - "no execution without an
  approval (ordering safety)", "escalation fires on an SLA breach (bounded liveness)", and
  "exactly one terminal state is reached (no double-execution)".

## The machine
```mermaid
stateDiagram-v2
    [*] --> Draft
    Draft --> Submitted : Submit (sla = 7)\nemit SubmitAck
    Submitted --> InReview : ReviewStart\nemit StartReview
    InReview --> Approved : Approve (approved_flag = true)\nemit ApprovalGranted
    InReview --> Rejected : Reject\nemit RejectionIssued
    InReview --> InReview : ExecuteReq\nemit RejectExecute
    InReview --> InReview : Delegate, depth < 3 (depth += 1)\nemit Delegated
    InReview --> InReview : Tick, sla > 0 (sla -= 1)
    InReview --> Escalated : Tick, sla == 0\nemit EscalationFired
    Approved --> Executed : ExecuteReq\nemit ExecuteCmd
    Escalated --> Approved : Approve (approved_flag = true)\nemit ApprovalGranted
    Escalated --> Rejected : Reject\nemit RejectionIssued
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 7 states, 8 events, 8 outputs, the
three variables, and the three monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (134 states): `no_execution_without_approval`
holds - a workflow is executed only after it has been approved, so no execution without an
approval; `escalation_on_sla_breach` holds (escalation fires only when the SLA countdown has
fully elapsed); and `delegation_depth_bounded` holds (delegation never exceeds the depth
cap). The negative variant `fail.rfs` removes the approval gate so an execution request
while still in review EXECUTES the workflow - a pinned **property-violation** CE on
`no_execution_without_approval` at step 3 (Submit, ReviewStart, then ExecuteReq moves the
workflow InReview -> Executed with approved_flag still false); `fixed.rfs` re-adds the gate
and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a business-process
machine with an SLA timer, bounded delegation and an approval gate compiles to shippable
workflow-engine / BPM code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (approval gate removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/approval_workflow
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test approval_workflow   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=134`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_execution_without_approval step=3`;
  the CE shows Submit, ReviewStart, then ExecuteReq moving the workflow InReview -> Executed
  with approved_flag still false - a draft executed without an approval. The fix re-adds the
  gate and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

## Simplification note
The SLA window is modelled as `bit<3>` (7 ticks) and the delegation depth cap as 3
(`bit<2>`) to keep the exact state space small; the real invariants (no execution without
approval, escalation on SLA breach, bounded delegation, single terminal outcome) are
unchanged by the coarser widths.

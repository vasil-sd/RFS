# two_phase_commit - Two-phase commit coordinator/participant FSM

## What it demonstrates
- A two-phase-commit **participant** state machine - the atomicity half of 2PC. The
  participant votes yes on a prepare (entering the in-doubt / Prepared state) and then
  commits or aborts **only** on the coordinator's explicit decision. The safety core is
  the **coordinator-decision guard**: the participant never commits on its own - it waits
  out recovery timeouts until the coordinator's Commit/Abort arrives, which is what gives
  2PC its all-or-nothing atomicity. RFS features: an atomicity invariant (commit only on
  the coordinator's decision), a bounded-liveness "in-doubt always resolves" property under
  a coordinator-recovers assumption, and witness vars (`decision`, `prepared`) that pin the
  ordering.
- The automaton is drawn from the classic 2PC protocol (the participant's prepared /
  in-doubt state and its recovery behaviour). Rationale: classic atomic-commit safety -
  "no commit without a coordinator commit" is the canonical all-or-nothing property, and
  "an in-doubt participant always resolves" is the bounded-liveness half.

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Prepared : Prepare(txn)\nemit VoteYes (prepared = true)
    Prepared --> Committed : CommitDecision\nemit DoCommit (decision = true)
    Prepared --> Aborted : AbortDecision\nemit DoAbort (decision = true)
    Prepared --> Prepared : Timeout (timeout_count += 1)
    Committed --> Committed : Timeout
    Aborted --> Aborted : Timeout
    Idle --> Idle : Timeout
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 4 states, 4 events, 3 outputs,
the three variables, and the two monitored properties. Rationale: the analysis gate
that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (16 states): `no_commit_without_coordinator`
holds - the participant is Committed only after receiving the coordinator's decision, so
no participant ever commits unless the coordinator commits (atomicity) - and
`in_doubt_resolves` holds under the `coord_recovers` assumption (an in-doubt participant
always reaches a terminal decision). The negative variant `fail.rfs` removes the
coordinator-decision guard so a recovery timeout commits the participant on its own - a
pinned **property-violation** CE on `no_commit_without_coordinator` at step 2 (Prepare ->
Prepared with decision=false, then Timeout -> Committed still with decision=false);
`fixed.rfs` re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: an atomic-commit
participant compiles to shippable transaction-manager code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (coordinator-decision guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/two_phase_commit
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test two_phase_commit   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=16`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_commit_without_coordinator step=2`;
  the CE shows Prepare (decision=false) then a Timeout committing on its own (decision still
  false) - a participant that committed without the coordinator. The fix re-adds the guard
  and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

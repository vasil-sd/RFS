# update_rollout - Software update / deployment rollout FSM

## What it demonstrates
- A software-update / deployment-rollout state machine - the A/B updater of an embedded
  device: Idle -> Downloading -> Verifying (the image's signature is checked) -> Staged ->
  Canary (the new image is trialed) -> Promoted (the good image is booted) or RolledBack
  (a failed canary reverts to the known-good image). The safety core is the
  **signature-verify gate**: an image may be staged - and therefore eventually booted -
  only after its signature verifies; a bad signature aborts the rollout. RFS features: a
  staged deployment machine with guarded transitions, an output-anchored integrity
  invariant (no `BootImage` without a verified signature), and atomic A/B switching (the
  rollout ends in exactly one terminal state).
- The automaton is drawn from the standard A/B firmware-update pattern (download ->
  verify-signature -> stage -> canary -> promote/rollback) used by embedded updaters and
  continuous-deployment systems. Rationale: integrity + safe-rollback invariants - "no
  boot from an unverified (bad-signature) image", "a canary failure triggers rollback (no
  bad promote)", and the A/B switch is atomic (no bricked state).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Downloading : StartUpdate\nemit FetchImage
    Downloading --> Verifying : ImageReady (image_hash = h)\nemit VerifySig
    Verifying --> Staged : SigOk (verified = true)\nemit StageImage
    Verifying --> Idle : SigBad\nemit AbortUpdate
    Staged --> Canary : BeginCanary
    Canary --> Promoted : CanaryHealthy\nemit BootImage
    Canary --> RolledBack : CanaryFailed\nemit RollbackBoot
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 7 states, 8 events, 6 outputs, the
two variables, and the monitored integrity property. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (112 states): `no_boot_from_unverified` holds
- an image is booted only after its signature verified, so a bad-signature image can never
reach the boot. The negative variant `fail.rfs` removes the signature-verify gate so the
image is staged WITHOUT a signature verdict (`verified` stays false) - a pinned
**property-violation** CE on `no_boot_from_unverified` at step 4 (StartUpdate, ImageReady
stages the unverified image, BeginCanary, then CanaryHealthy boots it with verified still
false); `fixed.rfs` re-adds the gate and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a staged deployment
machine with signature gating and canary/rollback compiles to shippable updater /
deployment-controller code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (signature-verify gate removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/update_rollout
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test update_rollout   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=112`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_boot_from_unverified step=4`;
  the CE shows an image staged without a signature verdict and then booted (verified still
  false) - a boot from an unverified image. The fix re-adds the verify gate and re-runs to
  PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

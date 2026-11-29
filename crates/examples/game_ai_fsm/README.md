# game_ai_fsm - Game AI / character controller FSM

## What it demonstrates
- A game-AI / character-controller state machine - the stimulus-driven behavior layer of
  an enemy NPC: Idle -> Patrol -> Alert (an enemy is spotted in range) -> Chase (closing
  the distance) -> Attack (in range, striking) -> Flee (health dropped below the
  threshold) -> Dead. The safety core is the **behavior-exclusion guard**: two
  mutually-exclusive behaviors (attack and flee) are never active at once - taking damage
  below the health threshold routes the AI to Flee instead of letting it keep attacking
  while fleeing. RFS features: a discrete behavior machine with stimulus payloads, guarded
  transitions and explicit priorities, an output-anchored mutual-exclusion invariant (no
  `Strike` and `FleeCmd` in the same step), a guard invariant (flee only below the health
  threshold), and a bounded-liveness recovery property under an assumption.
- The automaton is drawn from the standard stimulus-driven game-AI behavior machine
  (idle / patrol / alert / chase / attack / flee / dead) with a health-threshold flee
  guard. Rationale: discrete behavior-machine mutual exclusion + recovery - "never two
  mutually-exclusive behaviors are active at once", "the AI recovers from a stuck state
  (bounded liveness)", and "flee triggers below a health threshold (a guard invariant)".

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Patrol : Tick\nemit PatrolCmd
    Patrol --> Alert : SpotEnemy, dist <= 5 (distance = d)\nemit AlertCmd
    Alert --> Chase : Tick, distance > 1 (distance -= 1)\nemit ChaseCmd
    Alert --> Attack : Tick, distance <= 1\nemit AttackCmd
    Alert --> Patrol : LoseSight
    Chase --> Chase : Tick, distance > 1 (distance -= 1)
    Chase --> Attack : Tick, distance <= 1\nemit AttackCmd
    Chase --> Patrol : LoseSight
    Attack --> Attack : Tick\nemit Strike
    Attack --> Flee : TakeDamage, health - n < 3 && > 0 (health -= n)\nemit FleeCmd
    Attack --> Dead : TakeDamage, health - n == 0 (health = 0)
    Flee --> Patrol : Tick
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 7 states, 6 events, 6 outputs, the
two variables, and the monitored properties plus the recovery assumption. Rationale: the
analysis gate that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (265 states): `no_two_exclusive_behaviors`
holds - the AI never strikes and flees in the same step, so two mutually-exclusive
behaviors are never active at once; `flee_below_threshold` holds (a flee command is emitted
only when the resulting health is below the threshold); and under the `time_passes`
assumption `stuck_recovery` holds (an Alert or Flee state resolves to a stable behavior
within bounded steps - the AI recovers from a stuck state). The negative variant `fail.rfs`
removes the behavior-exclusion guard so that, below the threshold, the AI stays in Attack
(still striking) AND emits FleeCmd - a pinned **property-violation** CE on
`no_two_exclusive_behaviors` at step 4 (the AI enters Attack, then a TakeDamage of 5 drops
health to 2 and the defective transition emits both Strike and FleeCmd in one step);
`fixed.rfs` re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a stimulus-driven
behavior machine with health-threshold guards and mutual exclusion compiles to shippable
game-AI / robotics behavior-layer code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (behavior-exclusion guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/game_ai_fsm
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test game_ai_fsm   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=265`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_two_exclusive_behaviors step=4`;
  the CE shows a TakeDamage dropping health below the threshold and the defective
  transition emitting both Strike and FleeCmd in one step - the AI attacking and fleeing at
  once. The fix re-adds the exclusion guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

## Simplification note
Health is modelled as `bit<3>` (0..7) with a flee threshold of 3, and distance as `bit<3>`
with an attack range of 1, to keep the exact state space small; the real invariants
(behavior mutual exclusion, flee-below-threshold, stuck recovery) are unchanged by the
coarser widths. The platformer half (grounded / airborne / jumping / falling / wall-slide)
from PHASE_18.md C14 is omitted - the stimulus-driven enemy behavior machine already
exercises the full RFS surface this task targets.

# cache_writeback - Cache controller write-back FSM

## What it demonstrates
- A single-line cache controller with write-back coherence: a line is Invalid or Modified, a
  write makes it dirty, and a dirty line **must** be written back to memory before it is
  replaced or invalidated (no data loss). The safety core is the **writeback-before-replace
  guard**: replacing or invalidating a dirty line first takes the controller into the
  Writeback state; only once the writeback completes is the line actually dropped. RFS
  features: a coherence-state machine with guarded transitions and explicit priorities, a
  no-data-loss invariant pinned by the `dirty_data_held` witness (an invalid line never holds
  unwritten-back dirty data), and a coherence-safety invariant (no stale read after an
  invalidate).
- The automaton is drawn from the write-back cache coherence protocol (the Modified/Invalid
  line states and the writeback-before-eviction rule of MESI-style controllers). Rationale: a
  digital-cache coherence model - "a dirty line is written back before it is replaced" (no
  data loss) and "no stale read is served after an invalidate" (coherence safety).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Idle : Write (line_state = Modified, dirty_data_held = true)
    Idle --> Idle : Read, line valid\nemit ServeRead
    Idle --> Writeback : Replace, dirty\nemit Writeback
    Idle --> Idle : Replace, clean (line_state = Invalid)
    Idle --> Writeback : Invalidate, dirty\nemit Writeback
    Idle --> Idle : Invalidate, clean (line_state = Invalid)
    Writeback --> Idle : WritebackDone (line_state = Invalid, dirty_data_held = false)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 2 states, 5 events, 2 outputs,
the two variables, and the two monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (3 states): `no_data_loss` holds - a dirty line
is always written back before it is replaced or invalidated, so an invalid line never holds
unwritten-back dirty data - and `no_stale_read` holds (a read is served only from a valid,
non-invalidated line). The negative variant `fail.rfs` removes the writeback-before-replace
guard so a dirty line is replaced directly - a pinned **property-violation** CE on
`no_data_loss` at step 2 (a Write makes the line dirty, then a Replace drops it to Invalid
while `dirty_data_held` is still true - the dirty data is lost); `fixed.rfs` re-adds the
guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a cache coherence
controller compiles to shippable memory-subsystem firmware in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (writeback-before-replace guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/cache_writeback
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test cache_writeback   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=3`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_data_loss step=2`; the CE shows
  a Write making the line dirty, then a Replace dropping it to Invalid while `dirty_data_held`
  is still true - a dirty line replaced without a writeback (data loss). The fix re-adds the
  guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

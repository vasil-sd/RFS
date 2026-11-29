# media_player - Media player UI state machine

## What it demonstrates
- A media-player UI state machine: Stopped -> Buffering (the buffer is primed) -> Playing
  (position advances, the buffer drains) -> Paused (the exact position is preserved) ->
  Seeking (a seek is honored only with buffer headroom) -> Ended; an underrun (the buffer
  empties while playing) faults to Error, which is always recoverable to Stopped. The
  safety core is the **buffer-underrun guard on seek**: a seek is honored only when the
  buffer has headroom - honoring a seek during an underrun would drop the stream
  mid-frame. RFS features: a familiar UI machine with real invariants, guarded transitions
  and explicit priorities, an output-anchored safety invariant (no `SeekHonored` without
  buffer headroom), a state-preservation invariant (a pause preserves the exact position),
  and a bounded-liveness recovery property under an assumption.
- The automaton is drawn from the standard media-player UI state machine (stopped /
  buffering / playing / paused / seeking / ended / error with buffer-underrun handling).
  Rationale: a familiar UI machine with real invariants - "no seek is honored during a
  buffer underrun", "a pause preserves the exact position", and "an error is always
  recoverable to stopped (no dead state)".

## The machine
```mermaid
stateDiagram-v2
    [*] --> Stopped
    Stopped --> Buffering : Play (buffer = 0)
    Buffering --> Buffering : Tick, buffer < 4 (buffer += 1)
    Buffering --> Playing : Tick, buffer >= 4\nemit StartPlayback
    Playing --> Playing : Tick, buffer > 0 (position += 1, buffer -= 1)
    Playing --> Error : Tick, buffer == 0\nemit UnderrunFault
    Playing --> Seeking : Seek, buffer >= 2 (target = to)\nemit SeekHonored
    Playing --> Playing : Seek, buffer < 2\nemit SeekDeferred
    Playing --> Paused : Pause (paused_at = position)\nemit PauseEngaged
    Playing --> Ended : Eof\nemit EndReached
    Paused --> Playing : Play\nemit ResumePlayback
    Seeking --> Playing : Tick (position = target)
    Error --> Stopped : Recover\nemit Recovered
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 7 states, 8 events, 8 outputs, the
four variables, and the monitored properties plus the recovery assumption. Rationale: the
analysis gate that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (1616 states): `no_seek_during_underrun` holds - a seek is
honored only with buffer headroom, so the stream is never dropped mid-frame;
`pause_preserves_position` holds (while paused the position equals where we paused); and
under the `recover_arrives` assumption `error_recoverable` holds (an error always returns
to Stopped - no dead state). The negative variant `fail.rfs` removes the buffer-underrun
guard so a seek is honored at ANY buffer level - a pinned **property-violation** CE on
`no_seek_during_underrun` at step 10 (the buffer drains to 1 while playing, then a Seek is
honored into Seeking with buffer still 1 - below the headroom threshold); `fixed.rfs`
re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a UI state machine
with buffer accounting, position preservation and error recovery compiles to shippable
player / streaming-client code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (buffer-underrun guard on seek removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/media_player
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test media_player   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=1616`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_seek_during_underrun`;
  the CE shows the buffer draining to 1 while playing and a Seek being honored into Seeking
  with buffer still below the headroom threshold - a seek during an underrun. The fix
  re-adds the guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

## Simplification note
The stream length is modelled as 4 units (position/target/paused_at and the seek payload
are `bit<2>`) and the buffer as 8 levels (`bit<3>`) to keep the exact state space small;
the real invariants (underrun guard, pause preservation, error recovery) are unchanged by
the coarser widths. All assignment widths are kept equal to their sources' widths per the
task-3L no-implicit-conversion rule.

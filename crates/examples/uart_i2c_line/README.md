# uart_i2c_line - UART / I2C bit-level line FSM

## What it demonstrates
- A bit-level UART receive line machine: idle -> start-bit -> data-bits -> stop-bit, with
  framing-error detection on a bad stop bit - plus an I2C ack/nak handler. The safety core is
  the **frame-complete guard**: a byte is emitted only once the full frame (start + 8 data
  bits + a VALID stop bit) has been received - never mid-frame, and never on a framing error.
  RFS features: bit-level protocol sequencing with a bit-index counter and guarded
  transitions, a frame-atomicity invariant (no byte emitted mid-transmission) pinned by the
  `frame_complete` witness, and a framing-error-detection invariant (a bad stop never emits a
  byte). This spec also becomes a genuinely `#![no_std]` cargo-member crate in task 7.
- The automaton is drawn from the UART line protocol (the start/data/stop bit framing and
  framing-error detection) and the I2C acknowledgement handshake. Rationale: bit-level
  protocol sequencing - "no byte is emitted mid-transmission" (frame atomicity) and "a
  framing error is detected on a bad stop bit" (safety).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Receiving : StartBit (bit_index = 0, frame_complete = false)
    Receiving --> Receiving : DataBit, bit_index < 7 (bit_index += 1)
    Receiving --> StopBit : DataBit, bit_index >= 7 (bit_index += 1)
    StopBit --> Idle : StopOk\nemit EmitByte (frame_complete = true)
    StopBit --> FramingError : StopBad\nemit FramingErr
    FramingError --> Receiving : StartBit (resync)
    Idle --> Idle : I2cAck(ack) (i2c_ack = ack)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 4 states, 5 events, 2 outputs,
the three variables, and the two monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (24 states): `no_byte_mid_frame` holds - a byte
is emitted only once the frame is complete (a valid stop bit has been received), never
mid-transmission - and `no_byte_on_framing_error` holds (a framing error and a byte emit are
mutually exclusive: a bad stop bit never emits a byte). The negative variant `fail.rfs`
removes the frame-complete guard so the byte is emitted on the 8th data bit, before the stop
bit - a pinned **property-violation** CE on `no_byte_mid_frame` at step 9 (a full start + 8
data bits, with EmitByte emitted on the 8th data bit while `frame_complete` is still false);
`fixed.rfs` re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a bit-level line
controller compiles to shippable UART/I2C peripheral firmware in both backends (and, in task
7, as a genuinely `#![no_std]` crate).

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (frame-complete guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/uart_i2c_line
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test uart_i2c_line   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=24`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_byte_mid_frame step=9`; the CE
  shows a start bit + 8 data bits with EmitByte emitted on the 8th data bit (before the stop
  bit, `frame_complete` still false) - a byte emitted mid-frame. The fix re-adds the
  frame-complete guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

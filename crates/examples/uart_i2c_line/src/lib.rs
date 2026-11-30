//! uart_i2c_line (Phase 18 task 7.3 example): production codegen with
//! `--no-std` on a REAL bit-level protocol - the UART receive line machine +
//! I2C ack handler (Phase 18 C7), the real-protocol analog of Phase 17's
//! no_std_fsm. The crate lib is `#![no_std]` + `extern crate alloc` and
//! includes the generated artifact byte-identically; a test drives a full
//! frame session through that no_std artifact, proving the public API is
//! identical to the std build.
//! Docs: dev:workspace-crates-overview, dev:workspace-crates-examples, llm:workspace-crates

#![no_std]

extern crate alloc;

// The generated UART/I2C line artifact (build.rs strips its inner attributes
// and writes the byte-identical body to OUT_DIR). `include!` cannot carry
// inner attributes, so the module-level `#[allow]` mirrors the artifact's own
// `#![allow(...)]` header line exactly.
#[allow(
    dead_code,
    unused_variables,
    unused_mut,
    unused_parens,
    irrefutable_let_patterns,
    non_camel_case_types,
    clippy::all
)]
pub mod uart {
    include!(concat!(env!("OUT_DIR"), "/uart_i2c_line_body.rs"));
}

use alloc::format;
use alloc::string::String;
use uart::{Fsm, Input, Output};

/// What the driver observed over one full frame session.
#[derive(Debug)]
pub struct SessionReport {
    /// Bytes emitted on a valid stop bit (frame atomicity: never mid-frame).
    pub bytes_emitted: usize,
    /// Framing errors detected on a bad stop bit (no byte emitted with them).
    pub framing_errors: usize,
    /// The I2C ack step was accepted in Idle (the ack is recorded internally).
    pub i2c_ack_accepted: bool,
}

/// Drive one full bit-level frame session through the no_std artifact using
/// only its inherent API (`Fsm::new()` + `step`): a valid frame (start + 8
/// data bits + a good stop -> EmitByte), an I2C ack in Idle, and a framing-
/// error frame (bad stop -> FramingErr, NO byte emitted).
pub fn run_session() -> Result<SessionReport, String> {
    let mut f = Fsm::new();
    let mut report = SessionReport {
        bytes_emitted: 0,
        framing_errors: 0,
        i2c_ack_accepted: false,
    };

    // Frame 1: a valid frame - start bit, eight data bits, a good stop bit.
    expect_outputs(&mut f, Input::StartBit, &[], "start bit")?;
    for _ in 0..8 {
        expect_outputs(&mut f, Input::DataBit, &[], "data bit")?;
    }
    expect_outputs(&mut f, Input::StopOk, &[Output::EmitByte], "valid stop bit")?;
    report.bytes_emitted += 1;

    // I2C ack in Idle: accepted, no output (the ack flag is recorded inside
    // the FSM - observable only as a clean step).
    expect_outputs(&mut f, Input::I2cAck_A { ack: true }, &[], "i2c ack")?;
    report.i2c_ack_accepted = true;

    // Frame 2: a framing error - start bit, eight data bits, a BAD stop bit.
    // The frame-complete guard holds: FramingErr is emitted, NO byte is.
    expect_outputs(&mut f, Input::StartBit, &[], "error-frame start bit")?;
    for _ in 0..8 {
        expect_outputs(&mut f, Input::DataBit, &[], "error-frame data bit")?;
    }
    expect_outputs(
        &mut f,
        Input::StopBad,
        &[Output::FramingErr],
        "bad stop bit",
    )?;
    report.framing_errors += 1;

    Ok(report)
}

fn expect_outputs(
    fsm: &mut Fsm,
    input: Input,
    expected: &[Output],
    what: &str,
) -> Result<(), String> {
    match fsm.step(input) {
        Ok(outputs) => {
            if outputs.as_slice() == expected {
                Ok(())
            } else {
                Err(format!(
                    "{what}: expected outputs {expected:?}, got {outputs:?}"
                ))
            }
        }
        Err(e) => Err(format!("{what}: unexpected step error {e:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full frame session through the `#![no_std]` artifact: the public API
    /// is identical to the std build (one byte on a valid stop, the I2C ack
    /// accepted, one framing error with no byte emitted), driven here from a
    /// plain test context.
    #[test]
    fn full_frame_session_through_nostd_artifact() {
        let r = run_session().expect("session must complete");
        assert_eq!(r.bytes_emitted, 1);
        assert_eq!(r.framing_errors, 1);
        assert!(r.i2c_ack_accepted);
    }
}

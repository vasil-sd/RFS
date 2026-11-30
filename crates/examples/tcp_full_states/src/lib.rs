//! tcp_full_states (Phase 18 task 7.1 example): the FULL TCP connection state
//! machine (RFC 793/9293, Phase 18 A1) driven through ALL FOUR rfs-adapters -
//! the real-protocol analog of Phase 17's callback_minimal_adapters. The
//! generated spec implements `ProtocolFsm` (`.with_protocol_fsm(true)`), so
//! every generic adapter can drive it: the sync channel adapter, with FIFO
//! ordering and error survival across a rejected input; the futures stream
//! adapter, with ordering, Pending-until-close, and error carry-through; the
//! reactive callback driver, with completion / failure / step-limit outcomes;
//! and the no_std minimal wrapper, with forwarding and composition.
//! Docs: dev:workspace-crates-overview, dev:workspace-crates-examples, llm:workspace-crates

// The generated full-TCP artifact (build.rs strips its inner attributes and
// writes the byte-identical body to OUT_DIR). `include!` cannot carry inner
// attributes, so the module-level `#[allow]` mirrors the artifact's own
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
pub mod tcp {
    include!(concat!(env!("OUT_DIR"), "/tcp_full_states_body.rs"));
}

use rfs_adapters::callback::{drive, CallbackResult};
use rfs_adapters::channel::{ChannelFsm, ChannelOutcome};
use rfs_adapters::minimal::Minimal;
use std::vec::Vec;
use tcp::{Fsm, Input, Output, StepError};

/// The full TCP-like session: connect (RecvSyn -> SendSyn, RecvAck), one data
/// exchange Tick, clean teardown (LocalClose -> SendFin, RecvAck, RecvFin ->
/// SendAck, two TIME_WAIT Ticks to CLOSED). The outputs appear in exactly this
/// order: SendSyn, SendFin, SendAck. Ticks are interleaved so the spec's
/// `env_tick` assumption (a Tick within every 3 samples - enforced at runtime
/// by the generated FSM) is never starved: no run of more than two
/// non-Tick inputs.
pub const SESSION: &[Input] = &[
    Input::RecvSyn,
    Input::Tick,
    Input::RecvAck,
    Input::Tick,
    Input::LocalClose,
    Input::Tick,
    Input::RecvAck,
    Input::RecvFin,
    Input::Tick,
    Input::Tick,
];

/// The outputs the session emits, in order (the connect SYN, the teardown FIN,
/// the FIN/ACK exchange).
pub const SESSION_OUTPUTS: &[Output] = &[Output::SendSyn, Output::SendFin, Output::SendAck];

/// Channel round-trip + ordering: spawn the FSM thread, send the whole session
/// in order, and receive every outcome - all eight steps succeed and the
/// outputs arrive FIFO (SendSyn, SendFin, SendAck).
pub fn run_channel_session() -> Result<Vec<Output>, String> {
    let fsm = ChannelFsm::<Fsm>::spawn();
    let mut outputs = Vec::new();
    for inp in SESSION {
        fsm.send_input(*inp).map_err(|e| e.to_string())?;
        match fsm.recv_outcome().map_err(|e| e.to_string())? {
            ChannelOutcome::Outputs(o) => outputs.extend(o),
            ChannelOutcome::Error(e) => return Err(format!("session step must not error: {e:?}")),
        }
    }
    Ok(outputs)
}

/// Channel error survival: a RecvFin with nothing connected is rejected by the
/// FSM (UnexpectedEvent) - and the FSM thread KEEPS PROCESSING: the next input
/// (RecvSyn) still completes and emits SendSyn.
pub fn run_channel_error_survival() -> Result<(bool, bool), String> {
    let fsm = ChannelFsm::<Fsm>::spawn();
    fsm.send_input(Input::RecvFin).map_err(|e| e.to_string())?;
    let rejected = matches!(
        fsm.recv_outcome().map_err(|e| e.to_string())?,
        ChannelOutcome::Error(StepError::UnexpectedEvent)
    );
    if !rejected {
        return Err("RecvFin in LISTEN must be rejected as an unexpected event".into());
    }
    fsm.send_input(Input::RecvSyn).map_err(|e| e.to_string())?;
    let recovered = matches!(
        fsm.recv_outcome().map_err(|e| e.to_string())?,
        ChannelOutcome::Outputs(ref o) if o.as_slice() == [Output::SendSyn]
    );
    Ok((rejected, recovered))
}

/// Async stream ordering + Pending-until-close: submit the whole session, poll
/// every outcome (FIFO outputs), then - with an empty queue and no close - the
/// stream is Pending; after `close()` it ends.
pub fn run_async_session() -> Result<(Vec<Output>, bool, bool), String> {
    use futures::stream::StreamExt;
    use rfs_adapters::async_adapter::{AsyncFsm, AsyncOutcome};

    let outputs = futures::executor::block_on(async {
        let mut fsm = AsyncFsm::<Fsm>::new();
        for inp in SESSION {
            fsm.submit(*inp);
        }
        let mut got = Vec::new();
        for _ in 0..SESSION.len() {
            match fsm
                .next()
                .await
                .expect("queued input must produce an outcome")
            {
                AsyncOutcome::Outputs(o) => got.extend(o),
                AsyncOutcome::Error(e) => panic!("session step must not error: {e:?}"),
            }
        }
        got
    });
    // Empty queue, not closed: the stream is Pending (no outcome to deliver).
    let pending = futures::executor::block_on(async {
        use core::pin::Pin;
        use core::task::Poll;
        use futures::stream::Stream;
        let mut fsm = AsyncFsm::<Fsm>::new();
        let waker = futures::task::noop_waker();
        let mut cx = core::task::Context::from_waker(&waker);
        matches!(Pin::new(&mut fsm).poll_next(&mut cx), Poll::Pending)
    });
    // After close() the stream ends once the queue drains.
    let ends_after_close = futures::executor::block_on(async {
        let mut fsm = AsyncFsm::<Fsm>::new();
        fsm.close();
        fsm.next().await.is_none()
    });
    Ok((outputs, pending, ends_after_close))
}

/// Async error carry-through: a RecvFin in LISTEN yields an Error outcome - and
/// the stream KEEPS PRODUCING for subsequently submitted inputs (RecvSyn ->
/// SendSyn).
pub fn run_async_error_carry_through() -> Result<(bool, bool), String> {
    use futures::stream::StreamExt;
    use rfs_adapters::async_adapter::{AsyncFsm, AsyncOutcome};

    let (rejected, recovered) = futures::executor::block_on(async {
        let mut fsm = AsyncFsm::<Fsm>::new();
        fsm.submit(Input::RecvFin);
        let rejected = matches!(
            fsm.next()
                .await
                .expect("queued input must produce an outcome"),
            AsyncOutcome::Error(StepError::UnexpectedEvent)
        );
        fsm.submit(Input::RecvSyn);
        let recovered = matches!(
            fsm.next().await.expect("queued input must produce an outcome"),
            AsyncOutcome::Outputs(ref o) if o.as_slice() == [Output::SendSyn]
        );
        (rejected, recovered)
    });
    Ok((rejected, recovered))
}

/// The reactive driver shared by the completion and step-limit sessions: send
/// RecvSyn; after seeing SendSyn tick once and complete the connect (RecvAck);
/// exchange one Tick, then LocalClose; after seeing SendFin tick once,
/// acknowledge (RecvAck) and close the peer side (RecvFin); stop once SendAck
/// is observed - the handshake is done. Ticks are interleaved so the spec's
/// `env_tick` assumption is never starved. The closure carries its own stage
/// counter because most steps emit no output: an empty previous-outputs slice
/// alone cannot tell which step just happened.
fn tcp_session_driver() -> impl FnMut(&[Output]) -> Option<Input> {
    let mut stage = 0usize;
    move |prev: &[Output]| {
        if prev.iter().any(|o| matches!(o, Output::SendAck)) {
            return None; // the FIN/ACK exchange is done - stop
        }
        match stage {
            0 => {
                stage = 1;
                Some(Input::RecvSyn)
            }
            1 if prev.iter().any(|o| matches!(o, Output::SendSyn)) => {
                stage = 2;
                Some(Input::Tick)
            }
            2 => {
                stage = 3;
                Some(Input::RecvAck)
            }
            3 => {
                stage = 4;
                Some(Input::Tick)
            }
            4 => {
                stage = 5;
                Some(Input::LocalClose)
            }
            5 if prev.iter().any(|o| matches!(o, Output::SendFin)) => {
                stage = 6;
                Some(Input::Tick)
            }
            6 => {
                stage = 7;
                Some(Input::RecvAck)
            }
            7 => {
                stage = 8;
                Some(Input::RecvFin)
            }
            _ => None,
        }
    }
}

/// Callback completion: the reactive driver walks connect -> exchange ->
/// teardown and stops after observing SendAck - `Completed(8)` (RecvSyn, Tick,
/// RecvAck, Tick, LocalClose, Tick, RecvAck, RecvFin).
pub fn run_callback_completion() -> CallbackResult<StepError> {
    let mut f = Fsm::new();
    drive(&mut f, tcp_session_driver(), 20)
}

/// Callback failure: a RecvFin with nothing connected is rejected by the FSM;
/// the driver reports `Failed(UnexpectedEvent, 0)` (zero completed steps).
pub fn run_callback_failure() -> CallbackResult<StepError> {
    let mut f = Fsm::new();
    drive(&mut f, |_| Some(Input::RecvFin), 10)
}

/// Callback step limit: the session driver never stops on its own within three
/// steps; the driver halts at max_steps - `StepLimit(3)`.
pub fn run_callback_step_limit() -> CallbackResult<StepError> {
    let mut f = Fsm::new();
    drive(&mut f, tcp_session_driver(), 3)
}

/// Minimal forwarding: the wrapper passes every session step straight through
/// to the wrapped FSM - same outputs in order - and a fresh wrapper rejects an
/// out-of-band RecvFin exactly like the bare FSM, then hands the inner FSM back.
pub fn run_minimal_forwarding() -> Result<(Vec<Output>, bool), String> {
    let mut m = Minimal::<Fsm>::new();
    let mut outputs = Vec::new();
    for inp in SESSION {
        match m.step(*inp) {
            Ok(o) => outputs.extend(o),
            Err(e) => return Err(format!("forwarded session step must not error: {e:?}")),
        }
    }
    let mut m2 = Minimal::<Fsm>::new();
    let rejected = matches!(m2.step(Input::RecvFin), Err(StepError::UnexpectedEvent));
    if !rejected {
        return Err("RecvFin in LISTEN must be rejected through the wrapper".into());
    }
    // The wrapper hands the inner FSM back untouched.
    let _inner: Fsm = m2.into_inner();
    Ok((outputs, rejected))
}

/// Minimal composition: `Minimal<Fsm>` is itself a `ProtocolFsm`, so the
/// callback driver can drive it - the wrapper adds no behavior of its own (the
/// same Completed(6) as driving the bare FSM).
pub fn run_minimal_composition() -> CallbackResult<StepError> {
    let mut m = Minimal::<Fsm>::new();
    drive(&mut m, tcp_session_driver(), 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The channel adapter delivers the whole session FIFO: every step
    /// succeeds and the outputs arrive in protocol order (SendSyn, SendFin,
    /// SendAck).
    #[test]
    fn channel_session_round_trips_in_order() {
        let outputs = run_channel_session().expect("channel session must complete");
        assert_eq!(outputs.as_slice(), SESSION_OUTPUTS);
    }

    /// A rejected input does not kill the FSM thread: after the UnexpectedEvent
    /// outcome the next input still completes (error survival).
    #[test]
    fn channel_error_survival_keeps_the_fsm_thread_alive() {
        let (rejected, recovered) = run_channel_error_survival().expect("must complete");
        assert!(rejected);
        assert!(recovered);
    }

    /// The async stream delivers the session FIFO, is Pending with an empty
    /// queue, and ends after close().
    #[test]
    fn async_stream_orders_pending_and_close() {
        let (outputs, pending, ends) = run_async_session().expect("async session must complete");
        assert_eq!(outputs.as_slice(), SESSION_OUTPUTS);
        assert!(pending, "empty queue without close must be Pending");
        assert!(ends, "close() must end the stream");
    }

    /// An Error outcome does not end the stream: the next submitted input still
    /// produces its outputs (error carry-through).
    #[test]
    fn async_error_carry_through_keeps_producing() {
        let (rejected, recovered) = run_async_error_carry_through().expect("must complete");
        assert!(rejected);
        assert!(recovered);
    }

    /// The reactive driver completes the TCP session in exactly eight steps,
    /// stopping when it observes the SendAck output.
    #[test]
    fn callback_completion_walks_the_full_session() {
        assert_eq!(run_callback_completion(), CallbackResult::Completed(8));
    }

    /// An out-of-band RecvFin is rejected by the FSM; the driver reports the
    /// error with zero completed steps.
    #[test]
    fn callback_failure_reports_the_fsm_error() {
        assert_eq!(
            run_callback_failure(),
            CallbackResult::Failed(StepError::UnexpectedEvent, 0)
        );
    }

    /// A driver that would not stop is halted at the step limit.
    #[test]
    fn callback_step_limit_halts_at_max_steps() {
        assert_eq!(run_callback_step_limit(), CallbackResult::StepLimit(3));
    }

    /// The minimal wrapper forwards every session output in order and rejects
    /// an out-of-band RecvFin exactly like the bare FSM, then hands the inner
    /// FSM back.
    #[test]
    fn minimal_forwards_outputs_and_errors() {
        let (outputs, rejected) = run_minimal_forwarding().expect("forwarding must complete");
        assert_eq!(outputs.as_slice(), SESSION_OUTPUTS);
        assert!(rejected);
    }

    /// Adapters compose: driving a Minimal<Fsm> through the callback driver
    /// yields the same outcome as driving the bare FSM.
    #[test]
    fn minimal_composes_with_the_callback_driver() {
        assert_eq!(run_minimal_composition(), CallbackResult::Completed(8));
    }
}

//! bms_protection (Phase 18 task 7.2 example): production codegen with
//! `--with-property-monitors` on a REAL controller - the BMS protection
//! machine (Phase 18 B2), the real-protocol analog of Phase 17's
//! monitors_production. The generated spec carries online monitors for all
//! four safety properties; in debug builds an over-charged session crosses
//! VMAX and the violation surfaces at the step API (`StepError::
//! PropertyViolation`), and in release builds the monitor code is compiled
//! out entirely (zero runtime cost).
//!
//! The generated spec is the ONE-DEFECT variant (the over-voltage guard
//! removed - Phase 18 task correction): with the guard, `never_above_vmax`
//! holds on every reachable path and no violation could be injected through
//! the step API. Without it, a correct short-charge session (stopping at
//! exactly VMAX) keeps the monitors quiet, and one more Tick crosses VMAX.
//! Docs: dev:workspace-crates-overview, dev:workspace-crates-examples, llm:workspace-crates

// The generated BMS-protection artifact (build.rs strips its inner attributes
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
pub mod bms {
    include!(concat!(env!("OUT_DIR"), "/bms_protection_body.rs"));
}

use bms::{Fsm, Input, Output};

/// The outcome of driving one session with the online monitors active.
#[derive(Debug)]
pub struct MonitorReport {
    /// Steps that completed without a monitor violation.
    pub ok_steps: usize,
    /// ChargeFet outputs emitted (the Idle -> Charging transition).
    pub charge_fets: usize,
    /// The violated property's label (None when the monitors stayed quiet).
    pub violation_label: Option<String>,
    /// The sample at which the violation was confirmed (None when quiet).
    pub violation_step: Option<usize>,
}

/// Drive a CORRECT session: start charging, tick until the cell voltage
/// reaches exactly VMAX (42 - the property `cell_v <= 42` still holds), then
/// let the thermal controller shut the pack down and cool it back to Idle.
/// All four monitors must stay quiet.
pub fn run_correct_session() -> Result<MonitorReport, String> {
    let mut f = Fsm::new();
    let mut report = MonitorReport {
        ok_steps: 0,
        charge_fets: 0,
        violation_label: None,
        violation_step: None,
    };

    // ChargeCmd + seven Ticks: cell_v walks 35 -> 42 (VMAX exactly).
    let session = std::iter::once(Input::ChargeCmd)
        .chain(std::iter::repeat_n(Input::Tick, 7))
        .chain([Input::OverTemp, Input::CoolDown]);
    for inp in session {
        match f.step(inp) {
            Ok(outputs) => {
                report.ok_steps += 1;
                report.charge_fets += outputs
                    .iter()
                    .filter(|o| matches!(o, Output::ChargeFet))
                    .count();
            }
            Err(e) => return Err(format!("correct session must not error: {e:?}")),
        }
    }
    Ok(report)
}

/// Drive the OVER-CHARGED session: the same correct sequence plus ONE more
/// Tick - cell_v crosses VMAX (42 -> 43) while still in Charging, and the
/// `never_above_vmax` monitor confirms the violation at that sample. Debug
/// builds only: the `PropertyViolation` variant is `#[cfg(debug_assertions)]`.
#[cfg(debug_assertions)]
pub fn run_violating_session() -> MonitorReport {
    use bms::StepError;

    let mut f = Fsm::new();
    let mut report = MonitorReport {
        ok_steps: 0,
        charge_fets: 0,
        violation_label: None,
        violation_step: None,
    };

    // ChargeCmd + eight Ticks: the eighth crosses VMAX.
    let session = std::iter::once(Input::ChargeCmd).chain(std::iter::repeat_n(Input::Tick, 8));
    for inp in session {
        match f.step(inp) {
            Ok(outputs) => {
                report.ok_steps += 1;
                report.charge_fets += outputs
                    .iter()
                    .filter(|o| matches!(o, Output::ChargeFet))
                    .count();
            }
            Err(StepError::PropertyViolation { label, step }) => {
                report.violation_label = Some(label);
                report.violation_step = Some(step);
                break;
            }
            Err(e) => panic!("expected a property violation, got {e:?}"),
        }
    }
    report
}

/// Release-build twin of the over-charged sequence: with the monitors compiled
/// out, the same nine inputs all step Ok - zero runtime cost for the
/// properties.
#[cfg(not(debug_assertions))]
pub fn run_unmonitored_session() -> MonitorReport {
    let mut f = Fsm::new();
    let mut report = MonitorReport {
        ok_steps: 0,
        charge_fets: 0,
        violation_label: None,
        violation_step: None,
    };

    let session = std::iter::once(Input::ChargeCmd).chain(std::iter::repeat_n(Input::Tick, 8));
    for inp in session {
        match f.step(inp) {
            Ok(outputs) => {
                report.ok_steps += 1;
                report.charge_fets += outputs
                    .iter()
                    .filter(|o| matches!(o, Output::ChargeFet))
                    .count();
            }
            Err(e) => panic!("release build must not surface monitor violations: {e:?}"),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A correct session (charging to exactly VMAX, then thermal shutdown and
    /// cooldown) keeps all four monitors quiet and emits one ChargeFet.
    #[test]
    fn correct_session_keeps_monitors_quiet() {
        let r = run_correct_session().expect("correct session must not violate");
        assert_eq!(r.ok_steps, 10);
        assert_eq!(r.charge_fets, 1);
        assert_eq!(r.violation_label, None);
        assert_eq!(r.violation_step, None);
    }

    /// The over-charged session (one Tick past VMAX) surfaces `never_above_vmax`
    /// at the step API - the same property the MC counterexample reports for
    /// the one-defect variant.
    #[cfg(debug_assertions)]
    #[test]
    fn overcharged_session_surfaces_over_voltage_violation() {
        let r = run_violating_session();
        assert_eq!(r.ok_steps, 8);
        assert_eq!(r.violation_label.as_deref(), Some("never_above_vmax"));
        assert_eq!(r.violation_step, Some(9));
    }

    /// Release build: the same over-charged sequence steps all Ok - the
    /// monitors are compiled out.
    #[cfg(not(debug_assertions))]
    #[test]
    fn release_build_compiles_monitors_out() {
        let r = run_unmonitored_session();
        assert_eq!(r.ok_steps, 9);
        assert_eq!(r.violation_label, None);
        assert_eq!(r.violation_step, None);
    }
}

//! Fake diagram plugin registry (test-scope fixture): mirrors the shape of
//! the real src/cli/commands/diagram/mod.rs - fully-qualified plugin paths in
//! ALL_DIAGRAMS, plus the run_cli / run_diagram entry points.

pub mod fakefmt;

use std::process::ExitCode;

pub struct DiagramPlugin {
    pub name: &'static str,
}

const ALL_DIAGRAMS: &[&DiagramPlugin] =
    &[&crate::cli::commands::diagram::fakefmt::FAKE_FMT_PLUGIN];

pub fn run_cli(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

pub fn run_diagram() {}

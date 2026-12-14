//! Fake CLI command module (fixture): the run_cli entry the dispatch map
//! bridges.

use std::process::ExitCode;

pub fn run_cli(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

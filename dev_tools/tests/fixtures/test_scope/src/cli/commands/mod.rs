//! Fake CLI command registry (test-scope fixture): mirrors the shape of the
//! real src/cli/commands/mod.rs - one CommandPlugin per subcommand, the
//! ALL_COMMANDS static the dispatch-map sync test extracts.

pub mod diagram;
pub mod fakecmd;

use std::process::ExitCode;

pub struct CommandPlugin {
    pub name: &'static str,
    pub summary: &'static str,
    pub run: fn(&[String]) -> ExitCode,
}

pub static ALL_COMMANDS: &[CommandPlugin] = &[
    CommandPlugin {
        name: "fake",
        summary: "fixture command",
        run: fakecmd::run_cli,
    },
    CommandPlugin {
        name: "diagram",
        summary: "fixture diagram cluster",
        run: diagram::run_cli,
    },
];

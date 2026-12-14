//! Missing-bridge fixture codegen registry: two backends, only `fake` bridged.
pub mod backends;

use crate::codegen::backends::{fake, ghost};

pub struct Backend {
    pub name: &'static str,
}

pub enum CodegenCommandKind {
    Production,
}

impl CodegenCommandKind {
    pub fn run(self, backend: &Backend) -> &'static str {
        backend.name
    }
}

const ALL_BACKENDS: &[&Backend] = &[&fake::FAKE_BACKEND, &ghost::GHOST_BACKEND];

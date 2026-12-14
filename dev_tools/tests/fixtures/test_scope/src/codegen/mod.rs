//! Fake codegen registry (test-scope fixture): mirrors the shape of the real
//! src/codegen/mod.rs - a Backend struct, the CodegenCommandKind dispatch
//! entry points, and the ALL_BACKENDS static the dispatch-map sync test
//! extracts. The `fake` backend module stands in for c/rust.

pub mod backends;

use crate::codegen::backends::fake;

pub struct Backend {
    pub name: &'static str,
}

pub enum CodegenCommandKind {
    Production,
}

impl CodegenCommandKind {
    /// Dispatch to the backend's production generator (function pointer in
    /// the real registry - the boundary the dispatch map bridges).
    pub fn run(self, backend: &Backend) -> &'static str {
        backend.name
    }

    pub fn run_module(self, backend: &Backend) -> &'static str {
        backend.name
    }
}

pub fn get_backend(name: &str) -> Option<&'static Backend> {
    ALL_BACKENDS.iter().find(|b| b.name == name).copied()
}

const ALL_BACKENDS: &[&Backend] = &[&fake::FAKE_BACKEND];

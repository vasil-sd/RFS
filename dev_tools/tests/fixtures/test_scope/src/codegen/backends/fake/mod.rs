//! Fake backend plugin entry (fixture): registers FAKE_BACKEND in the
//! fixture's codegen registry.

pub static FAKE_BACKEND: super::super::Backend = super::super::Backend {
    name: "fake",
};

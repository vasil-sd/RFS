//! Fake diagram format plugin (fixture): registers FAKE_FMT_PLUGIN in the
//! fixture's diagram registry.

pub static FAKE_FMT_PLUGIN: super::DiagramPlugin = super::DiagramPlugin {
    name: "fakefmt",
};

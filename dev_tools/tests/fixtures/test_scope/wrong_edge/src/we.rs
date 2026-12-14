//! Wrong-edge fixture source (test-scope task 3 negative control): real_dep is
//! called by the test binary, ghost_dep never is.
pub fn real_dep() -> u32 {
    1
}

pub fn ghost_dep() -> u32 {
    2
}

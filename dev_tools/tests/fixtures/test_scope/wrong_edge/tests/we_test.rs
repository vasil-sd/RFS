//! Wrong-edge fixture test binary (test-scope task 3 negative control): both
//! tests call we::real_dep; the inventory rows decide what --verify-edges sees.
mod we {
    pub fn real_dep() -> u32 {
        1
    }
}

#[test]
fn wtest_missing() {
    let _ = we::real_dep();
}

#[test]
fn wtest_clean() {
    let _ = we::real_dep();
}

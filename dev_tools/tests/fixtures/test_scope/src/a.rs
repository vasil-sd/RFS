//! Fixture source for the test-scope integration suite (syn seeding target).
pub fn alpha() -> u32 {
    1
}

pub fn other_a() -> u32 {
    2
}

#[cfg(test)]
mod tests {
    #[test]
    fn inline_t() {
        assert_eq!(super::alpha(), 1);
    }
}

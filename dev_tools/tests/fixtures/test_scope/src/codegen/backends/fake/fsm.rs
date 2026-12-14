//! Fake backend FSM generator (fixture): the bridged leaf. No inventory row
//! depends on it directly - only the dispatch-map virtual edge connects it to
//! CodegenCommandKind::run, so seeding this file selects t_bridge ONLY when
//! the bridges are on (--strict selects nothing).

pub fn emit_fake_fsm() -> &'static str {
    "fake-fsm"
}

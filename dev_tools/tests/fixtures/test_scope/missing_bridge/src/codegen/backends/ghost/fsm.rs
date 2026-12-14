//! Missing-bridge fixture ghost backend FSM generator: registered and on disk
//! but absent from dispatch_map.tsv - --debt must tag it as a possible broken
//! bridge (zero reachable tests).
pub fn emit_ghost_fsm() -> &'static str {
    "ghost-fsm"
}

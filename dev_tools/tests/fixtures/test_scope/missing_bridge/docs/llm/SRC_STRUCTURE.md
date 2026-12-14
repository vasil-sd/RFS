# Missing-bridge fixture SRC inventory (test-scope task 3 negative control)

Two fake codegen backends: `fake` is bridged in dispatch_map.tsv, `ghost` is
registered and on disk but ABSENT from the map. --debt must show the ghost
backend file with zero reachable tests + the broken-bridge tag, while the fake
backend reaches t_bridge through its virtual edge.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| src/codegen/mod.rs::CodegenCommandKind::run |  | Codegen registry | cr | dispatch root (virtual-edge target) |  |
| src/codegen/backends/fake/fsm.rs::emit_fake_fsm |  | Fake backend | fb | bridged leaf - reaches t_bridge via the dispatch map |  |
| src/codegen/backends/ghost/fsm.rs::emit_ghost_fsm |  | Ghost backend | gb | UNBRIDGED leaf - absent from dispatch_map.tsv, zero reachable tests |  |

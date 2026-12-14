# Missing-bridge fixture TEST inventory (test-scope task 3 negative control)

t_bridge depends on the codegen dispatch root; only the bridged fake backend is
reachable from it. The ghost backend, lacking its dispatch-map row, is not.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| tests/t_test.rs::t_bridge | src/codegen/mod.rs::CodegenCommandKind::run | Test | tb | reaches the fake backend only through the dispatch-map virtual edge |  |

# Wrong-edge fixture SRC inventory (test-scope task 3 negative control)

Two leaf fns in one file: real_dep is actually called by the test binary,
ghost_dep is never called. The TEST inventory below encodes the WRONG edge -
wtest_missing names ghost_dep (stale) and omits real_dep (missing); wtest_clean
is correct. --verify-edges must detect both directions.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| src/we.rs::real_dep |  | WE | we | leaf fn actually called by the test binary |  |
| src/we.rs::ghost_dep |  | WE | we | leaf fn never called - the stale-edge subject |  |

# Wrong-edge fixture TEST inventory (test-scope task 3 negative control)

wtest_missing's Depends names ghost_dep (STALE - never called) and omits
real_dep (MISSING - actually called); wtest_clean's row is correct. Both test
fns call we::real_dep in the source.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| tests/we_test.rs::wtest_missing | src/we.rs::ghost_dep | Test | wm | WRONG row - stale ghost_dep, missing real_dep |  |
| tests/we_test.rs::wtest_clean | src/we.rs::real_dep | Test | wc | correct row - no mismatch expected |  |

# Fixture TEST inventory (test-scope integration suite)

Synthetic rows: helper H depends on A; t_one depends on H (the helper chain);
t_two depends on B directly; inline_t is an inline `#[cfg(test)]` fn depending
on A. Expected selections: seed A -> {t_one, inline_t}; seed B -> {t_two};
seed the root -> GLOBAL verdict.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| tests/common/h.rs::helper | src/a.rs::alpha | Helper | h | helper - traversed by the closure, never selected |  |
| tests/t_test.rs::t_one | tests/common/h.rs::helper | Test | t1 | runnable test reaching A through the helper chain |  |
| tests/t_test.rs::t_two | src/b.rs::beta | Test | t2 | runnable test reaching B directly |  |
| src/a.rs::tests::inline_t | src/a.rs::alpha | Test | ti | inline test-module fn (runnable via ::tests::) |  |
| tests/t_test.rs::t_three | src/lang/parser.rs::parse_source | Test | t3 | depends on the pipeline root - proves the verdict wins over a non-empty selection |  |
| tests/t_test.rs::t_bridge | src/codegen/mod.rs::CodegenCommandKind::run | Test | tb | selected ONLY through the dispatch-map virtual edge (emit_fake_fsm -> run) - the fixture's bridge functional test |  |

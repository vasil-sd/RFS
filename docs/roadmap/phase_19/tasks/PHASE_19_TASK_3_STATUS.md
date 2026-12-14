# Phase 19, Task 3 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_3.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (all changes extend the existing `dev_tools/src/test_scope.rs` and
`dev_tools/src/main.rs`; the new artifacts are test fixtures, listed under
Other file changes).

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/test_scope.rs` | changed | +`last_seg`, `CalleeCollector` (syn path/macro callee extraction with the primitive + single-lowercase-letter noise filter), `item_callees`, `resolve_callee`, `RowEdges`, `verify_file_edges`, `render_verify_edges`, `ScopeResult` + `compute_scope` (run()'s pre-render body factored for reuse - run() itself untouched, its output stays pinned), `changed_file_list`, `run_check` (the --check gate: warning / covered / empty-scope-data-rule-gap + automatic edge verification), `DebtRow` + `debt_report` + `render_debt` + `render_debt_json` + `run_debt` (per-src-file bridged coverage + broken-bridge tagging), `run_verify` (standalone --verify-edges). 8 new unit tests. |
| `dev_tools/src/main.rs` | changed | `run_test_scope` gains `--check` / `--debt` / `--verify-edges` flags, mutual-exclusivity among the five output modes (scope / dump-reverse / check / debt / verify-edges), and `--debt`-takes-no-seed-mode enforcement; dispatches to `run_check` / `run_debt` / `run_verify`. Both help texts (top-level line + the detailed `test-scope` block) document the three verbs. |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `dev_tools/SKILL.md` | changed | The `test-scope` CLI reference gains the three verb usage lines and a paragraph describing `--check` (warning-never-failure gate), `--debt` (bridged coverage + broken-bridge audit), and `--verify-edges` (MISSING/STALE/AMBIGUOUS edge cross-check) with their noise-filter semantics. |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/fixtures/test_scope/wrong_edge/` (7 files) | new | Negative-control mini-repo: a test row whose Depends names `ghost_dep` (STALE - never called) and omits `real_dep` (MISSING - actually called), plus a correct sibling row. Proves --verify-edges catches both directions. |
| `dev_tools/tests/fixtures/test_scope/missing_bridge/` (11 files) | new | Negative-control mini-repo: a codegen registry with two backends where `ghost` is registered + on disk but ABSENT from dispatch_map.tsv. Proves --debt tags the unbridged backend file as a possible broken bridge while the bridged one stays nonzero. |

## Changed functionality

None - the rfs toolchain (parser/validator/codegen/MC/CLI) is untouched. This
task adds verbs to the `rfs-dev` maintenance binary only.

## Removed functionality

None.

## New functionality

- `test-scope --check` - the src<->test change gate: bridged scope of the
  current diff; WARNING block naming every affected suite + the items/data that
  reach it when no in-scope test file was touched (exit 0 always), the covered
  line when one was, and a data-rule-gap warning on an empty scope over changed
  data files. Automatically runs `--verify-edges` on the changed `.rs` files.
- `test-scope --debt [--json]` - per-src-file count of runnable tests in its
  bridged reverse closure; zero coverage under a backend path tagged "possible
  broken bridge - check dispatch_map.tsv" (doubles as the bridge-completeness
  audit).
- `test-scope --verify-edges` - syn-extracts each changed file's referenced
  names and diffs against the inventory Depends column: MISSING EDGE / STALE
  EDGE / AMBIGUOUS per row. Bare primitive types and single lowercase letters
  are filtered as local noise; qualified references are kept.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/test_scope_test.rs` | changed | +8 integration tests: --check warning / covered / empty-scope-data-rule-gap / --json; --verify-edges on the wrong-edge fixture (missing + stale detected, clean file quiet); --debt on the missing-bridge fixture (ghost tagged, fake nonzero) + --json; task-3 usage errors (two output modes, --debt with a seed mode). Suite grows 19 -> 27. |
| `dev_tools/src/test_scope.rs` (inline `mod tests`) | changed | +8 unit tests: callee extraction (calls/type-refs/macro-idents), the primitive + single-letter noise filter, resolve_callee precedence, verify_file_edges missing/stale/clean/ambiguous, debt_report broken-bridge tagging, render_debt + render_verify_edges formatting. Lib suite grows 74 -> 82. |

## Tests run status

| Name | Status |
|---|---|
| `cargo test -p rfs-dev --lib` (82) | OK |
| `cargo test -p rfs-dev` main.rs unit (5) | OK |
| `cargo test -p rfs-dev` integration: calls(4) context(8) dispatch(6) doc_section(10) edit(13) inventory(5) sync(5) test_scope(27) | OK - 165 total, 0 fail |
| `cargo clippy -p rfs-dev --all-targets` | OK - 0 warnings |
| `cargo fmt -p rfs-dev --check` | OK - clean |
| `rfs-dev inventory audit` | OK - EXACT (SRC 1175 fns / 228 types, TEST 1317 fns / 35 types, zero per-file diffs) |
| `cargo build --workspace` | OK |

## Found problems/issues/mismatches

- **RUSTC_WRAPPER breaks `CARGO_BIN_EXE_rfs-dev` for integration tests**
  (pre-existing environment quirk, not caused by this task): with
  `RUSTC_WRAPPER=/workspace/host/RFS/scripts/rustc-wrap.sh` exported, every
  rfs-dev integration test fails to COMPILE with "environment variable
  CARGO_BIN_EXE_rfs-dev not defined at compile time" - reproduced identically on
  the pristine tree (changes stashed). The wrapper intercepts rustc in a way that
  defeats cargo's bin-path detection for member-package tests. Workaround used
  here: heal `/dev/null` and `unset RUSTC_WRAPPER` for the (short) rfs-dev test
  runs. Future sessions running rfs-dev integration tests must do the same, or
  the wrapper needs a fix that preserves cargo's bin-path env.
- **No inventory rows were owed** for the new pub fns: the inventory audit walks
  only `src/ crates/ tests/ fuzz/` at the repo root - `dev_tools/` is outside
  that region, so the task's "add inventory rows for all new items" step is a
  no-op and the audit stays EXACT unchanged. Recorded so a future session does
  not hunt for missing rows.

## Other important findings/information

- The `--verify-edges` noise filter (drop bare Rust primitive type names +
  single lowercase letters, keep qualified multi-segment references) was added
  after the first real-tree run showed primitive-type spam (`bool`/`str`
  colliding with method rows `Json::bool`, `FieldType::str`) and single-letter
  locals (`n` matching `Ctx::n`). Residual AMBIGUOUS lines for common method
  names (`to_json`, `from_json`) are inherent to bare-name resolution and are
  informational only (never a hard edge) - acceptable for a human-review audit
  aid.
- `compute_scope` carries 9 parameters (run()'s 7 + the pre-loaded bridge
  tables) and is deliberately `#[allow(clippy::too_many_arguments)]` so the
  caller controls table loading / error propagation; run() is left byte-
  identical so its pinned output tests keep passing.
- Real-tree `--debt` confirms all 8 backend files (`backends/{c,rust}/{fsm,mc,
  mod,test}.rs`) reach 158-167 runnable tests each (no broken bridges); 20
  non-backend src files are honestly reported as zero-coverage debt.

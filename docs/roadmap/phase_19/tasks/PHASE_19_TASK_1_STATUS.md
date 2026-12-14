# Phase 19, Task 1 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_1.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| `dev_tools/src/test_scope.rs` | The `test-scope` core (660 lines): reverse Depends index over both inventories, unbounded reverse BFS closure, the runnable-test filter (`tests/<n>_test.rs` non-common / `::tests::` inline / `crates/<m>/tests/`), the file->command mapping, syn-based item extraction with hunk intersection for git-diff seeding, the rationale-table + grouped-commands renderer, the GLOBAL CHANGE verdict (pipeline roots: `parse_source`, `Ir::to_json`, `Ir::from_json`), `--json` / `--dump-reverse` / `--strict` (no-op) output modes. 13 unit tests. |
| `dev_tools/tests/test_scope_test.rs` | Integration suite: 10 tests driving the built binary against the fixture repo - byte-pinned outputs for symbol/files/data-file/json/dump-reverse modes, the global verdict, usage errors (exit 2), unknown symbol (exit 1), `--strict` no-op proof. |
| `dev_tools/tests/fixtures/test_scope/` | Committed synthetic mini-repo: two inventory docs encoding known scopes (leaf A <- helper H <- t_one; leaf B <- t_two; standalone pipeline root <- t_three; inline test on A), the matching `.rs` files, a data file, and the repo marker. |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/lib.rs` | changed | `pub mod test_scope;` + the module-list doc line. |
| `dev_tools/src/main.rs` | changed | `test-scope` added to SUBCOMMANDS, usage(), top_help(), sub_help(); dispatch arm; `run_test_scope` argument parser (seed-mode conflict checks, exit-2 diagnostics). |
| `dev_tools/src/context.rs` | changed | **Latent-bug repair (task correction 3):** `parse_inventory_doc` now skips blank lines inside a table instead of stopping at them - the same tolerant rule as inventory.rs's audit parser. Before the fix, a stray blank line in TEST_STRUCTURE.md (old line 780) silently hid ~600 rows (every inline test-module row and all rows after it) from `context` and from `test-scope`. New regression unit test pins the rule. |
| `docs/llm/TEST_STRUCTURE.md` | changed | The stray blank line at old line 780 (mid All-functions table) removed - the table is one continuous markdown table again. Row content untouched; audit counts unchanged (1317 fns). |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `dev_tools/SKILL.md` | changed | CLI reference gains the `test-scope` block (usage + seed modes + output contract + the no-op-`--strict` note). The "when to use each" narrative and the test-execution algorithm are task 5's scope - deliberately not written yet. |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/mc_walkthrough/captures/fail-rust.json` | restored | A research-phase measurement run (`example_projects_test`) had rewritten the informational `peak_rss_kb` field (2532 -> 2656); restored to the committed value - not part of this task. |

## Changed functionality
- `rfs-dev context` now sees inventory rows that sit after a blank line inside a table (previously invisible) - strictly more rows, no output change for previously-visible items.

## Removed functionality
- None.

## New functionality
- `rfs-dev test-scope [--base REF] [--files F ...] [--symbol FILE.rs::name] [--strict] [--json] [--dump-reverse] [--root DIR]`: the minimal related test set for a change - reverse Depends closure over both structure inventories -> runnable tests -> grouped cargo commands, with a per-item rationale table and the GLOBAL CHANGE verdict when a pipeline root is reached. Read-only; exit 0/1/2 per convention.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/test_scope.rs` (13 unit tests) | new | reverse index, closure transitivity + cycle safety, runnable filter shapes, command mapping, item extraction (fn/impl-method/inline-mod), hunk parsing (incl. unit hunks), global verdict, empty-scope rendering, json escaping, sorted dump-reverse. |
| `dev_tools/tests/test_scope_test.rs` (10 integration tests) | new | byte-pinned output contract on the fixture repo for every mode + error paths. |
| `dev_tools/src/context.rs` (`a_blank_line_inside_a_table_does_not_truncate_it`) | new | regression pin for the parser repair. |

## Tests run status

| Name | Status |
|---|---|
| `cargo test -p rfs-dev --lib` (66) | OK (52 pre-existing + 13 test_scope + 1 context regression) |
| `cargo test -p rfs-dev --test test_scope_test` (10) | OK via the runtime-var workaround (see findings); the committed file keeps `env!("CARGO_BIN_EXE_rfs-dev")` consistent with the seven existing dev_tools test files |
| `cargo clippy -p rfs-dev --lib --bins` | OK, zero warnings |
| `cargo fmt -p rfs-dev --check` | OK |
| `rfs-dev inventory audit` | OK - EXACT: SRC 1175 fns / 228 types, TEST 1317 fns / 35 types, zero per-file diffs (unchanged counts) |
| `rfs-dev sync-check` | OK - clean |
| Real-tree spot checks | OK - monitor.rs -> 75 tests (prototype: 75), specgen.rs -> 22 (prototype: 22), validator.rs -> 183 tests / 12 suites scoped (prototype: 181 - conservative delta from the newly visible inline-test rows), parse_source + Ir::to_json -> GLOBAL verdict |

## Found problems/issues/mismatches
- **Latent inventory-truncation bug (repaired):** TEST_STRUCTURE.md carried a stray blank line at old line 780 inside the All-functions table. The audit parser tolerates in-table blank lines; `context.rs::parse_inventory_doc` did not - so `rfs-dev context` (and every consumer of `load_inventories`) silently missed ~600 rows, including ALL inline `#[cfg(test)]` rows. This is why the first real-tree run selected 11 tests for monitor.rs instead of the prototype's 75. Repaired in this task (blank line removed + parser made tolerant + regression test).
- **Sandbox quirk (pre-existing, documented):** `CARGO_BIN_EXE_rfs-dev` is not defined at COMPILE time in this sandbox (runtime only), so no dev_tools integration test file compiles here - verified pre-existing on the pristine tree via git stash. The committed test keeps `env!()` for consistency; behavior was verified by running the built binary directly against the fixture (all 10 assertions byte-identical) and by a temporary runtime-var substitution compile (10/10 pass, then reverted).

## Other important findings/information
- Task correction 1 rationale (validate_ir not a root): with `--files` seeding the whole file, keeping validate_ir in PIPELINE_ROOTS made EVERY validator edit print GLOBAL CHANGE - defeating scoping for the project's most common change class. The reverse closure already captures validation's blast radius precisely (a leaf-check change reaches exactly the tests exercising that check). True roots remain the parser entry and the IR wire format.
- Task correction 2 rationale (no inventory rows): the audit walks only `["src", "crates", "tests", "fuzz"]` - dev_tools/ is outside the structure inventories by construction (zero dev_tools rows exist), so test_scope.rs owes no rows and the audit stays EXACT.
- For task 2: the dispatch bridge must add edges from `CodegenCommandKind::run` / `run_module` / `get_backend` to the eight backend files, and the data rules must cover the corpus-walking suites - the under-selection measured without bridges (c/fsm.rs -> 4 tests) is the acceptance scenario.
- The `--strict` flag is a silent no-op until task 2 lands the bridges; task 5's SKILL.md algorithm section must say so.
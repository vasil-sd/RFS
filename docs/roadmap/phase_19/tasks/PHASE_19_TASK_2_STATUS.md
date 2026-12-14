# Phase 19, Task 2 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_2.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| `dev_tools/data/dispatch_map.tsv` | The committed dispatch bridge: 36 rows (root<TAB>file) - 3 codegen roots x 8 backend files, 8 CLI subcommand roots -> their command modules, the diagram command fn -> its mod.rs + the 4 plugin files (`table` and `md` share tables.rs, so 5 formats = 4 files). Strictly sorted; machine-checked by the dispatch-map sync test. |
| `dev_tools/data/data_rules.tsv` | The committed data rules: 16 rows (pattern<TAB>suite_or_filter) - the five corpus-walker pattern families from the plan's Context, with `DESIGN.md` keyed on the repo root (correction 2). Literal `cargo ...` values pass through; `suite:<filter>` emits cargo's name filter. |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/test_scope.rs` | changed | The bridge layer: TSV loader (pointed malformed/unsorted/duplicate-row errors, exit 1), the pattern matcher (`*` within a segment, `**` zero-or-more segments, `<name>` capture + substitution), virtual-edge augmentation of the reverse index (root depends on every symbol of the mapped file), data-rule post-selection with the merged command map, the `bridges:` status line (On / StrictOff / TablesMissing - an unbridged scope is never silent), `--strict` = pure inventory edges + stderr warning, `gen_module_fragment` (mirrors src/codegen/ident.rs::snake - the aggregate crate's module-name fragment doubles as a cargo-test filter), and the registry sync machinery: syn extractors for ALL_BACKENDS / ALL_COMMANDS / ALL_DIAGRAMS plus `dispatch_map_drift` / `data_rules_drift` (both-direction diffs) and `discover_walker_constants` (join()/collect_rfs_files() string-literal scan of tests/*_test.rs + src/training.rs). 8 new unit tests. |
| `dev_tools/src/main.rs` | changed | `run_test_scope` prints the warning channel to stderr; the test-scope help text documents the bridged default and the real `--strict` semantics (replacing the task-1 no-op note). |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `dev_tools/SKILL.md` | changed | The test-scope CLI reference now documents both bridge tables, the conservative default, the data-rule rationale lines (incl. the generated-code module filter), `--strict` = unbridged + warning, and the T0 sync tests that hold the tables to the live registries. Also corrected the stale `validate_ir` pipeline-root mention (task 1 correction 1). The test-execution algorithm narrative stays task 5's scope. |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/fixtures/test_scope/src/codegen/mod.rs` + `backends/fake/{mod,fsm}.rs` | new | Fake codegen registry mirroring the real static shape (ALL_BACKENDS with module-qualified entries, CodegenCommandKind dispatch roots, get_backend) - the sync test walks it in fixture mode; `emit_fake_fsm` is the bridged leaf no inventory edge connects to a test. |
| `dev_tools/tests/fixtures/test_scope/src/cli/commands/{mod,fakecmd}.rs` + `diagram/{mod,fakefmt}.rs` | new | Fake CLI command registry (ALL_COMMANDS with fake + diagram entries) and fake diagram plugin registry (ALL_DIAGRAMS with a fully-qualified plugin path) - the same shapes the real-tree extractors parse. |
| `dev_tools/tests/fixtures/test_scope/dev_tools/data/{dispatch_map,data_rules}.tsv` | new | The fixture's own bridge tables (9 dispatch rows, 1 data rule) under the same `<root>/dev_tools/data/` layout as the real repo - the loader is root-relative by design. |
| `dev_tools/tests/fixtures/test_scope/docs/llm/{SRC,TEST}_STRUCTURE.md` | changed | New fixture rows: the three codegen dispatch roots + emit_fake_fsm (SRC), t_bridge depending on CodegenCommandKind::run (TEST) - the bridge functional test's graph. |
| `dev_tools/tests/fixtures/test_scope/tests/t_test.rs` | new | The fixture's runnable test binary (t_one/t_two/t_three/t_bridge) - required by the data-rules sync check (a rule may only name a suite that exists as tests/<suite>.rs). |

## Changed functionality
- `test-scope`'s default scope is now the BRIDGED conservative scope: the reverse closure runs over the inventory graph augmented with the dispatch map's virtual edges, and changed data files post-select their data-rule suites/filters/commands (rationale lines marked `data rule`, generated-code rules naming the spec's module filter). The new `bridges:` line reports what was applied on every run.
- `--dump-reverse` now prints virtual bridge edges alongside inventory edges.
- `rfs-dev context` and every other consumer are untouched (the bridges live only in test_scope).

## Removed functionality
- None. (`--strict` stopped being a no-op - that is the point of this task.)

## New functionality
- `rfs-dev test-scope --strict`: the pure inventory-edge scope with a visible stderr warning that dispatch boundaries are unbridged (the under-selection risk made explicit, not silent).
- Registry sync checks inside `cargo test -p rfs-dev` (T0): the dispatch map is diffed both directions against the live ALL_BACKENDS / ALL_COMMANDS / ALL_DIAGRAMS statics + disk; the data rules are checked for unknown suites and uncovered walker constants. Drift fails the universal tier.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/test_scope.rs` (8 new unit tests) | new | bridge-table loader rejections (malformed / unsorted / duplicate / empty field), pattern matching (glob, `**`, captures, exact file), data-rule substitution + dedup, rule_command's three value forms, gen_module_fragment vs ident::snake, virtual-edge direction + closure reachability, the three registry extractors on real-shape snippets, dump-reverse with virtual edges. |
| `dev_tools/tests/test_scope_test.rs` (9 new integration tests) | new | bridge functional test (fake backend file selects t_bridge ONLY through the virtual edge), --strict on a bridged file selects nothing + warns, dispatch-map sync in fixture mode + both-direction drift negative controls (deleted row / stale row / new unregistered backend module), data-rules sync in fixture mode + drift negative controls (unknown suite / uncovered walker constant), and the two availability-gated real-tree sync tests (they RUN from the committed tree - verified green against the live registries). |
| `dev_tools/tests/test_scope_test.rs` (6 updated pins) | changed | every pinned output gains the `bridges:` line; the data-file pin became a data-rule selection (examples/valid/01_fixture.rfs now selects t_test via the fixture rule); dump-reverse grew from 5 to 9 edges (1 new inventory edge + 3 virtual); the task-1 no-op-strict test was replaced by strict-on-unbridged-file (same selection, bridges-off line, stderr warning). |

## Tests run status

| Name | Status |
|---|---|
| `cargo test -p rfs-dev --lib` (74) | OK (66 pre-existing + 8 new bridge unit tests) |
| `cargo test -p rfs-dev --test test_scope_test` (19) | OK via the runtime-var workaround (see findings); the committed file keeps `env!("CARGO_BIN_EXE_rfs-dev")` consistent with the other dev_tools test files. Includes both real-tree sync tests running against the live registries. |
| `cargo clippy -p rfs-dev --lib --bins` | OK, zero warnings (render_text's parameters bundled into TextRender to stay under the 7-argument limit) |
| `cargo fmt -p rfs-dev --check` | OK |
| `rfs-dev inventory audit` | OK - EXACT: SRC 1175 fns / 228 types, TEST 1317 fns / 35 types (unchanged - dev_tools/ is outside the structure inventories by construction, task 1 correction 2) |
| `rfs-dev sync-check` | OK - clean |
| `cargo test --test docs_md_test` (5) | OK (SKILL.md edit keeps the docs invariants green) |
| Real-tree acceptance scenarios | OK - see below |

### Acceptance scenario measurements (real tree)

| Scenario | Result |
|---|---|
| `--files src/codegen/backends/c/fsm.rs` | 161 runnable tests / 22 suites (plan prototype: 160/21 - the +1 is rfs-adapters nostd_minimal, correction 3), 750 virtual edges materialized; every parity/MC/codegen/compiler-agnostic/ref_mc_*/smt suite present |
| `--files src/cli/commands/diagram/mermaid.rs` | exactly 9 runnable tests / 3 suites (the plan's pinned number - the diagram bridge is inert by design, correction 1) |
| `--files examples/valid/01_trivial_two_state.rfs` | all 7 corpus-walking suites + `cargo test-generated-code [generated-code module filter: _01_trivial_two_state]` |
| `--files crates/examples/mc_walkthrough/spec.rfs` | `cargo test --test example_projects_test mc_walkthrough` (the leg name filter - no test-code change) |
| `--files src/codegen/backends/c/fsm.rs --strict` | 4 runnable tests / 1 suite (task 1's unbridged result reproduced) + the stderr unbridged warning |
| dispatch-map sync (live tree) | in sync - the committed 36 rows exactly match what the extractors derive from ALL_BACKENDS + ALL_COMMANDS + ALL_DIAGRAMS + disk |
| data-rules sync (live tree) | in sync - all suite values exist as test binaries; all 83 discovered walker constants covered |

## Found problems/issues/mismatches
- **Plan Context said "the subcommand dispatch in src/main.rs"** - main.rs only delegates to `rfs::cli::commands::find()`; the registry is ALL_COMMANDS in src/cli/commands/mod.rs. The sync test parses the real registry location (correction 4).
- **Plan Context put the DESIGN.md rule under `docs/**/*.md`** - DESIGN.md sits at the repository root and info_format_test reads it there; a separate exact-file rule was installed (correction 2).
- **Sandbox quirk (pre-existing, unchanged):** `CARGO_BIN_EXE_rfs-dev` is not defined at COMPILE time in this sandbox, so no dev_tools integration test file compiles here directly. Verified with the task-1 workaround: temporary runtime-var substitution compile -> 19/19 pass -> reverted to the committed `env!()` form.

## Other important findings/information
- **Dogfooding data point:** `test-scope --base HEAD` on this very change reports 0 runnable tests - dev_tools/ files carry no inventory rows (by construction), so the structural graph owes nothing for tooling changes; their T0 is `cargo test -p rfs-dev` itself. The data-file lines for SKILL.md + the fixture inventories correctly match no rule (they live under dev_tools/, not docs/).
- **The 750 virtual edges** reported on every real-tree run are the full dispatch map materialized against the inventory (3 codegen roots x ~125 backend symbols + CLI/diagram rows whose files' symbols have no test-facing dependents yet). The count is informational - it does not grow the scope unless a seed sits in a bridged file.
- **For task 3:** `--check` / `--debt` must consume the BRIDGED graph (augment_reverse_index + data rules) - a debt report on the unbridged graph would flag every backend file as zero-coverage, the broken-bridge false positive the plan warns about. The BridgeReport struct is the ready-made carrier for their output.
- **For task 5:** the SKILL.md worked examples can quote the measured numbers above (161/22 for a backend FSM change, 9 for a diagram plugin, the corpus-suite set + module filter for a valid spec).

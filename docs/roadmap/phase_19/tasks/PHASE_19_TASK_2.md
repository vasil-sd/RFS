# Phase 19, Task 2 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Add the two finite bridge tables - the DISPATCH MAP (bridging trait/registry
dispatch boundaries the static call graph cannot see) and the DATA RULES
(bridging corpus-driven suites that walk data files, not code) - to `test-
scope`, make the bridged scope the CONSERVATIVE DEFAULT (`--strict` becomes
"pure inventory edges only"), and gate both tables with registry sync tests so
a desynchronized bridge fails T0 instead of silently mis-scoping a future
change.

## Context

- **Why bridges are needed (measured).** Task 1's pure reverse closure
  under-selects at every dynamic-dispatch boundary. Measured on the real tree:
  all of `src/codegen/backends/c/fsm.rs` reverse-closes to only 4 runnable tests
  (codegen_test) - because tests reach the C backend through the plugin registry
  (`rfs::codegen::get_backend("c")` + `CodegenCommandKind::run`, trait dispatch),
  so no inventory edge connects a test row to the backend's internal fns. With
  the dispatch bridge applied, the same file selects 160 runnable tests / 21
  suites (all parity/MC/codegen/compiler-agnostic + ref_mc_* + smt legs) -
  conservative-correct. The mermaid diagram plugin selects exactly 9 tests with
  its bridge. These two scenarios are this task's acceptance references.
- **The dispatch map content.** Three registry boundaries, each a set of virtual
  edges "registry root depends on every symbol of these files":
  - codegen registry: roots `src/codegen/mod.rs::CodegenCommandKind::run`,
    `src/codegen/mod.rs::CodegenCommandKind::run_module`, and
    `src/codegen/mod.rs::get_backend` depend on every inventory row whose file is
    one of the eight backend files `src/codegen/backends/{rust,c}/{mod,fsm,
    test,mc}.rs`. (The registry dispatches to the backend's command fns through
    the Backend trait - a syn extraction sees no path reference across that
    boundary.)
  - CLI dispatch: each subcommand's command fn is a root that tests reach
    through the built `rfs` binary or through `src/cli/*` helpers. The map lists
    the eight subcommands and their command modules (read `src/main.rs`'s
    dispatch to get the exact list - validate, parse, codegen, mc-ref, test,
    diagram, info, gen-spec - and each one's module path under `src/cli/
    commands/`).
  - diagram plugin registry: format -> plugin file (`dot`, `puml`, `mmd`,
    `table`, `md` under `src/cli/commands/diagram/`), read from the registry in
    `src/cli/commands/diagram/mod.rs`.
- **The data rules content.** Static file-pattern -> suite mappings for the
  corpus-driven walkers (none of these suites depends on src symbols for what it
  walks - they walk DATA):
  - `examples/valid/*.rfs` -> [example_corpus_test, info_format_test,
    diagram_render_parity_test, backend_parity_test, prod_parity_test,
    benchmark_mc_test, liveness_mc_test] + the generated-code module for that
    spec (the aggregate crate path-dedups every valid spec into a module -
    `cargo test-generated-code` is owed when any valid spec changes).
  - `examples/invalid/*.rfs` -> [example_corpus_test, utils_test (the validate
    --json directory-mode pins)].
  - `crates/examples/<proj>/**` -> the example_projects_test leg(s) whose name
    contains `<proj>` (the 67 legs are independent `#[test]` fns named after
    their project - cargo's name filter does the selection; the rule emits the
    filter string, no test-code change is ever needed).
  - `training/**` -> [test-training (the extract/build/test trio), generated-
    code snippet modules].
  - `docs/**/*.md` -> [docs_md_test, dev_docs_test, info_format_test (the
    DESIGN.md section-6 ebnf-fence parity check when DESIGN.md itself changed)].
- **TSV format (decision from the plan's Other information).** Both tables are
  committed TSVs under `dev_tools/data/` - trivially diff-friendly, no parser
  needed (a line-based split on tabs; comment lines start with `#`).
  `dispatch_map.tsv` columns: `root<TAB>file_prefix` (one row per root-file
  pair; the CLI/diagram entries use their command-fn identifiers as roots).
  `data_rules.tsv` columns: `pattern<TAB>suite_or_filter` (one row per mapping;
  a pattern may appear in several rows for several suites). The loader rejects
  malformed rows with a pointed error (exit 1) - a corrupt table must never
  silently under-select.
- **Application semantics.** Bridged scope = task 1's reverse closure, computed
  on the inventory graph AUGMENTED with the dispatch map's virtual edges (each
  root gains every mapped file's symbols as dependencies). Data rules are NOT
  graph edges - they are a post-selection step: for each data file in the diff,
  append the rule's suites/filters to the selection and mark them "data rule"
  in the rationale table. The global-change verdict (task 1) is unaffected.
  `--strict` skips BOTH the virtual edges and the data rules (pure inventory
  scope) and prints a one-line warning that dispatch boundaries are unbridged.
- **Registry sync tests (the info_format pattern).** `info_format_test` walks
  REAL tool output against embedded models and fails on drift in both directions
  - do the same for the bridges, but against SOURCE: (1) the dispatch-map test
  parses the BACKENDS static in `src/codegen/mod.rs`, the subcommand dispatch in
  `src/main.rs`, and the diagram registry in `src/cli/commands/diagram/mod.rs`
  with the same syn/pulldown machinery dev_tools already has, extracts the real
  root->file mappings, and diffs them against `dispatch_map.tsv` - a missing or
  stale row fails the test; (2) the data-rules test walks each corpus walker's
  directory constant (the hard-coded `examples/valid`, `crates/examples`,
  `training`, `docs` paths in the walking suites' source) and asserts every
  walker is covered by at least one rule and no rule names a suite that does not
  exist as a test binary. These tests run inside `cargo test -p rfs-dev` (T0),
  so a registry change that desynchronizes a bridge fails the universal tier.
- **Inventory discipline + SKILL.md invariant** carry over from task 1: new
  fns/types get inventory rows in the same commit (`rfs-dev inventory add`),
  audit EXACT at the checkpoint, and the SKILL.md CLI reference gains the
  `--strict` semantics update (bridges on by default; --strict = unbridged).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 1. | test-scope core | the reverse-closure engine, seeding, and output this task augments with virtual edges + data rules |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3. | `--check` + `--debt` + negative controls | both verbs must use the BRIDGED graph (a debt report on the unbridged graph would flag every backend file as zero-coverage - a broken-bridge false positive) |
| 5. | SKILL.md test-execution algorithm | its worked examples quote bridged scope numbers |
| 9. | Per-leg filtering + long-pole splits | the leg-filter emission IS the `crates/examples/<proj>` data rule this task installs |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/src/test_scope.rs` | change | bridge loader (TSV), virtual-edge augmentation, data-rule post-selection, `--strict` semantics |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | CLI reference: `--strict` now means "unbridged"; default is conservative-bridged |
| `docs/llm/SRC_STRUCTURE.md` | change | inventory rows for new fns/types |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/tests/test_scope_test.rs` | change | bridge application tests + the two registry sync tests + updated fixture expectations (the fixture gains a fake registry file the dispatch map points at) |
| `dev_tools/tests/fixtures/test_scope/` | change | add the fake registry source files the sync tests walk |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/data/dispatch_map.tsv` | new | the committed dispatch bridge table |
| `dev_tools/data/data_rules.tsv` | new | the committed data-rule table |

## Planned actions

### Action 2.1 - TSV schema + committed tables
Define the two TSV schemas (columns from Context), write the loader with
pointed malformed-row errors, and commit BOTH tables filled with the real
content: dispatch_map.tsv with the codegen-registry rows (3 roots x 8 backend
files = 24 rows), the CLI-dispatch rows (8 subcommands -> their command
modules), and the diagram-registry rows (5 formats -> plugin files); data_
rules.tsv with the five pattern families from Context. Derive every entry by
READING the real registries first - never transcribe from memory.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/data/dispatch_map.tsv` | new | the dispatch bridge - finite, stable, and now machine-checked (action 2.3) |
| `dev_tools/data/data_rules.tsv` | new | the data rules - the corpus walkers' file->suite knowledge, previously only in BUILD.md section 5 prose |
| `dev_tools/src/test_scope.rs` | change (loader fn) | TSV parsing + validation - a corrupt table exits 1 with the offending line named, never under-selects silently |

### Action 2.2 - virtual-edge augmentation + data-rule post-selection
Augment the reverse index with the dispatch map's virtual edges before the
closure walk; after selection, apply the data rules to the diff's data files
and append their suites/filters (rationale rows marked "data rule"). `--strict`
skips both and warns. Update the summary line to report bridge usage (`N
virtual edges, M data rules applied`).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (closure + selection fns) | the bridged scope - conservative by default; the warning on --strict keeps the under-selection risk visible, not silent |

### Action 2.3 - registry sync tests
Write the two sync tests per Context: dispatch-map vs the real BACKENDS static
+ main.rs dispatch + diagram registry (syn-extracted); data-rules vs the real
walker directory constants + existing test binaries. Both directions: a table
row with no source counterpart fails, and a source entry with no table row
fails.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/tests/test_scope_test.rs` | change (two new test fns) | the info_format pattern applied to bridges - drift is caught at T0, not in a future regression hunt |
| `dev_tools/tests/fixtures/test_scope/` | change (fake registry files) | the sync tests need a controlled registry to walk in fixture mode; the real-tree walk runs as a separate availability-gated test (skips with a note when run outside the repo root) |

### Action 2.4 - acceptance scenarios + inventory + checkpoint
Verify on the REAL tree: c/fsm.rs scope is now 160 runnable tests / 21 suites
(all parity/MC/codegen/compiler-agnostic present); the mermaid plugin scope is
exactly 9 tests; a changed `examples/valid/<n>.rfs` selects the corpus-walking
suites + that spec's generated-code module + (if under crates/examples) its leg
filter. Add inventory rows for every new item; audit EXACT; T0 green.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/llm/SRC_STRUCTURE.md` | change (new rows) | same-commit inventory rule |
| `dev_tools/SKILL.md` | change (CLI reference) | --strict semantics documented the moment they change |

## Task deliverables
- `dev_tools/data/dispatch_map.tsv` + `dev_tools/data/data_rules.tsv` - the two
  committed bridge tables.
- Bridged conservative-default scoping in `test-scope`; `--strict` = unbridged
  with a visible warning.
- The two registry sync tests (dispatch map, data rules) failing on drift in
  both directions.
- Updated SKILL.md CLI reference; inventory rows; audit EXACT.

## Task exit criteria
- [ ] `test-scope --files src/codegen/backends/c/fsm.rs` selects the parity/MC/
      codegen/compiler-agnostic suites (the 160-test / 21-suite prototype
      expectation) - NOT the 4-test unbridged result.
- [ ] `test-scope --files src/cli/commands/diagram/mermaid.rs` selects exactly
      its 9 tests.
- [ ] `test-scope --files examples/valid/01_....rfs` (any valid spec) selects the
      corpus-walking suites + names the generated-code module; a
      `crates/examples/<proj>` file emits the leg name filter.
- [ ] Both registry sync tests pass against the live source AND fail when a
      table row is deleted or a fake registry entry is added (negative control
      in the fixture).
- [ ] `--strict` on c/fsm.rs reproduces task 1's 4-test result and prints the
      unbridged warning.
- [ ] T0 green; inventory audit EXACT; SKILL.md reference current.

## Non-goals
- No `--check` / `--debt` - task 3 (they consume this task's bridged engine).
- No per-leg FILTERING implementation in example_projects_test - the rule emits
  the cargo name-filter string; the legs are already independent `#[test]` fns
  (task 9 verifies end-to-end).
- No changes to the walking suites themselves, the rfs toolchain, examples, or
  training data.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| Diagram-registry root is `run_cli`, not `run_diagram` | The Context's "command-fn identifiers as roots" was implemented as the diagram subcommand's `run_cli` (consistent with the CLI-dispatch rows). Measured consequence: with `run_diagram` as root, mermaid.rs would select 15 tests (the six rows depending on `run_diagram`: utils_test stdout + the four format sweeps + diagram_render_parity_test::generate_source), violating the plan's pinned acceptance number "exactly 9 tests". The unbridged scope already contains the mermaid-specific all-examples rendering coverage (`parity_internal_mmd_all_valid_examples` and `internal_sweep` are among the nine direct-edge selections), so `run_cli` preserves the planned exact scope; the bridge activates automatically if a test row ever depends on diagram's `run_cli`. |
| `DESIGN.md` rule keys on the repo root, not `docs/DESIGN.md` | The Context's docs family said "info_format_test (the DESIGN.md section-6 ebnf-fence parity check when DESIGN.md itself changed)" under `docs/**/*.md`, but info_format_test reads `root().join("DESIGN.md")` - the file sits at the repository root, not under docs/. Implemented as a separate exact-file rule `DESIGN.md -> info_format_test`; `docs/**/*.md` keeps only dev_docs_test + docs_md_test. |
| c/fsm.rs acceptance number is 161 tests / 22 suites (plan: 160/21) | The extra suite is `cargo test -p rfs-adapters --test nostd_minimal`: its row `minimal_compiles_against_nostd_generated_fsm` depends on `get_backend` + `CodegenCommandKind::run` (it compiles against a REAL generated no_std FSM), so the bridge legitimately reaches it. Conservative superset of the plan's prototype measurement - more tests, never fewer. |
| CLI registry parsed from `src/cli/commands/mod.rs`, not `src/main.rs` | The Context said "the subcommand dispatch in src/main.rs", but main.rs only calls `rfs::cli::commands::find(name)`; the actual registry is the `ALL_COMMANDS` static in `src/cli/commands/mod.rs`. The sync test parses that file (module names from each entry's `run: <mod>::run_cli` path). |
| Tables resolve as `<root>/dev_tools/data/*.tsv` | The plan commits them under `dev_tools/data/`; for `--root` portability (the fixture repo runs the same code paths) the loader resolves them relative to the scoped tree root. In the RFS repository that is exactly `dev_tools/data/`. A missing table pair = foreign tree = unbridged with a visible `bridges: unavailable` line; a corrupt table = exit 1. |
| SKILL.md stale `validate_ir` reference corrected | The task-1 CLI reference still listed `validate_ir` as a pipeline root; this task's rewrite reflects the actual PIPELINE_ROOTS (parser entry + IR wire format only, per task 1 correction 1). |

## Other information

- The CLI-dispatch rows are the trickiest to derive: read `src/main.rs`'s
  dispatch match and each command module's entry fn before writing the rows -
  the sync test will hold you to it.
- If a backend file gains a ninth file (a future backend split), the dispatch-
  map sync test fails until the table is extended - that is the intended
  behavior (the table is a living document with a machine-checked audit, like
  the inventories).
- Keep the TSVs sorted (root/pattern order) so diffs are stable and the loader
  can detect duplicate rows.

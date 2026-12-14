# Phase 19, Task 1 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Build the core of the new seventh `rfs-dev` tool, `test-scope`: given a git diff
(or an explicit file/symbol list), compute the minimal related test set via a
REVERSE closure over the structure inventories' Depends columns, filter it to
runnable tests, map it to exact cargo commands, and print an explainable
rationale table - with a global-change verdict for pipeline-root changes. No
bridge tables yet (that is task 2); this task's scope is the pure inventory-edge
scope, which is also what `--strict` will mean later.

## Context

- **Why this exists.** The full test matrix costs ~1.5-2 h warm (measured
  2026-12-13: root `cargo test` ~48 min of which `example_projects_test` is
  40m48s; the two SMT invocations ~17 min each). Every change owes it today.
  The research record with all measured numbers, the gap analysis, and the
  prototype validation is `TEST_EFFECTIVENESS_RESEARCH.md` (repo root) - read
  its sections 1-4 before starting. The phase description is `PHASE_19.md`; the
  plan's task table and Context are in `PHASE_19_PLAN.md`.
- **The map already exists as data.** `docs/llm/SRC_STRUCTURE.md` (1325 rows)
  and `docs/llm/TEST_STRUCTURE.md` (1346 rows, of which 1262 are runnable
  `#[test]` fns) carry the Depends column: test rows list the src identifiers
  they call (387 distinct src ids referenced by tests). What is missing is the
  REVERSE direction - who depends on a changed symbol. PROTOCOL.md section 4
  already mandates bidirectional blast radius ("a row's own dependencies AND
  every row that depends on it define the change's blast radius"), but `rfs-dev
  context` implements only the forward walk (`depends_closure` in
  `dev_tools/src/context.rs` walks `row.depends`, never incoming edges). This
  task builds the reverse side as a standalone tool.
- **Reuse, do not re-parse.** `dev_tools/src/context.rs` already has
  `parse_inventory_doc(content, doc) -> Vec<Row>` and `load_inventories(root)
  -> Vec<Row>` (Row = identifier + parsed Depends list + the other columns),
  plus `file_part(id)` / `last_segment(id)` helpers. Reuse them verbatim for
  loading both inventories into ONE combined row set (identifiers are unique
  across both documents - context.rs relies on that too). The reverse index is
  then a plain `HashMap<String, Vec<String>>` built by iterating every row's
  Depends list and appending the row's identifier to each dependency's bucket.
- **The algorithm (reverse BFS).** Seeds = the changed identifiers. Closure =
  seeds + everything that transitively depends on them: repeatedly take the
  current frontier, look up each id in the reverse index, add unseen dependents
  to the next frontier. Unbounded depth by default - the graph is 2671 rows,
  the walk is milliseconds. A test helper row (`tests/common/*.rs`) depending
  on a src fn is an edge exactly like any other: helpers are TRAVERSED (they
  carry the closure from a runnable test down to the src symbol) but never
  SELECTED.
- **Runnable-test filter.** A test row is runnable iff its identifier matches
  one of: `tests/<name>_test.rs::...` (NOT `tests/common/...` - those are
  helpers), any id containing `::tests::` (inline `#[cfg(test)]` modules in src
  or crate files), or `crates/<member>/tests/<file>.rs::...`. Everything else
  in TEST_STRUCTURE.md is a helper. The prototype confirmed 1262 of 1346 rows
  are runnable under exactly this rule.
- **File -> command mapping.** `tests/<n>_test.rs` -> `cargo test --test <n>`
  (root workspace); `src/**/*.rs::tests::*` and other `::tests::` ids in root
  src -> `cargo test --lib`; `crates/<m>/tests/<t>.rs` -> `cargo test -p <m>
  --test <t>`; `fuzz/fuzz_targets/*` -> NOT cargo-testable (libFuzzer, nightly)
  - report them as "CI layer: toolchain_fuzz_test" instead of a command. Group
  selected fns by their command and print one line per group with the fn count.
- **Global-change verdict.** If the reverse closure reaches any PIPELINE ROOT -
  `src/lang/parser.rs::parse_source`, `src/lang/validator.rs::validate_ir`, or
  an IR wire-format fn (`src/lang/ir.rs::Ir::to_json` /
  `src/lang/ir.rs::Ir::from_json`) - print "GLOBAL CHANGE - full matrix
  required" and STOP (no suite list). Rationale: the prototype measured
  `parse_source` -> 389 runnable tests / 20 suites - scoping a pipeline root
  degenerates to "run everything", and the tool must say so explicitly instead
  of emitting a 389-line list that looks like a small scope.
- **Changed-item extraction from a diff.** For `--base <ref>`: run
  `git diff --name-only <ref>` (and `--diff-filter=DRM` to catch renamed files -
  a rename is a delete+add of identifiers) via std::process (the "version
  control -> git" no-tool rule in SKILL.md). For each changed `.rs` file, parse
  it with syn (already a dev_tools dependency; `dev_tools/src/edit.rs` has the
  item-extraction machinery - fn/type items with their source line spans) and
  map the diff's changed line ranges (`git diff --unified=0 <ref> -- <file>`
  hunk headers) onto those spans: a seed is every inventory row whose item's
  line range intersects a changed hunk. If NO item of a changed file intersects
  the hunks (e.g. only a doc comment or the `//! Docs:` line changed), fall
  back to ALL rows of that file (conservative). Non-`.rs` files (`.rfs`, `.md`,
  training JSONL, captures, Makefiles) are passed through as DATA-FILE entries
  in the rationale table but select NO tests in this task - data rules land in
  task 2. `--files a b c` bypasses git entirely (same item extraction for `.rs`
  args, data-file passthrough otherwise); `--symbol <file.rs::name>` seeds one
  inventory row directly.
- **CLI surface (this task).**
  ```
  usage: rfs-dev test-scope [--base REF] [--files F ...] [--symbol FILE.rs::name]
                            [--strict] [--json] [--dump-reverse] [--root DIR]
  ```
  Exactly one of `--base` / `--files` / `--symbol` (default: `--base HEAD`).
  `--strict` is accepted in this task as a NO-OP alias of the default behavior
  (bridges do not exist yet) so the flag surface is stable for task 2. Exit
  codes per the rfs-dev convention: 0 success, 1 operational failure (e.g. git
  error, no inventory rows found), 2 usage error.
- **Output shape (text mode).** A rationale table first - one line per changed
  item: `<item> -> <reached pipeline roots or 'no root'> -> <selected suite
  count>`; then the grouped commands to run (the file->command mapping); then a
  summary line `scope: N changed items, M affected identifiers, K runnable
  tests selected across S suites`. In `--json` mode the same data as a JSON
  document (hand-rolled writer - dev_tools has no serde; follow the compact
  style of the other tools' structured output). `--dump-reverse` prints the
  full reverse index (one line per `<dependent> <- <dependency>` edge) for
  inspection/audit and selects nothing.
- **Integration-test fixture pattern.** Follow the existing per-tool suites:
  committed synthetic repo trees under `dev_tools/tests/fixtures/<tool>/`
  (see `fixtures/context/`, `fixtures/inventory/` - each is a mini repo with
  its own `docs/llm/SRC_STRUCTURE.md` + `TEST_STRUCTURE.md` and marker file so
  `resolve_root` finds it), driven by the built binary with `--root <fixture>`.
  Build a fixture whose inventories encode a KNOWN scope by hand: e.g. src fn
  A <- helper H <- runnable test T1, and src fn B <- runnable test T2 directly,
  plus a pipeline-root fn R that everything reaches - then assert the exact
  selected set for seeds {A}, {B}, {R} (the last must print the global verdict).
- **Acceptance references from the prototype** (run against the REAL tree as a
  spot check, not as committed tests): reverse closure of all of
  `src/lang/validator.rs` -> 181 runnable tests / 12 suites; `src/codegen/
  monitor.rs` -> 75; `src/mc/plan.rs` -> 49 (27 of them ref_mc_smt_test);
  `src/cli/ext_tool.rs` -> 94 / 10 suites; `src/lang/specgen.rs` -> 22. These
  numbers are the no-bridge (`--strict`) expectations - task 2's bridges will
  grow the backend-file scopes.
- **Inventory discipline (PROTOCOL.md section 5).** Every new fn/type this task
  adds gets a `docs/llm/SRC_STRUCTURE.md` row in the SAME commit via `rfs-dev
  inventory add --doc SRC ...`; every new test fn gets a TEST row. `rfs-dev
  inventory audit` must print EXACT at the checkpoint.
- **SKILL.md invariant.** The "CLI reference (complete)" section of
  `dev_tools/SKILL.md` gains the `test-scope` usage block in this same commit
  (the six-tools narrative section and the algorithms are tasks 5-6 - do not
  write them here).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| - | none | first task of the phase; reuses only existing dev_tools machinery (context.rs parsing, edit.rs syn extraction) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 2. | Dispatch + data bridge tables | applies bridges ON TOP of this task's reverse closure; `--strict` becomes "this task's behavior" |
| 3. | `--check` + `--debt` + negative controls | both verbs compute scopes with this task's engine |
| 5. | SKILL.md test-execution algorithm | documents this tool's verdicts and commands |
| 6. | SKILL.md refactoring data-sync algorithm | its checkpoints invoke `test-scope --check` (task 3) built on this engine |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/src/test_scope.rs` | new | the tool: reverse index, closure, runnable filter, selection, rationale rendering, verbs |
| `dev_tools/src/lib.rs` | change | `pub mod test_scope;` |
| `dev_tools/src/main.rs` | change | SUBCOMMANDS entry + dispatch arm + help text |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | CLI reference block for `test-scope` (usage line + flag descriptions) - narrative sections come in tasks 5-6 |
| `docs/llm/SRC_STRUCTURE.md` | change | inventory rows for the new test_scope.rs fns/types |
| `docs/llm/TEST_STRUCTURE.md` | change | inventory rows for the new integration test fns |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/tests/test_scope_test.rs` | new | integration suite on the fixture repo: known-scope assertions, global verdict, --json shape, --dump-reverse, usage errors |
| `dev_tools/tests/fixtures/test_scope/` | new | committed synthetic mini-repo (inventories + marker) with hand-computed expected scopes |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| - | - | none - no rfs toolchain source, examples, or training data touched |

## Planned actions

### Action 1.1 - module skeleton + inventory loading
Create `dev_tools/src/test_scope.rs` with the public entry `run(args) -> i32`
(the main.rs dispatch convention). Load both inventories into one combined row
set by reusing `context::load_inventories(root)` (it already returns rows from
BOTH documents - verify this by reading context.rs before copying assumptions).
Build the reverse index: `HashMap<String, Vec<String>>` mapping each dependency
identifier to the list of row identifiers that depend on it. Unit-test the index
construction on a small inline row set (the module's own `#[cfg(test)]` tests,
the pattern every dev_tools module uses).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | new | skeleton + reverse index + unit tests - the index is the load-bearing data structure; get it right and tested before anything else |
| `dev_tools/src/lib.rs` | change (`pub mod` line) | export the module so integration tests can drive library fns directly where cheaper than spawning the binary |

### Action 1.2 - reverse closure + runnable filter + selection
Implement `reverse_closure(seeds) -> BTreeSet<String>` (deterministic order -
BTreeSet, matching context.rs's determinism convention) and the runnable filter
(the three identifier shapes from Context). Selection = closure members that are
runnable. Unit tests: a diamond dependency selects once; a helper-only chain
(helper <- helper <- test) selects the test; a src leaf with no dependents
selects nothing.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (new fns) | closure + filter + selection - the core computation; deterministic ordering is required so --json output is byte-stable across runs |

### Action 1.3 - diff/symbol seeding
Implement the three seed modes: `--base REF` (git diff --name-only +
--diff-filter=DRM, then per-.rs-file syn item extraction with changed-hunk
intersection and the all-rows-of-file fallback), `--files ...`, `--symbol
FILE.rs::name`. Reuse edit.rs's syn parsing for item extraction - read how it
locates fn/type items with line spans before writing new code. Data files pass
through as rationale entries selecting nothing (task 2 gives them rules).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (new fns) | seeding - the git interaction is std::process only (no new dependency); the syn reuse keeps item extraction consistent with edit-rename/move |

### Action 1.4 - rationale table + command grouping + global verdict
Render the text output: rationale table (changed item -> reached roots or 'no
root' -> suite count), grouped commands (file->command mapping, one line per
group with fn counts), summary line. The global-change verdict short-circuits
the list when a pipeline root is in the closure. `--json` emits the same data
as a compact hand-rolled JSON document; `--dump-reverse` prints the edge list
and nothing else.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (render fns) | output - the rationale table is the auditability contract: every selected suite must be traceable to a changed item in the printed lines |

### Action 1.5 - dispatch + help + SKILL.md CLI reference
Add `test-scope` to SUBCOMMANDS, the dispatch arm (`"test-scope" =>
run_test_scope(&args[1..])`), and the help text (top-level usage line + the
sub_help block). Update `dev_tools/SKILL.md`'s CLI reference with the complete
usage block. The dispatch_test.rs pattern pins help/usage surfaces - extend its
coverage if it asserts the SUBCOMMANDS list.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/main.rs` | change (SUBCOMMANDS + arm + help) | dispatch - follows the exact pattern of the six existing tools |
| `dev_tools/SKILL.md` | change (CLI reference section) | the "complete CLI reference" invariant - the tool is unusable by a future session until its usage block is here |
| `dev_tools/tests/dispatch_test.rs` | change (if it pins the subcommand list) | keep the dispatch surface pins honest |

### Action 1.6 - fixture repo + integration suite
Build `dev_tools/tests/fixtures/test_scope/`: a mini repo carrying the marker
file (`tests/dev_docs_manifest.txt` - whatever resolve_root looks for; check
main.rs's resolve_root before assuming), a `docs/llm/SRC_STRUCTURE.md` and
`docs/llm/TEST_STRUCTURE.md` with hand-written rows encoding the known scopes
from Context (A <- H <- T1; B <- T2; root R reached by all), and tiny `.rs`
files matching the row identifiers so syn seeding works. Write
`dev_tools/tests/test_scope_test.rs` driving the built binary with `--root
<fixture>`: exact selected sets for seeds {A}, {B}, {R}; the global verdict
line byte-pinned; --json parseable + key set pinned; --dump-reverse edge list
pinned; usage errors exit 2.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/tests/fixtures/test_scope/` | new (files) | the committed synthetic tree - the primary development feedback loop (fast, deterministic, no real-tree drift) |
| `dev_tools/tests/test_scope_test.rs` | new | integration suite - byte-pinned outputs per the dev_tools test convention (context_test.rs is the style reference) |

### Action 1.7 - inventory rows + audit checkpoint
Add SRC rows for every new test_scope.rs fn/type and TEST rows for every new
integration test fn, via `rfs-dev inventory add` (never hand-edit the tables).
Run `rfs-dev inventory audit` - it must print EXACT. Run `cargo test -p rfs-
dev` green + T0 (`cargo build && cargo fmt --check && cargo clippy
--all-targets && cargo test --lib`).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/llm/SRC_STRUCTURE.md` | change (new rows) | PROTOCOL.md section 5 same-commit rule - the phase's own code follows the discipline it installs |
| `docs/llm/TEST_STRUCTURE.md` | change (new rows) | same rule for the test fns |

## Task deliverables
- `dev_tools/src/test_scope.rs` - reverse index, unbounded reverse closure,
  runnable filter, selection, diff/symbol/file seeding, rationale table,
  command grouping, global-change verdict, `--json`, `--dump-reverse`,
  `--strict` (no-op alias for now).
- `test-scope` dispatched from `rfs-dev` with complete help text.
- `dev_tools/tests/test_scope_test.rs` + `dev_tools/tests/fixtures/test_scope/`
  - the fixture-driven integration suite.
- `dev_tools/SKILL.md` CLI reference block for `test-scope`.
- Inventory rows for all new items; audit EXACT.

## Task exit criteria
- [ ] `rfs-dev test-scope --base HEAD` on a clean tree prints an empty-scope
      summary (no changed items) and exits 0.
- [ ] On the fixture repo: seeds {A} select exactly {T1} (via helper H, which is
      traversed but not selected); {B} selects {T2}; {R} prints the GLOBAL
      CHANGE verdict and no suite list.
- [ ] `--symbol` on a real-tree symbol reproduces the prototype's no-bridge
      numbers within the documented expectations (validator file -> 181 runnable
      tests / 12 suites; monitor.rs -> 75; specgen.rs -> 22) - spot check, not a
      committed test.
- [ ] `--json` output parses and its key set is byte-pinned by the integration
      suite; `--dump-reverse` prints one line per reverse edge.
- [ ] Usage errors (two seed modes at once, unknown flag) exit 2 with the usage
      text.
- [ ] `cargo test -p rfs-dev` green incl. the new suite; T0 green; `rfs-dev
      inventory audit` EXACT; SKILL.md CLI reference complete for the tool.

## Non-goals
- No bridge tables (dispatch map, data rules) - task 2. Until then a backend-
  file change under-selects (known and documented: c/fsm.rs -> 4 tests); the
  rationale table must still print what it selected so the gap is visible.
- No `--check` / `--debt` verbs - task 3.
- No SKILL.md narrative/algorithms sections - tasks 5-6 (only the CLI reference
  block lands here).
- No PROTOCOL.md / BUILD.md changes - tasks 4 and 7.
- No changes to the rfs toolchain source, examples, or training data.
- No new dev_tools dependencies (syn/pulldown-cmark/regex only; git via
  std::process).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- If `context::load_inventories` turns out to load only ONE document (verify by
  reading it - the name suggests both, but confirm), combine two calls; do not
  fork the parser.
- The all-rows-of-file fallback for non-item hunks is deliberately conservative:
  a changed `//! Docs:` line or module-level doc comment still selects the file's
  whole scope. Task 2's data rules will refine docs-file handling separately.
- Keep every rendered line deterministic (BTreeSet iteration, stable group
  ordering by command string) - the integration suite byte-pins outputs, and a
  future session diffing two runs must see no noise.

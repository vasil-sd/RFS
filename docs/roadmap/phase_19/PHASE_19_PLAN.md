# Phase 19 - Implementation plan

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation immediately without re-deriving scope.

## Context

- **Source of truth for the research:** `TEST_EFFECTIVENESS_RESEARCH.md` (repo
  root) - measured per-suite wall times, the gap analysis of the four existing
  mapping layers, prototype scope results on the committed inventories, and the
  six proposals (A-F) this plan executes. Read its sections 1-4 and 11 before
  starting; the phase description (`PHASE_19.md`) carries the goal/scope/exit
  criteria.
- **Measured cost picture (warm cache, 2026-12-13):** root `cargo test` ~48 min,
  of which `example_projects_test` is 40m48s (85%); the two SMT invocations are
  ~17 min each (one test, `ref_mc_smt_test::task8d_trigger_pass`, runs ~990 s);
  `docs_md_test` 2m41s; everything else combined <6 min. Full Phase-18 matrix
  ~1.5-2 h. The skew drives every design choice below.
- **The map already exists as data.** `docs/llm/TEST_STRUCTURE.md` (1346 rows,
  1262 runnable `#[test]` fns) carries forward Depends edges to 387 distinct src
  identifiers; `SRC_STRUCTURE.md` (1325 rows) the other half. What is missing:
  a REVERSE closure (PROTOCOL.md section 4 mandates bidirectional blast radius,
  but `rfs-dev context` implements only the forward `depends_closure`), two
  bridge tables for dynamic-dispatch boundaries, and data-dependency rules.
  Prototype results that validate the approach: `parse_source` -> 389 tests
  (correctly GLOBAL - the verdict must say so); all of `backends/c/fsm.rs`
  WITHOUT bridges -> 4 tests (dangerous under-selection); WITH the dispatch
  bridge -> 160 tests / 21 suites (conservative-correct); the mermaid diagram
  plugin -> 9 tests (~10 s instead of ~48 min); `specgen.rs` -> 22.
- **The two user-directed documentation updates are first-class tasks** (tasks
  4-6 below): `PROTOCOL.md` gains an explicit testing-scope section (different
  scopes exist; the scope is determined by `rfs-dev test-scope`; the full matrix
  is mandatory only in stated cases - details referenced to
  `dev_tools/SKILL.md`), and `SKILL.md` gains (a) the detailed test-execution
  algorithm (when/what to run - full matrix only when really needed) and (b) the
  deep-refactoring data-sync algorithm: after EVERY atomic refactoring operation
  (file split, move, rename, deletion) issue ONE comprehensive multi-dimensional
  sync (inventories + docs<->source + tests<->sources scope) as a verifiable
  checkpoint - NOT ad-hoc incremental syncing (error-prone: many half-done states
  juggled at once) and NOT one giant end-of-refactor sync (too big to verify).
  Slower, but each checkpoint is clean and an error is caught while the
  operation's context is fresh.
- **Tool-first, docs-second ordering.** Tasks 1-3 build the complete `test-
  scope` tool; tasks 4-7 write the protocol/skill/build documentation describing
  it. From task 4 onward the session itself follows the new tiered protocol (the
  docs are live once written). Each tool-changing task updates `dev_tools/
  SKILL.md`'s CLI reference in the SAME commit (the SKILL.md "CLI reference
  (complete)" invariant), so the skill doc is never stale at a checkpoint.
- **Backend parity principle (PRINCIPLES.md section 2):** satisfied trivially -
  no backend functionality changes. The artifact cache (task 8) is backend-
  agnostic and is exercised by the existing cross-backend parity suites
  (`backend_parity_test`, `prod_parity_test`), which keep comparing rust vs c
  byte-for-byte on cached AND freshly-built artifacts alike.
- **No examples/training updates apply** ("where applicable" in PROTOCOL.md
  section 2 step g): this phase changes no language surface, so no valid/invalid
  examples and no training-set entries are owed. Test updates ARE owed and are
  explicit tasks (new dev_tools suites, bridge sync tests, cache adoption, leg
  filter, SMT split, docs_md filter).
- **Environment precondition for T2/T3 runs:** the mmdc/puppeteer gap recurs per
  sandbox (sixth occurrence recorded 2026-12-13). Before any run that includes
  the real-tool suites: `ln -sfn /workspace/host/.cache/puppeteer ~/.cache/
  puppeteer` (TOOLCHAIN.md section 6.4 remedy) or export
  `PUPPETEER_CACHE_DIR=/workspace/host/.cache/puppeteer`. This is exactly the
  environment-regression class the scheduled full run (task 7's convention) is
  meant to catch.
- **Inventory discipline (PROTOCOL.md section 5):** every task that adds,
  renames or removes a fn/type updates `SRC_STRUCTURE.md` / `TEST_STRUCTURE.md`
  rows in the SAME commit via `rfs-dev inventory add/update/remove`; `rfs-dev
  inventory audit` must print EXACT at every checkpoint. This phase's own new
  code follows the discipline it installs.
- **Conservative-by-default scoping.** Over-selection costs minutes; under-
  selection ships a missed regression. The default scope includes both bridge
  tables; `--strict` (pure inventory edges, no bridges) is opt-in and labeled as
  potentially under-selecting at dispatch boundaries. The rationale table makes
  every inclusion explainable.

## Planned tasks

| # | Task | Affected files (operation) | Description + rationale |
|---|------|----------------------------|--------------------------|
| 1. | `test-scope` core: reverse index + selection + rationale | `dev_tools/src/test_scope.rs` (new); `dev_tools/src/lib.rs` (change: `pub mod test_scope`); `dev_tools/src/main.rs` (change: dispatch + help text); `dev_tools/tests/test_scope_test.rs` (new); `dev_tools/tests/fixtures/test_scope/` (new: mini two-inventory fixtures with known scopes); `dev_tools/SKILL.md` (change: CLI reference entry for `test-scope`); `docs/llm/SRC_STRUCTURE.md` + `docs/llm/TEST_STRUCTURE.md` (change: inventory rows for the new fns/types) | Build the reverse Depends index over BOTH inventories (one graph - a test helper depending on a src fn is an edge like any other), the runnable-test filter (`tests/*_test.rs` fns, inline `::tests::` fns, crate test files; `tests/common/*` helpers traversed but never selected), the file->command mapping (`tests/<n>_test.rs` -> `--test <n>`; inline -> `--lib`; `crates/<m>/tests/<t>.rs` -> `-p <m> --test <t>`; `fuzz/fuzz_targets/*` -> not cargo-testable, CI layer is `toolchain_fuzz_test`), the rationale table (changed item -> reached roots -> selected suites), and the verbs `--base <ref>` / `--files ...` / `--symbol <file.rs::fn>` / `--json` / `--dump-reverse` / `--strict`. Changed `.rs` files are parsed with syn (already a dev_tools dep; `edit.rs` has the item-extraction machinery) and diff line ranges mapped to fn/type rows for symbol-level granularity. GLOBAL-CHANGE VERDICT: if the reverse closure reaches a pipeline root (`parse_source`, `validate_ir`, IR wire-format fns), print "GLOBAL CHANGE - full matrix required" instead of a list. No bridges yet - `--strict` behavior IS the default until task 2. Rationale: the core of Proposal A; everything else composes on this graph walk. Exit: fixture scopes match hand-computed expectations; `--dump-reverse` output matches a manual reverse index of the fixtures. |
| 2. | Dispatch + data bridge tables with registry sync tests | `dev_tools/data/dispatch_map.tsv` (new); `dev_tools/data/data_rules.tsv` (new); `dev_tools/src/test_scope.rs` (change: load + apply bridges, conservative default); `dev_tools/tests/test_scope_test.rs` (change: bridge application tests + the two REGISTRY SYNC TESTS); `docs/llm/SRC_STRUCTURE.md` + `docs/llm/TEST_STRUCTURE.md` (change: rows for new fns) | The dispatch map bridges dynamic-dispatch boundaries: codegen registry (`CodegenCommandKind::run`/`run_module` + `get_backend` depend on every symbol of the eight `backends/{rust,c}/{mod,fsm,test,mc}.rs` files), CLI subcommand dispatch (`src/main.rs` -> command fns), diagram plugin registry (format -> plugin file). The data rules bridge corpus-driven suites: `examples/valid/*.rfs` -> [example_corpus, info_format, diagram_render_parity, backend_parity, prod_parity, benchmark_mc, liveness_mc + the generated-code module]; `examples/invalid/*` -> [example_corpus + utils validate-json]; `crates/examples/<proj>` -> its example_projects leg name(s); `training/*` -> [test-training + snippet modules]; `docs/**.md` -> [docs_md, dev_docs, info_format DESIGN-sec-6 parity]. Each table gets a SYNC TEST that walks the REAL registry source (the BACKENDS static in `src/codegen/mod.rs`, the dispatch in `src/main.rs`, the diagram registry, and each corpus walker's directory constant) - the `info_format_test` pattern: a registry change that desynchronizes a bridge fails T0, not a future regression hunt. With bridges applied, the default scope is CONSERVATIVE (bridges on); `--strict` turns them off. Rationale: Proposal A section 4.4 - without these two finite tables the graph under-selects at every trait/registry boundary (measured: c/fsm.rs -> 4 tests without, 160 with). Exit: the c/fsm.rs scenario selects the parity/MC/codegen/compiler-agnostic suites; the mermaid-plugin scenario selects exactly its 9 tests; both registry sync tests pass against the live source. |
| 3. | `--check` sync gate + `--debt` report + negative-control fixtures | `dev_tools/src/test_scope.rs` (change: `--check`, `--debt`); `dev_tools/tests/test_scope_test.rs` (change: gate + debt tests); `dev_tools/tests/fixtures/test_scope/` (change: a fixture with a WRONG Depends edge and one with a MISSING bridge entry - both must produce the known-wrong scope, proving the negative controls catch them); `docs/llm/SRC_STRUCTURE.md` + `docs/llm/TEST_STRUCTURE.md` (change: rows) | `--check`: given the current diff, compute the scope; if it is non-empty and NO test file in the scope was touched by the change, print a WARNING list ("these suites cover your change but were neither updated nor run") - warning, not failure (a src fix needing no test change is normal; the decision becomes VISIBLE for the TASKS.md entry). `--debt`: for every src file, the count of runnable tests in its bridged reverse closure; files with zero are debt - and because the report uses the BRIDGED graph, a backend file showing 0 tests is a broken bridge, not a clean bill (the report doubles as the bridge-completeness audit). Rationale: Proposal F's tooling half - completes the docs<->source sync analogy (sync-check's "output IS the update list" becomes test-scope's "output IS the run list"). Exit: `--check` on a src-only fixture diff warns; on a diff that touches an in-scope test it stays quiet; `--debt` flags the fixture's zero-coverage file and the broken-bridge file. |
| 4. | PROTOCOL.md testing-scope section + section-5 extension | `docs/roadmap/PROTOCOL.md` (change: new section 6 "Testing scopes and verification" + section 5 extension) | New section 6 states EXPLICITLY that different testing scopes exist (T0-T3, one line each - the table lives in BUILD.md section 5), that the scope for a change is determined by `rfs-dev test-scope` (run it before verifying; its rationale table names every selected suite and why), that the FULL matrix (T2/T3) is mandatory only when: the tool prints the global-change verdict, a bridge table or data rule changed, at phase close-out, or on the scheduled full run - and that ALL details (the tier decision procedure, the scoping algorithm, worked examples) are in `dev_tools/SKILL.md`. Section 5 gains the src<->test same-commit expectation: a commit changing a src symbol's observable behavior touches at least one test in its scope OR records why not in the TASKS.md entry (enforced by review convention + the `--check` warning, NOT a hard gate - hard gates produce ritual test edits). Rationale: user note 1 - PROTOCOL.md states the rule; SKILL.md carries the algorithm. Exit: docs_md_test green (fences/links valid); the section names T0-T3 and points at SKILL.md verbatim. |
| 5. | SKILL.md test-execution algorithm | `dev_tools/SKILL.md` (change: new section "Test execution - when and what to run") | The detailed decision procedure a session follows after any change: (1) run T0 always; (2) run `rfs-dev test-scope` on the diff - read its verdict; (3) if GLOBAL CHANGE, run the full matrix (T2 or T3 per the change class) and stop reasoning; (4) otherwise run the emitted scoped commands (T1) - never more, never less, unless the user directs; (5) the tier floor rule: scoping never replaces T3 for a codegen/MC/SMT/generated-output change (the bridges force it explicitly); (6) the scheduled full run convention (independent of any change - catches environment regressions like the recurring puppeteer gap that scoped runs cannot see); (7) worked examples with REAL measured numbers: doc-only change -> docs_md + dev_docs + info_format parity (~3 min); one example spec -> corpus suites + its leg + generated-code module (~5-8 min); diagram plugin fix -> 9 tests (~10 s); validator tweak -> 181 tests / 12 suites, no example_projects, no SMT (~4 min); backend FSM lowering -> 160 tests + filtered legs + generated-code (~15-20 min, still large - correctly so). Rationale: user note 2a - this is where the "details" that PROTOCOL.md section 6 points to live; full matrix only when really needed. Exit: every worked example's command list matches what `test-scope` actually emits on the corresponding fixture diff. |
| 6. | SKILL.md deep-refactoring data-sync algorithm | `dev_tools/SKILL.md` (change: new section "Deep refactoring - per-operation data sync") | The discipline for multi-operation refactorings (the Phase 11 class of work): do NOT keep cross-references incrementally consistent piecemeal (error-prone - many half-done states juggled at once) and do NOT defer everything to one giant end-of-refactor sync (too big to verify, high risk of a silent mess). Instead, after EACH atomic refactoring operation issue ONE comprehensive multi-dimensional sync as a verifiable checkpoint, then commit the operation + its sync together. The per-operation command sequences: RENAME - `rfs-dev edit-rename old new` -> `rfs-dev inventory update/remove+add` for the renamed rows -> `rfs-dev sync-check` + `sync-fix` (docs<->source pointers) -> `rfs-dev test-scope --check` (tests<->sources scope still covered) -> `rfs-dev inventory audit` (must print EXACT). MOVE - `rfs-dev edit-move from to` -> same four sync steps. SPLIT - create the new file(s) -> `inventory add` every moved item under its new id -> `sync-check`/`sync-fix` -> `test-scope --check` -> `audit`. DELETE - `inventory remove` every vanished item -> `sync-check`/`sync-fix` (dangling doc pointers die here) -> `test-scope --check` (orphaned tests surface here) -> `audit`. A checkpoint is DONE only when all four dimensions are clean; if any dimension reports problems, fix them BEFORE the next operation - never carry staleness forward. Rationale: user note 2b - slower than plowing through, but every checkpoint is clean and auditable and an error is caught while the operation's context is still fresh; this is the docs<->source same-commit rule (PROTOCOL.md section 5) extended to ALL data dimensions at refactoring granularity. Exit: the four sequences are copy-paste executable; a dry-run walkthrough of a fixture rename/move/split/delete reaches a clean checkpoint at each step. |
| 7. | BUILD.md T0-T3 tiered matrix + START.md update | `BUILD.md` (change: section 5 rewritten as the T0-T3 tier table with required-tier rules + the scheduled-full-run convention; section 3 gains a one-line pointer to the tiers); `START.md` (change: the task->read/do/verify table's Verify column points at `rfs-dev test-scope` + the tiers; workflow rule 6 updated from "keep cargo test/clippy/fmt green" to "run the tier your change owes (BUILD.md section 5) - T0 always, scope with test-scope") | The tier table (T0 build/fmt/clippy/lib ~1-2 min EVERY change; T1 scoped selection - the default for small changes; T2 full root + workspace - global verdict / bridge-table change / phase close-out; T3 + smt + generated-code + fuzz smoke - codegen/MC/SMT/generated-output changes, close-out, scheduled run) with the floor rule stated verbatim. Rationale: Proposal B's documentation half - replaces "always the full matrix" with explicit required tiers; PROTOCOL.md section 6 (task 4) states the rule exists, BUILD.md section 5 IS the table a session consults. Exit: docs_md_test green; every old section-5 checklist row is preserved inside some tier (nothing dropped - the tiers reorganize, they do not remove). |
| 8. | Persistent content-addressed artifact cache | `tests/common/artifact_cache.rs` (new); `tests/common/mod.rs` (change: `pub mod artifact_cache`); `tests/backend_parity_test.rs` (change: replace the in-memory `cached_binary` with the persistent cache); `tests/prod_parity_test.rs` (change: adopt); `tests/example_projects_test.rs` (change: build dirs keyed by the cache); `docs/llm/TEST_STRUCTURE.md` (change: rows for the new helper fns) | A content-addressed cache under `target/rfs_artifact_cache/`: key = SHA-256 over (spec bytes, codegen command, backend, relevant BackendOptions, and the rfs binary's line-1 stamp - toolchain version + spec-hash machinery from D-P6-3, so a REBUILT TOOLCHAIN invalidates everything); value = the compiled binary / built project tree. One shared helper in `tests/common/` replaces each suite's private per-process cache (today `backend_parity_test::cached_binary` is a HashMap lost between runs - every `cargo test` re-pays all compilation). A `cache-clean` path (delete the dir) for manual resets. Rationale: Proposal C - orthogonal to scoping and multiplicative with it: after the first full run, a doc-only or validator change re-runs example_projects in seconds for the 66 untouched legs; scoped selection + cached artifacts = the small subset at near-zero compile cost. Exit: two consecutive runs of backend_parity_test - the second shows cache hits (no rustc/gcc invocations for unchanged specs); rebuilding rfs invalidates the cache (second run recompiles). |
| 9. | Per-leg filtering + long-pole splits | `tests/ref_mc_smt_test.rs` (change: split `task8d_trigger_pass` - the bounded 200k-state twin stays in-tier; the full pass-complete bit<8> leg runs only when `RFS_RUN_FULL_SMT=1`, which T3/close-out sets); `tests/docs_md_test.rs` (change: `RFS_DOCS_MD_ONLY=<path>` restricts the walk to changed files, default all - cross-file link resolution unchanged); `docs/llm/TEST_STRUCTURE.md` (change: rows for the split test fns) | Per-leg filtering of example_projects_test needs NO code change - its 67 legs are already independent `#[test]` fns and cargo's name filter does the job; task 2's data rules make `test-scope` EMIT `cargo test --test example_projects_test <leg-name>` when only some example projects changed. The long poles get direct fixes: the ~990 s SMT pass-complete leg is a soundness proof, not a regression test - it moves to T3-only (env-gated; the bounded twin keeps in-tier coverage), and docs_md_test's 2m41s full-tree parse scopes to changed .md files at T1 (full tree stays at T2/T3). Rationale: Proposals D + E - attack the measured time sinks directly; no test semantic weakens (the full SMT leg still runs at every close-out and scheduled run; docs_md still parses everything at T2+). Exit: with `RFS_RUN_FULL_SMT` unset the SMT suite runs its bounded legs in seconds and the full leg skips with a note (skip-never-fail preserved); setting it runs the full leg to pass-complete; docs_md with `RFS_DOCS_MD_ONLY` on one file parses only that file's links. |
| 10. | Close-out: measured baseline re-pin + status | `docs/roadmap/phase_19/PHASE_19_STATUS.md` (new); `TASKS.md` (change: append); `docs/roadmap/CURRENT_STATE.md` (change: phase-19 row -> COMPLETE + header date); `BUILD.md` (change: section 3 expected-results re-pinned with caching on - per-suite times + the tier table's measured costs); `TEST_EFFECTIVENESS_RESEARCH.md` (change: timing table gains the after-state column); `START.md` (change: test-count rows if shifted) | Run the FULL matrix (T3 - this close-out owes it regardless of scoping): root/workspace/smt/generated-code at or above the Phase 18 floor (754/906/815/967/1825), clippy at baseline, fmt clean, rfs-dev suite green incl. all test-scope tests, inventory audit EXACT. Re-measure every suite with the cache warm and record before/after in the status report + the research doc. Write PHASE_19_STATUS.md per FORMATTING.md section 4; sync every state record; commit. Rationale: the phase exits only on a fully green matrix AND an honest re-pinned baseline - the numbers that justify the tiers must be measured, not projected. |

## Plan corrections (during execution)

| # | Task | Correction type | Description + rationale |
|---|------|-----------------|--------------------------|
| 6.1 | 6 (action 6.1 walkthrough) | change | the four per-operation sequences needed verified additions the plan omitted: (a) `git add -A` BEFORE `test-scope --check` - untracked new files are invisible to the diff-based check (verify-edges skipped the freshly created file until staged); (b) MOVE additionally needs a manual rewrite of inline fully-qualified call sites + the manifest line swap - edit-move rewrites the module declaration and use-tree imports only, and T0's `clippy --all-targets` names every survivor as E0433 (real RFS tests use both import styles); (c) RENAME's docs<->source dimension is a MANUAL doc rewrite - sync-fix --map is path-only, a `path::old=path::new` map matches nothing ("no stale references match the given mappings"); (d) item removal (edit-replace-item with an empty --new-from, or a manual delete) can leave fmt residue that T0's `fmt --check` catches - run `cargo fmt` before the checkpoint. The section cites the verified sequences; PHASE_19_TASK_6.md's Context is updated to match. |
| 6a | 3 (sync-fix) | new | sync-fix defect found by the task-6 walkthrough: the replacement pattern `format!("`{span}")` omits the CLOSING backtick, so every rewritten span ends double-backticked (`` `new::item`` ``). sync-check and the committed sync test are both blind to it (the corrupted span still parses as a code span containing the correct reference), and on a multi-reference line the broken pairing pushes SUBSEQUENT references out of code-span status, making them invisible to sync-check's doc->code direction (verified: a stale `src/two.rs::gamma_fn` went unflagged while a control `nope_fn` in a well-formed span was flagged). New task file PHASE_19_TASK_6A.md: the one-character pattern fix + test strengthening (assert no doubled backticks in rewritten output) + a multi-reference-line fixture. |
| 8.1 | 8 (cache key) | change | the line-1 stamp's version component is `env!("CARGO_PKG_VERSION")` - frozen at 1.0.0 since Phase 6, so rebuilding rfs does NOT change the stamp; hashing it alone cannot meet the mandatory rebuild->miss exit criterion. Two key components added beyond the task's specified set: a source-tree BUILD FINGERPRINT (SHA-256 over every file under src/ + Cargo.toml + .cargo/config.toml - sensitive to any source change, committed or not; a git-HEAD marker would miss uncommitted edits and could serve a stale artifact) and the COMPILER VERSION string (rustc --version / first line of gcc --version, resolved as the suites resolve their compilers - a toolchain change must miss). The stamp stays in the key as specified. Verified at the checkpoint: source change + rebuild -> 120/120 MISS; revert + rebuild -> 120/120 HIT. |
| 8.2 | 8 (example_projects adoption) | change | adoption in example_projects_test is VACUOUS: none of its 67 legs compiles generated artifacts inside the test fn - every compilation is script-internal (run.sh scripts, the c_sync_handler Makefiles), rfs-subprocess-internal (`rfs test`/`rfs codegen` invoke the compilers themselves), or a nested cargo build (cargo's own cache). Per the task's own escape clause ("record which legs are script-internal compilations ... and leave them"), the legs are recorded in the status file + TASKS.md entry and left untouched. The cache benefits backend_parity_test + prod_parity_test (and any future in-process compile leg). |

## Other information

- The research prototype (throwaway python, not committed) already validated the
  reverse-closure algorithm, the runnable/helper split (1262 of 1346 test rows
  runnable), and the file->command mapping rules - task 1 ports that logic to
  Rust against the real inventories; expect the fixture-based integration suite
  to be the primary development feedback loop (fast) with spot-checks against
  the real tree (the c/fsm.rs -> 160 and mermaid -> 9 scenarios are the
  acceptance references).
- `dev_tools` dependencies stay syn + pulldown-cmark + regex (no new deps):
  git-diff parsing is `git diff --name-only`/`--unified=0` via std::process
  (the "version control -> git" no-tool rule), line-range-to-item mapping reuses
  edit.rs's syn extraction, and the bridge tables are plain JSON parsed by the
  existing hand-rolled `src/json/json_rw.rs`... NO - dev_tools is a separate
  crate; it parses the two small JSON data files with its own minimal reader or
  line-based TSV instead (prefer TSV: trivially diff-friendly, no parser needed).
  Decision at implementation: TSV for both bridge tables unless a field needs
  nesting.
- The scheduled full run (task 7's convention) is a SCRIPT + a TASKS.md entry,
  not CI infrastructure: `scripts/full_matrix.sh` runs T3 end-to-end (with the
  puppeteer symlink precondition) and is invoked at close-outs and on a manual
  schedule; its existence is documented in BUILD.md section 5.
- Watch item for task 8: the cache key MUST include the rfs binary stamp - a
  stale-cache false positive (serving an artifact built by an older rfs) would
  silently break byte-parity pins. The invalidation test (rebuild rfs -> cache
  miss) is mandatory, not optional.
- Watch item for task 9: env-gated tests must SKIP WITH A NOTE when the env var
  is unset (the availability-gated pattern in `tests/common/toolchain.rs`),
  never fail - and the skip note must name the var, so a T1 run visibly explains
  what it did not check.

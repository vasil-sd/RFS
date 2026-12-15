# Phase 19 - Implementation status

> Written once when all exit criteria of `PHASE_19.md` are reached. Not rewritten
> afterwards; later fixes go into `TASKS.md` entries and follow-up phase plans.

## Added source files

| Name | Description |
|---|---|
| `dev_tools/src/test_scope.rs` | The seventh rfs-dev tool: reverse Depends closure over both structure inventories -> runnable tests -> cargo commands, bridged by the two committed tables; rationale table + GLOBAL CHANGE verdict; verbs --base/--files/--symbol/--strict/--json/--dump-reverse (tasks 1-2) and --check/--debt/--verify-edges (task 3); registry sync machinery (dispatch_map_drift / data_rules_drift / discover_walker_constants) that machine-checks both bridges against the live registries in T0 |
| `tests/common/artifact_cache.rs` | Persistent content-addressed cache under target/rfs_artifact_cache/ (task 8): key = spec bytes + command + backend + byte-affecting BackendOptions + rfs line-1 stamp + source-tree build fingerprint + compiler version (correction 8.1 - the frozen CARGO_PKG_VERSION stamp alone could not prove rebuild->miss); atomic-rename race safety; .meta sidecars; clean(); RFS_ARTIFACT_CACHE_LOG=1; 8 inline tests that ride along in every binary that includes tests/common |
| `dev_tools/data/dispatch_map.tsv` | The dispatch bridge (task 2): 36 rows - 3 codegen roots x 8 backend files, 8 CLI subcommand roots -> command modules, the diagram command fn -> mod.rs + 4 plugin files; strictly sorted; machine-checked by the dispatch-map sync test |
| `dev_tools/data/data_rules.tsv` | The data rules (task 2, extended by task 9): pattern -> suite mappings for the corpus-driven walkers (examples/valid x7 suites + generated-code module filter, examples/invalid x2, crates/examples/<proj> per-leg filter + the two member-crate rows task 9 added, training x2, docs x2, DESIGN.md); machine-checked by the data-rules sync test |
| `scripts/full_matrix.sh` | The scheduled full run (task 7): activation preamble + puppeteer symlink precondition + T0-T3 end-to-end with per-suite timing to target/full_matrix.log; exports RFS_RUN_FULL_SMT=1 for the smt suites (task 9); exit nonzero on the first failing suite |
| `dev_tools/tests/test_scope_test.rs` + `dev_tools/tests/fixtures/test_scope/` | The test-scope integration suite (27 tests) over a committed synthetic mini-repo: byte-pinned outputs for every seed mode, the global verdict, bridge application, --check/--debt/--verify-edges, and the negative controls proving a wrong edge / missing bridge is caught (tasks 1-3) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/main.rs` | changed | test-scope dispatch + help text (task 1); warning channel to stderr (task 2) |
| `dev_tools/src/lib.rs` | changed | pub mod test_scope export (task 1) |
| `dev_tools/src/context.rs` | changed | LATENT BUG REPAIRED (task 1): parse_inventory_doc silently dropped ~600 TEST_STRUCTURE rows after a stray in-table blank line - the audit parser tolerated it, this one did not; now blank-line-tolerant + regression test |
| `dev_tools/src/sync.rs` | changed | sync-fix backtick-pattern fix (task 6a): search the fully backticked span so the replace swaps both delimiters (the old pattern left a double-backtick that blinded sync-check to later refs on the same line) |
| `tests/backend_parity_test.rs` | changed | adopted the persistent artifact cache (task 8) - replaced the in-process HashMap; warm runs 53s -> 3.4s |
| `tests/prod_parity_test.rs` | changed | adopted the persistent artifact cache (task 8); warm runs ~2s -> 0.22s |
| `tests/common/prod_driver.rs` | changed | standard_options helper extracted for the cache key (task 8) |
| `tests/ref_mc_smt_test.rs` | changed | the SMT long-pole split (task 9): task8d_trigger_pass -> _full (env-gated RFS_RUN_FULL_SMT=1, skip-with-note) + new _bounded in-tier twin (parity legs only - correction 9.1: a capped exact-ref run explores the whole 131073-state graph regardless of cap, measured 942s at the specified 200k cap) |
| `tests/docs_md_test.rs` | changed | RFS_DOCS_MD_ONLY=<path> per-file filter in collect_docs (task 9); both vacuity guards relaxed under an active filter only; unfiltered behavior byte-identical |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/roadmap/PROTOCOL.md` | changed | new section 6 "Testing scopes and verification" (scopes exist, the scope is determined by rfs-dev test-scope, the full matrix mandatory only in four closed cases - details referenced to SKILL.md) + section-5 src<->test same-commit extension (task 4) |
| `dev_tools/SKILL.md` | changed | CLI reference entry for test-scope (tasks 1-3); "Test execution - when and what to run" - the tiered decision procedure with five worked examples on measured numbers (task 5); "Deep refactoring - per-operation data sync" - the three-strategy comparison, four dimensions, checkpoint-done rule, four verified per-operation sequences (task 6); sync-fix artifact note dropped (task 6a) |
| `BUILD.md` | changed | section 5 rewritten as the T0-T3 tier table with required-tier rules + floor rule + scheduled-run convention, every old bullet preserved or subsumed (task 7); T3 line gains RFS_RUN_FULL_SMT=1 + the bounded/full split note (task 9); section 3 re-pinned at this close-out (898/1108/976/1186/1825 with per-suite counts and steady-state times) |
| `START.md` | changed | task-table Verify column + workflow rule 6 + section 7 routed through the tiers (task 7); known-good baseline row re-pinned at this close-out |
| `docs/user/PROPERTIES.md` | changed | five-surface-parity pointer updated for the task8d_trigger_pass rename (task 9) |
| `docs/llm/TEST_STRUCTURE.md` | changed | inventory rows for every new fn/type across tasks 1-3, 6a, 8, 9 (same-commit discipline; audit EXACT at every checkpoint) - TEST 1317 fns / 35 types -> 1349 / 36 |
| `TEST_EFFECTIVENESS_RESEARCH.md` | changed | section-1 timing table gains the measured after-state column (this close-out) |
| `docs/roadmap/CURRENT_STATE.md` | changed | phase-19 row PLANNED -> COMPLETE + header date (this close-out) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| none | - | no examples, training sets, or build-file changes - the plan's "where applicable" check: this phase changes no language surface |

## Changed functionality
- The verification PROCESS (no rfs toolchain behavior changed - that distinction is
  the phase's safety argument): a change now owes exactly one tier DETERMINED by
  `rfs-dev test-scope` + the change class, instead of the flat full-matrix minimum.
- Deep refactoring now carries a binding per-operation checkpoint discipline
  (inventories + docs<->source + tests<->sources scope + T0, all four clean before
  the next operation) instead of ad-hoc incremental or end-of-refactor mega-syncs.

## Removed functionality
- None. The SMT full pass-complete leg and the full docs walk still run - at T3 /
  close-out / the scheduled run (env-gated skips with notes, never silent).

## New functionality
- `rfs-dev test-scope` - diff -> minimal related test set: reverse Depends closure
  over both inventories, dispatch + data bridges (conservative default, --strict
  opt-out), rationale table, GLOBAL CHANGE verdict, --check sync gate (warning,
  never failure), --debt coverage report, --verify-edges edge-correctness cross-check.
- Two finite machine-checked bridge tables with registry sync tests (a registry
  change that desynchronizes a bridge fails T0).
- Persistent content-addressed artifact cache (tests/common) adopted by the parity
  suites - invalidated by any source change or compiler change; unchanged legs cost
  a hash lookup, not a recompile.
- Per-leg filtering of example_projects_test driven by the data rules (no test-code
  change - cargo's name filter + the rule's emitted leg name).
- Two env-gated skips with notes naming the var + the tier that runs the check:
  RFS_RUN_FULL_SMT (the ~990 s SMT soundness leg) and RFS_DOCS_MD_ONLY (the docs
  walk scoped to changed files at T1).
- The T0-T3 tiered checklist (BUILD.md section 5) + the scheduled full run
  convention (scripts/full_matrix.sh).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/test_scope_test.rs` (+ fixtures) | new | 27 integration tests: byte-pinned scope outputs, global verdict, bridges, --check/--debt/--verify-edges, negative controls (wrong edge / missing bridge caught) |
| `dev_tools/src/test_scope.rs` unit tests | new | 30 lib unit tests (pattern matcher, TSV loader, reverse index, command mapping, drift detectors) - dev_tools lib 52 -> 82 |
| `tests/common/artifact_cache.rs` inline tests | new | 8 tests (key sensitivity/stability, hit/miss + .meta sidecars, parallel-miss race, clean, stamp-in-key) - compiled into every binary that includes tests/common (+144 root / +160 smt) |
| `tests/ref_mc_smt_test.rs::task8d_trigger_pass` | changed | renamed _full (env-gated) + new _bounded twin (net +1 under --features smt) |
| `dev_tools/tests/sync_test.rs` | changed | strengthened: no-double-backtick assertion, two-reference fixture line, blindness negative control (task 6a) |

## Tests run status

| Name | Status |
|---|---|
| T0 build / fmt --check / clippy --all-targets / test --lib (360) | OK (clippy 95 warning lines - all pre-existing, zero in this phase's files) |
| T2 root `cargo test` (898) | OK in 3020 s |
| T2 `cargo test --workspace` (1108) | OK in 3087 s |
| T3 `cargo test --features smt` with RFS_RUN_FULL_SMT=1 (976) | OK in 4055 s (ref_mc_smt_test 1012 s incl. the full leg to pass-complete) |
| T3 `cargo test --workspace --features smt` (1186) | OK in 4041 s |
| T3 `cargo test-generated-code` (1825 / 208 modules) | OK in 5 s warm (the 1825 tests themselves: 0.04 s) |
| T3 bounded toolchain-fuzz smoke | SKIPPED - nightly + clang absent in this sandbox (availability-gated by design, never a failure) |
| ref_mc_smt_test with RFS_RUN_FULL_SMT unset (56) | OK in 428 s (the full leg skips with its note - the bounded-tier cost) |
| docs_md_test unfiltered (5) / filtered-on-one-file | OK 163 s / 0.6 s |
| backend_parity_test warm (20) / prod_parity_test warm (9) | OK 3.4 s / 0.22 s (before the phase: 53 s / ~2 s) |
| rfs-dev suite (166: lib 82 + main 5 + integration 79) | OK |
| `rfs-dev inventory audit` | EXACT - SRC 1175 fns / 228 types, TEST 1349 fns / 36 types, zero per-file diffs |
| `rfs-dev sync-check` | clean (exit 0) |

Count arithmetic vs the Phase 18 floor (every delta accounted): root 754 -> 898
(+144 = the 8 artifact_cache tests x the 18 common-including binaries in a plain
run); workspace 906 -> 1108 (+144 cache + 58 dev_tools growth: lib-side 56 -> 87,
integration 52 -> 79 incl. the new test_scope_test 27 + dispatch_test 3 + sync 1);
smt root 815 -> 976 (+160 = cache x all 20 common-including binaries + 1 net SMT
split); smt workspace 967 -> 1186 (+160 + 1 + 58); generated-code 1825 EXACT. No
rfs functional test was added or removed - the floors hold by construction.

## Found problems/issues/mismatches
- The specified bounded twin (task 9, action 9.2) was unachievable as written: the
  measured post-fix graph is 131073 states, which closes under ANY sub-500k cap, so
  a capped exact-ref run explores the whole graph regardless of the cap (measured:
  200k soft cap -> pass-complete in 942 s, not seconds). Corrected per plan
  correction 9.1 - the twin keeps only the bounded SMT + monitor parity legs (1.12 s);
  the soundness proof lives solely in _full at T3.
- Data-rule drift found by task 9's systematic check: async_handler (zero example_
  projects legs -> silent skip of its owed crate tests) and sync_handler (substring
  over-selecting c_sync_handler's C legs). Fixed with two explicit rows in the same
  commit; the merged-semantics residue (the generic rule still fires a zero-leg /
  over-selecting filter alongside the correct one) is conservative and recorded.
- BUILD.md section 3's per-suite breakdown was stale since before Phase 18 (only the
  totals were re-pinned at that close-out: "root row 612 -> 754"). This close-out
  re-pins both totals and per-suite counts to measured values.
- The clippy baseline drifted 87 -> 95 warning lines through Phase 19 tasks 1-8
  (artifact_cache.rs +5, test_scope.rs patterns); zero new from any single task's
  changed files - the "at baseline" convention holds per-task.
- Stale example-count descriptions predate this phase: the suite parentheticals in
  BUILD.md section 3 still say "50-example sweep" / "all 13 invalid examples" while
  the tree carries 60 valid + 30 invalid specs (the Phase 18 corpus expansion). The
  suites directory-walk, so they cover everything; only the descriptive text is
  stale. Left as-is (historical suite descriptions - the same treatment the Phase 18
  close-out gave them); START.md's baseline paragraph now states the true 60/30.
- Tasks 6/6a/7 had been committed without their status files or TASKS.md entries
  (protocol steps m/p skipped). Status files back-filled 2026-12-15 from their
  commits (85efff3); the three TASKS.md entries remain absent - recorded here rather
  than fabricating retroactive entries.

## Other important findings/information
- Steady-state costs the tiers now quote (warm cache, this machine): a doc-only T1
  change with RFS_DOCS_MD_ONLY = 26 s end-to-end (measured demo; the unfiltered
  docs_md walk alone is 163 s); a single valid-spec T1 change = 54 s (7 corpus suites
  + filtered generated-code module); a diagram-plugin touch = 8 s (exactly the 9-test
  scope). Vs ~48 min for the full root matrix. The projections in SKILL.md's worked
  examples (~3 min / ~5-8 min / ~10 s) were written against pre-phase timings; the
  cache + filters beat them - recorded as positive deltas, not papered over.
- example_projects_test remains the single biggest time sink (2470 s of the 3020 s
  root run, 85%) - its legs compile script-internally, which the artifact cache
  cannot wrap (correction 8.2). Per-leg filtering is the mitigation; a capture-
  fingerprint skip was explicitly declined (non-goal) as weakening the run.sh
  exit-0 guarantee.
- The SMT suite's non-full-leg remainder is 428 s, not the "seconds" the research
  doc projected - the multi-bound five-surface parity tests dominate. The split
  still saves ~9.5 min per sub-T3 invocation (999 s -> 428 s).
- full_matrix.sh's fuzz smoke is availability-gated (nightly + clang); this sandbox
  has neither, so the scheduled run skips it with a note - the T3 fuzz obligation
  remains documented in BUILD.md section 6 for machines that have the tools.

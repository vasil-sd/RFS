# Phase 19: Testing effectiveness - scoped verification and data-sync discipline

## Goal
Make the cost of verifying a change proportional to the size of the change.
Today every change - including a one-line doc fix - owes the full test matrix
(~1.5-2 h warm, dominated by a 41-minute example suite and two ~17-minute SMT
invocations). This phase builds the sources<->tests map into `rfs-dev` (a new
`test-scope` tool), introduces explicit testing scopes (tiers T0-T3) stated in
`PROTOCOL.md` with the algorithms in `dev_tools/SKILL.md`, adds a persistent
artifact cache and per-leg filtering to crush the two biggest time sinks, and
codifies the deep-refactoring data-sync discipline (a comprehensive multi-
dimensional sync after every atomic refactoring operation). No test semantics,
pins, or gates change - only WHEN and HOW MUCH of the existing suite runs.

## Scope
- A new seventh `rfs-dev` tool, `test-scope`: computes the minimal related test
  set for a git diff (or explicit file/symbol list) via a reverse closure over
  the structure inventories' Depends columns, bridged across dynamic-dispatch
  boundaries (codegen registry, CLI dispatch, diagram plugins) and data-
driven suites (corpus/training/docs walkers), with a conservative default, a
  global-change verdict, and an explainable rationale table.
- Two finite, machine-checked bridge tables (dispatch map + data rules), each
  gated by a sync test against the real registry source (the `info_format`
  pattern).
- A tiered verification matrix T0-T3 that replaces "always the full matrix":
  T0 (build/fmt/clippy/lib) for every change; T1 (scoped integration suites)
  for small changes; T2/T3 (full root/workspace/SMT/generated-code) reserved
  for global changes, phase close-outs, and scheduled runs.
- `PROTOCOL.md` gains an explicit testing-scope section: different testing
  scopes exist, the scope is determined by `rfs-dev test-scope`, the full
  matrix is mandatory only in the stated cases - with details referenced to
  `dev_tools/SKILL.md`.
- `dev_tools/SKILL.md` gains two detailed algorithms: (a) the test-execution
  decision procedure (when/what to run, full matrix only when really needed),
  and (b) the deep-refactoring data-sync discipline - after EVERY atomic
  refactoring operation (file split, move, rename, deletion) issue a
  comprehensive multi-dimensional sync (inventories + docs<->source +
  tests<->sources scope) as one verifiable checkpoint, instead of ad-hoc
  incremental syncing or one giant end-of-refactor sync.
- A persistent content-addressed artifact cache for generated-code binaries
  (shared `tests/common` helper), invalidated by the line-1 spec-hash stamp,
  so unchanged example legs and parity artifacts cost a hash lookup instead of
  a recompile on every run.
- Per-leg filtering of `example_projects_test` (67 independent `#[test]` fns)
  driven by the data rules, plus long-pole splits: the ~990 s SMT pass-complete
  leg moves to T3-only (its bounded twin stays in-tier) and `docs_md_test`
gains a per-file filter.
- A src<->test change-sync gate (`test-scope --check` warning + `--debt`
  coverage report) completing the docs<->source sync analogy, with a
  PROTOCOL.md section-5 extension and negative-control fixtures for the scope
  computation itself.
- A measured baseline re-pin: every suite re-timed with caching on; BUILD.md
  section 3's expected-results table and the research document's timing table
  updated; before/after recorded in the phase status report.

## The testing scopes (T0-T3)

| Tier | Content | Required when |
|---|---|---|
| T0 | `cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib` | EVERY change (the universal row) |
| T1 | T0 + the `rfs-dev test-scope` selection (scoped integration suites) | any src/ or data-file change - the default for small changes |
| T2 | full root `cargo test` + `--workspace` | a global-change verdict (parser/validator-root/IR wire format); any change to a bridge table or data rule; phase close-out |
| T3 | T2 + `--features smt` + `cargo test-generated-code` + bounded fuzz smoke | codegen/MC/SMT changes; generated-output changes; phase close-out; the scheduled full run |

The tier is a FLOOR: scoping never replaces T3 for a codegen change - the
global-change verdict and the bridge tables force the higher tier explicitly.
A scheduled full run (independent of any change) catches environment
regressions that scoped runs cannot see (the recurring mmdc/puppeteer gap is
the standing example).

## The deep-refactoring data-sync discipline

During a deep refactoring (file splits, moves, renames, deletions), do NOT keep
cross-references incrementally consistent piecemeal (error-prone - many half-
done states juggled at once) and do NOT defer everything to one giant end-of-
refactor sync (too big to verify, high risk of a silent mess). Instead: after
EACH atomic refactoring operation, issue ONE comprehensive multi-dimensional
data sync as a verifiable checkpoint - the structure inventories (`rfs-dev
inventory` add/update/remove + `audit`), the docs<->source pointers (`sync-
check`/`sync-fix`), and the tests<->sources scope (`test-scope --check`). This
is slower than plowing through and syncing once, but every checkpoint is clean
and auditable, and an error is caught while the operation's context is still
fresh. The exact per-operation command sequence (rename / move / split /
delete) is specified in `dev_tools/SKILL.md`.

## Deliverables
- `dev_tools/src/test_scope.rs` (+ dispatch in `main.rs`, lib export) - the
  `test-scope` tool with `--base`/`--files`/`--symbol`/`--strict`/`--json`/
  `--dump-reverse`/`--check`/`--debt`.
- The two bridge tables (dispatch map + data rules) as committed data, each
  with a sync test against the real registry source.
- `dev_tools/tests/test_scope_test.rs` - integration suite + committed fixtures
  (incl. negative controls proving a wrong edge / missing bridge is caught).
- `docs/roadmap/PROTOCOL.md` - new testing-scope section (scopes exist, how the
  scope is determined, when the full matrix is mandatory; details ->
  `dev_tools/SKILL.md`) + section-5 extension for the src<->test same-commit
  rule.
- `dev_tools/SKILL.md` - the test-execution algorithm (change class -> tier ->
  scoped suites, full matrix only when really needed) and the deep-refactoring
  data-sync algorithm (per-operation comprehensive sync command sequences).
- `BUILD.md` section 5 rewritten as T0-T3 with required-tier rules; section 3
  expected-results re-pinned after caching; `START.md` task table + workflow
  rules updated.
- `tests/common/artifact_cache.rs` - the shared persistent content-addressed
  cache; adopted by `backend_parity_test`, `prod_parity_test`,
  `example_projects_test`.
- Per-leg filtering in `example_projects_test` (data-rule driven); the ~990 s
  SMT pass-complete leg split to T3-only with its bounded twin kept in-tier;
  `docs_md_test` per-file filter.
- `TEST_EFFECTIVENESS_RESEARCH.md` timing table updated with the measured
  after-state; `PHASE_19_STATUS.md` recording before/after.

## Exit criteria
- [ ] `rfs-dev test-scope` computes a correct, explainable minimal test set for
      a diff: reverse closure over both inventories + dispatch/data bridges +
      global-change verdict; conservative by default; `--strict`, `--json`,
      `--dump-reverse`, `--check`, `--debt` all work.
- [ ] Both bridge tables are machine-checked by sync tests against the real
      registries (a registry change that desynchronizes a bridge fails T0).
- [ ] `PROTOCOL.md` explicitly states that different testing scopes exist, how
      the scope is determined (`rfs-dev test-scope`), and when the full matrix
      is mandatory - with details referenced to `dev_tools/SKILL.md`.
- [ ] `dev_tools/SKILL.md` contains the detailed test-execution algorithm (when/
      what to run; full matrix only when really needed) AND the deep-
      refactoring data-sync algorithm (comprehensive multi-dimensional sync
      after every atomic split/move/rename/delete, with per-operation command
      sequences).
- [ ] `BUILD.md` section 5 is the T0-T3 tiered matrix with required-tier rules;
      `START.md` task table + workflow rules point at it.
- [ ] The persistent artifact cache is adopted by the parity/example suites and
      invalidated by the line-1 spec-hash stamp (a rebuilt toolchain invalidates
      everything); unchanged legs cost a hash lookup, not a recompile.
- [ ] `example_projects_test` supports per-leg filtering driven by the data
      rules; the ~990 s SMT pass-complete leg runs only at T3 (bounded twin
      stays in-tier); `docs_md_test` supports a per-file filter.
- [ ] `test-scope --check` warns when a src change's scope was neither updated
      nor run; `--debt` reports per-file reachable-test counts (using the
      bridged graph); negative-control fixtures prove a wrong edge / missing
      bridge is caught.
- [ ] Every suite re-timed with caching on; BUILD.md section 3 + the research
      doc's timing table updated; before/after recorded in PHASE_19_STATUS.md.
- [ ] Full verification matrix green at close-out (T3): root/workspace/smt/
      generated-code counts at or above the Phase 18 floor (754/906/815/967/
      1825), clippy at baseline, fmt clean, `rfs-dev` suite green incl. the new
      `test-scope` tests, inventory audit EXACT.

## Non-goals
- No test-semantic changes: no pin weakened, no gate removed, no test skipped
  by default. The generated-code byte-identity contract, parity pins, and
  capture pins run exactly as today - just not on every change.
- No new test framework or runner (cargo-nextest is noted as optional for
  timing reports but not required).
- No CI infrastructure: the scheduled full run is a convention + a script, not
  a new system.
- No language/IR/codegen/MC functionality change - this is a tooling and
  process phase; the `rfs` toolchain's observable behavior is untouched.
- No weakening of the availability-gated skip-never-fail semantics (real tools,
  z3, nightly) inside any tier.

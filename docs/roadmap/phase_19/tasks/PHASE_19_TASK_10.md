# Phase 19, Task 10 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Close out Phase 19: run the FULL matrix (T3 - this close-out owes it regardless of
scoping, per PROTOCOL.md section 6's mandatory cases), re-measure every suite with
the artifact cache warm and record the before/after, write PHASE_19_STATUS.md per
FORMATTING.md section 4, sync every state record (CURRENT_STATE.md, BUILD.md
section 3, the research doc's timing table, START.md counts if shifted), and commit
per FORMATTING.md section 7. The phase exits only on a fully green matrix AND an
honest re-pinned baseline - the numbers that justify the tiers must be measured,
not projected.

## Context

- **The Phase 18 floor (the close-out bar).** Root `cargo test` 754/0; `--workspace`
  906/0; `--features smt` 815 root / 967 workspace (z3 env per TOOLCHAIN.md section
  5.2); `cargo test-generated-code` 1825/208 modules; docs_md_test 5/5; dev_docs_
  test 9/9; inventory audit EXACT (SRC 1175 fns / 228 types, TEST 1317 fns / 35
  types - these counts GROW in this phase: every task added inventory rows, so the
  close-out audit must print EXACT at the NEW higher counts, not the Phase 18
  ones); fmt clean; clippy at baseline (87 lines - new dev_tools code must add zero
  new warnings, the Phase 12 convention). The rfs-dev suite count grows from 104/108
  (the two recorded baselines) by this phase's new test fns - record the exact new
  count.
- **What this phase changed that the matrix must absorb.** New: dev_tools/src/
  test_scope.rs + its integration suite + fixtures + two data TSVs; tests/common/
  artifact_cache.rs adopted by three suites; the SMT split (one test renamed + one
  added - the smt suite count moves by +1 net, and the full leg runs only because
  the close-out sets RFS_RUN_FULL_SMT=1); the docs_md filter (unfiltered behavior
  unchanged - the 5/5 count holds). Changed: BUILD.md section 5 (tiers), START.md
  (task table + rule 6), PROTOCOL.md (section 6 + section-5 paragraph), SKILL.md
  (CLI reference + two algorithm sections), CURRENT_STATE.md (phase-19 row),
  TEST_EFFECTIVENESS_RESEARCH.md (section 11 alignment - already done at planning;
  the timing table update lands here). No rfs toolchain source, example, or
  training change - the 754/906/1825 functional counts must hold EXACTLY (any move
  is a regression to chase, not a re-pin).
- **The re-measurement protocol.** With the cache WARM (run each adopted suite
  twice; time the second run - that is the steady-state cost the tiers quote),
  measure: every root suite's wall time; the SMT suites with RFS_RUN_FULL_SMT=1
  (the close-out owes the full leg) and note the bounded-only time separately;
  docs_md unfiltered AND filtered-on-one-file; test-generated-code warm. Compare
  against the research doc's section-1 table (the before-state, measured 2026-12-
  13 pre-phase). The after-state goes into: BUILD.md section 3 (per-suite expected
  results gain their steady-state times where the table carries them), TEST_
  EFFECTIVENESS_RESEARCH.md's timing table (an after-state column), and PHASE_19_
  STATUS.md's tests-run-status section (the before/after record the phase exists
  to produce).
- **The scoped-run demonstration (the phase's proof of concept).** As part of the
  close-out record, run THREE real scoped verifications end-to-end and record
  their wall times in the status report: a doc-only change (expect ~3 min: docs_md
  filtered + dev_docs + info_format parity), a single valid-spec change (expect
  ~5-8 min: corpus suites + leg + generated-code module), a diagram-plugin touch
  (expect ~10 s of test time: the 9-test scope). These are the worked examples'
  live proof - if any lands far outside its projected band, record why (the
  projection was wrong, or the scope over/under-selected) - an honest delta is
  more valuable than a clean number.
- **PHASE_19_STATUS.md content (FORMATTING.md section 4).** Added source files
  (test_scope.rs, artifact_cache.rs, the two TSVs, full_matrix.sh, fixtures);
  changed/removed source files (the three adopted suites, ref_mc_smt_test's split,
  docs_md_test's filter, main.rs/lib.rs/mod.rs wiring); added/changed documentation
  (PROTOCOL.md section 6 + section-5 paragraph, SKILL.md CLI reference + two
  sections, BUILD.md section 5 tiers + section 3 re-pin, START.md task table + rule
  6, CURRENT_STATE.md row, the research doc timing table); other file changes
  (none expected - flag any); changed functionality (the verification PROCESS -
  tiered scopes replace the flat full-matrix minimum; the refactoring sync
  discipline is now protocol; NO rfs toolchain behavior changed - state that
  explicitly); removed functionality (none - the SMT full leg and docs full walk
  still run, at T3/scheduled); new functionality (test-scope with its verbs, the
  bridges + their sync tests, the persistent cache, the leg filter, the two env-
  gated skips, the tiered checklist); tests add/change/remove (the new dev_tools
  suite + fixtures, the SMT split's row churn, the cache helper rows); tests run
  status (one row per suite actually run, exact counts - the full T3 matrix);
  found problems (any scoped-run delta, any cache miss anomaly, any leg-name drift
  fixed in task 9); other findings (the measured steady-state costs that the tiers
  now quote).
- **Commit discipline.** One commit for the close-out per PROTOCOL.md section 3
  step u: message per FORMATTING.md section 7 (one-line subject; Changes / Issues
  and findings / Verification results sections, bare labels, factual bullets with
  exact counts). The TASKS.md entry (this task's own record) is appended in the
  same commit - it names the before/after numbers and the three scoped-run
  demonstrations.
- **Environment precondition.** The close-out run needs the puppeteer symlink in
  place (the recurring gap - full_matrix.sh does this itself; a manual run must do
  it first) and the z3 env for the smt leg. Both are in the activation context;
  verify before starting the matrix or the real-tool suites skip and the close-out
  is not the full matrix it claims to be.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 1.-9. | all prior tasks | the close-out verifies the phase's complete deliverable set - every task's exit criteria must already hold; a failing prior criterion is a plan correction to that task, not a close-out workaround |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| - | none | final task of the phase |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/roadmap/phase_19/PHASE_19_STATUS.md` | new | the phase completion report per FORMATTING.md section 4 - written once, not rewritten afterwards |
| `docs/roadmap/CURRENT_STATE.md` | change | phase-19 row PLANNED -> COMPLETE with the close-out verification summary; header date refreshed |
| `BUILD.md` | change | section 3 expected-results re-pinned (steady-state times with cache warm; the SMT split's count arithmetic; the rfs-dev suite's new count) |
| `TEST_EFFECTIVENESS_RESEARCH.md` | change | section-1 timing table gains the after-state column (measured, not projected) |
| `START.md` | change | test-count rows only if a count actually shifted (the functional 754/906/1825 must NOT shift - any shift is a regression, not a re-pin) |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `TASKS.md` | change (append) | the close-out entry per its first-paragraph template - before/after numbers + the three scoped-run demonstrations + any found problems |

## Planned actions

### Action 10.1 - precondition check + full T3 matrix
Verify the puppeteer symlink + z3 env, then run scripts/full_matrix.sh (it sets
RFS_RUN_FULL_SMT=1 and captures per-suite timing to target/full_matrix.log). The
matrix must land at/above the Phase 18 floor: 754/906/815/967/1825 EXACTLY for the
functional counts (no rfs behavior changed this phase), docs_md 5/5, dev_docs 9/9,
rfs-dev at its new higher count, clippy at the 87-line baseline with zero new
warnings, fmt clean, inventory audit EXACT at the new counts. Any functional-count
move stops the close-out for diagnosis.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | the matrix is the gate - the phase's non-goal "no test semantic changed" is proven by the functional counts holding exactly, not asserted |

### Action 10.2 - warm-cache re-measurement + before/after record
Run each adopted suite twice (cache warm on the second) and record steady-state
wall times; run docs_md filtered-on-one-file; run the SMT bounded-only time
separately from the full-leg time. Build the before/after table against the
research doc's section-1 numbers.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | measurement only - the numbers feed action 10.3's document updates; a measured number replaces every projection the tiers quoted |

### Action 10.3 - the three scoped-run demonstrations
Execute and time: a doc-only change (scratch edit to a docs/user file, test-scope
selection, run it), a single valid-spec change (scratch edit to one examples/valid
spec + its owed suites), a diagram-plugin touch (a no-op reformat of the mermaid
plugin forcing its 9-test scope). Record each wall time against its projected band;
any large delta gets an honest why in the status report.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | the phase's proof of concept - the tiers' quoted costs are demonstrated live, and a delta is recorded rather than papered over |

### Action 10.4 - write PHASE_19_STATUS.md + sync state records
Write the status report per FORMATTING.md section 4 (content from Context). Update
CURRENT_STATE.md's phase-19 row to COMPLETE with the verification summary; re-pin
BUILD.md section 3; add the research doc's after-state column; update START.md
counts only if shifted. Append the TASKS.md close-out entry.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/phase_19/PHASE_19_STATUS.md` | new | the phase record - written once at exit criteria, never rewritten (later fixes go to TASKS.md) |
| `docs/roadmap/CURRENT_STATE.md` | change (row + date) | the phase-state table stays current per INTRO.md's rule |
| `BUILD.md` | change (section 3 re-pin) | expected results describe the tree as it is after the phase - steady-state times, new counts |
| `TEST_EFFECTIVENESS_RESEARCH.md` | change (timing table) | the research record gains its measured after-state - the document that justified the phase now carries its proof |
| `START.md` | change (counts only if shifted) | the session entry point's numbers stay true |
| `TASKS.md` | change (append) | the close-out entry per template - before/after + demonstrations + findings |

### Action 10.5 - commit the close-out
One commit per PROTOCOL.md section 3 step u, message per FORMATTING.md section 7:
subject naming the phase close-out; Changes listing every file with its operation;
Issues and findings carrying any scoped-run delta or cache anomaly; Verification
results carrying the exact matrix counts + the three demonstration times.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | the commit is the record - FORMATTING.md section 7's format keeps it greppable and standalone in git log --oneline |

## Task deliverables
- A fully green T3 matrix at/above the Phase 18 floor (functional counts exact).
- The measured before/after timing table (research doc + BUILD.md section 3 +
  status report).
- The three scoped-run demonstrations with recorded wall times.
- PHASE_19_STATUS.md; CURRENT_STATE.md row COMPLETE; TASKS.md entry; the close-out
  commit.

## Task exit criteria
- [ ] Full T3 matrix green: 754/906/815/967/1825 functional counts EXACT (no rfs
      behavior change), docs_md 5/5, dev_docs 9/9, rfs-dev at its new count, clippy
      at baseline + zero new warnings, fmt clean, inventory audit EXACT at the new
      counts.
- [ ] RFS_RUN_FULL_SMT=1 was set for the close-out's smt leg (the full ~990 s test
      ran - the close-out owes it) and its time is recorded.
- [ ] The before/after timing table is measured (warm-cache steady state) in all
      three locations; no projected number remains where a measurement exists.
- [ ] The three scoped-run demonstrations executed with wall times recorded;
      any delta from the projected band has an honest explanation in the status
      report.
- [ ] PHASE_19_STATUS.md written per FORMATTING.md section 4 (all mandatory
      sections); CURRENT_STATE.md row COMPLETE; TASKS.md entry appended; one close-
      out commit per FORMATTING.md section 7.
- [ ] Every prior task's exit criteria re-verified as part of the matrix (a failing
      prior criterion would have stopped action 10.1 - its absence here is the
      confirmation).

## Non-goals
- No new functionality: the close-out measures, records, and commits - it builds
  nothing. A defect found in the matrix is a plan correction to the owning task,
  fixed and re-verified before the status report is written (the status describes
  a green tree, never a red one).
- No rewriting of prior tasks' status files or the plan's initial task table
  (PROTOCOL.md section 3: corrections go to the corrections tables; implemented
  tasks' files are untouched).
- No START.md count changes unless a count genuinely shifted - the functional
  counts holding exactly is itself a finding worth stating in the status report.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- The close-out is the one place the full matrix runs by OBLIGATION (PROTOCOL.md
  section 6's mandatory case) - do not "optimize" it with scoping; the phase that
  installs scoped verification must demonstrate it can still run everything when
  everything is owed.
- If the warm-cache re-measurement shows a suite FASTER than its before-state for
  a reason other than the cache (e.g. machine variance), record both runs - a single
  measurement is not a baseline; the before/after table quotes steady state (second
  run) with the first-run time noted where materially different.
- The status report's "changed functionality" section must lead with: the
  verification process changed (tiered scopes + refactoring sync discipline), the
  rfs toolchain's observable behavior did NOT - that distinction is the phase's
  entire safety argument and a future reader must meet it first.

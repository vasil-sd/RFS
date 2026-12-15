# Phase 19, Task 9 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Finish the time-sink attacks: (a) make per-leg filtering of example_projects_test
work end-to-end through test-scope's data rules (the 67 legs are already independent
`#[test]` fns - no test-code change is needed, only verification that the emitted
filter selects exactly the owed legs); (b) split the ~990 s SMT pass-complete leg
out of the default SMT tier into an env-gated T3-only run, keeping its bounded
twin in-tier; (c) give docs_md_test a per-file filter so a doc change at T1 parses
only what changed. No test semantic weakens: every skipped check still runs at T3
and on the scheduled full run.

## Context

- **Per-leg filtering needs no code change - verify, don't build.** The 67 legs
  of `tests/example_projects_test.rs` are independent `#[test]` fns with stable,
  descriptive names (one per example project: `tcp_full_states_checks_all_modes_
  and_the_large_twin`, `bms_protection_never_above_vmax_and_the_overvoltage_guard_
  defect`, ... - the full list is grep-able from the file). cargo's native name
  filter (`cargo test --test example_projects_test <substring>`) already selects
  any subset. Task 2's data rule `crates/examples/<proj>/**` -> leg name(s) makes
  `test-scope` EMIT that filter string. This task's work is the END-TO-END proof:
  for a sample of projects (at least one Group-A protocol, one Group-B control,
  one C1-C15 other, and one with a nested-cargo member build), change a scratch
  copy of the project's spec, run test-scope on it, and assert the emitted filter
  selects exactly that project's leg(s) - no more, no less. If a project's legs do
  not match its directory name (a naming drift), fix the DATA RULE (task 2's table)
  in the same commit - the rule is the source of truth for the mapping.
- **The SMT long pole (measured).** `tests/ref_mc_smt_test.rs::task8d_trigger_pass`
  (line ~1658) runs a FULL pass-complete bit<8> exact-ref leg via
  `assert_pass_complete_capped(&out, 500_000, "trig_pass")` - soft cap 500k states,
  wall ~990 s (the Phase 18 task 8D.8 record: hard cap 1M ~7.6x, soft cap 500k
  ~3.8x, wall-clock guard 2000s). It is a SOUNDNESS proof (the trigger-snapshot
  encoding does not inflate the state space), not a regression test - it does not
  need to run on every SMT-touching change. The split: rename the existing test to
  `task8d_trigger_pass_full` and gate it behind `RFS_RUN_FULL_SMT=1` (unset -> skip
  WITH A NOTE naming the var, the availability-gated pattern from tests/common/
  toolchain.rs - skip-never-fail preserved); add a NEW in-tier test
  `task8d_trigger_pass_bounded` that runs the same spec with a much smaller soft
  cap (200k states per the plan - verify the cap still exercises the trigger-
  snapshot path: it must reach a pass-complete verdict on the capped graph, which
  assert_pass_complete_capped already asserts) in seconds. The six small
  trigger/trigger_prev specs (the other assert_pass_complete_capped call sites at
  lines ~1743-1816, soft cap 10k, 300 s guards) STAY in-tier untouched - they are
  already bounded and fast.
- **Why env-gate rather than #[ignore] or a feature.** `#[ignore]` changes the
  suite's pass count (the 47-test count is pinned in BUILD.md section 3 and the
  Phase 18 close-out record) and hides the test from a plain `cargo test` with no
  visible reason. A cargo feature would require the smt-feature rebuild dance for
  what is really a runtime-time decision. An env var follows the suite's existing
  availability-gating convention (RFS_Z3_DIR etc.): unset -> skip with a note that
  names the var and says the leg runs at T3/close-out; set -> full run. T3 (task
  7's tier table + scripts/full_matrix.sh) sets `RFS_RUN_FULL_SMT=1` - update both
  in this task so the gate's "runs at T3" promise is real, not aspirational.
- **The docs_md per-file filter.** `tests/docs_md_test.rs::collect_docs(root)`
  (line ~155) walks every .md file (skipping target/, __pycache__/) and the suite
  takes 2m41s doing it all. Add an env var `RFS_DOCS_MD_ONLY=<path>`: when set,
  collect_docs returns only that file (path relative to repo root, or absolute);
  the walk's sanity check ("at least 10 .md files, found N" - a silent-empty-walk
  guard) must be RELAXED when the filter is active (a one-file selection is valid;
  the guard stays for the unfiltered walk). Link resolution is unaffected:
  check_link resolves relative links against the file's base dir and tests file
  EXISTENCE - a filtered file's links to unfiltered targets still resolve (the
  targets exist on disk even if not parsed). The full-tree parse stays at T2/T3
  (task 7's table) and on the scheduled run - a doc change at T1 parses only what
  changed, catching the fence/link/mermaid errors in the edited file without the
  2m41s whole-repo cost.
- **Inventory discipline.** The SMT split changes test-fn identities: remove the
  old `task8d_trigger_pass` row, add `task8d_trigger_pass_full` +
  `task8d_trigger_pass_bounded` rows (TEST_STRUCTURE.md, same commit, audit EXACT).
  The docs_md filter adds no new fns if implemented inside collect_docs (an env
  check) - verify; if a helper fn is extracted, it gets a row.
- **The skip-note contract.** Both gated skips (SMT full leg, and any future env-
  gated leg) must print a note naming the var AND the tier that runs the skipped
  check - a T1 run must visibly explain what it did not check. This is the plan's
  watch item: env-gated tests skip with a note, never fail silently.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 2. | Dispatch + data bridge tables | the leg-filter emission IS task 2's `crates/examples/<proj>` data rule - this task verifies it end-to-end and fixes any naming drift in that table |
| 7. | BUILD.md T0-T3 tiered matrix + START.md update | the SMT full leg's "runs at T3" promise requires T3 to actually set RFS_RUN_FULL_SMT=1 - task 7 writes the tier table, this task updates it + full_matrix.sh with the env var (same-commit coordination) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 10. | Close-out: measured baseline re-pin | the re-measured SMT suite time (bounded in-tier, full at T3) and docs_md filtered time are recorded in the close-out's before/after |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/ref_mc_smt_test.rs` | change | task8d_trigger_pass -> _full (env-gated RFS_RUN_FULL_SMT=1, skip-with-note) + new _bounded in-tier twin (200k soft cap, seconds) |
| `tests/docs_md_test.rs` | change | RFS_DOCS_MD_ONLY=<path> filter in collect_docs + relaxed sanity check under the filter |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/llm/TEST_STRUCTURE.md` | change | remove old task8d_trigger_pass row; add _full + _bounded rows (and a docs_md helper row if one is extracted) |
| `BUILD.md` | change | T3 tier line gains `RFS_RUN_FULL_SMT=1`; the SMT suite's expected-result note names the bounded/full split |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `scripts/full_matrix.sh` | change | export RFS_RUN_FULL_SMT=1 before the smt suites (the T3 promise made real) |
| `dev_tools/data/data_rules.tsv` | change (if leg-name drift found) | the crates/examples rule corrected to match actual leg names - same commit as the verification that found the drift |

## Planned actions

### Action 9.1 - end-to-end leg-filter verification
For the four sample projects (Group-A protocol, Group-B control, C1-C15 other,
nested-cargo member), make a scratch spec change under crates/examples/<proj>/,
run `rfs-dev test-scope --files <changed>`, and assert the emitted example_
projects filter selects exactly that project's leg(s). Grep the actual leg names
from example_projects_test.rs first - the rule must match reality. Any drift is a
data_rules.tsv fix in this same commit.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/data/data_rules.tsv` | change (only if drift found) | the rule is the source of truth for project->leg mapping; a drifted rule would emit a filter that selects zero legs - silently skipping the owed check |

### Action 9.2 - the SMT long-pole split
Rename task8d_trigger_pass to task8d_trigger_pass_full + gate on RFS_RUN_FULL_
SMT=1 (skip-with-note naming the var + the T3 tier when unset). Add
_task8d_trigger_pass_bounded with the 200k soft cap asserting the same pass-
complete verdict on the capped graph - verify the bounded run reaches pass-complete
in seconds (if 200k does not close the graph, lower the cap until it does while
still exercising the trigger-snapshot encoding - the assertion is what matters,
not the exact cap). Update BUILD.md's T3 line + full_matrix.sh with the env var.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/ref_mc_smt_test.rs` | change (split + gate) | the ~990 s soundness proof leaves the default SMT tier (it was 17 of the suite's ~17 min); its bounded twin keeps in-tier coverage of the trigger-snapshot path; skip-never-fail preserved with a note that names the var and tier |
| `BUILD.md` | change (T3 line + SMT note) | the tier table must set the var or the full leg never runs - the promise and its mechanism land together |
| `scripts/full_matrix.sh` | change (export the var) | the scheduled full run executes the full leg - the environment-regression AND soundness-proof catcher |

### Action 9.3 - the docs_md per-file filter
Add RFS_DOCS_MD_ONLY to collect_docs (only-that-file selection); relax the >=10-
file sanity check under an active filter (it stays for unfiltered walks). Verify:
filtered run on one file parses only it (and its links still resolve to existing
targets), unfiltered run is byte-identical in behavior to today.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/docs_md_test.rs` | change (filter + relaxed sanity) | a doc change at T1 costs the edited file's parse (~seconds) instead of 2m41s; the full-tree gate stays at T2/T3 + scheduled runs where the cross-file view is owed |

### Action 9.4 - inventory rows + checkpoint
Remove the old task8d_trigger_pass TEST row; add _full + _bounded rows (and any
docs_md helper row). Audit EXACT. Run the SMT suite with the var unset (bounded
twin passes in seconds, full leg skips with its note) and set (full leg runs to
pass-complete - this is the one slow verification, ~16 min, run it once and record
the time). Run docs_md filtered + unfiltered. T0 green.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/llm/TEST_STRUCTURE.md` | change (row churn) | same-commit inventory rule - the split changes test identities, the inventory must describe the tree as it is |

## Task deliverables
- End-to-end proven leg filtering (four sample projects; data rule corrected if
  drifted).
- The SMT split: bounded twin in-tier (seconds), full leg env-gated to T3 with a
  skip-with-note; BUILD.md T3 + full_matrix.sh set the var.
- The docs_md RFS_DOCS_MD_ONLY filter with relaxed-under-filter sanity check.
- Inventory rows updated; audit EXACT; both skip notes verified to name var + tier.

## Task exit criteria
- [ ] test-scope on a scratch change to each of the four sample projects emits a
      filter selecting exactly that project's leg(s) - verified by running the
      filtered cargo test and seeing only the owed leg execute.
- [ ] SMT suite with RFS_RUN_FULL_SMT unset: bounded twin passes in seconds, full
      leg skips with a note naming the var + T3; with it set: full leg runs to
      pass-complete (recorded ~16 min once).
- [ ] docs_md with RFS_DOCS_MD_ONLY on one file: only that file parsed, links
      resolve, suite green; unfiltered: behavior identical to pre-task.
- [ ] No test semantic weakened: the full SMT leg and the full docs walk both run
      at T3/scheduled (full_matrix.sh evidence); skip-never-fail holds (no env-gated
      leg ever fails when its var is unset).
- [ ] Inventory audit EXACT; T0 green.

## Non-goals
- No example_projects_test code change for filtering (the legs are already
  independent fns - cargo's name filter suffices; adding a custom filter mechanism
  would duplicate cargo).
- No capture-fingerprint leg skipping (the plan's optional mechanism 2): a leg
  whose inputs are unchanged still RUNS when selected - weakening the run.sh exit-
  0 guarantee is not worth the savings; per-leg selection is the safe default.
- No changes to the six small trigger specs' guards (they are already bounded at
  10k/300 s and stay in-tier).
- No new env vars beyond RFS_RUN_FULL_SMT and RFS_DOCS_MD_ONLY - both follow the
  suite's existing RFS_* availability-gating convention.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| Bounded twin drops the exact-ref leg (action 9.2) | The specified bounded twin - "runs the same spec with a much smaller soft cap (200k states per the plan)... in seconds" - is unachievable on this tree: the measured post-fix graph is 131073 states, which closes under ANY sub-500k cap, so a capped exact-ref run explores the whole graph regardless of the cap. Measured 2026-12-15 exactly as specified (exact_ref_guarded with 200k soft cap): pass-complete in 942 s - the assertion holds, the "in seconds" exit criterion does not. Exploration cost scales with state count, not with the cap. Corrected design: `task8d_trigger_pass_bounded` keeps only the bounded SMT surfaces (all three engines at bounds [1,3,5] via --full-properties) + the generated exact test-monitor parity legs - 1.12 s, still covering the trigger-snapshot encoding in-tier; the exact-ref pass-complete soundness leg lives solely in `task8d_trigger_pass_full` (RFS_RUN_FULL_SMT=1, T3 / close-out / scheduled run). The "Other information" escape clause ("if no sub-500k cap closes the graph, the twin keeps a higher cap") did not anticipate this case: the cap DOES close the graph - it just does not close it fast. |
| Data-rule drift found by the systematic check (action 9.1) | The four sample projects all matched their legs exactly, but a systematic check of ALL 65 crates/examples directories against the 67 leg names found two drifted projects the samples would have missed: `async_handler` (a cargo member with its own inline tests, ZERO example_projects legs - the generic rule emitted a filter selecting nothing, silently skipping the owed `cargo test -p async_handler`) and `sync_handler` (its name is a substring of c_sync_handler's leg names - the generic rule over-selected the two C legs and missed the crate's own tests). Fixed in the same commit with two explicit rows in dev_tools/data/data_rules.tsv (`crates/examples/{async,}_handler/** -> cargo test -p <crate>`); the merged-rule semantics (documented in the table header) mean the generic row still fires alongside - a harmless 0-leg no-op for async_handler and a conservative over-selection for sync_handler. |

## Other information

- The bounded twin's cap choice is an assertion-satisfaction question, not a
  performance target: pick the largest cap that still closes to pass-complete in
  seconds on this machine (200k is the plan's starting point - measure, then pin).
  If no sub-500k cap closes the graph, the twin keeps a higher cap and the task
  records why the split saves less than projected - an honest number beats a
  forced one.
- When updating BUILD.md's SMT expected-result line, preserve the count arithmetic
  the Phase 18 close-out recorded (the suite's test count changes by +1 net: one
  renamed, one added) - the close-out (task 10) re-pins the final numbers anyway,
  but this task's edit must not leave an internally inconsistent line.

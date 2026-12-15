# Phase 19, Task 9 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_9.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| - | none (no new .rs files - the docs_md filter lives inside collect_docs, so no helper fn was extracted) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `tests/ref_mc_smt_test.rs` | changed | `task8d_trigger_pass` renamed to `task8d_trigger_pass_full` + gated on `RFS_RUN_FULL_SMT=1` (unset -> skip with a note naming the var + the T3 tier, skip-never-fail); new in-tier twin `task8d_trigger_pass_bounded` (bounded SMT surfaces at bounds [1,3,5] via --full-properties + generated exact test-monitor parity - 1.12 s; the exact-ref pass-complete leg is NOT duplicated here, see Task corrections) |
| `tests/docs_md_test.rs` | changed | `RFS_DOCS_MD_ONLY=<path>` filter in collect_docs (repo-relative or absolute; a nonexistent/non-.md target panics loudly); both vacuity guards (>=10 files + the required-core-docs assertion) relaxed under an active filter only - they stay for unfiltered walks |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/llm/TEST_STRUCTURE.md` | changed | removed the old `task8d_trigger_pass` row; added `_full` + `_bounded` rows with their Depends edges (the old row had none - the new ones are strictly better) |
| `BUILD.md` | changed | T3 tier line: `cargo test --features smt` now runs with `RFS_RUN_FULL_SMT=1` exported + names the bounded/full split (the var un-gates the ~990 s soundness leg that skips in every lower tier) |
| `docs/user/PROPERTIES.md` | changed | the five-surface-parity pointer updated for the rename: `task8d_trigger_pass_bounded` / `task8d_trigger_pass_full` (RFS_RUN_FULL_SMT=1) / `task8d_trigger_fail_stale_counter` |
| `docs/roadmap/phase_19/tasks/PHASE_19_TASK_9.md` | changed | Task corrections table: the bounded-twin design correction + the data-rule drift finding |
| `docs/roadmap/phase_19/PHASE_19_PLAN.md` | changed | Plan corrections table: row 9.1 (the plan's "200k soft cap in seconds" twin is unachievable - graph closes at 131073 states under any sub-500k cap) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `scripts/full_matrix.sh` | changed | exports `RFS_RUN_FULL_SMT=1` before the T3 smt suites - the "runs at T3" promise made real |
| `dev_tools/data/data_rules.tsv` | changed | two new rows for the drifted member crates: `crates/examples/async_handler/** -> cargo test -p async_handler`, `crates/examples/sync_handler/** -> cargo test -p sync_handler` (the generic `<proj>` rule emitted a 0-leg filter for async_handler - silent skip of the owed check - and over-selected c_sync_handler's C legs for sync_handler) |

## Changed functionality
- none (no rfs toolchain behavior changed - test-suite organization + data rules only).

## Removed functionality
- none (the full SMT leg still runs - at T3 / close-out / the scheduled run, env-gated; no pin weakened).

## New functionality
- Per-leg filtering of example_projects_test proven end-to-end through test-scope's data rules (four sample projects: Group-A protocol tls13_handshake, Group-B control traffic_light_ctrl, C1-C15 other media_player, nested-cargo member no_std_fsm - each scratch change emits exactly its own leg filter, and the filtered cargo run executes exactly that one leg).
- The SMT long-pole split: `task8d_trigger_pass_full` (the ~990 s pass-complete soundness proof) runs only when `RFS_RUN_FULL_SMT=1`; `task8d_trigger_pass_bounded` keeps in-tier coverage of the trigger-snapshot encoding in 1.12 s.
- The docs_md per-file filter: a doc change at T1 parses only the edited file (0.58 s vs 162.64 s for the full walk); the full-tree gate stays at T2/T3 + scheduled runs.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/ref_mc_smt_test.rs::task8d_trigger_pass` | removed (renamed) | -> `task8d_trigger_pass_full`, env-gated on RFS_RUN_FULL_SMT=1 with a skip-with-note naming the var + tier |
| `tests/ref_mc_smt_test.rs::task8d_trigger_pass_bounded` | new | in-tier twin: bounded SMT surfaces + generated test-monitor parity for the trigger-correlation PASS spec (1.12 s) |
| `tests/docs_md_test.rs::all_repo_docs_pass_quality_checks` | changed | honors RFS_DOCS_MD_ONLY (single-file selection); vacuity guards relaxed under an active filter only |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test example_projects_test tls13_handshake` (filtered) | OK - 1 passed / 74 filtered out, 1.24 s |
| `cargo test --test example_projects_test traffic_light_ctrl` (filtered) | OK - 1 passed / 74 filtered out, 1.77 s |
| `cargo test --test example_projects_test media_player` (filtered) | OK - 1 passed / 74 filtered out, 2.86 s |
| `cargo test --test example_projects_test no_std_fsm` (filtered) | OK - 1 passed / 74 filtered out, 0.25 s |
| `cargo test --features smt --test ref_mc_smt_test task8d_trigger_pass_bounded` (var unset) | OK - 1 passed in 1.12 s |
| `cargo test --features smt --test ref_mc_smt_test task8d_trigger_pass_full` (var unset) | OK - skipped with the note naming RFS_RUN_FULL_SMT + T3, 0.00 s |
| `RFS_DOCS_MD_ONLY=docs/user/FAQ.md cargo test --test docs_md_test all_repo_docs` | OK - 1 passed in 0.58 s (only that file parsed) |
| `RFS_DOCS_MD_ONLY=nope.md ...` (negative control) | FAILED loudly as designed - "not an existing .md file" panic |
| `RFS_RUN_FULL_SMT=1 cargo test --features smt --test ref_mc_smt_test` | OK - 56 passed / 0 failed in 999.85 s (~16 m 40 s; the full leg ran to pass-complete) |
| `cargo test --test docs_md_test` (unfiltered) | OK - 5 passed in 162.64 s (behavior identical to pre-task, research record 2 m 41 s) |
| `cargo test` (root, T2 - owed by the data-rule change) | OK - every suite green, 50 m 05 s |
| `cargo test --workspace` (T2) | OK - every suite green, 50 m 54 s |
| T0: `cargo build` + `cargo fmt --check` + `cargo clippy --all-targets` + `cargo test --lib` | OK - build clean, fmt clean after two line-wrap fixes, clippy 95 warning lines ALL pre-existing (zero in the changed files), lib 360 passed |
| `cargo test -p rfs-dev` (wrapper unset per the task-3 CARGO_BIN_EXE quirk) | OK - 82 lib + all integration suites green incl. the data-rules sync test against the changed table |
| `rfs-dev inventory audit` | OK - EXACT: SRC 1175 fns / 228 types, TEST 1349 fns / 36 types, zero per-file diffs |
| `rfs-dev sync-check` | OK - clean (exit 0) |
| `rfs-dev test-scope --check` | OK - "scope covered: 2 in-scope test file(s) touched" (no warning) |

## Found problems/issues/mismatches
- **The plan's bounded twin was unachievable as specified** (task correction + plan correction 9.1): the measured post-fix graph is 131073 states, which closes under ANY sub-500k cap - a capped exact-ref run explores the whole graph regardless of the cap (measured: 200k soft cap -> pass-complete in 942 s, not seconds). The twin keeps only the fast parity legs; the soundness proof lives solely in `_full`.
- **Data-rule drift in two member crates** (fixed in this commit): `async_handler` had ZERO example_projects legs (the generic rule silently skipped the owed `cargo test -p async_handler`); `sync_handler`'s name is a substring of c_sync_handler's leg names (over-selection + missed own tests). Two explicit rows added.
- **test-scope's "(N fns)" annotation on data-rule lines counts applied rule ROWS, not selected test functions** - it prints "(1 fns)" for the 0-leg `example_projects_test async_handler` filter. Display nuance from task 2's output format; actual selection verified correct by cargo runs. No code change (would break task 2's byte-pinned outputs); recorded here so a future session does not mistake it for a selection bug.
- **The task file's premise "the 47-test count is pinned in BUILD.md section 3" does not match the tree**: BUILD.md has no per-suite SMT row - the smt counts live in the Phase 18 close-out records (CURRENT_STATE.md / PHASE_18_STATUS.md). The net +1 test (one renamed, one added) will be re-pinned by task 10's baseline work; nothing internally inconsistent was left in BUILD.md.
- **The clippy baseline drifted from the Phase 18 close-out's 87 lines to 95** through Phase 19 tasks 1-8 (artifact_cache.rs +5, other additions) - all pre-existing patterns, zero new from this task (verified per-file: no warning in tests/docs_md_test.rs or tests/ref_mc_smt_test.rs).

## Other important findings/information
- Measured times for task 10's before/after record: bounded twin 1.12 s (was ~990 s inside the monolithic test); full SMT suite with RFS_RUN_FULL_SMT=1: 999.85 s (~16 m 40 s, consistent with the 8D.8 measurement of ~990 s for the leg alone); docs_md filtered 0.58 s vs unfiltered 162.64 s.
- The skip-note contract holds: both gated skips print a note naming the var AND the tier that runs the skipped check (verified with --nocapture).
- For task 10: the root/workspace T2 counts are unchanged by this task (754/906 - no non-smt test added or removed; docs_md_test still has exactly 5 #[test] fns); the smt-root count moves +1 net (815 -> 816) and smt-workspace likewise (967 -> 968) - re-pin at close-out.
- The puppeteer environment gap recurred this session (seventh occurrence) and was fixed with the documented symlink before any real-tool suite ran.
# Phase 18, Task 5E - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_5E.md` are reached.

## Schema fixture (action 1)
- `crates/examples/json_schema_ci/pass.rfs`: added a `Done` terminal state + a task-3L cast (`bit<3>(3)`); finished outcomes now route to Done. validate.sh emits the schema fresh and validates the generated document - all five formats VALID, and the spec-json document carries both `terminal_states=['Done']` and a `cast` expr (previously neither was exercised).

## True-sink rewrites (action 2) - deadlock -> pass-complete
- 04_tcp_handshake_like: `terminal Established` (now PASS, 20 states).
- 15_bounded_eventually: `terminal Complete` (now PASS).
- 16_next_property: `terminal B` (now PASS).
- 42_bounded_liveness_protocol: `terminal Done` (now PASS, 2051 states).

## Self-loop rewrites (action 3) - removed artificial arms
- 43_sliding_window: `terminal Done`, deleted 2 Done self-loops (94/188/22 -> 90/178/21).
- quic_loss_recovery/{pass,fixed,fail}.rfs: `terminal Done`, deleted 2 Done self-loops each; fail variant STILL fails (liveness-violation, defect preserved); all 12 captures regenerated via run.sh.

## Docs (actions 4-5)
- FAQ.md section 4 rewritten: terminal is the first-preference fix; stale 'terminal state = deadlock' example retired; 04/15/16/42/43 now listed as passing.
- PROPERTIES.md: specs 15/16/42 sections re-framed from 'deadlock' to 'terminal -> PASS'.
- EXAMPLES.md: 04 row + deep-dive, 43 convention + counts, 47 Closed clarified (self-loop, not declared terminal).
- USAGE.md: mc_deadlock_fail row clarified (no-exit state NOT declared terminal).

## Example-crate drivers (task correction)
- async_handler, sync_handler, c_sync_handler all generate from spec 43 and drive it to Done; their 'quiescence tick' phases updated to expect the terminal-end outcome (Error / RFS_UNEXPECTED_EVENT) instead of an absorbed self-loop.

## Test pins re-pinned
- test_plan.rs example_43 (8->6 transitions); backend_parity_test Pinned table (04/15/16/42 fail->pass, 43 metrics) + pass/fail split (16/9 -> 20/5) + mc_json deadlock case (04 -> 41); benchmark_mc_test 43 pin; example_projects_test quic transitions (16->8) + fuzz_c spec hash.

## Tests run status
- cargo test --workspace --features smt (full env): ALL GREEN, zero failures.
- cargo test-generated-code: 1739 passed / 0 failed.
- cargo test-training: 4/4 (snippets derive from the unchanged JSONL - no training change needed; teaching terminal states in SFT data is task 9's scope).
- cargo fmt --check: clean. cargo clippy --all-targets: no new warnings.
- dev_docs_test 9/9, docs_md_test 5/5.

## Non-goals honoured
- No NEW examples; borderline sinks (39/41 Closed, 23 Dead, syntax demos) and the mc_deadlock_fail negative control left unchanged; training JSONL untouched.

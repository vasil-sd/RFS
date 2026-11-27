# Phase 18, Task 5 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_5.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (example specs + test legs only; no `src/` change).

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` | changed | 8 new pinned test legs (one per FSM C1-C8): run.sh exit 0, pinned PASS summary (state count), pinned FAIL reason/label/step + the CE defect step line (copied verbatim from the real capture), pinned JSON label, both-backend parity (3x pass summary), both-backends production compile proofs; suite grows 49 -> 57 legs |
| `docs/llm/TEST_STRUCTURE.md` | changed | +8 inventory rows (one per new test fn, added via `rfs-dev inventory add --doc TEST`); llm-budget raised 1510 -> 1518 |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `crates/examples/{raft_election_log,two_phase_commit,circuit_breaker,token_bucket_limiter,cache_writeback,pcie_ltssm,uart_i2c_line,bus_arbiter}/README.md` | new | 8 template-conformant walkthroughs (PHASE_18.md shared template): What it demonstrates / The machine (mermaid stateDiagram-v2) / RFS modes demonstrated (one subsection per mode with rationale) / Files layout / Build-run-test / Expected results with the negative CE walkthrough + fix proof; raft_election_log carries a simplification note (leader-completeness liveness omitted) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/{raft_election_log,two_phase_commit,circuit_breaker,token_bucket_limiter,cache_writeback,pcie_ltssm,uart_i2c_line,bus_arbiter}/` | new | 8 Other-FSM example projects: `pass.rfs` + `fail.rfs` (one defect) + `fixed.rfs` (= pass.rfs) + `run.sh` + `captures/` (pinned text + JSON CEs) each; no smt-bounded capture (none of C1-C8 is a large-state-space twin) |

## Changed functionality

None - no command behaviour changed; new example projects + test legs only.

## Removed functionality

None.

## New functionality

- 8 real-world "Other" FSMs (consensus / resilience / hardware-digital) modelled at
  their discrete level, each demonstrating the full RFS workflow: specify -> analyze
  (`rfs validate`/`rfs info`) -> model-check positive (PASS complete) and negative (a
  pinned counterexample) -> generate production code in both backends.
- Distributed-safety showcases: Raft at-most-one-leader-per-term via the majority-vote
  guard + a log-append-only-advances invariant (raft_election_log), 2PC atomicity - no
  commit without the coordinator's decision + in-doubt-always-resolves liveness under a
  coordinator-recovers assumption (two_phase_commit).
- Resilience showcases: circuit-breaker no-request-while-open + half-open-single-probe
  (circuit_breaker), token-bucket never-exceed-rate via the balance guard + capacity cap
  (token_bucket_limiter).
- Hardware-digital showcases: cache write-back no-data-loss (a dirty line is written back
  before it is replaced) + no-stale-read-after-invalidate (cache_writeback), PCIe LTSSM
  no-data-outside-L0 + valid-speed-once-up + no-stuck-training liveness (pcie_ltssm),
  UART/I2C bit-level frame atomicity (no byte mid-frame) + framing-error detection
  (uart_i2c_line), bus-arbiter at-most-one-grant mutual exclusion + grant-release-on-
  deassert (bus_arbiter).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` (8 new fns) | changed | one pinned test leg per FSM - pins the failures so a regression in CE format or codegen is caught; suite grows 49 -> 57 legs |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test example_projects_test` (57) | OK - all 8 new legs + the 49 pre-existing (2203 s) |
| `cargo test` (root, all binaries) | OK - 0 failures across every suite |
| `cargo test --test docs_md_test` (5) | OK - the 8 new READMEs are in its file set and parse/render clean |
| `cargo test --test dev_docs_test` (9) | OK - after the TEST_STRUCTURE budget raise |
| `rfs-dev inventory audit` | EXACT - SRC 1044 fns / 217 types, TEST 1170 fns / 35 types, zero per-file diffs |
| `cargo clippy --all-targets` | OK - no errors; only the pre-existing duplicate dead-code warnings, zero in this task's files |
| `cargo fmt --check` | OK - clean |

## Found problems/issues/mismatches
- RFS requires an EXPLICIT `next <State>` on every transition, even self-loops - there is
  no implicit stay. The first C1 draft used guard-only self-loop transitions (no `next`)
  and failed to parse; a per-transition bisect isolated the four offending lines. Every
  self-loop in all 8 specs carries an explicit `next <same-state>`.
- The task-3F rule bites inside properties: named fields in `input_is(...)` /
  `output_has(...)` are labeled wildcards that bind NOTHING, so a payload value is not
  referenceable in a property body. C1's planned "log index is monotonic" invariant could
  not read the append index directly; it was re-expressed with the established witness-var
  technique (`append_advanced` set on the advancing transition, `always (output_has(
  AppendEntry) -> append_advanced)`). C5's no-data-loss invariant uses the same idiom
  (`dirty_data_held`).
- The task-3L equal-width rule: `bit<6> + bit<4>` is a validation error (no implicit
  conversion). C4's Refill payload was declared bit<4> against a bit<6> token count and
  failed with nine bitwidth-mismatch errors; widening the payload to bit<6> fixed it.
- A terminal state with no outgoing transitions is a DEADLOCK configuration (exit 1), not
  a quiet end (the task-3 finding, re-hit on C6): pcie_ltssm's Disabled state initially had
  no exit and deadlocked the exact MC; a `Disabled on Ts1 -> Detect` re-detect transition
  was added.
- Raft's leader-completeness liveness ("an available node eventually becomes leader") was
  omitted rather than forced: it requires a strong availability assumption (no higher-term
  preemption while candidate) that interacts fragily with the vote-grant timing at this
  single-node abstraction - a `no_preemption` assumption of the form
  `always (state == Candidate -> !input_is(VoteReq) && ...)` pruned correctly in isolation
  but not in the full spec, and the liveness bound kept false-failing. Per the plan's
  simplify-and-note rule it was dropped and the omission is documented in the README; the
  two safety invariants (the flagship `single_leader_per_term` + the log invariant) are
  retained and are what the negative defect targets.

## Other important findings/information
- All 8 `fixed.rfs` are byte-identical to their `pass.rfs` (the one-line correction is
  re-adding the removed guard), so each re-runs to PASS complete with the same state count.
- The 8 new legs reuse the existing `run_script` / `repo_root` / `project_local_rustc_exists`
  helpers and the `common::toolchain::available_named` gating - no new test infrastructure,
  no clippy warnings.
- State counts are small (3 to 8064) so exact MC is fast; only raft_election_log (8064
  states, from the bit<5> term x bit<3> votes x bit<5> log-index product) takes ~87 s per
  leg - the rest run in well under a second.

# Phase 18, Task 6 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_6.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (example specs + test legs only; no `src/` change).

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` | changed | 7 new pinned test legs (one per FSM C9-C15): run.sh exit 0, pinned PASS summary (state count), pinned FAIL reason/label/step + the CE defect step line (copied verbatim from the real capture), pinned JSON label, both-backend parity (3x pass summary), both-backends production compile proofs; suite grows 57 -> 64 legs |
| `docs/llm/TEST_STRUCTURE.md` | changed | +7 inventory rows (one per new test fn, added via `rfs-dev inventory add --doc TEST`); llm-budget raised 1544 -> 1551 |
| `ide/textmate/rfs.json` | changed | pre-existing breakage fixed (failed at HEAD): task 5D added "terminal" to KEYWORDS but never to the IDE grammar, so `utils_test::ide_grammar_valid_json_and_covers_all_keywords` failed with "grammar missing keyword 'terminal'"; added a `terminal-decl` rule mirroring `initial-decl` + its include in the module-item choice |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `crates/examples/{oauth2_authcode,fw_conntrack,login_lockout,update_rollout,media_player,game_ai_fsm,approval_workflow}/README.md` | new | 7 template-conformant walkthroughs (PHASE_18.md shared template): What it demonstrates / The machine (mermaid stateDiagram-v2) / RFS modes demonstrated (one subsection per mode with rationale) / Files layout / Build-run-test / Expected results with the negative CE walkthrough + fix proof; media_player + game_ai_fsm carry simplification notes |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/{oauth2_authcode,fw_conntrack,login_lockout,update_rollout,media_player,game_ai_fsm,approval_workflow}/` | new | 7 Other-FSM example projects: `pass.rfs` + `fail.rfs` (one defect) + `fixed.rfs` (= pass.rfs) + `run.sh` + `captures/` (pinned text + JSON CEs) each; no smt-bounded capture (none of C9-C15 is a large-state-space twin) |

## Changed functionality

None - no command behaviour changed; new example projects + test legs only (plus the
pre-existing IDE-grammar keyword gap closed, which changes printed grammar coverage, not
toolchain behaviour).

## Removed functionality

None.

## New functionality

- 7 real-world "Other" FSMs (security / deployment / UI / AI / workflow) modelled at
  their discrete level, each demonstrating the full RFS workflow: specify -> analyze
  (`rfs validate`/`rfs info`) -> model-check positive (PASS complete) and negative (a
  pinned counterexample) -> generate production code in both backends.
- Security showcases: OAuth2 authorization-code grant - no token without a matching state
  parameter (CSRF safety), with a task-5B formula-binding same-step correlation
  (`input_is(CodeReply(R(s, c))) && output_has(RejectCode) -> s != expected_state`) and a
  bounded-liveness auth-completes property under a server-replies assumption
  (oauth2_authcode); stateful-firewall conntrack - no outside reply to NEW + related-
  tracked-to-parent + assumption-free new-flow-resolves liveness (fw_conntrack); login
  lockout - no refresh past the session window (output-anchored bounded validity) +
  lockout-cooldown and session-validity counter invariants (login_lockout).
- Deployment showcase: A/B update rollout - no boot from an unverified image (integrity),
  canary-failure rollback, atomic terminal switch (update_rollout).
- UI showcase: media player - no seek during a buffer underrun + pause-preserves-position
  (witness-var invariant) + error-recoverable liveness under a recover-arrives assumption
  (media_player).
- AI showcase: game-AI behavior machine - never two exclusive behaviors at once (strike +
  flee mutual exclusion) + flee-below-threshold guard invariant + stuck-recovery liveness
  under a time-passes assumption (game_ai_fsm).
- Workflow showcase: approval workflow - no execution without an approval (ordering
  safety) + escalation-on-SLA-breach + bounded delegation depth, single terminal outcome
  (approval_workflow).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` (7 new fns) | changed | one pinned test leg per FSM - pins the failures so a regression in CE format or codegen is caught; suite grows 57 -> 64 legs |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test example_projects_test` (64) | OK - all 7 new legs + the 57 pre-existing |
| `cargo test` (root, all binaries, --no-fail-fast) | OK - 0 failures across every suite (incl. utils_test after the IDE-grammar fix) |
| `cargo test --test docs_md_test` (5) | OK - the 7 new READMEs are in its file set and parse/render clean |
| `cargo test --test dev_docs_test` (9) | OK - after the TEST_STRUCTURE budget raise |
| `rfs-dev inventory audit` | EXACT - zero per-file diffs |
| `cargo clippy --all-targets` | OK - no errors; warning baseline unchanged, zero in this task's files |
| `cargo fmt --check` | OK - clean |

## Found problems/issues/mismatches
- PRE-EXISTING breakage (failed at HEAD, fixed here): task 5D added "terminal" to the
  parser KEYWORDS but never to the IDE TextMate grammar, so
  `utils_test::ide_grammar_valid_json_and_covers_all_keywords` failed with "grammar
  missing keyword 'terminal'". Added a `terminal-decl` rule mirroring `initial-decl`.
- Validator width-check gap (NOT fixed here - recorded for a future task): a plain path
  assignment is not width-checked against the target variable's declared width - only
  binary/arithmetic expressions are. `set y = x` with x a bit<3> pattern binding and y
  bit<2> validates, and ref_mc stores the UNMASKED value (target/position then range 0..7
  in a bit<2> var) while the generated engines mask to the declared width - so the two
  engine families explore DIFFERENT state spaces (10312 vs 1616 states on the first
  media_player draft; all other pins byte-identical). Worked around by keeping every
  assignment source width-equal to its target in all 7 specs (the task-3L principle); the
  gap itself needs a validator rule + engine decision (reject vs mask) in a future task.
- `bounded_eventually[N]` off-by-one when pinning liveness bounds: from a trigger sample,
  the obligation window is N further samples - a 15-tick countdown that reaps on the next
  tick needs [17], not [16] (hit on fw_conntrack's new_flow_resolves).
- Output-anchored properties see POST-transition variable values: a guard-removal defect
  whose transition also resets the witnessed variable is invisible to a state invariant
  (hit on login_lockout - the refresh rotates ttl to 7 in the same step, so
  `state == SessionActive -> session_ttl > 0` held even with the guard gone; re-anchored
  on `output_has(IssueRefreshedToken) -> session_ttl == 7`).

## Other important findings/information
- All 7 `fixed.rfs` are byte-identical to their `pass.rfs` (the one-line correction is
  re-adding the removed guard), so each re-runs to PASS complete with the same state count.
- The 7 new legs reuse the existing `run_script` / `repo_root` / `project_local_rustc_exists`
  helpers and the `common::toolchain::available_named` gating - no new test infrastructure,
  no clippy warnings.
- State counts: oauth2_authcode 177, fw_conntrack 82, login_lockout 51, update_rollout 112,
  media_player 1616, game_ai_fsm 265, approval_workflow 134 - all fast (<= 0.7 s per leg).
- oauth2_authcode is the first Phase 18 example to use a task-5B formula binding in a
  committed spec property (the `rejected_reply_mismatched` same-step correlation); the
  cross-sample half it cannot express (correlating the code reply's state with the later
  token issue) still needs the witness-var idiom (`state_matched`) - task 8B territory.

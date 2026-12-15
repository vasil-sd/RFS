# Phase 19, Task 7 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_7.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.
>
> Back-filled 2026-12-15 from commit 228cb6d (the task was committed without its
> status file - a protocol step-m gap); verification rows below were re-run on
> the current tree at back-fill time, not copied from the original session.

## Added source files

| Name | Description |
|---|---|
| - | none (docs + one script; no Rust) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| - | - | none |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `BUILD.md` | changed (section 5 rewritten, ~104 lines) | the flat "run at minimum + additional checks depending on what changed" list replaced by the T0-T3 tier table: T0 (build/fmt/clippy/lib - EVERY change), T1 (T0 + the `rfs-dev test-scope` selection - the default for small changes), T2 (full root + workspace - global-change verdict / bridge-table or data-rule change / phase close-out), T3 (T2 + smt dual-workspace + generated-code + bounded fuzz smoke - codegen/MC/SMT/generated-output changes, close-out, scheduled run) + the floor rule stated verbatim + the change-class obligations no tier replaces. Every old section-5 bullet was assigned to a tier in action 7.1's mapping and appears (or is subsumed by a scope selection) in the new table - nothing dropped. The RUSTC_WRAPPER activation preamble survives byte-for-byte |
| `START.md` | changed (14 lines) | the task->read/do/verify table's Verify column routes every task type through "T0 always + `rfs-dev test-scope` selection (`BUILD.md` section 5 tiers)"; workflow rule 6 updated from "keep cargo test/clippy/fmt green" to "run the tier your change owes (BUILD.md section 5) - T0 always, scope the rest with test-scope, full matrix only per its mandatory cases"; section 7's build-and-test block gains the one-line tier pointer. No other START.md line disturbed |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `scripts/full_matrix.sh` | new (77 lines) | the scheduled full run: activation preamble (incl. the /dev/null heal + RUSTC_WRAPPER export), the puppeteer symlink precondition (TOOLCHAIN.md section 6.4 - the recurring environment regression scoped runs cannot see), then T0-T3 end-to-end with per-suite wall-clock timing appended to `target/full_matrix.log` (gitignored); exit nonzero on the first failing suite. A CONVENTION + SCRIPT, not CI infrastructure |

## Changed functionality
- none (no tool behavior changed - this is the documentation half of Proposal B; PROTOCOL.md section 6 (task 4) states the rule exists, BUILD.md section 5 IS the table a session consults).

## Removed functionality
- none (the old flat checklist's content lives on inside the tiers or as scope selections - the tiers reorganize, they do not remove).

## New functionality
- The T0-T3 tiered verification matrix as the operative checklist: a change owes exactly one tier, DETERMINED by `rfs-dev test-scope` and the change class - not chosen by the session.
- The scheduled-full-run convention + script: independent of any change, the full T3 matrix runs at phase close-outs and on a manual schedule, catching environment regressions (the standing example: the recurring mmdc/puppeteer cache loss) that scoped runs never execute.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| - | - | no test code changed |

## Tests run status

| Name | Status |
|---|---|
| `bash -n scripts/full_matrix.sh` | OK - syntax passes (re-verified at back-fill) |
| `cargo test --test docs_md_test` | OK - 5 passed in 161.75 s (re-verified at back-fill) |
| `rfs-dev sync-check` | OK - clean, exit 0 (re-verified at back-fill) |
| T0-T3 three-document consistency (PROTOCOL.md section 6 / BUILD.md section 5 / SKILL.md test-execution section) | OK - verified in action 7.5 at the original checkpoint: tier contents + the four mandatory full-matrix cases agree verbatim across all three documents |

## Found problems/issues/mismatches
- None recorded.

## Other important findings/information
- For task 9: the T3 line's smt entry is where `RFS_RUN_FULL_SMT=1` gets exported (task 9 updates this line + the script so the env-gated full SMT leg's "runs at T3" promise is real, not aspirational).
- For task 10: the tier table's measured costs are warm-cache sums from `TEST_EFFECTIVENESS_RESEARCH.md` section 1 - the close-out re-measures every suite with the artifact cache (task 8) on and re-pins them.
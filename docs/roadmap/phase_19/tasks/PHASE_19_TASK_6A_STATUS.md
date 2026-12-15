# Phase 19, Task 6A - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_6A.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.
>
> Back-filled 2026-12-15 from commit 08e754e (the task was committed without its
> status file - a protocol step-m gap); verification rows below were re-run on
> the current tree at back-fill time, not copied from the original session.

## Added source files

| Name | Description |
|---|---|
| - | none |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `dev_tools/src/sync.rs` | changed | the one-character fix in `fix()`: the replacement now searches the FULLY backticked span (`"`{span}`"`) instead of only the opening backtick ("`{span}"), so the replace swaps BOTH delimiters - previously the original closing backtick was left behind, producing `` `new/path::item`` `` double-backtick corruption |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `dev_tools/SKILL.md` | changed (-2 lines) | the MOVE sequence's "KNOWN ARTIFACT - correction 6a: rewritten spans end double-backticked, check the plan's lines and repair" note dropped - the artifact no longer exists |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/fixtures/sync/moved/docs/dev/newmod.md` | changed | the moved fixture's doc now carries TWO references on one line (the blindness case: with the old pattern, the first rewrite's broken pairing pushed the second ref out of code-span status) |
| `dev_tools/tests/fixtures/sync/moved/src/newmod.rs` | changed | matching source for the two-reference fixture line |

## Changed functionality
- `rfs-dev sync-fix` rewritten spans: previously ended double-backticked (`` `new`` ``); now clean single-backtick spans. Output of a correct fix is byte-identical to what a hand rewrite would produce.

## Removed functionality
- none.

## New functionality
- The strengthened sync test catches the corruption class: an assertion that no rewritten output contains doubled backticks, the two-reference fixture line (both refs must resolve after the fix), and a blindness negative control proving sync-check flags a stale second reference on a multi-reference line.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `dev_tools/tests/sync_test.rs` | changed (+44 lines) | no-double-backtick assertion over rewritten output + the two-reference-line fixture case + the blindness negative control (a stale second ref on a well-formed-first-ref line must be flagged by sync-check) |

## Tests run status

| Name | Status |
|---|---|
| `cargo test -p rfs-dev --test sync_test` | OK - 6 passed in 0.00 s (re-verified at back-fill; wrapper unset per the task-3 CARGO_BIN_EXE quirk) |
| T0 (`cargo build` + `fmt --check` + `clippy --all-targets` + `test --lib`) | OK - green at the original checkpoint; clippy/fmt state re-confirmed clean for dev_tools at back-fill (zero warnings in sync.rs) |

## Found problems/issues/mismatches
- **Why the defect survived tasks 1-6:** sync-check and the original sync test are BOTH blind to double-backtick corruption - the corrupted span `` `new::item`` `` still parses as a code span whose content is the correct reference, so doc->code resolution succeeds on the broken text. Only a multi-reference line exposes it: the broken backtick pairing desynchronizes pulldown-cmark's inline parsing for the REST of the line, pushing subsequent references out of code-span status where sync-check's doc->code direction never looks. The negative control in this task pins exactly that blindness.

## Other important findings/information
- The fix is deliberately minimal (one character + comment): `fix()`'s plan rendering already showed the fully backticked span, so search and render now agree by construction.
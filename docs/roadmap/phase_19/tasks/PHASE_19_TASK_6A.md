# Phase 19, Task 6a - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Fix the sync-fix replacement-pattern defect found by task 6's action-6.1
walkthrough: every rewritten doc reference ends with a DOUBLED closing backtick
(`` `new/path::item`` ``) because the search pattern omits the closing backtick.
Strengthen the sync test so the corruption class is caught, and add a
multi-reference-line fixture that covers the blindness case (subsequent refs on
the same line falling out of code-span status).

## Context

- **The defect (verified in the task-6 walkthrough, scratch repo /tmp/rfs_walk6).**
  `dev_tools/src/sync.rs` `fix()`: the rewrite does
  `new_content.replace(&format!("`{span}"), &rewritten)` where `span` is the
  BACKTICK-FREE inline-code text (pulldown-cmark `Event::Code`) and `rewritten`
  is backtick-WRAPPED (`` `{new}::{it}` ``). The search string therefore carries
  only the OPENING backtick; the original closing backtick survives the replace,
  producing `` `new/path::item`` ``. The in-code comment ("the closing backtick
  is part of it") shows the intent - the format string just misses it.
- **Why nothing caught it.** (1) sync-check: pulldown parses `` `x` `` as a code
  span whose content is exactly `x`, so the corrupted reference still resolves -
  check-clean. (2) The committed test
  (`sync_fix_with_mapping_rewrites_the_reference_and_the_tree_becomes_clean`)
  asserts `doc.contains("`src/newmod.rs::run`")` - a substring that matches INSIDE
  the doubled form. (3) The nastier consequence: on a line with TWO references,
  the stray backtick re-pairs with the second reference's opening backtick, so
  the second reference becomes PLAIN TEXT - invisible to sync-check's doc->code
  direction. Verified: after a MOVE rewrite, a stale `src/two.rs::gamma_fn` on
  such a line went unflagged while a control `nope_fn` in a well-formed span was
  flagged.
- **The fix.** One character: search for the FULLY backticked span,
  `format!("`{span}`")`, so the replace swaps both delimiters. The replacement
  string is already correct.
- **The test strengthening.** In `dev_tools/tests/sync_test.rs`: after the apply
  run, assert the rewritten doc contains NO "``" sequence (the doubled-backtick
  signature) - this alone would have caught the defect. Extend the `moved`
  fixture's newmod.md Overview line to carry TWO backticked references on one
  line (e.g. `src/oldmod.rs::run` and `src/oldmod.rs::other`) so the blindness
  case is covered: after the fix both must resolve, and a deliberately stale
  second reference must be flagged by sync-check.
- **No behavior change beyond the delimiters.** The plan lines, exit codes,
  dry-run semantics and mapping grammar are untouched; SKILL.md's MOVE sequence
  ("Deep refactoring - per-operation data sync") cites the artifact note that
  becomes obsolete once this lands - drop the "KNOWN ARTIFACT" parenthetical from
  that section in the same commit.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3. | `--check` + `--debt` + negative controls | sync-fix is task 3's tool; its test lives in the same suite this task strengthens |
| 6. | SKILL.md deep-refactoring section | cites the artifact note that this fix obsoletes - the section edit is part of this task's commit |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| - | none in-phase | future refactoring phases run MOVE checkpoints on a clean sync-fix |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | drop the "KNOWN ARTIFACT - correction 6a" parenthetical from the MOVE sequence (the fix lands) |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/src/sync.rs` | change | the one-character search-pattern fix in `fix()` |
| `dev_tools/tests/sync_test.rs` | change | no-"``" assertion after apply + two-reference fixture line |
| `dev_tools/tests/fixtures/sync/moved/docs/dev/newmod.md` | change | second backticked reference on the Overview line (the blindness-case fixture) |

## Planned actions

### Action 6a.1 - fix the pattern + strengthen the test
Apply the one-character fix in `fix()`; add the no-doubled-backtick assertion to
the apply test; extend the moved fixture with a second reference on the same
line and assert BOTH resolve after the fix (plus a negative control: a stale
second reference is flagged by sync-check). Run `cargo test -p rfs-dev` (T0 for
dev_tools) - the strengthened suite must pass on the fixed code and FAIL on the
old pattern (verify by temporarily reverting the one character).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/sync.rs` | change | the fix itself - search for the fully backticked span so both delimiters are swapped |
| `dev_tools/tests/sync_test.rs` | change | the assertion that would have caught the defect + the blindness-case coverage |
| `dev_tools/tests/fixtures/sync/moved/docs/dev/newmod.md` | change | two references on one line - the shape that exposed the blindness |

### Action 6a.2 - obsolete the artifact note + verification checkpoint
Drop the "KNOWN ARTIFACT" parenthetical from SKILL.md's MOVE sequence (same
commit). `cargo test --test docs_md_test` green; T0 green.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/SKILL.md` | change | the note describes a defect that no longer exists - leaving it would mislead future MOVE checkpoints |

## Task deliverables
- sync-fix rewrites references with clean single-backtick spans; the test suite
  fails on any doubled-backtick output and on a stale second reference sharing a
  line with a rewritten one.

## Task exit criteria
- [ ] `fix()` searches for the fully backticked span; a reverted one-character
      pattern makes the strengthened test FAIL (negative control run).
- [ ] The moved fixture carries two references on one line; both resolve after
      the fix and a stale second reference is flagged by sync-check.
- [ ] SKILL.md's MOVE sequence no longer carries the artifact note; docs_md_test
      green; T0 green.

## Non-goals
- No change to the mapping grammar, plan format, exit codes or dry-run semantics.
- No retroactive repair of any doubled-backtick span in the real tree (verified
  absent: docs/dev + docs/llm contain "``" only inside code fences).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- This task was FILED by task 6's action 6.1 (PHASE_19_PLAN.md correction 6a)
  before the section was written - the section cites the artifact as a known
  defect with a pointer here, so the two stay consistent across the fix.

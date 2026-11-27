# Phase 18, Task 5A - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_5A.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (documentation-only task).

## Changed/removed source files

None.

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/user/LANGUAGE.md` | changed | section 7 "Transitions": a new paragraph after the general-form block stating that every transition carries exactly one explicit `next`, a self-loop is written `next <same-state>`, a body with no `next` is a parse error, and this is a deliberate design choice (implicit behaviour leads to subtle errors; RFS keeps everything explicit and visible even at the cost of extra code) |
| `docs/SEMANTICS.md` | changed | section 3.1: the "exactly one `next` is required" bullet extended with the same design-choice statement + rationale in normative register (NO implicit/invisible transition exists; a self-loop is written explicitly; a body with no `next` is ill-formed) |

## Other file changes

None.

## Changed functionality

None - documentation only; the parser already enforced the rule, this task documents WHY.

## Removed functionality

None.

## New functionality

None user-facing beyond the documented design rationale.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| (none) | - | no test change - the two docs are machine-checked by the existing doc gates, which were re-run and stay green |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK - the two edited docs parse/render clean (fences/links/mermaid) |
| `cargo test --test dev_docs_test` (9) | OK - no stale reference introduced |

## Found problems/issues/mismatches
- None recorded.

## Other important findings/information
- Both notes are kept short (2-3 sentences) per the task file's guidance - the goal is
  visibility at the point of use, with the full rationale in the plan-correction row and this
  status. No other doc needed the note: the rule is enforced by the parser and was already
  stated syntactically in both files; only the design-choice framing was missing.

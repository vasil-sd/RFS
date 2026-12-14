# Phase 19, Task 4 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_4.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (docs-only task).

## Changed/removed source files

None.

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/roadmap/PROTOCOL.md` | changed | New section 6 "Testing scopes and verification" (appended after section 5, no renumbering): names T0-T3 with one-line descriptions + pointer to BUILD.md section 5; states the scope is DETERMINED by `rfs-dev test-scope` (citing the verified rationale-table shape and the GLOBAL CHANGE verdict); the four closed full-matrix-mandatory cases; the tier-is-a-floor rule; and the pointer to `dev_tools/SKILL.md` for all details (naming the exact section titles tasks 5-6 will use). Section 5 gains the src<->test same-commit correspondence paragraph naming `test-scope --check` as warning-not-hard-gate. |

## Other file changes

None - no source, test, example, or training file touched.

## Changed functionality

None (no tooling change; PROTOCOL.md describes the already-implemented task 1-3 surface).

## Removed functionality

None.

## New functionality

None in code. The protocol now carries an explicit testing-scope obligation:
section 6 states the T0-T3 tiers exist, that `rfs-dev test-scope` determines the
owed scope (not the session), the four closed cases that mandate the full matrix,
the floor rule, and the SKILL.md pointer; section 5 extends the living-document
correspondence rule to the TEST dimension.

## Tests add/change/remove

None (no test code added; `docs_md_test` is the verification gate - it parses
every repo .md including the edited PROTOCOL.md).

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK - all_repo_docs_pass_quality_checks + mermaid/link checks green over the edited file |
| `rfs-dev sync-check` | OK - exit 0, no fragment created/orphaned by the edit |

## Found problems/issues/mismatches

None recorded. Action 4.1's tool-surface verification confirmed every cited
command/verdict behaves as written: `--base HEAD` on a clean tree prints the empty
scope; a real change prints the rationale table (`<item> -> no root -> N test(s)`);
`--symbol src/lang/parser.rs::parse_source` prints the GLOBAL CHANGE verdict;
`--check` on a no-inline-test src file (src/codegen/ident.rs) prints the WARNING
block naming each suite + reaching items; `--debt` prints "debt: N src file(s), M
with zero reachable tests". No cited-but-absent flag was found, so no plan
correction to tasks 1-3 was needed.

## Other important findings/information

- Section 6 is 38 lines - within the small-file rule; all algorithm detail (tier
  decision procedure, worked examples, refactoring checkpoints) is deliberately
  deferred to the SKILL.md sections tasks 5-6 will write, referenced by their exact
  titles ("Test execution - when and what to run", "Deep refactoring - per-operation
  data sync") so a future session can `rfs-dev doc-section` straight to them.
- The four full-matrix-mandatory cases are kept closed on purpose: a new case is a
  plan correction amending the list, never an ad-hoc escalation.

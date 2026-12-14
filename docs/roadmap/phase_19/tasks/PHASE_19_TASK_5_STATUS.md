# Phase 19, Task 5 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_5.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up phase plans.

## Added source files

None (documentation only).

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| - | - | none - no `src/`, test, example, or training file touched |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `dev_tools/SKILL.md` | changed | new top-level section "Test execution - when and what to run (the tiered protocol)" (thesis + six-step procedure + tier floor + scheduled run + five worked examples on measured numbers); "The six tools" renamed to "The seven tools"; narrative entry 7 added for `test-scope` |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| - | - | none |

## Changed functionality

None (documentation only - no tool behavior changed).

## Removed functionality

None.

## New functionality

- The tiered test-execution algorithm is now written into the skill: the full-
  matrix-only-when-really-needed thesis with its five owed-by cases, the six-step
  decision procedure (T0 always -> test-scope verdict -> exact scoped commands ->
  --check -> tier floor -> scheduled run), and five worked examples whose command
  lists were re-verified against the implemented `test-scope` on the matching diff.
- `test-scope` is now the seventh tool in the narrative index (entry 7), so a
  future session does not count six and miss it.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| - | - | none - `docs_md_test` is the gate (it parses every repo .md, incl. the edited SKILL.md) |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK |
| `rfs-dev doc-section dev_tools/SKILL.md "Test execution - when and what to run (the tiered protocol)"` | OK (exit 0, resolves by title) |

## Found problems/issues/mismatches

- The research record's validator worked example was STALE: it claimed a validator
  change owes "NO SMT" at 181 tests / 12 suites (file level). On the current tree
  the file-level scope is 327 tests / 25 suites and DOES include `ref_mc_smt_test`
  + `smt_bounded_test` - because smt-bounded mode validates, any validator symbol
  on that path reaches the SMT suites. A true LEAF check
  (`contradictory_equalities`) is 19 tests / 2 suites with no SMT. The worked
  example now cites the verified leaf-check numbers and states honestly that
  broader symbols reach SMT - no projected number was papered over (action 5.1).
- The backend-FSM example measured 161 tests / 22 suites (the research record said
  160/21) - the tree grew by one test since; the current verified number is cited.

## Other important findings/information

- All five worked-example command lists were re-run against the implemented
  `test-scope` before writing (action 5.1): doc-only -> dev_docs_test +
  docs_md_test; example spec -> 7 corpus suites + filtered generated-code;
  mermaid plugin -> exactly 9 tests / 3 suites; leaf validator check -> 19 tests /
  2 suites; backend c/fsm.rs -> 161 tests / 22 suites incl. the SMT suites.
- Costs are stated as warm-cache sums of the selected suites' measured times
  (source: `TEST_EFFECTIVENESS_RESEARCH.md` section 1) and flagged in the section
  header as relative, not absolute, so a session on other hardware reads them
  correctly.
- The section cross-references PROTOCOL.md section 6, BUILD.md section 5 (task 7),
  the task-6 "Deep refactoring" section (forward reference - not yet written), and
  the research doc. `scripts/full_matrix.sh` is likewise a task-7 forward reference.
- SKILL.md is a docs file: no inventory rows owed; `docs_md_test` is the fence/link
  gate and it is green.
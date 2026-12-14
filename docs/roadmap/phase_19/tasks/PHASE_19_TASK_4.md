# Phase 19, Task 4 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Give `docs/roadmap/PROTOCOL.md` an explicit testing-scope section: state that
different testing scopes exist (T0-T3), that the scope owed by a change is
determined by `rfs-dev test-scope`, and that the FULL matrix is mandatory only
in the stated cases - with ALL details referenced to `dev_tools/SKILL.md`. Also
extend PROTOCOL.md section 5 with the src<->test same-commit expectation that
completes the docs<->source correspondence rule. This is the user-directed note
1: PROTOCOL.md states the RULE; SKILL.md carries the ALGORITHM (tasks 5-6).

## Context

- **Current PROTOCOL.md structure (read it fully before editing).** Sections:
  1 (two main stages), 2 (planning stage, steps a-k), 3 (implementation stage,
  steps a-u), 4 (impact calculation - the inventory Depends consultation rule),
  5 (docs<->source correspondence - the inventories are living documents,
  same-commit updates, the string-masked audit as the check). The new testing-
  scope section becomes **section 6** (append after section 5 - do NOT renumber
  existing sections; TASKS.md history and prior phase docs cite them by number).
- **What section 6 must state (the rule, not the algorithm).**
  1. Different testing scopes exist: T0 (build/fmt/clippy/lib - every change),
     T1 (T0 + the `test-scope` selection - the default for small changes), T2
     (full root + workspace matrix), T3 (T2 + smt + generated-code + fuzz smoke).
     One line per tier - the full table with required-tier rules lives in
     BUILD.md section 5 (task 7 rewrites it); PROTOCOL.md names the tiers and
     points there.
  2. The scope owed by a change is DETERMINED, not chosen: run `rfs-dev test-
     scope` on the diff before verifying; its rationale table names every
     selected suite and why; its GLOBAL CHANGE verdict (pipeline-root reach)
     overrides all scoping and mandates the full matrix.
  3. The FULL matrix (T2/T3) is mandatory ONLY when: the tool printed the
     global-change verdict; a bridge table (`dev_tools/data/*.tsv`) or a data
     rule changed; at phase close-out (PROTOCOL.md section 3 step r already
     requires the exit-criteria check - this makes its verification explicit);
     or on the scheduled full run (the convention task 7 installs in BUILD.md -
     independent of any change, catching environment regressions scoped runs
     cannot see).
  4. ALL details - the tier decision procedure, the scoping algorithm, the
     worked examples, the refactoring sync checkpoints - are in `dev_tools/
     SKILL.md` (the sections tasks 5-6 write). PROTOCOL.md carries no algorithm
     prose; it states the obligation and points at the skill.
  5. The tier is a FLOOR: scoping never replaces T3 for a codegen/MC/SMT/
     generated-output change - the bridges force the higher tier explicitly, and
     a session may always run MORE than owed, never less.
- **The section-5 extension (src<->test correspondence).** Section 5 today says
  every commit adding/removing/renaming a fn/type updates the inventory rows in
  the SAME commit, checked by the string-masked audit. Append one paragraph:
  the same discipline extends to the TEST dimension - a commit that changes a
  src symbol's observable behavior is expected to touch at least one test in its
  `test-scope` scope OR record why not in the TASKS.md entry; `rfs-dev test-
  scope --check` (task 3) prints the warning list when neither happened, and its
  output IS the run list. Enforced by review convention + the warning - NOT a
  hard gate (hard gates on "tests must change" produce ritual test edits). This
  makes section 5's title truth: docs<->source AND tests<->source
  correspondence, both living-document rules.
- **Placement discipline.** PROTOCOL.md is a roadmap file parsed by
  `docs_md_test` (fence/link validity) but NOT part of the dev_docs fragment
  system (no `//! Docs:` pointers reference it - verify with `rfs-dev sync-
  check` after editing, not before: the edit must not create or orphan any
  fragment). Keep the section short - the file's own rule is "all files here
  are small by design"; the algorithm detail that tempts you to write belongs in
  SKILL.md (task 5), not here.
- **Why tool-first ordering matters here.** Tasks 1-3 landed the complete tool
  surface (`test-scope`, bridges, `--check`/`--debt`). This task's text names
  real verbs and real verdicts - write them against the IMPLEMENTED behavior
  (run each named command once before citing its output shape), so PROTOCOL.md
  never describes a flag that does not exist.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3. | `--check` + `--debt` + negative controls | the section-5 extension names `test-scope --check` as the gate; the tool must exist and behave as cited before the protocol text lands |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 7. | BUILD.md T0-T3 tiered matrix + START.md update | BUILD.md section 5 is the table PROTOCOL.md section 6 points at; START.md's workflow rule cites both |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/roadmap/PROTOCOL.md` | change | new section 6 "Testing scopes and verification" + the section-5 src<->test paragraph |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| - | - | none - no source, test, example, or training file touched; `docs_md_test` is the verification gate (it parses every repo .md) |

## Planned actions

### Action 4.1 - verify the tool surface as implemented
Run each command this task will cite: `rfs-dev test-scope --base HEAD` (clean-
tree empty scope), a real small diff's scope + rationale table, the global-
verdict case (a parser-root symbol via `--symbol`), `--check`'s warning block,
`--debt`'s output shape. Record the exact output shapes - the protocol text
quotes them.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | read-only verification - PROTOCOL.md must cite implemented behavior, not planned behavior; a flag cited but absent would break every future session that trusts the protocol |

### Action 4.2 - write section 6 "Testing scopes and verification"
Append after section 5: the five statements from Context (tiers named with one-
line descriptions + pointer to BUILD.md section 5; scope is determined by
`rfs-dev test-scope`, not chosen; the four full-matrix-mandatory cases; the
pointer to `dev_tools/SKILL.md` for ALL details; the floor rule). No algorithm
prose - obligations and pointers only.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/PROTOCOL.md` | change (new section 6, after section 5) | user note 1 - the protocol explicitly states different testing scopes exist and references SKILL.md for details; existing sections keep their numbers (history cites them) |

### Action 4.3 - extend section 5 with the src<->test paragraph
Append the correspondence paragraph from Context to section 5 (same-commit
test-scope expectation, `--check` as the gate whose output is the run list,
warning-not-hard-gate rationale).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/roadmap/PROTOCOL.md` | change (section 5 append) | completes the docs<->source analogy: tests<->source correspondence becomes a protocol obligation with the same living-document discipline |

### Action 4.4 - verification checkpoint
`cargo test --test docs_md_test` green (fences/links valid in the edited file);
`rfs-dev sync-check` clean (no fragment created/orphaned); re-read the section
against FORMATTING.md's small-file rule - if it grew past ~40 lines, move prose
to the SKILL.md task's scope.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | docs_md_test + sync-check are the gates; no file change beyond PROTOCOL.md itself |

## Task deliverables
- `docs/roadmap/PROTOCOL.md` section 6 - the explicit testing-scope rule (tiers
  named, scope determined by test-scope, full-matrix-mandatory cases, SKILL.md
  pointer, floor rule).
- The section-5 src<->test correspondence paragraph.

## Task exit criteria
- [ ] PROTOCOL.md section 6 exists after section 5 (no renumbering) and states:
      different testing scopes exist (T0-T3 named); the scope is determined by
      `rfs-dev test-scope`; the full matrix is mandatory in exactly the stated
      cases; details are in `dev_tools/SKILL.md`.
- [ ] Every command/verdict cited in section 6 was run and behaves as cited
      (action 4.1's verification recorded).
- [ ] Section 5 carries the src<->test same-commit expectation naming `test-
      scope --check` as warning-not-hard-gate.
- [ ] `cargo test --test docs_md_test` green; `rfs-dev sync-check` clean.
- [ ] The section obeys the small-file rule (no algorithm prose - that is task
      5's SKILL.md content).

## Non-goals
- No BUILD.md / START.md changes - task 7 (the tier TABLE and the workflow-rule
  update land there; this task only names the tiers and points).
- No SKILL.md algorithm sections - tasks 5-6.
- No tooling changes: if action 4.1 finds a cited behavior missing or different,
      the fix is a PLAN CORRECTION to the offending task (1-3), not a silent
      tool edit here - PROTOCOL.md describes, it does not implement.
- No renumbering of existing PROTOCOL.md sections (TASKS.md history and prior
  phase docs cite them by number).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- The four full-matrix-mandatory cases are deliberately closed: a future session
  asking "do I owe the full matrix?" gets a yes/no from the list, not a judgment
  call. If a new case becomes necessary, it is a plan correction that amends this
  list - never an ad-hoc escalation.
- Keep the SKILL.md pointer exact: name the section titles tasks 5-6 will use
  ("Test execution - when and what to run", "Deep refactoring - per-operation
  data sync") so a future session can `rfs-dev doc-section dev_tools/SKILL.md
  <title>` straight to the detail.

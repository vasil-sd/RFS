# Phase 19, Task 5 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Write the detailed test-execution algorithm into `dev_tools/SKILL.md`: the
decision procedure from change to tier to scoped suites, the full-matrix-only-
when-really-needed rule with its four mandatory cases, and worked examples on
the MEASURED numbers - so a future session reading START.md + the roadmap set +
this skill knows exactly when and what to run without re-deriving anything. This
is where the "details" that PROTOCOL.md section 6 (task 4) points to live.

## Context

- **SKILL.md's current structure (read it fully before editing).** Sections:
  the governing rule + build/verify preamble; "CLI reference (complete)" (all
  seven tools' usage blocks - task 1 added test-scope's); "The six tools - when
  to use each" (numbered narratives 1-6); "No tool - use the normal mechanism
  instead"; "Session integration". This task: (a) renames "The six tools" to
  "The seven tools" and adds narrative entry 7 for `test-scope` (when to use it:
  before verifying ANY change, and at every refactoring checkpoint - the latter
  is task 6's territory, cross-referenced); (b) inserts a NEW top-level section
  **"Test execution - when and what to run (the tiered protocol)"** between the
  seven-tools section and "No tool" - that is the algorithm.
- **The algorithm to write (the decision procedure).** A session after any
  change follows, in order:
  1. Run T0 always: `cargo build && cargo fmt --check && cargo clippy
     --all-targets && cargo test --lib` (~1-2 min warm). No change is verified
     without it - it is the universal floor.
  2. Run `rfs-dev test-scope` on the diff (default `--base HEAD`). Read its
     verdict FIRST: if it printed GLOBAL CHANGE (a pipeline root - parser entry,
     validator entry, IR wire format - is in the reverse closure), stop
     reasoning and run the full matrix (T2 or T3 per step 5's class rule).
  3. Otherwise run EXACTLY the emitted scoped commands (T1) - never more, never
     less, unless the user directs otherwise in the conversation. The rationale
     table names every selected suite and the changed item that reached it; if a
     suite looks wrong, the table shows why - trim or widen only with that
     evidence, and record the deviation in the TASKS.md entry.
  4. Run `rfs-dev test-scope --check`: if it warns (scope neither updated nor
     run), either run the warned suites or record the reason in the TASKS.md
     entry - the warning is the record-keeping trigger, not a blocker.
  5. The tier FLOOR by change class (scoping never goes below this): codegen /
     MC / SMT / generated-output changes owe T3 (the bridges force it - a
     backend-file scope includes the parity/MC/smt suites); a bridge table or
     data rule change owes T2; phase close-out owes T3 regardless of scope;
     everything else owes T1. A session may always run MORE than owed, never
     less.
  6. The scheduled full run: independent of any change, the full matrix (T3 via
     `scripts/full_matrix.sh`, task 7) runs at phase close-outs and on a manual
     schedule - it catches environment regressions (the recurring mmdc/puppeteer
     cache loss is the standing example: scoped runs never execute the real-tool
     suites, so only the scheduled full run sees that failure class).
- **Worked examples to include (MEASURED numbers from the research record -
  `TEST_EFFECTIVENESS_RESEARCH.md` section 1; verify each command list against
  what `test-scope` actually emits on a matching fixture diff before writing it):**
  - doc-only change (a docs/user/*.md edit): scope = docs_md_test + dev_docs_
    test + info_format_test's DESIGN-sec-6 parity (only if DESIGN.md changed) -
    ~3 min instead of the ~2 h full matrix.
  - one valid example spec (examples/valid/<n>.rfs): the corpus-walking suites
    (example_corpus, info_format, diagram_render_parity, backend_parity,
    prod_parity, benchmark_mc, liveness_mc) + that spec's generated-code module
    + its example_projects leg if it has one - ~5-8 min.
  - a diagram plugin fix (src/cli/commands/diagram/mermaid.rs): exactly 9 tests
    (diagram_render_parity 6 + info_format 1 + utils 2) - ~10 s of test time.
  - a validator check tweak (one fn in src/lang/validator.rs): the symbol's
    reverse closure - tens of tests across lib + codegen_test + ref_mc_* +
    utils, NO example_projects, NO SMT - ~4 min at file level (181 tests / 12
    suites), less at symbol level.
  - a backend FSM lowering change (backends/c/fsm.rs): 160 tests / 21 suites +
    filtered example legs + generated-code - ~15-20 min, still large - correctly
    so, and the rationale table shows why each suite is in.
  Each example states: the diff shape, the test-scope verdict line, the emitted
  commands, the measured cost, and the tier floor that applied.
- **The full-matrix-only-when-really-needed rule (stated verbatim in the
  section).** The full matrix is owed ONLY by: a global-change verdict; a bridge
  table / data rule change (T2); a codegen/MC/SMT/generated-output change (T3
  floor); phase close-out (T3); the scheduled run (T3). Every other change owes
  T0 + its scoped T1 selection. This sentence is the section's thesis - put it
  first.
- **Cross-references.** The section points to: PROTOCOL.md section 6 (the rule
  this algorithm implements), BUILD.md section 5 (the tier table with required-
  tier rules - task 7), task 6's refactoring-sync section (checkpoints invoke
  test-scope --check), and the research doc (the measured numbers' source).
  Use `rfs-dev doc-section`-resolvable heading titles so future sessions can
  fetch this section by path.
- **Inventory discipline.** SKILL.md is a docs file - no inventory rows owed.
  But `docs_md_test` parses it: fences must close, links must resolve. Verify
  with the suite after editing.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 1. | test-scope core | the verdicts and commands the algorithm cites must exist |
| 2. | Dispatch + data bridge tables | the worked examples quote BRIDGED scope numbers (c/fsm.rs -> 160, mermaid -> 9) - unbridged numbers would mis-teach |
| 3. | `--check` + `--debt` | step 4 of the procedure cites --check's warning behavior |
| 4. | PROTOCOL.md testing-scope section | this section is the detail that section points at; writing it first would leave a dangling pointer |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 7. | BUILD.md T0-T3 tiered matrix + START.md update | BUILD.md/START.md cite this section as the algorithm reference |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | new "Test execution - when and what to run (the tiered protocol)" section + "six tools" -> "seven tools" rename + narrative entry 7 for test-scope |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| - | - | none - documentation only; docs_md_test is the gate |

## Planned actions

### Action 5.1 - verify every cited number and command
For each worked example, construct the matching fixture diff (or use a real
scratch diff in a temp worktree) and run `rfs-dev test-scope` on it: record the
actual verdict line, the actual emitted commands, and time the scoped run. The
worked examples quote ONLY verified output - a projected number in SKILL.md
becomes a mis-teaching artifact every future session trusts.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | read-only verification against the implemented tool - the skill doc's authority comes from citing measured, reproducible behavior |

### Action 5.2 - write the algorithm section
Insert "Test execution - when and what to run (the tiered protocol)" between
the seven-tools section and "No tool": the thesis sentence (full matrix only
when really needed + the five owed-by cases), the six-step decision procedure,
the tier floor rule, the scheduled full run convention, and the five worked
examples with their verified command lists and measured costs. Cross-reference
PROTOCOL.md section 6, BUILD.md section 5, and task 6's section by exact
doc-section-resolvable titles.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/SKILL.md` | change (new top-level section) | user note 2a - the detailed when/what algorithm with full-matrix-only-when-really-needed; PROTOCOL.md states the rule, this section IS the detail it points to |

### Action 5.3 - seven-tools rename + test-scope narrative
Rename "The six tools - when to use each" to "The seven tools - when to use
each" and add entry 7: `test-scope` - when to use it (before verifying any
change; at every refactoring checkpoint per the next section; `--debt` for the
standing coverage question), its one-line purpose, and a pointer to the new
algorithm section for the full procedure.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/SKILL.md` | change (heading rename + entry 7) | the tool is seventh; the narrative index must say so or a future session counts six and misses it |

### Action 5.4 - verification checkpoint
`cargo test --test docs_md_test` green (fences/links); `rfs-dev doc-section
dev_tools/SKILL.md "Test execution"` resolves the new section by heading path
(the cross-reference contract); re-read the section as a future session would:
START.md + roadmap set + this file only - no step may require knowledge from
elsewhere.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | docs_md_test + doc-section resolution are the gates; the entry-point self-test is the real acceptance check |

## Task deliverables
- `dev_tools/SKILL.md` section "Test execution - when and what to run (the
  tiered protocol)" - thesis, six-step procedure, tier floor, scheduled run,
  five verified worked examples.
- The seven-tools rename + test-scope narrative entry.

## Task exit criteria
- [ ] The section states the full-matrix-only-when-really-needed rule with its
      five owed-by cases verbatim-citable.
- [ ] Every worked example's command list matches `test-scope`'s actual output
      on the matching diff (action 5.1 verified) and its cost is a measured
      number, not a projection.
- [ ] The six-step procedure is executable from START.md + roadmap set +
      SKILL.md alone (the entry-point self-test).
- [ ] "The seven tools" heading + entry 7 present; `rfs-dev doc-section` resolves
      the new section by title.
- [ ] docs_md_test green.

## Non-goals
- No refactoring-sync algorithm - task 6 (cross-referenced, not written).
- No BUILD.md/START.md/PROTOCOL.md edits - tasks 4 and 7 own those files; this
  task only cites them.
- No tooling changes: if a worked example cannot be reproduced, that is a bug in
      tasks 1-3 - file it as a plan correction, do not paper over it with a
      projected number.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- Keep the worked examples' diff shapes minimal (one file each) - they teach the
  verdict->commands mapping, not diff archaeology. A multi-file example belongs
  in the research doc, not the skill.
- The measured costs are warm-cache numbers on this machine; state that in the
  section header so a future session on different hardware reads them as
  relative, not absolute.

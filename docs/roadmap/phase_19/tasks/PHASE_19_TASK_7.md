# Phase 19, Task 7 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Install the T0-T3 tiered verification matrix as the operative checklist: rewrite
`BUILD.md` section 5 from the flat "run at minimum + additional checks depending
on what changed" list into explicit tiers with required-tier rules, add the
scheduled-full-run convention and its script, and update `START.md`'s task table
and workflow rules so every future session enters the tiered protocol. This is
Proposal B's documentation half - PROTOCOL.md section 6 (task 4) states the rule
exists; this task IS the table a session consults.

## Context

- **BUILD.md section 5 today (read it fully before rewriting).** It says: after
  any non-trivial change run at minimum `cargo build && cargo test && cargo
  clippy --all-targets && cargo fmt --check` (with the RUSTC_WRAPPER export
  preamble - KEEP that preamble verbatim, it is task 3K's /dev/null defense),
  then a bullet list of "additional checks depending on what changed" (parser/
  validator/examples -> example_corpus_test; codegen/backends -> test-generated-
  code; training sets -> the extract/build/test trio; syntax -> DESIGN/KB update;
  SMT -> feature rebuild + z3 env; adapters/example crates -> workspace tests +
  handler runs; fuzz pipelines -> e2e_fuzz; external-tool resolution -> the
  hardcoded-path grep; diagrams -> diagram_render_parity; docs/dev+llm -> dev_
  docs_test; dev_tools -> cargo test -p rfs-dev; parser/validator/IR/codegen/MC
  -> bounded fuzz smoke). EVERY one of those bullets must be preserved inside
  some tier - the tiers reorganize, they do not remove (an exit criterion).
- **The tier table to write (one line per tier + the required-tier rules).**
  - T0 - `cargo build && cargo fmt --check && cargo clippy --all-targets &&
    cargo test --lib` (~1-2 min warm). Required by EVERY change - the universal
    floor, replacing today's "run at minimum" line (note: T0 drops the full
    `cargo test` from the minimum - that is the whole point; the integration
    suites move to T1+).
  - T1 - T0 + the `rfs-dev test-scope` selection (run the tool on the diff, run
    its emitted commands). Required by any src/ or data-file change - the default
    for small changes. The scope's rationale table is recorded in the TASKS.md
    entry (which suites ran, which were skipped and why).
  - T2 - full root `cargo test` (754) + `cargo test --workspace` (906). Required
    by: a global-change verdict from test-scope; any change to a bridge table
    (`dev_tools/data/*.tsv`) or a data rule; phase close-out.
  - T3 - T2 + `cargo test --features smt` (815 root / 967 workspace, z3 env per
    TOOLCHAIN.md section 5.2) + `cargo test-generated-code` (1825) + the bounded
    toolchain-fuzz smoke (BUILD.md section 6). Required by: codegen/MC/SMT/
    generated-output changes; phase close-out; the scheduled full run.
  - The FLOOR rule, stated verbatim: the tier is a floor, not a target - scoping
    never replaces T3 for a codegen/MC/SMT/generated-output change (the bridges
    force it explicitly); a session may always run MORE than owed, never less.
- **The scheduled full run convention + script.** `scripts/full_matrix.sh`:
  the activation preamble (RUSTC_WRAPPER etc. - copy from BUILD.md section 2's
  block), the puppeteer symlink precondition (`ln -sfn /workspace/host/.cache/
  puppeteer ~/.cache/puppeteer` - the recurring environment gap, TOOLCHAIN.md
  section 6.4), then T3 end-to-end with per-suite timing captured to a log. It
  is a CONVENTION + SCRIPT, not CI infrastructure (a non-goal): invoked at phase
  close-outs and on a manual schedule; its existence is documented in BUILD.md
  section 5 so a future session knows the full matrix runs even when no change
  "deserves" it - that is what catches environment regressions scoped runs never
  execute (the mmdc/puppeteer failure class, six recorded occurrences).
- **START.md changes (two precise edits).** (1) The task->read/do/verify table's
  Verify column: the generic "Full checklist (BUILD.md section 5)" entries become
  "T0 always + `rfs-dev test-scope` selection (BUILD.md section 5 tiers)" - the
  table routes every task type through the tiered protocol. (2) Workflow rule 6
  ("Keep cargo test, clippy, fmt green, and keep the docs synchronized...")
  becomes: run the tier your change owes (BUILD.md section 5) - T0 always, scope
  with `rfs-dev test-scope`, full matrix only per its mandatory cases; keep the
  docs-sync half of the rule verbatim. START.md's section-7 build/test essentials
  block gains the one-line tier pointer. Do NOT rewrite START.md's other content
  - it is the session entry point and every other line is load-bearing.
- **Cross-reference consistency.** After this task, three documents describe the
  tiers: PROTOCOL.md section 6 (the rule - task 4), BUILD.md section 5 (the table
  - this task), SKILL.md's test-execution section (the algorithm + worked examples
  - task 5). They must agree on tier names, contents, and mandatory cases - verify
  by re-reading all three after editing (a one-line discrepancy between them is
  how a future session picks the wrong tier).
- **Verification gates.** docs_md_test parses BUILD.md + START.md (fences/links);
  the RUSTC_WRAPPER preamble must survive the rewrite byte-for-byte (it is cited
  by TOOLCHAIN.md section 4 and the activation blocks); `rfs-dev sync-check`
  clean (no pointer references BUILD.md section 5's old bullet shapes - check
  whether any docs/dev or docs/llm fragment cites a specific bullet; if so, update
  the citation in the same commit per PROTOCOL.md section 5).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 4. | PROTOCOL.md testing-scope section | BUILD.md section 5 is the table PROTOCOL.md section 6 points at - writing the table first would leave the protocol's pointer dangling, and the tier names must already be fixed by the protocol text |
| 5. | SKILL.md test-execution algorithm | the worked examples cite BUILD.md section 5 as the tier-table reference; the three documents must agree, and the skill's examples were verified against the tiers this task installs |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 10. | Close-out: measured baseline re-pin | the close-out runs T3 via the convention this task installs and re-pins section 3's numbers against the tier table |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `BUILD.md` | change | section 5 rewritten as the T0-T3 tier table + required-tier rules + floor rule + scheduled-run convention; section 3 gains a one-line pointer to the tiers; the RUSTC_WRAPPER preamble preserved verbatim |
| `START.md` | change | task-table Verify column routes through the tiers; workflow rule 6 updated; section-7 essentials gain the tier pointer |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `scripts/full_matrix.sh` | new | the scheduled full run: activation preamble + puppeteer precondition + T3 end-to-end with per-suite timing to a log |

## Planned actions

### Action 7.1 - inventory the old section-5 bullets
List every "additional checks" bullet in today's BUILD.md section 5 and assign
each to a tier (most map to T1 scope selections - e.g. "touched codegen -> test-
generated-code" becomes the T3 floor for codegen changes; "touched docs/dev ->
dev_docs_test" becomes a data rule already in task 2's table). Record the
assignment - it is the proof nothing was dropped.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | read-only mapping - the preservation proof behind the exit criterion "every old bullet lives inside some tier" |

### Action 7.2 - rewrite BUILD.md section 5 as the tier table
Write the T0-T3 table (contents from Context), the required-tier rules, the floor
rule verbatim, and the scheduled-full-run convention naming scripts/full_matrix.
sh. Keep the RUSTC_WRAPPER preamble byte-for-byte. Add the one-line pointer in
section 3 ("verification tiers: section 5").

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `BUILD.md` | change (section 5 rewrite + section 3 pointer) | the operative checklist becomes tiered - a session consulting BUILD.md gets floors and mandatory cases, not an always-everything minimum |

### Action 7.3 - write scripts/full_matrix.sh
The script per Context: activation preamble (copied from BUILD.md section 2),
puppeteer symlink precondition with a comment citing TOOLCHAIN.md section 6.4,
T0-T3 in sequence with `time` per suite and output to `target/full_matrix.log`
(gitignored path - verify .gitignore covers target/). Exit nonzero on any suite
failure. `bash -n` syntax check + one real run is task 10's job (this task only
writes + syntax-checks the script).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `scripts/full_matrix.sh` | new | the scheduled full run as a convention + script (not CI) - the environment-regression catcher that scoped runs structurally cannot be |

### Action 7.4 - update START.md (the two precise edits)
Edit the task-table Verify column entries and workflow rule 6 per Context; add
the section-7 tier pointer. Re-read START.md end-to-end after editing - it is the
session entry point and the edit must not disturb any other line.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `START.md` | change (task table + rule 6 + section-7 pointer) | every future session enters through START.md - if it still says "run the full checklist", the tiers are dead letter |

### Action 7.5 - three-document consistency check + gates
Re-read PROTOCOL.md section 6, BUILD.md section 5, and SKILL.md's test-execution
section side by side: tier names, contents, and mandatory cases must agree
exactly. `cargo test --test docs_md_test` green; `rfs-dev sync-check` clean (fix
any citation of an old bullet shape in the same commit); T0 green.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | the consistency check is the real acceptance test - three documents describing one protocol must not drift from each other |

## Task deliverables
- `BUILD.md` section 5 - the T0-T3 tier table with required-tier rules, floor
  rule, and scheduled-run convention; section 3 pointer.
- `scripts/full_matrix.sh` - the scheduled full run script.
- `START.md` - task table + workflow rule 6 + section-7 pointer updated to the
  tiered protocol.

## Task exit criteria
- [ ] Every old section-5 bullet is assigned to a tier in action 7.1's mapping
      and appears (or is subsumed by a scope selection) in the new table -
      nothing dropped.
- [ ] The RUSTC_WRAPPER preamble survives byte-for-byte; docs_md_test green;
      sync-check clean.
- [ ] T0-T3 contents + mandatory cases agree across PROTOCOL.md section 6,
      BUILD.md section 5, and SKILL.md's test-execution section (action 7.5).
- [ ] START.md's task table routes every task type through "T0 always + test-
      scope selection" and rule 6 states the tier obligation; no other START.md
      line disturbed.
- [ ] `bash -n scripts/full_matrix.sh` passes; the script names the puppeteer
      precondition and the T3 suite list.

## Non-goals
- No tooling changes (test-scope is complete after task 3; this task only cites
  it).
- No CI infrastructure: full_matrix.sh is a manual/convention script - no cron,
  no pipeline config, no new system (a phase non-goal).
- No changes to section 3's per-suite EXPECTED RESULTS (those are re-pinned in
  task 10 after caching lands - this task only adds the pointer line).
- No PROTOCOL.md / SKILL.md edits beyond what tasks 4-5 already wrote (the
  consistency check reads them; it does not rewrite them - a discrepancy found is
  a plan correction to the owning task).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- If action 7.1 finds an old bullet that fits no tier (a check that is neither
  scope-selectable nor a floor), the answer is usually "it is a data rule" -
  verify task 2's data_rules.tsv covers it; if not, that is a plan correction to
  task 2's table, applied here as a same-commit table edit with its sync test re-run.
- The tier costs quoted in the table are warm-cache measurements from the research
  record - label them as such ("~1-2 min warm") so a cold-tree reader does not
  mistake them for guarantees.

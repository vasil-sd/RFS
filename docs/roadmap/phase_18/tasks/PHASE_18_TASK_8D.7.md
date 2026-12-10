# Phase 18, Task 8D.7 - Docs sync + grammar-model/IDE/schema sync + inventory + full verification

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. Final subtask of the 8D split; runs after 8D.5 (corpus demo
> landed), BEFORE task 9 (training sync) and task 10 (close-out). Completes the
> `value_at` operator documentation for all four designators and closes out 8D.

## Goal
Bring every document and machine-checked model into line with the completed
`value_at(trigger, …)` / `value_at(trigger_prev, …)` implementation: complete the
normative SEMANTICS.md treatment (all four designators, trigger-sample definition,
vacuity-at-trigger-0, scoping rule), the user docs (PROPERTIES.md operator entry +
worked walkthrough, MODEL_CHECKING.md per-mode treatment, LANGUAGE.md if the
expression-language section names the designators), the INEXPRESSIBLE.md note (8D
landed - new capability, no row retired), and the machine-checked grammar models
that 8D.6 synced for now/prev (EBNF model, spec-json schema/model, TextMate
grammar) - extended to the two new keywords. Then inventory rows + audit EXACT and
the full verification matrix.

## Context

### The docs surface (what each file needs)
- **`docs/SEMANTICS.md` section 5.6** (the normative `value_at` subsection, written
  by 8C): the designator table currently marks trigger/trigger_prev as "reserved
  (task 8D)" - complete both rows with their implemented semantics; add the
  TRIGGER-SAMPLE definition (the three obligation shapes where it exists: BE /
  always implication consequent, top-level one-shot BE at sample 0); add the
  vacuity-at-trigger-0 rule (instance triggered at sample 0 + trigger_prev in body =
  vacuously satisfied; trigger-at-0 well-defined = initial configuration) alongside
  the existing prev vacuity rules; add the scoping rule (where trigger references
  are legal - and the strict consequent reading: a BE buried under another
  constructor in the consequent has no trigger); note the interaction with 8B's
  payload capture (they compose freely - value_at reads STATE vars, captures read
  PAYLOAD fields) and with weak-at-trace-death (3A). Section 9.9 (SMT encoding
  notes): add the anchor-step / anchor-1 var-reference encoding + the vacuity gates
  (the in-process engine's instance-true rendering, the one-shot skip).
- **`docs/user/PROPERTIES.md`**: section 4's operator entry for value_at (8C wrote
  it for now/prev with trigger forms "noted as task 8D") - complete it for all four
  designators; add a worked walkthrough in the section-11 style (the visualized-
  temporal-operator convention: formula on top, per-sample explanation, HOLD +
  VIOLATION cases backed by REAL pinned mc-ref output quoted verbatim) on 8D.5's
  demo example - the trigger-correlation PASS and its FAIL twin's pinned CE. The
  full visualized treatment of all four designators is task 8E's scope (scheduled
  after this) - this task completes the REFERENCE entries, 8E adds the deep
  walkthrough series.
- **`docs/user/MODEL_CHECKING.md`**: the per-mode treatment paragraph (exact: monitor-
  carried trigger snapshots; smt-bounded: anchor-step var references, no carry) +
  the summary-table row for value_at completed for all four designators (8C wrote
  the prev/now row).
- **`docs/user/LANGUAGE.md`**: section 9 (expression language) - if it carries an
  operator table or typing rules that name value_at, complete the trigger forms
  (verify from the validator, not guessed: trigger expressions type as their inner's
  type; formula-position only).
- **`INEXPRESSIBLE.md`** (project root): a note in the value_at record (the C1 row's
  ADOPTED paragraph names tasks 8C + 8D) that 8D landed - the trigger forms are NEW
  CAPABILITY, not a C1/C5 fix: C1 was fixed by 8C's prev; C5 stays out of reach for
  the whole value_at family (unbounded history + guard access). No row flips to
  RESOLVED.
- **Machine-checked grammar models** (the 8D.6 cluster-A lesson - 8D.6 synced these
  for now/prev; 8D adds two keywords that MUST be added in the same close-out or the
  info_format/utils tests go red again): `src/cli/info_format/ebnf_grammar.rs` - the
  value_at primary-expr rule's time choice gains `trigger` / `trigger_prev`
  terminals; `src/cli/info_format/mod.rs` - the spec-json model's value_at variant
  time enum gains both values; `crates/examples/json_schema_ci/work/schemas/spec-
  json.json` - the committed schema's time enum gains both values (the CI fixture
  specs need no change - none uses the forms yet); `ide/textmate/rfs.json` - the
  now/prev keyword match gains trigger/trigger_prev. The utils_test IDE-grammar
  keyword-coverage test asserts every KEYWORDS entry is matched by the grammar - it
  goes red the moment 8D.1 lands the keywords if this sync is skipped, so it can
  also run as an early check inside 8D.1's session (record which).

### Inventory (same-commit rule)
Every new fn/type/test from 8D.1-8D.5 gets its `docs/llm/SRC_STRUCTURE.md` /
`TEST_STRUCTURE.md` row in THIS task (the subtasks deliberately deferred inventory
work to keep them focused - record that convention in each status file): the two
validator walkers, the sig_uses_trigger / mon_uses_trigger family, the Se variants'
rendering fns if named, the new test fns (five-surface pins, inline pins, corpus
legs). Bump the llm line budgets if the rows push them over (8C bumped SRC 1957->
1970, TEST 1602->1615 - measure, don't guess). `rfs-dev inventory add/update` for
row ops (never hand-edit), `rfs-dev inventory audit` must end EXACT with zero per-
file diffs.

### Full verification matrix (the close-out bar)
- `cargo build --workspace`
- `cargo test --workspace --no-fail-fast` - all green, corpus counts at the new pins
- `cargo test --workspace --features smt --no-fail-fast` - all green INCLUDING the
  generated C SMT runtime compilation (the 8D.6 stray-line failure mode: a plain
  workspace run never compiles it - the smt-feature run is the proof; BOTH runs are
  mandatory, not one or the other)
- `cargo test-generated-code` - byte-identity of all pre-existing modules + the new
  demo's module
- `cargo clippy --all-targets` - no new warnings over the documented baseline
- `cargo fmt --check` - clean
- `cargo test --test docs_md_test` + `cargo test --test dev_docs_test` - doc gates
  green (the PROPERTIES.md walkthrough links must resolve; mermaid fences valid)
- `rfs-dev sync-check` - no stale doc<->source pointers
- `rfs-dev inventory audit` - EXACT
- mmdc-dependent diagram suites: run with the repaired environment (mmdc on PATH +
  PUPPETEER_CACHE_DIR=/workspace/host/.cache/puppeteer) or record them SKIPPED per
  TOOLCHAIN.md section 8.4 - never let an environment skip masquerade as a pass.

### Branch hint (temp_phase18_task_8D - analyzed, NOT a ready solution)
The branch did NOT do this subtask (its only doc changes were coap-quarantine link
updates in PROPERTIES.md/EXAMPLES.md). Its REMOVAL of the 8C grammar-model entries
in the diff is an artifact of its pre-8D.6 vintage, not a design choice - master's
e9486e7 added those entries; this task EXTENDS them, it does not remove them.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.5. | demo example + corpus sweep | the walkthrough quotes the demo's REAL pinned output; the inventory rows cover its test legs |
| 8D.1-8D.4. | the implementation subtasks | every documented behavior must be implemented and pinned first - docs describe ground truth, never intent |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8E. | Documentation of value_at (all four designators) - visualized treatment | builds on this task's completed reference entries; adds the section-13 walkthrough series |
| 9. | Training set sync | runs after; reads the final example state |
| 10. | Phase close-out | reads the final docs state; the full matrix includes this task's pins |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/SEMANTICS.md` | change | 5.6 completed (all four designators, trigger-sample definition, vacuity-at-trigger-0, scoping rule); 9.9 SMT encoding note extended |
| `docs/user/PROPERTIES.md` | change | section 4 operator entry completed; a worked walkthrough on the demo (PASS + pinned FAIL CE) in the section-11 convention |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment + summary-table row completed for all four designators |
| `docs/user/LANGUAGE.md` | change | expression-language operator/typing entries completed (if present - verify first) |
| `INEXPRESSIBLE.md` | change | the 8D-landed note in the value_at record (new capability; C5 unaffected) |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | inventory rows for every 8D.1-8D.5 fn/type/test + budget bumps if needed |

### Affected source files (machine-checked models only)

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/cli/info_format/ebnf_grammar.rs` | change | value_at rule's time choice gains trigger/trigger_prev terminals |
| `src/cli/info_format/mod.rs` | change | spec-json model's value_at time enum gains both values |
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | change | committed schema's time enum gains both values |
| `ide/textmate/rfs.json` | change | the now/prev keyword match gains trigger/trigger_prev |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| (none new) | verify-only | info_format_test + utils_test keyword coverage go green on the extended models; docs_md_test + dev_docs_test gate the doc changes |

## Planned actions

### 8D.7.1 - Normative + user docs
Complete SEMANTICS.md 5.6/9.9, PROPERTIES.md (operator entry + demo walkthrough with
real pinned output), MODEL_CHECKING.md (per-mode + summary row), LANGUAGE.md (if it
names value_at), INEXPRESSIBLE.md note. Rationale: the normative record is what 8E
and the close-out build on - write it against the implemented + pinned ground truth.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md`, `docs/user/PROPERTIES.md`, `docs/user/MODEL_CHECKING.md`, `docs/user/LANGUAGE.md`, `INEXPRESSIBLE.md` | change | the completed value_at reference |

### 8D.7.2 - Machine-checked grammar models
Extend the four models (EBNF rule, spec-json model + committed schema, TextMate
grammar) with trigger/trigger_prev; run info_format_test + utils_test to prove the
models match the parser's KEYWORDS. Rationale: the 8D.6 cluster-A failure mode -
the models lag the keywords and four tests go red; syncing in the same close-out
keeps the suite green by construction.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/cli/info_format/ebnf_grammar.rs`, `src/cli/info_format/mod.rs`, `crates/examples/json_schema_ci/work/schemas/spec-json.json`, `ide/textmate/rfs.json` | change | the two new keywords in every model |

### 8D.7.3 - Inventory + budgets
Add/update every 8D.1-8D.5 inventory row via rfs-dev; bump llm budgets if over;
audit EXACT. Rationale: the same-commit rule is satisfied at the subtask arc's end
(recorded as a convention in each subtask's status file) - the inventories describe
the tree as it is after 8D.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | change | rows + budgets (via rfs-dev inventory, never hand-edited) |

### 8D.7.4 - Full verification matrix
Run the complete matrix from the Context section (BOTH workspace runs - plain AND
--features smt - plus generated-code, clippy, fmt, doc gates, sync-check, inventory
audit). Rationale: 8D.6's close-out ran only the plain workspace run and shipped a
broken generated-C template; the dual-run bar is the correction.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (none) | verify-only | the matrix |

## Task deliverables
- Docs completed for all four designators (normative + user + INEXPRESSIBLE note);
  machine-checked grammar models cover trigger/trigger_prev; inventory EXACT.
- The full verification matrix green - both workspace runs, generated-code byte-
  identity, doc gates, sync-check.
- 8D as a whole is complete: every parent-task exit criterion satisfied (this task
  writes the evidence into its own status file and the parent's close-out record).

## Task exit criteria
- [ ] SEMANTICS.md 5.6 names all four designators as implemented with the trigger-sample definition, vacuity-at-trigger-0, and the scoping rule; 9.9 carries the SMT encoding note.
- [ ] PROPERTIES.md operator entry + demo walkthrough green under docs_md_test (links resolve, mermaid valid, quoted output byte-matches a fresh run).
- [ ] MODEL_CHECKING.md per-mode treatment + summary row complete for all four designators; LANGUAGE.md verified/updated; INEXPRESSIBLE.md note landed (no row flipped).
- [ ] info_format_test + utils_test green on the extended grammar models (EBNF / spec-json / committed schema / TextMate all carry trigger + trigger_prev).
- [ ] `rfs-dev inventory audit` EXACT (zero per-file diffs); `rfs-dev sync-check` clean.
- [ ] Full matrix green: `cargo test --workspace --no-fail-fast` AND `cargo test --workspace --features smt --no-fail-fast` (the generated C SMT runtime compiles - no stray references), `cargo test-generated-code` byte-identity + new module, clippy at baseline, fmt clean, docs_md_test + dev_docs_test green.

## Non-goals
- No source-behavior change - if verification exposes a bug, it belongs to 8D.1-
  8D.5 (fix there, record in that task's corrections, re-run this task).
- No deep visualized walkthrough series for all four designators (that is task 8E,
scheduled after this one - this task completes the reference entries only).
- No training-set regeneration (the demo is not fenced - verified in 8D.5).
- No phase close-out (task 10) - this task closes 8D, not the phase.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|

### Changes in design decisions (optional)

## Other information
- Effort: MODERATE - docs authoring against pinned ground truth + mechanical model
  syncs + the matrix. The walkthrough's quoted output must be re-verified byte-for-
  byte against a fresh run before committing (the section-11 convention).
- The dual-workspace-run bar (plain + --features smt) is recorded here as the
  standing correction to 8D.6's single-run close-out - future value_at-family tasks
  inherit it.

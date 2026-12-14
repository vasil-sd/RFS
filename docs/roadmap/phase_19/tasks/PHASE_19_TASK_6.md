# Phase 19, Task 6 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Write the deep-refactoring data-sync algorithm into `dev_tools/SKILL.md`: the
discipline that after EVERY atomic refactoring operation (file split, move,
rename, deletion) ONE comprehensive multi-dimensional data sync is issued as a
verifiable checkpoint - instead of ad-hoc incremental syncing (error-prone: many
half-done states juggled at once) or one giant end-of-refactor sync (too big to
verify, high risk of a silent mess). Slower than plowing through, but each
checkpoint is clean and auditable, and an error is caught while the operation's
context is still fresh. This is user note 2b.

## Context

- **The three strategies compared (state this comparison in the section - it is
  the rationale a future session needs to follow the discipline under time
  pressure).**
  1. *Ad-hoc incremental sync* - fix references piecemeal as edits happen, no
     fixed checkpoint. Error-prone: a rename half-done leaves doc pointers,
     inventory rows, and test scopes all stale at once; nothing is verifiable
     until the whole refactor is finished, by which time the error space is huge.
  2. *One giant end-of-refactor sync* - plow through every operation, then
     reconcile everything at the end. The reconciliation is too big to verify:
     a single missed edge among hundreds of changed references is invisible, and
     the final audit failure gives no clue WHICH operation introduced it.
  3. *Per-operation comprehensive sync (the discipline this section installs)* -
     each atomic operation (rename / move / split / delete) is followed by ONE
     full multi-dimensional sync checkpoint; the operation + its clean sync are
     committed together. Slower (every operation pays the sync cost), but each
     checkpoint is small enough to verify completely, an error is attributed to
     the exact operation that introduced it, and no staleness ever carries
     forward into the next operation's context.
- **The four sync dimensions (every checkpoint runs all four - "comprehensive"
  means none is skipped).**
  1. *Inventories* - `rfs-dev inventory add/update/remove` for every identifier
     the operation created/renamed/deleted, then `rfs-dev inventory audit`
     (string-masked completeness: EXACT or the checkpoint fails).
  2. *Docs<->source pointers* - `rfs-dev sync-check` (lists every stale/
     missing/orphan `//! Docs:` pointer and doc reference), then `rfs-dev sync-
     fix --map OLD=NEW ...` for the operation's renames/moves (plan-first,
     `--dry-run` first), then `sync-check` again - clean or the checkpoint fails.
  3. *Tests<->sources scope* - `rfs-dev test-scope --check` on the operation's
     diff: warns if the operation's test scope was neither updated nor run, and
     auto-runs `--verify-edges` on the touched rows (a rename that missed a call
     site surfaces here as a missing/stale edge). For behavior-preserving
     refactors the expectation is "scope covered" (the tests still reach the
     moved/renamed symbols through the updated edges) - a warning here means an
     edge was dropped and the refactor is NOT behavior-preserving.
  4. *The build floor* - T0 (`cargo build && cargo fmt --check && cargo clippy
     --all-targets && cargo test --lib`): the operation must compile and the lib
     tests must pass before any sync dimension is even attempted (a non-
     compiling tree makes every other check meaningless).
- **The per-operation command sequences (write these verbatim, copy-paste
  executable, with the activation preamble noted once at the section top).**
  - *RENAME* (`rfs-dev edit-rename old new`) - VERIFIED form (action 6.1):
    run the edit (declaration + every reference site, incl. tests) -> `inventory
    remove`+`add` for the renamed rows (identifier column is immutable - a rename
    is remove+add per the inventory tool's contract) + `update` the test rows'
    Depends edges -> `sync-check` (lists the stale doc refs, file + span exactly)
    -> rewrite each listed ref BY HAND in docs/dev/ + docs/llm/ (sync-fix --map
    is PATH-ONLY - a `path::old=path::new` map matches nothing: "no stale
    references match the given mappings") -> `sync-check` clean -> `git add -A`
    -> `test-scope --check` -> `inventory audit` -> T0.
  - *MOVE* (`rfs-dev edit-move from to`) - VERIFIED form (action 6.1): run the
    edit (it rewrites the module declaration + use-tree import sites ONLY) ->
    rewrite inline fully-qualified call sites BY HAND (T0's `clippy
    --all-targets` names every survivor as E0433 - real RFS tests use both
    import styles) + swap the manifest line (the manifest is tool-less) ->
    `inventory remove` the old-file rows + `add` the new-file rows (same
    identifiers' file part changes) + `update` the test edges -> `sync-check` +
    `sync-fix --map from=to` (rewrites every stale path ref, `::item` suffixes
    preserved; KNOWN ARTIFACT - correction 6a: rewritten spans end double-
    backticked, check the plan's lines and repair) -> `sync-check` clean ->
    `git add -A` -> `test-scope --check` -> `inventory audit` -> T0.
  - *SPLIT* (create new file(s), move items out) - VERIFIED form (action 6.1):
    create the file(s) BY HAND (each with its own `//! Docs:` line + fragments;
    brand-new files are design work per the No-tool rule) + mod declaration +
    manifest line -> `edit-replace-item` with an EMPTY --new-from = item removal
    / manual item moves -> rewrite the moved items' call sites by hand ->
    `inventory add` every moved item under its new id + `remove` from the old
    file + `update` the test edges -> `sync-check` (the old file's fragment
    CONTENT may need dividing too - a normal doc edit) -> `git add -A` ->
    `test-scope --check` -> `inventory audit` -> `cargo fmt` (removals can leave
    blank-line residue that `fmt --check` catches) + T0.
  - *DELETE* (remove a file or item) - VERIFIED form (action 6.1): `git rm` the
    file + drop its mod declaration -> `inventory remove` every vanished item ->
    `sync-check` (dangling doc pointers die here: stale refs + orphan fragments
    + the manifest entry are listed; the deletions are manual - sync-fix has no
    mapping target for a vanished path) -> `sync-check` clean -> `git add -A` ->
    `test-scope --check` (WARNING expected BEFORE the test decision: the
    untouched test file still holds the orphaned test - the warning forces the
    deliberate delete/re-point, recorded in the commit message per FORMATTING.md
    section 7) -> re-run `--check` after the decision ("scope covered") ->
    `inventory audit` -> `cargo fmt` + T0.
- **The checkpoint-done rule (state it as the section's binding sentence).** A
  checkpoint is DONE only when ALL FOUR dimensions are clean: audit EXACT, sync-
  check empty, test-scope --check quiet (or its warning explicitly accepted and
  recorded), T0 green. If any dimension reports problems, fix them BEFORE the
  next operation - never carry staleness forward. The operation + its clean
  checkpoint are ONE commit (the PROTOCOL.md section 5 same-commit rule at
  refactoring granularity; commit message per FORMATTING.md section 7).
- **Where the section lives in SKILL.md.** A new top-level section "Deep
  refactoring - per-operation data sync" immediately AFTER task 5's test-
  execution section (the two are siblings: one is the daily verification
  protocol, the other is the refactoring-mode protocol; both invoke test-scope).
  Cross-reference task 5's section (checkpoints use its --check step) and
  PROTOCOL.md sections 4-5 (the impact-calculation and correspondence rules this
  discipline operationalizes for multi-operation work).
- **The Phase 11 precedent (cite it as the motivation).** Phase 11 executed 43
  source-file renames + a module merge + 8 new files + import-site rewrites +
  the docs<->source re-sync (1,794 stale references) - the scale at which ad-hoc
  incremental sync becomes unmanageable and an end-of-refactor mega-sync becomes
  unverifiable. This section is the protocol that scale demands; Phase 11's
  byte-identity preservation (535 main + 1683 generated tests unchanged) is the
  outcome the discipline exists to make routine rather than heroic.
- **Inventory discipline for this task itself.** SKILL.md is a docs file - no
  inventory rows owed; docs_md_test is the gate (fences/links). The command
  sequences cite only verbs that exist after tasks 1-3 (verify each by running
  it in a scratch worktree before citing - same standard as task 5's action 5.1).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 3. | `--check` + `--debt` + negative controls | every checkpoint's tests<->sources dimension IS `test-scope --check` (with its automatic --verify-edges) - the verb must exist and behave as cited |
| 5. | SKILL.md test-execution algorithm | sibling section placed immediately before this one; the cross-reference and the shared --check step assume it exists |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| - | none in-phase | future refactoring phases (the Phase 11 class of work) are the consumers; no later Phase 19 task depends on this section |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | new "Deep refactoring - per-operation data sync" section: the three-strategy comparison, the four dimensions, the four per-operation command sequences, the checkpoint-done rule, the Phase 11 precedent |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| - | - | none - documentation only; docs_md_test is the gate |

## Planned actions

### Action 6.1 - dry-run walkthrough of all four sequences on a fixture repo
In a scratch worktree (or the dev_tools fixture repo extended with a renameable
item + a doc pointer to it + a test depending on it), execute each sequence end
to end: RENAME, MOVE, SPLIT, DELETE. At each step record: the exact command,
its output, and whether the checkpoint reached all-four-clean. Any command that
errors or any dimension that cannot reach clean is a defect in tasks 1-3 - file
it as a plan correction before writing the section (the sequences must be copy-
paste TRUE, not aspirational).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | read-only verification in a scratch space - a sequence that fails its own walkthrough would install a discipline future sessions cannot follow; the fixture walkthrough is the acceptance test of the protocol text |

### Action 6.2 - write the section
Insert "Deep refactoring - per-operation data sync" after task 5's section:
the three-strategy comparison (why per-operation comprehensive sync wins), the
four dimensions (inventories / docs<->source / tests<->sources / build floor)
with each one's command and its clean criterion, the four per-operation command
sequences verbatim from action 6.1's verified walkthrough, the checkpoint-done
rule as the binding sentence, the one-commit-per-operation rule, and the Phase
11 precedent as the motivation paragraph.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/SKILL.md` | change (new top-level section) | user note 2b - the refactoring-mode data-sync protocol; slower than plowing through, but every checkpoint clean and every error attributed to its operation |

### Action 6.3 - cross-references + verification checkpoint
Cross-link task 5's section (the shared --check step), PROTOCOL.md sections 4-5
(the rules this operationalizes), and the edit-tool narratives (entries 3 in the
seven-tools section - the sequences start from their commands). `cargo test
--test docs_md_test` green; `rfs-dev doc-section dev_tools/SKILL.md "Deep
refactoring"` resolves the section by title.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| - | - | docs_md_test + doc-section resolution are the gates; the cross-links make the two protocol sections (daily + refactoring) one navigable unit |

## Task deliverables
- `dev_tools/SKILL.md` section "Deep refactoring - per-operation data sync" -
  three-strategy rationale, four dimensions, four verified per-operation command
  sequences, checkpoint-done rule, Phase 11 precedent.

## Task exit criteria
- [ ] All four sequences (rename/move/split/delete) were executed end-to-end in
      action 6.1's walkthrough and reached all-four-clean checkpoints; the
      section cites only commands that walkthrough verified.
- [ ] The checkpoint-done rule is stated as the binding sentence: audit EXACT +
      sync-check empty + test-scope --check quiet (or accepted-and-recorded) +
      T0 green, before the next operation, one commit per operation+checkpoint.
- [ ] The three-strategy comparison names why ad-hoc incremental and end-of-
      refactor mega-sync both lose (the rationale a future session needs to hold
      the discipline under time pressure).
- [ ] `rfs-dev doc-section` resolves the section by title; docs_md_test green;
      cross-references to task 5's section and PROTOCOL.md sections 4-5 present.

## Non-goals
- No tooling changes: the sequences compose EXISTING verbs (edit-*, inventory,
  sync-check/fix, test-scope --check). If a sequence needs a new verb, that is a
  plan correction to tasks 1-3, not a silent addition here.
- No PROTOCOL.md edit for this discipline: PROTOCOL.md section 5's same-commit
  rule already covers the commit granularity; the per-operation checkpoint
  protocol lives in SKILL.md as the detailed procedure (the note-1 division of
  labor: protocol states, skill details).
- No automation of the checkpoint (no wrapper script that runs all four
  dimensions): the sequence is short enough to run by hand and long enough that
  a wrapper would hide the per-dimension outputs the discipline depends on.
      Revisit only if a future refactoring phase finds the manual sequence error-
      prone in practice.
- No changes to the edit tools' behavior (plan-first, --dry-run conventions stay).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| 6.1 (change) | the four per-operation sequences above are the VERIFIED form from action 6.1's walkthrough - they add `git add -A` before every `test-scope --check` (untracked new files are invisible to the diff-based check), MOVE's manual inline-path rewrite + manifest swap (edit-move covers declarations + use-trees only), RENAME's manual doc rewrite (sync-fix --map is path-only), and `cargo fmt` before T0 after item removals (fmt residue). See PHASE_19_PLAN.md correction 6.1. |
| 6a (new) | sync-fix defect found by the walkthrough: the replacement pattern omits the closing backtick, so every rewritten span ends double-backticked; sync-check and the committed sync test are blind to it, and on multi-reference lines subsequent refs fall out of code-span status and go invisible to sync-check. Fix task filed as PHASE_19_TASK_6A.md. See PHASE_19_PLAN.md correction 6a. |

## Other information

- The SPLIT sequence is the only one where the `//! Docs:` line itself may need
  editing (a split file inherits or divides its fragment list) - that edit is a
  normal source edit inside the operation, and sync-check verifies it; do not
  treat it as a fifth dimension.
- A DELETE whose test-scope --check warns about orphaned tests is the discipline
  working as designed: the warning forces the deliberate decision (delete the
  test too, or re-point it) instead of letting a dead test rot. Record the
  decision in the commit message per FORMATTING.md section 7.
- If action 6.1's walkthrough reveals that `sync-fix --map` does not cover some
  reference shape the operation produces (e.g. a reference inside a fenced code
  block), that is a sync-tool gap - file it as a plan correction naming the
  shape; do not hand-edit around it in the section text.

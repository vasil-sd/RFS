# Phase 19, Task 3 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Complete the `test-scope` tool surface with the two sync-discipline verbs:
`--check` (the src<->test change gate - warn when a change's test scope was
neither updated nor run) and `--debt` (per-file reachable-test coverage report
on the BRIDGED graph, which doubles as the bridge-completeness audit), plus the
negative-control fixtures proving a wrong inventory edge or a missing bridge
entry is caught rather than silently mis-scoping.

## Context

- **The docs<->source analogy this completes.** docs<->source sync has two
  halves: `sync-check`/`sync-fix` repair stale references (the gate's output IS
  the update list), and PROTOCOL.md section 5 forces inventory updates in the
  same commit. The test side gets the analogous pair: `--check` is the gate
  (its output is the RUN list - which suites cover this change), and task 4
  writes the PROTOCOL.md section-5 extension that makes "touched a test in
  scope OR recorded why not" the same-commit expectation. This task builds the
  tooling half; task 4 builds the protocol half.
- **`--check` semantics (warning, never failure).** Given the current diff
  (default `--base HEAD`, overridable), compute the bridged scope. If the scope
  is non-empty and NO test file in the scope was itself touched by the diff,
  print a WARNING block: one line per affected suite naming it and the changed
  items that reach it, plus the header "these suites cover your change but were
  neither updated nor run - record the decision in the TASKS.md entry". Exit
  code stays 0 (a src fix needing no test change is normal - the point is to
  make the decision VISIBLE, not to block). If the diff touches at least one
  in-scope test file, print "scope covered: N in-scope test files touched" and
  exit 0. An empty scope prints "no test scope (data-only or doc-only change)"
  - which is itself the signal that a docs/training rule (task 2's data rules)
  should have fired; if data files changed but no data rule matched, warn about
  that specifically (a missing data rule is a task-2 table gap).
- **`--debt` semantics.** For EVERY src file in SRC_STRUCTURE.md, count the
  runnable tests in its BRIDGED reverse closure (the task-2 engine). Print one
  line per file: `<file>\t<test-count>\t<suite-list-summary>`. Files with zero
  are DEBT - and because the report uses the bridged graph, a backend file
  showing 0 is a BROKEN BRIDGE (the dispatch map lost an entry), not a clean
  bill: the report must tag zero-coverage files under a backend path as
  "possible broken bridge - check dispatch_map.tsv". A `--debt --json` variant
  emits the same data machine-readably. This report is the standing answer to
  "what tests my file?" and the audit that the bridge tables stay complete.
- **Negative-control fixtures (the dev_docs_test pattern).** `dev_docs_test`
  carries committed fixture files (`tests/fixtures/dev_docs/*.rs`) that are
  deliberate failure subjects proving each gate catches its failure class. Do
  the same for scope computation: extend `dev_tools/tests/fixtures/test_scope/`
  with (1) a WRONG-EDGE inventory - a test row whose Depends names a src fn it
  does not actually call, and a src fn it DOES call missing from Depends - the
  expected scope computed from the (wrong) table must differ from the scope
  computed by actually parsing the fixture's .rs files with syn; the test asserts
  the divergence is DETECTED (test-scope gains no new magic here - the detection
  is a cross-check mode: `--check --verify-edges` re-parses the changed files
  and compares the syn-extracted call set against the inventory Depends column,
  reporting mismatches). (2) a MISSING-BRIDGE fixture - a fake registry with a
  backend file absent from dispatch_map.tsv; the debt report on that fixture
  must tag the file as possible-broken-bridge. These fixtures pin that the two
  silent-failure classes of a data-driven scope tool are caught.
- **`--verify-edges` (the cross-check mode).** For each changed .rs file, syn-
  extract the fn/type items and their direct call targets (the same extraction
  edit.rs uses), and diff against the inventory Depends column for those rows:
  a call present in source but absent from Depends is a MISSING EDGE (under-
  selection risk); an entry present in Depends but absent from source is a STALE
  EDGE (over-selection - harmless but noise). Report both lists; this is what
  makes edge CORRECTNESS auditable, complementing the inventory audit's row
  COMPLETENESS check. It runs only on changed files (fast) and is invoked by
  `--check` automatically (a check that also verifies its own map's edges for
  the touched rows).
- **Inventory discipline + SKILL.md invariant** carry over: new fns/types get
  rows in the same commit; audit EXACT; the SKILL.md CLI reference gains
  `--check`, `--debt`, `--verify-edges`.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 1. | test-scope core | the closure engine, seeding, and output rendering these verbs extend |
| 2. | Dispatch + data bridge tables | `--check`/`--debt` must use the BRIDGED graph - an unbridged debt report false-flags every backend file; the missing-bridge negative control needs the table to be absent from |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 4. | PROTOCOL.md testing-scope section + section-5 extension | the protocol text names `test-scope --check` as the gate whose output is the run list |
| 6. | SKILL.md refactoring data-sync algorithm | every per-operation checkpoint runs `test-scope --check` as its tests<->sources dimension |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/src/test_scope.rs` | change | `--check`, `--debt`, `--verify-edges` (syn call-set extraction + Depends diff), broken-bridge tagging |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/SKILL.md` | change | CLI reference: the three new flags with their warning-not-failure semantics |
| `docs/llm/SRC_STRUCTURE.md` | change | inventory rows for new fns/types |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `dev_tools/tests/test_scope_test.rs` | change | --check warning/quiet/empty-scope cases; --debt counts + broken-bridge tag; the two negative-control fixture tests |
| `dev_tools/tests/fixtures/test_scope/` | change | wrong-edge inventory variant + missing-bridge registry variant (committed failure subjects) |

## Planned actions

### Action 3.1 - `--verify-edges` cross-check mode
Implement the syn call-set extraction for changed files (reuse edit.rs's item
extraction; extend it to collect each item's direct callee identifiers - path
references in expressions and use-declarations, strings/comments masked per the
inventory audit convention) and the diff against the inventory Depends column.
Report MISSING EDGE / STALE EDGE lists per row. Unit tests on inline row sets.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (new fns) | edge correctness becomes auditable - the inventory audit checks row completeness, this checks edge truth; together they bound both silent-failure classes of a data-driven scope tool |

### Action 3.2 - `--check` gate
Implement the warning block per Context: scope computation (bridged), in-scope
test-file touch detection from the diff, the three output cases (warning /
covered / empty-scope-with-data-rule-gap), automatic `--verify-edges` on the
changed rows, exit 0 in all cases. The warning header names the TASKS.md
recording expectation verbatim.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (new fn) | the gate - warning-not-failure by design: it makes the test decision visible for the record without producing ritual test edits |

### Action 3.3 - `--debt` report + broken-bridge tagging
Implement the per-src-file bridged reachable-test count, the text table and
`--json` variant, and the zero-coverage-under-a-backend-path tag ("possible
broken bridge - check dispatch_map.tsv").

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/src/test_scope.rs` | change (new fn) | the standing "what tests my file?" answer + the bridge-completeness audit in one report |

### Action 3.4 - negative-control fixtures + integration tests
Extend the fixture repo with the wrong-edge inventory variant and the missing-
bridge registry variant; write the integration tests asserting: the wrong edge
is DETECTED by --verify-edges (missing + stale both reported); the missing
bridge is TAGGED by --debt; a clean fixture reports neither. Follow the
dev_docs_test negative-control convention (committed failure subjects, each
failure class pinned).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/tests/fixtures/test_scope/` | change (new fixture variants) | the failure subjects - without them the gate's sensitivity is unproven |
| `dev_tools/tests/test_scope_test.rs` | change (new test fns) | pin each failure class is caught, per the dev_docs_test pattern |

### Action 3.5 - SKILL.md reference + inventory + checkpoint
Update the CLI reference with the three flags; add inventory rows for all new
items; audit EXACT; T0 green.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `dev_tools/SKILL.md` | change (CLI reference) | complete-reference invariant |
| `docs/llm/SRC_STRUCTURE.md` | change (new rows) | same-commit inventory rule |

## Task deliverables
- `test-scope --check` - the src<->test change gate (warning block, covered
  case, empty-scope data-rule-gap warning, automatic edge verification).
- `test-scope --debt [--json]` - per-file bridged coverage report with broken-
  bridge tagging.
- `--verify-edges` cross-check mode (syn call-set vs inventory Depends).
- The two negative-control fixture variants + their pinning tests.
- Updated SKILL.md reference; inventory rows; audit EXACT.

## Task exit criteria
- [ ] `--check` on a src-only fixture diff prints the warning block naming every
      affected suite and exits 0; on a diff touching an in-scope test file it
      prints the covered line and exits 0; on a data-file diff with no matching
      data rule it warns about the rule gap.
- [ ] `--debt` on the real tree reports nonzero counts for every backend file
      (bridged) and tags a fixture missing-bridge file as possible-broken-bridge.
- [ ] `--verify-edges` detects both the missing edge and the stale edge in the
      wrong-edge fixture; a clean file reports no mismatches.
- [ ] Both negative-control tests pass (each failure class caught) - the
gate's sensitivity is pinned, not assumed.
- [ ] T0 green; inventory audit EXACT; SKILL.md reference current.

## Non-goals
- No PROTOCOL.md text - task 4 writes the section-5 extension that names this
  gate.
- No hard failure mode: `--check` never exits nonzero for an uncovered scope
  (the plan's deliberate choice - hard gates produce ritual test edits).
- No changes to the inventory audit itself (row completeness stays task of the
  existing tool; this task adds edge-truth checking on changed files only).
- No rfs toolchain, example, or training changes.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|

## Other information

- The syn call-set extraction must mask string literals and comments exactly as
  the inventory audit does (the "phantom" failure class - a comment mentioning a
  fn is not a call). Reuse the audit's masking rather than writing a second one.
- `--debt` over the full real tree is still fast (2671-row graph, per-file
  closure memoized) - but print progress to stderr if it ever exceeds a few
  seconds, per the rfs-dev compact-output convention.
- The broken-bridge tag heuristic (zero coverage under a backend path) is
  deliberate: a genuinely untested backend helper would also be tagged, and that
  is the RIGHT answer - it forces a human to confirm "untested" vs "broken
  bridge" instead of letting either slide.

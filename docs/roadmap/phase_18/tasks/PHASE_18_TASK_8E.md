# Phase 18, Task 8E - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. SCHEDULED after task 8D (which completes the operator - all four
> designators parse, validate, and model-check on five surfaces), BEFORE task 9
> (training sync) and task 10 (close-out). This is a DOCUMENTATION-ONLY task: no
> source, test, or example changes. The user's request: "documentation update about
> introduced `value_at` ... add detailed description and examples like in section 11
> about temporal operators with visualization, user should understand all nuances and
> subtleties about `value_at` (links to corresponding usage examples like C1), and may
> be other documents, where temporal operators described."

## Goal
Write the complete user-facing documentation for `value_at(time, expr)` covering ALL
FOUR designators (`now`, `prev`, `trigger`, `trigger_prev`) as landed by tasks 8C+8D.
The centerpiece is a new section in `docs/user/PROPERTIES.md` (section 13, after the
pattern-language reference) that teaches the operator the way section 11 teaches the
temporal operators: formula on top, discrete time axis below, per-sample truth values,
ASCII timeline visualizations of HOLD and VIOLATION cases plus every vacuity/identity
subtlety, each VIOLATION backed by a real pinned `rfs mc-ref` counterexample, with links
to the usage examples (C1's raft_election_log for `prev`, 8D's trigger-correlation demo
for `trigger`/`trigger_prev`, 8C's prev-demo corpus example). The remaining user docs
that describe temporal operators or expressions get their `value_at` entries completed:
SEMANTICS.md (normative subsection verified/completed - this task is the authority on
its final form), LANGUAGE.md section 9 (expression-language entry + typing rule +
legality boundary), MODEL_CHECKING.md (per-mode treatment + summary-table row), FAQ.md
(sweep for stale witness-variable guidance). After this task a user can read ONE doc
set and understand every nuance of `value_at` without touching the roadmap.

## Context

### The operator (read `INEXPRESSIBLE.md` rows C1/C5 + tasks 8C/8D files first)
`value_at(time, expr)` evaluates `expr` at a DESIGNATED sample instead of the current
one. RFS property bodies read variables at the sample's POST-step valuation (SEMANTICS
5.1); formula binding (5B/8B) captures PAYLOAD fields across samples - never a
variable's value at another sample. `value_at` closes that gap for state variables:

| time | semantics |
|---|---|
| `now` | identical to bare `expr` (symmetry no-op; desugars at conversion) |
| `prev` | `expr` at the PREVIOUS sample's post-step valuation (= current sample's pre-step valuation) - fixes C1: `idx > value_at(prev, last_log_index)` in raft_election_log retires the `append_advanced` witness |
| `trigger` | `expr` at the enclosing obligation's TRIGGER SAMPLE (in `A -> be[N](B)`, the sample where A held; constant-true trigger: the anchor itself; top-level one-shot BE: sample 0; persistent consequent `A -> always(B)`: the sample where A held) - generalizes 8B's payload capture to state variables |
| `trigger_prev` | `expr` at the sample BEFORE the trigger sample |

Constraints (all pinned by 8C/8D): no nested `value_at` inside `expr` (structural
check); temporal operators cannot appear in `expr` by construction (formula
constructors, not expression constructors); `trigger`/`trigger_prev` valid ONLY inside
an obligation body where a trigger sample is defined (validation error otherwise).
Vacuity rules (the soundness core): universal anchor 0 DROPPED for prev-bearing
formulas (sound, like next_depth clipping); a BE window position at absolute sample 0
OMITTED from the satisfaction disjunction (exact semantics - "exists j in [0,N-1] with
e at j-1" = "e at some sample in [0,N-2]", no false FAIL); `next(value_at(prev, e))`
NEVER vacuous (net shift 0 - it is exactly `e` at the current sample); an obligation
instance triggered at sample 0 whose body references `trigger_prev` is VACUOUSLY
SATISFIED (no pre-trigger sample exists - the whole instance renders satisfied, NOT a
saturating read of sample 0's vars). C5 (cache_writeback) stays out of reach for the
whole family: unbounded history + guard-level access.

### What 8C/8D's docs sync already did vs what this task adds
Tasks 8C.5 and 8D.5 each carry a "docs sync" action that lands NORMATIVE entries:
SEMANTICS.md value_at subsection (semantics table, vacuity rules, scoping rule, 9.9 SMT
note), PROPERTIES.md operator reference entry, MODEL_CHECKING.md per-mode treatment +
summary-table row, INEXPRESSIBLE.md C1 marked expressible. Those entries are terse by
design - they state the semantics. THIS TASK adds the DETAILED educational treatment:
the section-11-style visualizations, the subtlety-by-subtlety walkthroughs, the links
to usage examples, and the completion/verification of every entry 8C/8D left terse or
incomplete. Where this task and a 8C/8D sync entry disagree on wording, THIS TASK's
version is final (it is written with the full operator in hand - 8C wrote its entry
knowing only now/prev would parse). If a 8C/8D entry is already complete and correct,
verify it, add the cross-link to the new PROPERTIES section, and record "verified,
unchanged" in the status file - do not rewrite for the sake of rewriting.

### The section-11 style spec (the format to reproduce exactly)
Section 11 ("Temporal operators, visualized", added by task 8A) is the template. Its
conventions, all mandatory here:
- Binary images are PROHIBITED in this documentation set (START.md rule 7); every
  visualization is an annotated ASCII timeline in a code fence: a header row of sample
  indices `t0..tN`, one row per relevant proposition/state/atom with T/F marks, and a
  final row marking the formula's verdict per sample.
- Every VIOLATION timeline is backed by a REAL `rfs mc-ref` counterexample quoted
  VERBATIM and re-verified byte-for-byte against a fresh run of the referenced spec.
- Every HOLD timeline is constructed from the spec's transition table and marked as an
  ILLUSTRATIVE walk-through (mc-ref only prints FAIL traces).
- A teaching set table up front: | # | Example | Formula (abridged) | Concept it uniquely teaches |
- Scratch teaching specs (for VIOLATION cases no corpus spec provides) are fenced
  inline in the doc exactly as 11.3/11.7 do - written to a temp file, run through
  mc-ref, output pinned verbatim; NOT added to the corpus (no corpus-count pin changes).
- Step-by-step narration: which sub-formula holds/fails at which sample and why the
  verdict follows.

### The nuances and subtleties the user must understand (coverage checklist)
The new PROPERTIES section must cover EVERY one of these - this is the user's explicit
request ("all nuances and subtleties"). Each gets prose + at least one visualization
where a timeline makes it concrete:
1. **`now` is a symmetry no-op** - `value_at(now, e)` is identical to bare `e`; it
   exists so a family of formulas can vary only the time designator. One short example,
   no elaborate treatment.
2. **`prev` = pre-step valuation** - the core subtlety: a bare variable reference in a
   property body reads the POST-step value; `value_at(prev, var)` reads the value the
   step that produced this sample STARTED FROM. They differ exactly when that step
   modified the variable. C1 is the canonical case: after an advancing append,
   post-step `last_log_index == idx`, so the invariant MUST compare against the
   pre-step value - visualize the false-fail of the naive same-sample form AND the
   correct prev form on the same trace.
3. **Sample-0 vacuity for `prev`** - at absolute sample 0 no previous sample exists:
   universal anchors drop sample 0 (sound, like next_depth trailing-anchor clipping);
   a BE window position at absolute sample 0 is omitted from the satisfaction
   disjunction (EXACT semantics, not a weakening - show the set-equivalence argument).
   Visualize both: a prev-bearing property that would false-fail at t0 if checked, and
   a BE triggered at t0 whose first window position is simply absent.
4. **The `next(value_at(prev, e)) == e` identity** - under `next` the body evaluates at
   s+1 >= 1, so prev there is never vacuous; net shift 0. Teach the MONOTONICITY idiom
   it enables: `always (next (value_at(prev, counter) <= counter))` compares a variable
   across two CONSECUTIVE samples' post-step valuations - a genuine two-sample check
   with no witness variable. Visualize it.
5. **`trigger` = the obligation's trigger sample** - in `A -> be[N](B)` the sample
   where A held (per anchor in reactive form); constant-true trigger: the anchor
   itself; top-level one-shot BE: sample 0; persistent consequent `A -> always(B)`: the
   sample where A held. Visualize on 8D's demo example: the payload at the trigger
   moment correlated with a STATE VARIABLE read there.
6. **`trigger_prev` = one step before the trigger** - and the vacuity rule: an instance
   triggered at sample 0 is VACUOUSLY SATISFIED (no pre-trigger sample exists) - the
   whole instance renders satisfied, NOT a saturating read of sample 0's vars (that
   would silently become `now`). Visualize both the normal case and the trigger-at-0
   vacuity.
7. **Scoping rule** - `trigger`/`trigger_prev` valid ONLY inside an obligation body
   (BE body that is an implication consequent, top-level one-shot BE, persistent always
   consequent); everywhere else (bare top level, plain `always` without an implication,
   inside `until` operands, under `next`) there is no trigger sample - validation error.
   Show the pinned diagnostics for each illegal shape. Explain WHY until has no single
   trigger sample (its left operand is checked throughout a prefix) and why plain
   always has no antecedent to anchor.
8. **No nested `value_at`** - every occurrence is a single-step reference; nesting is a
   structural validation error. Show the diagnostic.
9. **Temporal operators cannot appear in `expr` by construction** - they are formula
   constructors, not expression constructors; nothing to check, but state it so users
   don't look for a way.
10. **`prev`/`now` inside an obligation body keep their 8C semantics** - prev is
    relative to the BODY's evaluation sample, NOT the trigger. Visualize a composition
    case where both appear in one formula and the two "past" references point at
    different samples.
11. **Composition with 8B's payload capture** - captures and value_at are independent
    and compose freely: a captured payload field at the trigger sample PLUS a state
    variable at the trigger sample via `value_at(trigger, ...)`. One worked formula.
12. **Weak-at-trace-death interaction** - a prev-reference on a dead path is both
    unconfirmable and non-existent; the obligation cannot fail past the end of a dead
    path (same rule as 11.3's next-form).
13. **The formula-vs-guard legality boundary** - see the verify-and-document item below;
    document whatever the implementation actually enforces, precisely.
14. **Per-mode behavior** - all five surfaces agree; the vacuity rules are identical
    across exact / fuzz / smt-bounded (cross-link MODEL_CHECKING.md rather than
    duplicating the table).

### Which example demonstrates which designator (links mandatory)
- `prev`: C1's [raft_election_log](../../../../crates/examples/raft_election_log/README.md)
  - the REAL pinned usage: `always (output_has(AppendEntry) -> input_is(AppendOk(A(idx)))
  && idx > value_at(prev, last_log_index))` in all three spec variants (pass/fail/fixed).
  HOLD walkthrough from pass.rfs's transition table; VIOLATION from a scratch teaching
  spec where a stale append emits AppendEntry (the naive same-sample form false-fails -
  visualize that too, it is the most instructive contrast). Also link 8C's prev-demo
  corpus example (`examples/valid/<name>.rfs` - find its actual name at execution).
- `trigger`/`trigger_prev`: 8D's trigger-correlation demo example (find its actual path
  under `examples/valid/` at execution) + its FAIL twin (check whether 8D pinned it as
  a file or only in tests - if test-only, fence a scratch teaching spec per the
  section-11 convention). HOLD from the demo's transition table; VIOLATION from the
  stale-counter twin.
- `now`: no dedicated example needed - one inline formula.

### Verify-and-document items (resolve from the implementation, do not guess)
This task documents what IS, not what was planned. Before writing, verify each of
these against the code + pinned tests and document the actual behavior:
1. **Formula-vs-guard boundary**: is `value_at` legal in transition guards /
   assignments / emits, or rejected there? The design record says it is a formula-
   language operator ("sample" and "trigger sample" are formula-evaluation concepts),
   but 8C's validator work added the typing arm to the shared `type_expr` walk - check
   whether the validator rejects value_at in guard position (and with what diagnostic)
   or whether it parses there. Document the boundary precisely, including the
   diagnostic text if one exists. If it turns out value_at PARSES in guard position
   with a coherent meaning, document that meaning and flag it as a finding in the
   status file (do not silently pick a reading).
2. **What 8C/8D's docs sync actually landed**: read the value_at entries in SEMANTICS.md
   / PROPERTIES.md / MODEL_CHECKING.md as committed; enumerate gaps against the
   coverage checklist above; this task fills them.
3. **Real mc-ref outputs**: run `rfs mc-ref` on every referenced spec and quote the
   output verbatim (byte-identical to a fresh run - the section-11 convention).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8C. | `value_at(now/prev, expr)` | lands now/prev + the IR node with all four variants + the C1 retirement in raft_election_log + the prev-demo corpus example + its docs-sync entries this task completes |
| 8D. | `value_at(trigger/trigger_prev, expr)` | lands trigger/trigger_prev + the scoping rule + the vacuity-at-trigger-0 rule + the trigger-correlation demo example (+ FAIL twin) + its docs-sync entries this task completes |
| 8A. | PROPERTIES.md temporal-operator visualizations | section 11 - the STYLE this task reproduces (ASCII timelines, pinned mc-ref output, teaching-set table, scratch-spec convention) and the section numbering this task extends (new section = 13, after the pattern-language reference in 12) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 9. | Training set sync | unaffected by docs - but runs after so any doc-derived training material (if the convention ever changes) sees the final text |
| 10. | Phase close-out | reads the final docs state; the full-verification matrix includes this task's doc gates |

### Affected source files

NONE - documentation only. No `src/`, no `tests/`, no `examples/`, no
`crates/examples/` changes. (If verification reveals a genuine semantic ambiguity the
docs cannot resolve, STOP and record it as a finding + plan correction candidate - do
not change code in this task.)

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/user/PROPERTIES.md` | change | section 4 operator table: add the `value_at(time, expr)` row (one-line meaning + tiny example); NEW section 13 "value_at: reading other samples, visualized" - teaching-set table + per-designator subsections (13.1 now, 13.2 prev with C1, 13.3 trigger, 13.4 trigger_prev, 13.5 scoping/restrictions with pinned diagnostics, 13.6 composition: payload capture + weak-at-trace-death + per-mode cross-link) covering the full 14-item coverage checklist |
| `docs/SEMANTICS.md` | change | verify/complete the value_at subsection under section 5 (all four designators, vacuity rules, scoping rule, interaction with next_depth clipping and weak-at-trace-death; 9.9 SMT note) - this task is the authority on its final form; add a cross-link from the subsection to PROPERTIES section 13 |
| `docs/user/LANGUAGE.md` | change | section 9 expression language: operator-table entry for `value_at(time, expr)` + typing rule (has its inner expr's type - bool, bit<N>, or enum) + no-nesting rule + the formula-vs-guard legality boundary as verified from the validator |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment completed for all four designators (exact / fuzz / smt-bounded; vacuity rules identical across modes) + summary-table row (section 10.7 "Summary - construct by construct") |
| `docs/user/FAQ.md` | change | sweep for stale witness-variable guidance that value_at now supersedes (e.g. any "how do I compare a payload with the previous state" answer pointing at witness idioms); add/update an entry pointing at PROPERTIES section 13 if warranted |
| `INEXPRESSIBLE.md` | verify | C1 row: confirm 8C's "marked expressible" pointer reaches the new PROPERTIES section (add the section link if 8C pointed only at the task file); C5 row untouched (still inexpressible) |

### Affected test files

NONE directly - but the doc gates run as part of the full checklist: `docs_md_test`
(link resolution + mermaid machine-check) is the binding gate for this task. No
corpus-count pins change (no corpus examples added; scratch teaching specs are fenced
in the doc, not committed to the corpus).

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | verify | inventory audit after the doc changes - user docs are typically outside the llm inventory, but run `rfs-dev inventory audit` and fix whatever it flags (same-commit rule) |

## Planned actions

### 8E.1 - Survey: what exists after 8C/8D + capture real outputs
Read the value_at entries in SEMANTICS.md / PROPERTIES.md / MODEL_CHECKING.md /
LANGUAGE.md as committed by 8C/8D's docs sync; locate the actual paths of 8C's
prev-demo corpus example and 8D's trigger-correlation demo (+ FAIL twin - file or
test-only?); run `rfs mc-ref` on raft_election_log (all three variants) + both demo
examples and capture the verbatim outputs; resolve the three verify-and-document items
(formula-vs-guard boundary first). Rationale: document what IS; every number and every
pinned output in the new section must come from a real run.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (read-only survey) | - | no file changes in this step |

### 8E.2 - PROPERTIES.md section 13: value_at visualized (the main deliverable)
Write the new section per the style spec + coverage checklist: teaching-set table,
then 13.1-13.6 with ASCII timelines (HOLD illustrative walk-throughs from transition
tables; VIOLATION cases backed by real pinned mc-ref counterexamples; scratch teaching
specs fenced inline for the false-fail contrast, the sample-0 vacuity, the trigger-at-0
vacuity, and the monotonicity idiom), links to every usage example, step-by-step
narration. Rationale: this is what the user asked for - a reader finishes section 13
having seen every subtlety made concrete.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | new section 13 (after the pattern-language reference in 12) |

### 8E.3 - PROPERTIES.md section 4 row + LANGUAGE.md section 9 entry
Add the operator-table row to PROPERTIES section 4 and the expression-language entry
to LANGUAGE.md section 9 (operator table + typing rule + no-nesting + legality
boundary as verified in 8E.1). Rationale: these are the reference entries a user hits
FIRST; they must agree with section 13 word-for-word on semantics.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | section 4 operator-table row |
| `docs/user/LANGUAGE.md` | change | section 9 expression-language entry |

### 8E.4 - SEMANTICS.md completion + MODEL_CHECKING.md per-mode rows
Verify/complete the normative value_at subsection in SEMANTICS.md (authority on final
form; cross-link to PROPERTIES 13) and complete MODEL_CHECKING.md's per-mode treatment
+ summary-table row for all four designators. Rationale: SEMANTICS is normative - any
gap between it and section 13 is a bug in one of them; reconcile in favor of the
pinned implementation behavior.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md` | change | value_at subsection verified/completed + cross-link |
| `docs/user/MODEL_CHECKING.md` | change | per-mode treatment + summary-table row |

### 8E.5 - FAQ sweep + INEXPRESSIBLE pointer + inventory + full verification
Sweep FAQ.md for stale witness-variable guidance (update or add an entry); verify the
INEXPRESSIBLE.md C1 pointer reaches the new section; run `rfs-dev inventory audit`
(fix flags, same-commit rule); full checklist green including docs_md_test. Rationale:
the doc set is only consistent when the peripheral entries point at the new section.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/FAQ.md` | change | stale-guidance sweep / new entry if warranted |
| `INEXPRESSIBLE.md` | verify/change | C1 pointer to PROPERTIES section 13 (only if incomplete) |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | verify/change | inventory audit flags, if any |

## Task deliverables
- A new `docs/user/PROPERTIES.md` section 13 teaching all four designators with the
  full 14-item coverage checklist: ASCII timeline visualizations (HOLD + VIOLATION +
  every vacuity/identity case), real pinned mc-ref outputs, links to C1's
  raft_election_log, 8D's trigger-correlation demo (+ FAIL twin), and 8C's prev-demo
  example.
- Completed reference entries: PROPERTIES section 4 operator row, LANGUAGE.md section
  9 expression-language entry (with the verified formula-vs-guard boundary),
  SEMANTICS.md value_at subsection (final form + cross-link), MODEL_CHECKING.md
  per-mode treatment + summary row, FAQ sweep result.
- INEXPRESSIBLE.md C1 pointer verified; inventory audit EXACT; full checklist green.

## Task exit criteria
- [ ] PROPERTIES.md section 13 exists and covers all 14 checklist items; every VIOLATION timeline is backed by a real mc-ref counterexample quoted verbatim and re-verified byte-for-byte against a fresh run; every HOLD timeline is marked illustrative; the teaching-set table lists each example with its uniquely-taught concept.
- [ ] Links to usage examples resolve: raft_election_log (C1, `prev`), 8D's demo + FAIL twin (`trigger`/`trigger_prev`), 8C's prev-demo corpus example - all relative paths checked by docs_md_test.
- [ ] The sample-0 vacuity (universal drop + BE disjunct omission), the `next(value_at(prev,e)) == e` identity, and the trigger-at-0 vacuous-instance rule each have a dedicated visualization with the set-equivalence / net-shift argument in prose.
- [ ] Scoping-rule diagnostics shown for every illegal shape (bare top level, plain always, until operands, under next) + the no-nesting diagnostic; the formula-vs-guard boundary documented as verified from the validator (finding recorded if it parses in guards).
- [ ] SEMANTICS.md value_at subsection complete and mutually consistent with section 13 (no wording drift); cross-link present both directions where useful.
- [ ] LANGUAGE.md section 9 + MODEL_CHECKING.md per-mode/summary entries completed; FAQ sweep done (stale witness guidance updated or "none found" recorded).
- [ ] No source/test/example files changed (`git status` shows docs only, plus inventory files if the audit flags them); `rfs-dev inventory audit` EXACT; full checklist green (`cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check`, doc gates including docs_md_test).

## Non-goals
- No source, test, or example changes - documentation only (a semantic ambiguity found
  during verification is recorded as a finding + plan-correction candidate, not fixed
  here).
- No new corpus examples (scratch teaching specs are fenced in the doc per the
  section-11 convention; no corpus-count pin changes).
- No training-set regeneration.
- No redesign or rewording of 8C/8D's normative semantics - this task completes and
  cross-links them; if a genuine conflict with pinned behavior is found, the pins win
  and the finding is recorded.
- No C5 work: cache_writeback's witness stays (the value_at family does not reach it).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|

### Changes in design decisions (optional)

## Other information
- The section-11 rendering convention is mandatory: binary images prohibited (START.md
  rule 7); ASCII timelines in code fences; VIOLATION = real pinned mc-ref output quoted
  verbatim and re-verified byte-for-byte; HOLD = illustrative walk-through from the
  transition table, marked as such. Mermaid blocks are machine-checked by docs_md_test
  but timelines are NOT mermaid - they are plain text fences.
- Scratch teaching specs follow 11.3/11.7 exactly: a small module fenced inline in the
  doc, written to a temp file at execution, run through `rfs mc-ref`, output pinned
  verbatim in the doc. They never enter the corpus.
- The five-surface parity convention is irrelevant here (no engine work) - but every
  mc-ref output quoted must be from the CURRENT build (post-8D), re-run at execution,
  not copied from a task file or an earlier status file.
- If SEMANTICS.md's value_at subsection turns out complete and correct after 8C/8D,
  this task's SEMANTICS work reduces to verification + the cross-link - record
  "verified, unchanged" in the status file rather than rewriting.
- Section numbering: PROPERTIES.md currently ends at section 12 (pattern-language
  reference). The new section is 13. If a future task inserts a section before it, the
  number shifts - use the heading text, not the number, in cross-links where possible.

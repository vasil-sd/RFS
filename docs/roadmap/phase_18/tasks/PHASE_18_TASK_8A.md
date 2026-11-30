# Phase 18, Task 8A - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Add to `docs/user/PROPERTIES.md` a new section of EDUCATIONAL examples: temporal
formulae paired with TRACE VISUALIZATIONS in the style of
https://matrix.ai/learn/blog/programming-with-linear-temporal-logic-operators - a
formula on top, a discrete time axis below, per-sample truth values, and clearly marked
regions where the formula HOLDS and where it is VIOLATED. For each selected property or
assumption there must be SEVERAL trace visualizations (hold cases AND violation cases),
each with a detailed step-by-step description of what happens at every sample. Rationale:
give a user a strong understanding and intuition about temporal operators, their
combinations, and the assumption/property distinction - the single biggest usability gap
of the property language. EXTENDED SCOPE (user request, runs after task 4B): also add a
comprehensive PATTERN-LANGUAGE reference - a table | pattern-name | examples | explanation
with detailed information | covering every event/output pattern class for BOTH surfaces
(formula `input_is`/`output_has` AND transition `on ...`), explaining in detail what a
BINDING captures (which variable gets which values), what a CONSTRAINT restricts, and what
a WILDCARD means - so a user develops an intuition for the pattern-matching language itself,
not just the temporal operators that wrap it.

## Context
- **The reference style (matrix.ai LTL blog):** each operator is illustrated with a
  diagram showing a proposition's truth values over discrete samples t0, t1, t2, ... and
  shading/markers for where `G p`, `F p`, `X p`, `p U q` etc. hold or fail. The intuition
  being taught: temporal operators are statements about WINDOWS of the trace, not about
  single states.
- **Rendering constraints (binding):** binary images are PROHIBITED by START.md rule 7;
  `docs_md_test` (the mdr-stack gate) machine-checks only markdown + mermaid. The
  visualization format is therefore: annotated ASCII timelines in code fences (a row per
  proposition/property, a column per sample, T/F marks, with the hold/violate region
  marked), plus mermaid `stateDiagram-v2` for the machines where one adds clarity. This
  reproduces the matrix.ai intuition in text form and stays machine-checkable.
- **Traces must be REAL.** Every trace shown is either (a) an actual pinned mc-ref output
  already captured in a Phase 18 example's `captures/` (the fail.rfs counterexamples), or
  (b) the output of running a small teaching spec through `rfs mc-ref` during this task,
  pinned verbatim in the doc. No hand-drawn traces: a visualization that disagrees with
  what the engine prints is worse than none. Where a hold-case trace is needed (mc-ref
  only prints FAIL traces), run the spec and quote the PASS summary + construct the
  timeline from the spec's transition table, marking it as an illustrative walk-through.
- **Existing material to build on:** PROPERTIES.md section 10 already carries four worked
  examples (specs 13/15/16/42) with real mc-ref output - the new section extends that
  discipline with the timeline visualizations and the hold/violate case pairs. The
  operator reference is sections 3-7 (atoms, operators one by one, bounded-eventually
  obligation model, liveness, monitor subset).
- **Pattern-language source (task 4A Table 1 + post-4B validation):** the pattern classes to
  document are exactly task 4A's Table 1 - bare group, unit variant, struct with `_` wildcard
  fields / named binds / integer+boolean literal constraints / `Enum::Variant` paths / named
  `name:<pattern>` fields. After task 4B, formula patterns are structurally validated like
  transitions (unknown group/variant, arity mismatch, non-fitting literal are all errors), so
  the docs must state that a formula pattern is checked the same way an `on`-pattern is - while
  a NAMED field in a formula is still a labeled wildcard (captures nothing, since 3F) whereas
  the SAME named field in a transition binds a usable variable referenceable in guards /
  assignments / emits. This binding-vs-constraint-vs-wildcard distinction across the two
  surfaces is the core of the new reference and the main thing a user currently cannot infer.
- **Candidate educational material (select from these; each was chosen in Phase 18 for
  demonstrating a distinct temporal concept):**
  - `coap_retransmit` (crates/examples): `ack_or_abort : always (state == AwaitingAck ->
    bounded_eventually[16] (state == Idle || state == Aborted))` + the assumption
    `env_timeout : always (bounded_eventually[3] (input_is(Timeout)))` - the flagship
    reactive obligation + environment-contract pair.
  - `vending_machine`: `jam_resets_to_idle : always (input_is(Jam) -> next (state == Idle))`
    - the next-form step semantic, including its weak-at-trace-death behavior (task 3A/3B).
  - `uav_flight_modes`: `geofence_held : always (input_is(GeoBreach) -> state == Rtl ||
    state == Failsafe)` - input-anchored same-sample form (the post-transition sampling
    rule made concrete).
  - `watchdog_reset`: `window_enforced` with its `last_feed_rem` witness - how a witness
    variable makes an otherwise-unobservable pre-step fact checkable.
  - `examples/valid/15_bounded_eventually.rfs` + `42_concurrent_obligations.rfs` (or
    similar from section 10's set) - the obligation window mechanics and concurrent
    obligations.
  - A small NEW teaching spec if a gap remains (e.g. `until` has no Phase 18 example -
    `p until q` needs one to be visualized honestly).
- **Operator coverage requirement:** across the selected examples, the section must
  visualize at minimum: `always`, `always[N]` (if any candidate uses it), `next`,
  `bounded_eventually[N]` (reactive + one-shot forms), `until` or `eventually` (MC-only
  liveness - with the monitor-skip caveat from section 7), and the `input_is` /
  `output_has` anchoring atoms. Assumptions must appear at least once as a first-class
  citizen (what an assumption prunes vs what a property checks - section 1's distinction,
  made visual).

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8. | EXAMPLES.md "Other examples" section | same docs/user pass; 8A runs right after it in the plan order (user-scheduled) and reuses the example projects' captures |
| 4B. | Patterns validation in formulae (P5) | the pattern-language reference must describe the POST-4B validated surface (formula patterns structurally checked like transitions); task 4A's Table 1 is the class inventory to document - 8A assumes 4B is complete before writing it |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/user/PROPERTIES.md` | change | new section "Temporal operators, visualized" (numbered after the existing sections): one subsection per selected property/assumption with formula + operator explanation + hold/violate trace visualizations + per-case descriptions |
| `docs/user/README.md` | change (if it indexes PROPERTIES.md content) | pointer to the new section if the index lists sections |

### Other affected files

| File | Operation | Brief description |
|------|-----------|-------------------|
| scratch teaching specs (e.g. an `until` example) | new, under `/tmp` or a throwaway dir - NOT committed unless fenced into the doc as a code block | only if the candidate set has a coverage gap; committed ONLY if the doc references it by path, in which case it goes to `examples/valid/` with the corpus test implications checked |

## Planned actions

### 8A.1 - Select the teaching set
Pick 5-7 properties/assumptions from the Context candidate list (adding a small teaching
spec only for a genuine coverage gap, e.g. `until`). For each, write one line of
selection rationale: which temporal concept it teaches that no other selected example
covers. The set must satisfy the operator-coverage requirement in Context.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | the selection (with rationales) is stated in the new section's intro |

### 8A.2 - Per-example subsections: formula + operator explanation
For each selected property/assumption: quote the RFS formula verbatim (from the example
spec, linked), then explain EVERY temporal operator and atom it uses in plain language -
what window of the trace it quantifies over, what re-arms it, when it is weak/vacuous.
This is the "formula on top" half of the matrix.ai style.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | one subsection per selected example, formula + explanation first |

### 8A.3 - Trace visualizations: hold cases AND violation cases
For each selected example produce at least TWO trace visualizations: one where the
formula HOLDS and one where it is VIOLATED (for assumptions: one trace satisfying the
assumption and one violating it - showing which paths get pruned). Format: an annotated
ASCII timeline in a code fence - a header row of sample indices t0..tN, one row per
relevant proposition/state/atom with T/F marks, and a final row marking the formula's
verdict per sample (HOLD / VIOLATED from this point on), plus the real mc-ref output
(PASS summary or pinned FAIL report + counterexample trace) directly below it. Each
visualization gets a detailed description: walk every sample, state which sub-formula is
evaluated, why it holds or fails there, and how the verdict follows. Violation traces
must be the REAL pinned counterexamples (from `captures/` or a fresh mc-ref run quoted
verbatim); hold-case timelines are constructed from the spec's transition table and
marked as illustrative walk-throughs.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | the timelines + real outputs + per-sample descriptions - the core of the section |

### 8A.4 - Gate verification
Run `cargo test --test docs_md_test` (the new section is in its file set - every fence
and mermaid block must parse/render) and `cargo test --test dev_docs_test` (no doc->code
reference may dangle). Re-check that every quoted mc-ref output matches a fresh run of
the referenced spec byte-for-byte on the relevant lines (state counts, labels, steps).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (none - verification only) | - | docs gates green; quoted outputs re-verified against live runs |

### 8A.5 - Pattern-language reference: bindings, constraints, wildcards (both surfaces)
Add a new PROPERTIES.md section (sibling to the temporal-operator visualizations) that is a
single comprehensive table | pattern-name | examples | explanation with detailed information |
covering EVERY event/output pattern class from task 4A's Table 1, for BOTH the formula surface
(`input_is(...)` / `output_has(...)`) and the transition surface (`on ...`). For each class the
explanation must give the user a working intuition, not just a definition: (a) BARE GROUP -
"any variant of this group", the payload-agnostic form; (b) UNIT VARIANT - names one
payload-less variant; (c) STRUCT WITH `_` WILDCARD FIELDS - which positions are unconstrained;
(d) STRUCT WITH NAMED BINDS - what a bind CAPTURES: in a transition `on Temp(T(n))` the name
`n` becomes a variable holding that field's value, usable in the guard / `set` / `emit`; in a
formula `input_is(Job(J(n)))` the SAME `n` is a LABELED WILDCARD - it captures nothing and is
not referenceable (task 3F), so it constrains no value; (e) INTEGER / BOOLEAN LITERAL
CONSTRAINTS - which exact values make the field match, and the V8a fit rule (a literal must fit
the field's bit width); (f) `Enum::Variant` PATH CONSTRAINTS - naming the enum variant rather
than its index; (g) NAMED `name:<pattern>` FIELDS - binding a name AND constraining it at once.
Each row cites a REAL example from the corpus or test suite (task 4A's Table 1 already collected
these). The section must also state, plainly, that after task 4B a formula pattern is validated
exactly like an `on`-pattern (unknown group/variant, wrong arity, non-fitting literal are all
rejected up front) - so the user learns both surfaces share one pattern grammar and one set of
structural rules, differing only in whether a named field binds a usable variable (transition)
or is a labeled wildcard (formula). Rationale: this is the detailed understanding-and-intuition
deliverable the user asked for - bindings (what variable captures which values), constraints,
and wildcards - made concrete across both surfaces.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/PROPERTIES.md` | change | the new pattern-language reference section: the full table (every 4A Table-1 class, both surfaces) with binding/constraint/wildcard intuition + real examples + the post-4B validation statement |

## Task deliverables
- A new PROPERTIES.md section: 5-7 selected properties/assumptions, each with its formula,
  a plain-language operator explanation, and >=2 trace visualizations (hold + violate)
  with per-sample descriptions - covering always / next / bounded_eventually[N] /
  until-or-eventually / input_is-output_has anchoring / the assumption distinction.
- A second new PROPERTIES.md section: the pattern-language reference table
  | pattern-name | examples | explanation with detailed information | covering every task-4A Table-1 class for
  both the formula and transition surfaces, with binding/constraint/wildcard intuition and a
  statement that formula patterns are now validated like transitions (post-4B).

## Task exit criteria
- [ ] The new section exists in `docs/user/PROPERTIES.md`, numbered after the existing sections, with an intro stating the selection + rationales.
- [ ] Every selected example has >=2 trace visualizations (at least one hold case, at least one violation/pruning case), each with a per-sample description; violation traces are REAL pinned mc-ref outputs (re-verified byte-for-byte on the quoted lines).
- [ ] The operator-coverage requirement from Context is met (always, next, bounded_eventually[N], until-or-eventually, anchoring atoms, assumptions as first-class).
- [ ] No binary images; all visualizations are code-fence ASCII timelines (+ mermaid stateDiagrams where used); `cargo test --test docs_md_test` and `cargo test --test dev_docs_test` green.
- [ ] If a new teaching spec was added to `examples/valid/`: the corpus tests account for it (example_corpus_test count moves by exactly that, recorded) - otherwise no example changes at all.
- [ ] The pattern-language reference section exists in PROPERTIES.md as a table | pattern-name | examples | explanation with detailed information | covering every task-4A Table-1 class for BOTH surfaces; each row explains what a binding captures (transition: a usable variable holding the field value; formula: a labeled wildcard capturing nothing), what a constraint restricts, and what a wildcard means; real corpus/test examples are cited; and the post-4B statement (formula patterns validated like transitions) is present.

## Non-goals
- No property-language, parser, validator, or MC-engine change - documentation only. (The
  pattern-language reference DOCUMENTS the post-4B validated surface; it assumes task 4B is
  already complete and makes no behavior change of its own.)
- No PNG/SVG binary assets (START.md rule 7); the matrix.ai style is reproduced in text.
- No restructuring of PROPERTIES.md's existing sections 1-10 (the new section is appended;
  at most a one-line pointer from section 10 to it).

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| Section 12 documents the POST-5B binding state, not the pre-5B state the Context describes | The task file's Context (written before task 5B) says "a NAMED field in a formula is still a labeled wildcard (captures nothing, since 3F) whereas the SAME named field in a transition binds a usable variable". Task 5B (completed 2026-11-29, after this task file was frozen) partially REVERSED 3F: a named field in a formula `input_is` now CAPTURES its payload value into the formula body's scope - same-sample only, under evaluation-order dominance, with type identity by name and temporal uses rejected naming 8B - while `output_has` constrains already-bound names (capture there is a validation error naming 8B). PROTOCOL.md step d requires taking implemented tasks' corrections/statuses into account, so the implemented pattern-language reference documents the post-5B ground truth (verified against live validator probes: `input_is(Job(J(n))) && n == 5` validates; `output_has(Out(O(y)))` without a prior bind is rejected with the exact 8B-naming diagnostic; the `Group(_)` trap is rejected on both surfaces post-4B). The pre-5B "labeled wildcard" reading survives in the doc only as the historical note explaining what 5B changed. No other deviation: the two-section structure, the ASCII-timeline rendering constraint, the real-output discipline, and the operator-coverage requirement are all met as planned. |
| Teaching-set selection filled two coverage gaps with scratch specs + one non-candidate property | The Context candidate list offers "15 or 42 (or similar)" for obligation-window mechanics, but the operator-coverage requirement mandates visualizing `until` - and spec 43's `bounded_until_done` is the corpus's ONLY `until` property, so it took that slot (its violation case needed a scratch spec since no corpus spec violates an until). The one-shot top-level `bounded_eventually[N]` form has NO corpus example at all (verified by grep across examples/, crates/, training/) - a genuine gap closed by two scratch specs fenced inline in the doc. `vending_machine no_dispense_underpaid` was added beyond the candidate list because the coverage requirement names the `output_has` anchoring atom and no candidate property uses it; its fail.rfs violates exactly this property, supplying a real pinned CE. Net: 7 subsections covering 8 formulas (the 8th being the gap-filler one-shot obligation), within the task's "5-7 properties/assumptions + a small teaching spec for a genuine coverage gap" allowance. All six scratch specs live under /tmp/task8a/, are fenced inline as code blocks, and are NOT committed - so no example changes at all and no corpus-test count moves (exit criterion satisfied via the "otherwise" branch). |

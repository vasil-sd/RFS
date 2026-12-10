# Phase 18, Task 8D.1 - Parser + validator: trigger/trigger_prev keywords + obligation-scoping rule

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope. First subtask of the 8D split (plan-corrections row in
> `PHASE_18_PLAN.md`); runs right after 8C + 8D.6 (both landed), BEFORE 8D.2.

## Goal
Make `value_at(trigger, expr)` and `value_at(trigger_prev, expr)` PARSE and VALIDATE:
add the two designator keywords to the parser's value_at rule, and implement the
obligation-scoping rule in the validator - a trigger reference is legal ONLY where a
trigger sample is defined (a `bounded_eventually[N]` or `always` body that is the
direct consequent of an implication, or a top-level one-shot BE). No engine work:
after this task the forms parse and validate but every MC surface still rejects them
at conversion/evaluation time (the existing "not yet implemented (task 8D)" errors),
so nothing model-checks differently.

## Context

### The design (agreed with the user 2026-12-03; full record in `INEXPRESSIBLE.md`
and task 8C's Context - read both first)
`value_at(time, expr)` with `time` from {`now`, `prev`, `trigger`, `trigger_prev`}.
8C implemented `now`/`prev`; 8D.6 closed every exact-mode `prev` divergence. This
subtask adds the remaining two designators' LEGALITY boundary:

| time | semantics |
|---|---|
| `trigger` | `expr` evaluated at the enclosing obligation's TRIGGER SAMPLE - in `A -> be[N](B)`, the sample where A held (per anchor in reactive form); for a constant-true trigger (`be[N]` under `always` without an implication), the anchor sample itself; for a top-level one-shot BE, sample 0. Also defined for persistent consequents `A -> always(B)` (task 8B's Mon::Persistent): the sample where A held. |
| `trigger_prev` | `expr` evaluated at the sample BEFORE the trigger sample. If the trigger is at sample 0, no such sample exists - the instance is VACUOUSLY SATISFIED (engine work in 8D.2/8D.3; this task only makes the form validate). |

The IR node (`Expr::ValueAt`) and the `ValueAtTime` enum (all four variants) already
exist from 8C - this task changes NO IR. The parser gains two keywords; the validator
gains the scoping rule.

### The scoping rule (the whole of this task's semantics)
A trigger sample is defined EXACTLY at these positions, and only there:
1. **Implication consequent that IS a `bounded_eventually[N]`** - `A -> be[N](B)`,
   including always-wrapped reactive forms (`always (A -> be[N](B))`). The trigger
   sample is the antecedent's sample, per anchor.
2. **Implication consequent that IS an `always`** - `A -> always(B)` (task 8B's
   persistent consequent). The trigger sample is the activation sample.
3. **Top-level one-shot `bounded_eventually[N]`** - a single instance triggered at
   sample 0 (task 8B's `SmtProp.one_shot` / `Mon::Obligation { trig: Sig::True, .. }`
   shape).
Everywhere else there is NO trigger sample - validation error with a pinned
diagnostic: bare top level, under a plain `always` without an implication, inside
`until` operands (until has no single trigger sample - its left operand is checked
throughout a prefix), under a top-level `next`, and in a BE buried under another
constructor in the consequent (`A -> (be[N](B) && C)` - strict reading: the
consequent must BE the temporal node, not merely contain one). Rationale: "the
trigger sample" must have exactly one referent; the obligation shapes are precisely
where SEMANTICS 5.5 defines one.

### What exists to reuse (verified in source)
- **Parser** (`src/lang/parser.rs`, `primary_expr`): 8C's value_at arm already matches
  `now`/`prev` via `soft_keyword` and errors at the time position otherwise - add two
  more `soft_keyword` arms (`trigger` -> `ValueAtTime::Trigger`,
  `trigger_prev` -> `ValueAtTime::TriggerPrev`) + the two entries in `KEYWORDS`
  (alphabetical: after `transition`, before `true`). The inner is a FULL expression
  (parsed by `expr`) - unchanged.
- **Validator** (`src/lang/validator.rs`): the dominance walk `type_formula_dom`
  already distinguishes every shape above for task 8B's barriered-binding logic -
  thread ONE extra `trig: bool` parameter through it (true at the three positions
  above, inherited by the obligation body's whole subtree - a `next`/`until`/nested
  temporal INSIDE the body still refers to the same trigger sample; reset to the
  outer value when leaving the body). At `Formula::Expr { expr }` positions with
  `trig == false`, reject via a new walker `expr_uses_value_at_trigger` (mirrors
  8C's `expr_uses_value_at_prev` structure: ValueAt/Unary/Binary/Cast arms).
  Add the sibling walker `expr_uses_value_at_trigger_prev` NOW (8D.2/8D.3 need it
  for the vacuity flags; landing it here keeps each engine subtask free of validator
  edits). The top-level entry `type_formula` computes the initial flag:
  `matches!(f, Formula::BoundedEventually { .. })`.
- **Existing pins to retire/keep**: 8C's inline test
  `task8c_trigger_designators_do_not_parse_yet` asserts both designators FAIL to
  parse - flip it to assert they parse (legality moves to the validator). The no-
  nesting check (`nested value_at is not allowed`) already covers all four
  designators structurally - re-pin it for a trigger occurrence. The formula-
  position restriction (`expr_uses_value_at` rejecting guards/sets/inits/emit args)
  is designator-agnostic - unchanged.

### Branch hint (temp_phase18_task_8D - analyzed, NOT a ready solution)
The branch implemented exactly this subtask and it is sound: the `trig` flag threaded
through `type_formula_dom`, the strict consequent reading (`match &**right {
Formula::BoundedEventually { inner, .. } | Formula::Always { inner } => walk(inner,
true), other => walk(other, trig) }`), the two walkers, and four inline pin tests
(parse; valid-in-obligation-bodies covering all three shapes + nested-under-next;
rejected-outside covering bare-top-level / plain-always / until-operand /
top-level-next; nesting re-pin). Its pinned diagnostic text: "value_at(trigger, ...) /
value_at(trigger_prev, ...) are only defined inside an obligation body - a
bounded_eventually[N] or always consequent of an implication, or a top-level
bounded_eventually (trigger sample 0); no trigger sample exists here". Reuse the
design; re-derive the code against current master (the branch's validator also carries
8D.3-era edits that do NOT belong here).

### Constraints (validate + pin all of these)
- **No nested `value_at` inside `expr`** - the 8C structural check already covers all
  four designators (re-pin for trigger/trigger_prev).
- **Temporal operators cannot appear in `expr` by construction** (formula
  constructors) - nothing to check.
- **Typing unchanged**: `value_at(time, e)` has `e`'s type (8C's arm is
  designator-agnostic) - no typing edit needed; pin that a trigger expression types
  as its inner's type.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8C. | `value_at(now/prev, expr)` | the IR node + ValueAtTime enum (all four variants), the parser's value_at arm this task extends, the no-nesting check, and the `expr_uses_value_at_prev` walker structure the new walkers mirror |
| 8D.6. | exact-mode prev divergence fix | landed; its grammar-model sync (ebnf/ide/spec-json for now/prev) is the pattern 8D.7 repeats for trigger/trigger_prev - this task must NOT touch those models yet (the keywords are not legal outside obligation bodies, and the EBNF primary-expr rule is position-agnostic - syncing it early would advertise unimplemented forms) |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 8D.2. | SMT anchor-step rendering | consumes `expr_uses_value_at_trigger_prev` for its `has_trigger_prev` flags; needs the forms to parse |
| 8D.3. | exact-mode trigger snapshots | same walker dependency; the scoping rule is what makes "outside an obligation body" unreachable in the evaluator |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/parser.rs` | change | two KEYWORDS entries + two soft_keyword arms in the value_at rule; comment updated from "8D adds" to implemented |
| `src/lang/validator.rs` | change | `trig` parameter through `type_formula_dom` (+ top-level init in `type_formula`), the Expr-position scoping rejection, walkers `expr_uses_value_at_trigger` / `expr_uses_value_at_trigger_prev`, inline pins (parse flip, valid shapes, rejected shapes, nesting re-pin) |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `src/lang/validator.rs` (inline tests) | change | the pins above - no integration-test change (no engine accepts the forms yet) |

## Planned actions

### 8D.1.1 - Parser: the two keywords
Add `trigger` / `trigger_prev` to KEYWORDS and two soft_keyword arms to the value_at
time position; update the arm's comment. Rationale: one-line-class change that makes
the forms parseable so the validator (and later the engines) can see them.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/parser.rs` | change | KEYWORDS + the two arms + comment |

### 8D.1.2 - Validator: the scoping walk + walkers + pins
Thread `trig` through `type_formula_dom` per the Context design; reject at Expr
positions with `!trig && expr_uses_value_at_trigger(expr)` using the pinned
diagnostic; add both walkers; flip the 8C not-parseable pin; add the valid/rejected/
nesting pins. Rationale: fix the legality boundary before any engine work - every
later subtask assumes "a trigger reference outside an obligation body is
unreachable".

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `src/lang/validator.rs` | change | the walk, the rejection, the two walkers, all inline pins |

## Task deliverables
- `value_at(trigger, …)` / `value_at(trigger_prev, …)` parse everywhere an expression
  does; validate exactly at the three obligation-body shapes (and their subtrees);
  rejected with a pinned diagnostic at every other position.
- The two walkers (`expr_uses_value_at_trigger`, `expr_uses_value_at_trigger_prev`)
  available as `pub(crate)` for 8D.2/8D.3.
- All pre-existing pins still green (now/prev semantics untouched; no engine change).

## Task exit criteria
- [ ] Both designators parse (the flipped 8C pin green); a non-designator token at the time position is still a syntax error.
- [ ] Valid shapes validate: `A -> be[N](B)` body, always-wrapped reactive form, `A -> always(B)` consequent, top-level one-shot BE, and trigger references nested under next/until INSIDE those bodies.
- [ ] Rejected shapes fail with the pinned diagnostic: bare top level, plain `always` without implication, `until` operands, top-level `next`, BE buried under And in the consequent.
- [ ] Nested value_at (trigger inside a value_at inner) rejected with the 8C diagnostic; typing of a trigger expression = inner's type (pinned).
- [ ] No engine accepts the forms yet: mc-ref exact/smt-bounded on a validating trigger spec still reports the existing "not yet implemented (task 8D)" conversion/evaluation error (spot-check one shape by hand - do NOT add a pin for this; it is transient by design).
- [ ] `cargo test` green (validator inline + full suite); `cargo clippy --all-targets` no new warnings; `cargo fmt --check` clean.

## Non-goals
- No engine rendering (8D.2 SMT, 8D.3 exact ref, 8D.4 generated monitors).
- No vacuity-rule implementation (trigger-at-0 + trigger_prev = vacuously satisfied - that is 8D.2/8D.3 encoding work; this task only makes the form legal).
- No grammar-model / IDE / schema sync (8D.7 - syncing now would advertise forms no engine can check).
- No IR change, no docs beyond code comments.

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| Grammar-model syncs pulled forward from 8D.7 (user-approved) | The non-goal "no grammar-model / IDE / schema sync" conflicts with exit criterion 7 (`cargo test` green): adding `trigger`/`trigger_prev` to KEYWORDS mechanically breaks three `info_format_test` tests (every KEYWORDS entry must be a quoted terminal in the EBNF model - `keywords_appear_as_terminals_in_model`, `spec_rfs_md_pins_all_rules_and_keywords`, `spec_rfs_plantuml_pins_structure`) and `utils_test::ide_grammar_valid_json_and_covers_all_keywords` (substring drift guard) - the exact 8C -> 8D.6 stale-grammar-model cluster recurrence. Pulled forward ONLY the two mechanical syncs: the EBNF value_at rule's designator Choice (`now \| prev` -> all four terminals, comment states EBNF does not express the scoping rule) and the IDE keyword match (`\\b(now\|prev)\\b` -> all four - syntax coloring, advertises no form). The genuine form-advertising surfaces (spec-json time enum in `info_format/mod.rs`, committed `json_schema_ci` schema) have no test dependency yet and stay in 8D.7 as planned. |
| `#[allow(dead_code)]` on the forward-landed walker | `expr_uses_value_at_trigger_prev` has no consumer until 8D.2/8D.3 (the scoping rejection uses the combined `expr_uses_value_at_trigger`), so clippy flags it - a NEW warning, which exit criterion 7 forbids. The task file explicitly lands the walker here ("keeps each engine subtask free of validator edits"), so it carries a cited `#[allow(dead_code)]` that goes with the first consumer. No precedent for this idiom in src/lang or src/mc - recorded so 8D.2 removes it rather than adding another allow. |
| Fifth rejected-shape pin added (strict reading) | The exit criteria list FIVE rejected shapes, but the branch hint's `task8d_trigger_rejected_outside_obligation_bodies` array covered only four - the strict-reading case (a BE buried under an And in the consequent, `A -> (be[N](B) && C)`) was missing even though the branch's validator code handles it. Added as a fifth pin; re-deriving against the exit criteria rather than the branch caught the gap. |

### Changes in design decisions (optional)
- None - the corrections change no semantics: the scoping rule, the pinned diagnostic, and the walker behavior stand verbatim as written in Goal/Context.

## Other information
- The strict consequent reading (`A -> (be[N](B) && C)` does NOT define a trigger for
  the BE) is a deliberate choice recorded in the branch's validator comment - it keeps
  "the trigger sample" single-referent. If a future use case needs the buried-BE form,
  that is a new design decision, not an 8D.1 scope creep.
- Effort: SMALL (one parser rule + one walk parameter + two walkers + pins). The
  branch did it in a fraction of its session; expect under an hour including tests.

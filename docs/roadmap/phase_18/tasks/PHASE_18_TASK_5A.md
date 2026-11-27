# Phase 18, Task 5A - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Make the explicit-`next` rule a VISIBLE DESIGN CHOICE in the two authoritative language
documents: every RFS transition carries exactly one explicit `next <State>` - a self-loop
must be written `next <same-state>` - and NO implicit/invisible transition exists, because
implicit behaviour routinely leads to subtle errors and RFS prefers everything explicit and
visible even at the cost of some extra code. Rationale: task 5's finding (1) - the first
`raft_election_log` draft failed to parse until four guard-only self-loop transitions gained
an explicit `next`; this is a recurring trap for spec authors and the rule deserves an
explicit design-rationale note at the point of use.

## Context
- `docs/user/LANGUAGE.md` section 7 "Transitions" shows the general form with
  `next <next_state>;      # required, exactly one` - it states the SYNTAX requirement but
  not that it is a deliberate design choice excluding implicit transitions.
- `docs/SEMANTICS.md` section 3.1 "Transition structure and pattern matching" states
  "`S`, `T` are `State` variants; exactly one `next` is required." - normative, but again
  without the design rationale.
- The parser enforces this: a transition body with no `next` is a parse error (there is no
  implicit stay). Task 5 hit this on C1 (four guard-only self-loops failed to parse).
- This is a DOCUMENTATION-ONLY task: no source, test, example, or training-set change. The
  two docs are machine-checked by `docs_md_test` (mermaid/links/fences) and the
  docs<->source gates, so the edits must keep those green.

## Scope

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/user/LANGUAGE.md` | change | section 7 "Transitions": add a short note that exactly one explicit `next` is a design choice (no implicit self-loop; write `next <same-state>` to stay) with the explicitness rationale |
| `docs/SEMANTICS.md` | change | section 3.1: extend the "exactly one `next` is required" bullet with the same design-choice statement + rationale (normative register) |

## Planned actions

### 5A.1 - Add the design-choice note to LANGUAGE.md section 7
In the "Transitions" section, immediately after the general-form code block (the one showing
`next <next_state>;      # required, exactly one`), add a short paragraph stating: every
transition carries EXACTLY ONE explicit `next`; there is no implicit or invisible transition
- a transition that stays in its own state must say so with `next <same-state>`. Give the
rationale in one sentence: implicit behaviour routinely leads to subtle errors, so RFS keeps
everything explicit and visible even where it costs a little extra code. Keep it user-facing
in tone (this is the external language reference).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/user/LANGUAGE.md` | change (section 7, after the general-form block) | the explicit-`next` design-choice note + rationale |

### 5A.2 - Add the normative statement to SEMANTICS.md section 3.1
Extend the existing bullet "`S`, `T` are `State` variants; exactly one `next` is required."
so it also states that this is a deliberate design choice: NO implicit transition exists, a
self-loop is written explicitly as `next <same-state>`, and the rationale is that implicit
behaviour leads to subtle errors while explicitness keeps every transition visible at the
cost of some extra code. Keep the normative register of SEMANTICS.md.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/SEMANTICS.md` | change (section 3.1 bullet) | the normative explicit-`next` design-choice statement + rationale |

### 5A.3 - Verify the doc gates stay green
Run `cargo test --test docs_md_test` and `cargo test --test dev_docs_test` to confirm the two
edits keep the machine-checked doc gates green (no broken fence/link/mermaid, no stale
reference). No source change means no other suite is affected.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| (none) | - | verification only |

## Task deliverables
- `docs/user/LANGUAGE.md` section 7 carries the explicit-`next` design-choice note + rationale.
- `docs/SEMANTICS.md` section 3.1 carries the normative explicit-`next` design-choice statement + rationale.
- Both doc gates green.

## Task exit criteria
- [ ] LANGUAGE.md section 7 states that exactly one explicit `next` is required, a self-loop is written `next <same-state>`, no implicit transition exists, and gives the explicitness-over-implicit rationale.
- [ ] SEMANTICS.md section 3.1 states the same in normative register.
- [ ] `cargo test --test docs_md_test` green; `cargo test --test dev_docs_test` green.
- [ ] No source/test/example/training file changed (documentation-only).

## Non-goals
- No parser/validator change (the rule is already enforced; this task only documents WHY).
- No new examples or training entries.
- No change to the `on_error` fallback semantics (section 3.6) - that is a separate, already-documented mechanism.

## Other information
- Keep both notes SHORT (2-3 sentences each) - the goal is visibility at the point of use,
  not a treatise. The full rationale lives in this task file and the plan-correction row.

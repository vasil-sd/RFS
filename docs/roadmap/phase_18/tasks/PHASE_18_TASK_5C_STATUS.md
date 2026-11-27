# Phase 18, Task 5C - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_5C.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (research-only task - no code change).

## Changed/removed source files

None.

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/roadmap/phase_18/tasks/PHASE_18_TASK_5C.md` | changed | the "Other information" section now carries the completed research deliverable: the per-mode impact analysis (exact / smt-bounded / fuzz / both generated runtimes), the open-question decision table (5 questions, each with a recommendation + rationale), and the concrete design proposal (syntax `terminal <State>`, additive IR field `Module.terminal_states` with no version bump, validator rules, printer/JSON, the four MC-engine touch points) + a MODERATE effort estimate for the follow-up implementation task |

## Other file changes

None.

## Changed functionality

None - research only; no behaviour changed.

## Removed functionality

None.

## New functionality

None user-facing - the deliverable is the recorded design for a future terminal-states feature.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| (none) | - | no test change - the current deadlock behaviour was confirmed empirically with a scratch no-exit-state spec (not committed), and the doc gate was re-run to confirm the new markdown parses clean |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK - the rewritten task file (three tables + a code fence) parses/render clean |
| empirical probe (`rfs mc-ref` on a no-exit-state spec) | confirmed: `status=fail reason=deadlock label=- step=1`, with or without a liveness property (the deadlock fires before liveness is analysed) - the baseline the feature changes |

## Found problems/issues/mismatches
- None recorded. The research confirmed the current semantics are consistent across modes
  (a no-exit state is a deadlock in exact + both generated runtimes; SMT already treats a dead
  end as a weak/vacuous liveness via `alive[]`; fuzz counts every terminal-state input as an
  unexpected termination) - so the feature is a clean carve-out, not a reconciliation of divergent
  behaviour.

## Other important findings/information
- The key semantic insight: reaching a declared terminal state should make pending liveness
  obligations WEAK/vacuous (the path ended normally before the deadline), exactly matching the
  task-3A trace-death rule SMT mode already uses (`alive[hi-1] AND NOT(...)`). No new liveness
  algorithm is needed - the existing trace-death semantics apply to a declared normal end.
- SEMANTICS.md section 8.4 currently cites "a terminal state with no outgoing transitions" as the
  canonical DEADLOCK example - the follow-up implementation must rewrite that sentence (it is the
  exact behaviour this feature changes), plus LANGUAGE.md (the new declaration) and
  MODEL_CHECKING.md (per-mode terminal-end treatment).
- The follow-up implementation is estimated MODERATE and is a single focused task (not an arc):
  a small front-end surface (parser keyword + ModuleItem arm + additive IR field + printer + JSON
  + validator rules) plus four MC-engine touch points (exact deadlock exclusion, SMT
  classification note, fuzz normal-end outcome, both generated runtimes' mirrored exclusion) and
  parity pins. It is the same order as task 3M (a cross-mode semantic unification with parity
  pins).

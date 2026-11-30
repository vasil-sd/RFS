# Phase 18, Task 8A - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8A.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (documentation-only task; the six scratch teaching specs live under
/tmp/task8a/ and are fenced inline in the doc as code blocks - not committed,
not added to examples/valid/, per the task file's "Other affected files" clause).

## Changed/removed source files

None.

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/user/PROPERTIES.md` | changed | two new sections appended after section 10 (+ TOC entries + a one-line pointer from section 10): **section 11 "Temporal operators, visualized"** - matrix.ai-style teaching: 7 subsections (coap_retransmit `ack_or_abort` reactive bounded obligation; coap_retransmit `env_timeout` assumption pruning with the real `--assumes none` contrast; vending_machine `jam_resets_to_idle` next-form + weak-at-trace-death; vending_machine `no_dispense_underpaid` output_has anchoring; uav_flight_modes `geofence_held` input_is same-sample anchoring; watchdog_reset `window_enforced` witness variable; spec 43 `bounded_until_done` weak until + a scratch one-shot top-level bounded_eventually pair) - each with the verbatim formula, a plain-language operator explanation, >=2 annotated ASCII timelines (hold case(s) marked illustrative + violation/pruning case), per-sample walk-throughs, and the REAL mc-ref output quoted verbatim; **section 12 "Pattern language reference: bindings, constraints, wildcards"** - the comprehensive table covering every task-4A Table-1 pattern class for BOTH surfaces (bare group, unit variant, `_` wildcard fields, named binds, int/bool literals + V8a fit, Enum::Variant paths, `name:<pattern>` fields, empty field list, the now-rejected `Group(_)` trap) with binding/constraint/wildcard intuition, real corpus/test examples, exact post-4B error texts, and the post-5B statement (formula `input_is` captures same-sample under evaluation-order dominance; `output_has` constrains only) |

## Other file changes

None.

## Changed functionality

None - documentation only; no source, test, example or training-set change.

## Removed functionality

None.

## New functionality

- User-facing intuition for the property language: temporal operators visualized on a
discrete time axis (hold AND violation regions, per-sample verdicts) and a complete
pattern-language reference distinguishing bindings / constraints / wildcards across the
formula and transition surfaces.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| (none) | - | no test change - the new sections are machine-checked by the existing doc gates, which were re-run and stay green; every quoted mc-ref output was re-verified byte-for-byte against a fresh run of the referenced spec (all 12 report fences verified line-by-line, whitespace-exact) |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK - all new fences parse, all links resolve, no mermaid added; 161 s |
| `cargo test --test dev_docs_test` (9) | OK - no dangling doc->code reference introduced |
| `cargo build` | OK |
| `cargo test --no-fail-fast` (34 suites, 706 tests) | OK - 706 passed / 0 failed (same counts as the task-8 baseline; docs-only change) |
| `cargo clippy --all-targets` | OK - 0 errors, baseline warnings only |
| `cargo fmt --check` | OK - clean |

## Found problems/issues/mismatches
- The task file's Context describes the PRE-5B binding state ("a NAMED field in a formula
  is still a labeled wildcard (captures nothing, since 3F)") - task 5B landed after the
  task file was written and reversed that half of 3F. The implemented section 12 documents
  the POST-5B ground truth (formula `input_is` captures same-sample under evaluation-order
  dominance; `output_has` constrains only, capture names 8B), verified against live
  validator probes (exact error texts quoted in the doc). Recorded as a task correction.
- The candidate list's "15 or 42" slot was filled by spec 43's `bounded_until_done`
  instead: it is the corpus's ONLY `until` property, which the operator-coverage
  requirement mandates visualizing honestly; its violation case needed a scratch spec
  (no corpus spec violates an until). The one-shot top-level bounded_eventually[N] form
  has NO corpus example at all - a genuine coverage gap closed by two scratch specs
  fenced inline in the doc.
- `vending_machine no_dispense_underpaid` was added to the teaching set beyond the
  candidate list because the operator-coverage requirement names the `output_has`
  anchoring atom and no candidate property uses it; its fail.rfs violates exactly this
  property, giving a real pinned CE.

## Other important findings/information
- The coap_retransmit assumption contrast is the strongest visual in the section: the SAME
  spec PASSes with `env_timeout` active and FAILs at step 16 with `--assumes none`
  (Timeout starved, retries frozen at 1) - the real outputs of both runs are quoted side by
  side, making section 1's property/assumption distinction concrete.
- The vending fail CE exposes a bit-vector wrap artifact worth teaching: with the guard
  removed, `owed = money - price = 0 - 50` wraps to 14 in bit<6> - noted in the doc as the
  second half of the defect that the sibling `correct_change` invariant would catch.
- The until violation report format is pinned verbatim: `reason=liveness-violation`,
  `cycle length: 1`, and the note line `until left fails at step 1 without right holding`
  - the engine names WHICH weak-until branch failed, which the doc calls out.
- All six scratch teaching specs (next_fail, geofence_fail, oneshot_pass, oneshot_fail,
  until_pass, until_fail) are fenced inline in section 11 with their real mc-ref outputs;
  none is committed to the repo, so no corpus-test count moves.

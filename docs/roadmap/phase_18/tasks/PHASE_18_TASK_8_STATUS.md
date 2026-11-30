# Phase 18, Task 8 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

None (documentation-only task).

## Changed/removed source files

None.

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/user/EXAMPLES.md` | changed | new section 12 "Other examples - the real-world FSM catalogue" after the TLA+ adaptations: intro paragraph (real-world FSMs modelling the full RFS workflow - specify -> analyze -> model-check positive/negative -> production codegen in both backends; complementing the `examples/valid/` teaching specs and the Phase 17 integration examples) + a 50-row table (title \| short FSM description + rationale \| README link), one row per FSM in catalogue order A1-A20 / B1-B15 / C1-C15, each row naming the machine, its standard/industrial area, and the RFS functionality it showcases (incl. the five large-state-space `full.rfs` twins and the three workspace-member integration crates); TOC entry added |
| `docs/user/README.md` | changed | the "Which doc for which question?" EXAMPLES.md row now also points at the new section (anchor link to "Other examples") - the README indexes EXAMPLES.md content at doc level, so the pointer applies per the task file's condition |

## Other file changes

None.

## Changed functionality

None - documentation only; no source, test, example or training-set change.

## Removed functionality

None.

## New functionality

- The user-facing discovery surface for the Phase 18 catalogue: `docs/user/EXAMPLES.md`
  section 12 indexes all 50 real-world FSM example projects with a per-FSM description +
  rationale and a resolvable README link, so a user can find any machine from the user docs.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| (none) | - | no test change - the new links are machine-checked by the existing `docs_md_test` gate (every repo `.md` cross-link must resolve, every mermaid block must parse), which was re-run and stays green |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test docs_md_test` (5) | OK - all 50 new README links resolve; EXAMPLES.md + README.md parse/render clean (fences/links/mermaid); 161 s |
| `cargo build` | OK |
| `cargo test --no-fail-fast` (34 suites, 706 tests) | OK - 706 passed / 0 failed; per-suite: lib 334, utils_test 114, frontend logic inside lib, info_format_test 38, codegen_test 60, example_projects_test 67 (2210 s), diagram_render_parity_test 13, backend_parity_test 12, dev_docs_test 9, liveness_mc_test 9, ref_mc_diff_test 6, benchmark_mc_test 5, monitor_integration_test 4, c_compiler_agnostic_test 3, example_corpus_test 3, parser_comparison_test 4, ref_mc_fuzz_test 3, wide_ops_parity_test 3, endpoint_protocol_test 2, monitor_ref_test 2, toolchain_fuzz_test 2, prod_parity_test 1, psl_translation_test 1, ref_mc_diag_test 1, ref_mc_sweep_test 1, training_test 4; `ref_mc_smt_test` / `smt_bounded_test` empty without the smt feature (expected) |
| `cargo clippy --all-targets` | OK - 0 errors; warnings at the pre-task baseline (dead-code in shared test modules + pre-existing patterns, all "duplicates") |
| `cargo fmt --check` | OK - clean |

## Found problems/issues/mismatches
- None recorded.

## Other important findings/information
- The section heading follows EXAMPLES.md's own numbered-section convention (`## 12. Other
  examples - the real-world FSM catalogue` + TOC entry) rather than a bare `## Other
  examples`; the title still carries "Other examples" verbatim and the exit criterion
  (section exists with exactly 50 rows, all links resolving) is met - recorded as a task
  correction for analyzability.
- Row content was derived from PHASE_18.md's per-FSM Description + RFS usage scenarios
  (positive property, negative defect + pinned CE, production showcase), so each row states
  what the machine is, its standard/industrial area, and which RFS functionality it
  showcases - no claim was invented beyond the phase description.
- The five large-state-space twins (`tcp_full_states`, `quic_loss_recovery`,
  `dns_resolver`, `mqtt_qos_session`, `nvme_controller`) and the three workspace-member
  integration crates (`tcp_full_states` adapters, `bms_protection` property monitors,
  `uart_i2c_line` no_std) are called out in their rows and in the intro paragraph.

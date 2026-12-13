# Phase 18, Task 8D.7 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_8D.7.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| (none) | 8D.7 is docs + machine-checked-model + verification only - no source-behavior change (the task's non-goal held: verification exposed no bug) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| (none) | - | the four machine-checked grammar models (`src/cli/info_format/ebnf_grammar.rs`, `src/cli/info_format/mod.rs`, `crates/examples/json_schema_ci/work/schemas/spec-json.json`, `ide/textmate/rfs.json`) ALREADY carry `trigger` / `trigger_prev` - synced when the keywords landed (8D.1's early-check option, recorded in that status file) and extended by 8D.6 for now/prev; 8D.7.2 therefore ran as verify-only: info_format_test + utils_test green on both workspace runs prove the models match the parser's KEYWORDS |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/SEMANTICS.md` | changed | 5.6 completed for all four designators: the designator table marks trigger/trigger_prev implemented (task 8D); the TRIGGER-SAMPLE definition (the three obligation shapes: reactive BE / always-implication consequent, persistent consequent activation sample, top-level one-shot at sample 0) with the deliberate `until` exclusion; the vacuity-at-trigger-0 rule (trigger_prev body + trigger at sample 0 = vacuously satisfied instance, no saturating read; trigger at sample 0 well-defined = initial configuration); the scoping rule with its strict-consequent reading (a BE buried under another constructor in the consequent has no trigger); the composition notes with 8B payload capture and 3A weak-at-trace-death. 9.9 extended: the anchor-step / anchor-1 var-reference SMT encoding (no new quantifiers, no carried state), the vacuity gates' rendering (anchored-BE instance at anchor 0 with a trigger_prev body contributes TRUE; one-shot skip = no solver call), and the exact-mode mirror including the 8D.8 usage-gated key encoding. |
| `docs/user/PROPERTIES.md` | changed | section-4 operator entry completed for all four designators (trigger-sample definition, scoping rule, payload-vs-state distinction); the section-11 walkthrough 11.9 added on 8D.5's demo: spec 60's `correlate` property with the HOLD walk-through and REAL pinned mc-ref output (PASS complete, 513 states) plus the stale-counter FAIL twin's pinned counterexample quoted verbatim - re-verified byte-for-byte against a fresh run this task (the twin's summary block had gone stale when the test constant's widths changed: states 33->513, monitor 7->11 bits; the CE trace and violation details were already byte-identical). |
| `docs/user/MODEL_CHECKING.md` | changed | the per-mode treatment paragraph completed (exact: monitor-carried trigger snapshots + usage-gated keys per 8D.8; smt-bounded: anchor-step var references, no carry) and the summary-table row for value_at(trigger/trigger_prev) added alongside the 8C now/prev row - five-surface parity stated for both. |
| `docs/user/LANGUAGE.md` | changed | section-9 expression-language entry completed: the operator table row names all four designators with their referents; the formula-position-only restriction and the trigger scoping rule cross-referenced to SEMANTICS 5.6 (verified against the validator, not guessed). |
| `INEXPRESSIBLE.md` | changed | the C1 row's record gains the "Task 8D landed (2026-12-13)" note: trigger/trigger_prev implemented with five-surface parity, vacuity-at-trigger-0, and the scoping rule; the trigger forms are NEW CAPABILITY, not a C1/C5 fix - C1 was fixed by 8C's prev, C5 stays out of reach for the whole value_at family (unbounded history + guard access); no row flips to RESOLVED. The C5 row's re-confirmation against the value_at family already stood. |
| `docs/llm/SRC_STRUCTURE.md` | changed | arc-end inventory rows (the subtasks deferred inventory work by recorded convention): the two validator expr walkers, the sig_uses_trigger / mon_uses_trigger families in ref_mc + both codegen backends (incl. the C mirrors), push/read_trig_cfg_words, enum_variant_index, Sample::eval_ctx_trig, formula_has_trigger_prev; budget header 1970 -> 2000 (measured 1987). |
| `docs/llm/TEST_STRUCTURE.md` | changed | arc-end inventory rows: the five-surface pins + guarded helpers in ref_mc_smt_test, the SMT generated-backend leg in smt_bounded_test, all 27 value_at_prev_test items, and the inline test pins (validator scoping/designator tests, ref_mc trigger/prev pins) - the latter belong to this doc by the inline-unit-test convention; one stale row removed (`tests::task8c_trigger_designators_do_not_parse_yet` - superseded by 8D's parse acceptance); budget header 1615 -> 1700 (measured 1665). |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| (none) | - | - |

## Changed functionality
- None - documentation and machine-checked models only. The one content correction: PROPERTIES.md 11.9's FAIL-twin summary block re-pinned to the fresh run (see above).

## Removed functionality
- One stale inventory row (`task8c_trigger_designators_do_not_parse_yet`) - the 8C-era pin that trigger designators do not parse, superseded by 8D.1's parser acceptance.

## New functionality
- None in source. The completed value_at reference documentation (all four designators) is what task 8E's visualized walkthrough series and task 10's close-out build on.

## Verification (full matrix - the dual-workspace-run bar)

- `cargo build --workspace` - clean
- `cargo test --workspace --no-fail-fast` - **906/0** = exactly the 8D.3 baseline; no pre-existing capture or count moved by the doc/inventory changes
- `cargo test --workspace --features smt --no-fail-fast` - **967/0** = 957 pristine + 7 (8D.3) + 3 (8D.4), fully accounted; includes the generated C SMT runtime compilation (the 8D.6 stray-line failure mode's proof) and `task8d_trigger_pass`'s full pass-complete bit<8> exact-ref leg
- mmdc-dependent diagram suites - ran in the REPAIRED environment (mmdc on PATH + PUPPETEER_CACHE_DIR=/workspace/host/.cache/puppeteer): zero skip notes, `e2e_diagram_render_mmd_real_tool` + `diagram_mmd_negative_control_parse_error` both passed (no environment skip masquerading as a pass)
- `cargo test-generated-code` - **1790/0** byte-identical (= 1783 + example 60's 7-test module from 8D.5)
- `cargo clippy --all-targets` - zero warnings in any touched file (the 87-line total = pre-existing baseline); `cargo fmt --check` clean
- doc gates: `docs_md_test` **5/0** (walkthrough links resolve, mermaid fences valid), `dev_docs_test` **9/0** (llm-budget headers hold at the bumped values)
- grammar-model gates: `info_format_test` **38/0** + `utils_test` **114/0** on BOTH workspace runs - EBNF / spec-json model / committed schema / TextMate all carry trigger + trigger_prev and match the parser's KEYWORDS
- `rfs-dev sync-check` - clean (no stale doc<->source pointers)
- `rfs-dev inventory audit` - **EXACT**: SRC 1175 fns / 228 types, TEST 1317 fns / 35 types, zero per-file diffs
- Only churn: mc_walkthrough `peak_rss_kb` 2620 -> 2476 (the known run-dependent memory metric regenerated by the suite runs - every semantic field byte-identical; the same churn class recorded in tasks 3F/8D.3/8D.5)

## Conventions recorded
- The 8D-arc inventory backlog is cleared at the arc's end (this task) per the convention recorded in each subtask's status file - all 8D.1-8D.5 + 8D.8 items inventoried here in one pass.
- The dual-workspace-run bar (plain AND --features smt, both mandatory) stands as the correction to 8D.6's single-run close-out; future value_at-family tasks inherit it.

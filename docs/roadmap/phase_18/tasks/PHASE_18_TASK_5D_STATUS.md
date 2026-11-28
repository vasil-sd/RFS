# Phase 18, Task 5D - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_5D.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| - | none - all changes are to existing files (the feature is a front-end + MC-engine carve-out, no new module) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/lang/parser.rs` | changed | "terminal" added to KEYWORDS; `ModuleItem::Terminal(String)` variant; `terminal_decl` parse arm (mirrors `initial_decl`) in the `module_item` dispatch; `build_module` Terminal arm pushing onto the new field |
| `src/lang/ir.rs` | changed | additive `Module.terminal_states: Vec<String>` field; to_json EMITS THE KEY ONLY WHEN NON-EMPTY (omitted when empty so specs without terminal states serialize byte-identically - the whole-file IR JSON hash / line-1 artifact header is unchanged); from_json reads it as an absent-OK key (old documents parse as an empty vec) - NO IR_VERSION bump |
| `src/lang/printer.rs` | changed | prints one `terminal <State>` line per entry, after the `initial` line |
| `src/lang/specgen.rs` | changed | the literal `Module { ... }` construction gains `terminal_states: Vec::new()` (the 5C "no change" claim covered only specgen's wildcard-arm walkers, not this literal construction) |
| `src/lang/validator.rs` | changed | `validate_module`: a terminal state with any outgoing transition is an error; the initial state declared terminal is an error; each terminal must name a State variant. `module_warnings`: an unreachable declared terminal gets the specific "terminal state 'X' is unreachable" warning (reusing the existing reachability set) |
| `src/mc/ref_mc_exact.rs` | changed | the deadlock check excludes terminal configs (`!any_successor && !is_terminal`); a terminal config's unmatched inputs do NOT increment `unexpected` / set `first_unexpected` (a normal end). Liveness at a terminal end is weak/vacuous via the existing trace-death semantics (no new algorithm) |
| `src/mc/ref_mc_fuzz.rs` | changed | new `StepErr::TerminalEnd`; `step_fsm` returns it (not `UnexpectedEvent`) when no effect matches at a terminal state; the allowed-phase empty-list check treats a terminal state as a NORMAL completion (status_completed stays true) instead of "stuck" - so `unexpected=` is not inflated |
| `src/mc/smt_plan.rs` | changed | classification note in `build_smt_spec`: a terminal end is handled by the existing `alive[]` trace-death gate (no formula-size change, no new SMT handling) |
| `src/codegen/backends/rust/fsm.rs` | changed | new `Gen::emit_terminal_helper` emits `pub fn is_terminal_state(&State) -> bool` into the generated FSM core ONLY when the module declares terminal states (specs without them stay byte-identical) |
| `src/codegen/backends/rust/mc.rs` | changed | `EXACT_RUN` gains two placeholders (`__UNEXPECTED_INCREMENT__`, `__DEADLOCK_TERM_GUARD__`) filled by `exact_codegen`: with no terminal states both are the original forms (byte-identical engine); with terminal states the deadlock check excludes terminal configs and their unmatched inputs are not counted |
| `src/codegen/backends/c/mc.rs` | changed | mirror of the Rust change: `is_terminal_state(state_t)` helper emitted in the MC source only when terminal states exist; `EXACT_RUN_C` placeholders filled identically (no-terminal = original `if (!any_successor) {`, byte-identical) |
| `src/cli/info_format/mod.rs` | changed | spec-json model gains `terminal_states` as an OPTIONAL field (`Field::opt`, "key omitted when none are declared") |
| `src/cli/info_format/ebnf_grammar.rs` | changed | new `terminal_decl` production ("terminal" identifier) added to the `module_item` choice + registered in the rules and descriptions tables (61 -> 62 rules) |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/SEMANTICS.md` | changed | section 8.4 REWRITTEN: the deadlock definition now carves out declared terminal states (a no-exit state is a normal end iff declared terminal); the old "terminal state with no outgoing transitions" canonical-deadlock example replaced; section 8.3 handoff updated |
| `docs/user/LANGUAGE.md` | changed | section 4 retitled + new "Terminal states" subsection: the `terminal <State>` declaration, the validator rules, and per-mode MC treatment |
| `docs/user/MODEL_CHECKING.md` | changed | new "Terminal states (task 5D)" subsection under the status taxonomy: exact/generated, fuzz, and SMT-bounded terminal-end treatment |
| `docs/dev/mc_engine.md` | changed | exact-checker fragment: deadlock = no successor AND NOT terminal; terminal end is a normal end with weak/vacuous liveness |
| `docs/dev/validator.md` | changed | fatal-pass list gains the terminal-state rules (new item 3, rest renumbered) |
| `DESIGN.md` | changed | section 6 EBNF: `terminal_decl` added to the `module_item` choice + the production (machine-checked against the grammar model) |
| `docs/llm/SRC_STRUCTURE.md` | changed | inventory rows for `Gen::emit_terminal_helper` + `terminal_decl`; llm-budget 1845 -> 1847 |
| `docs/llm/TEST_STRUCTURE.md` | changed | inventory rows for the 15 new test fns; llm-budget 1518 -> 1533 |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `examples/valid/53_terminal_states.rfs` | new | the discipline example: a request machine with TWO terminal states (Done, Aborted) - no artificial exit edges; PASS complete under exact MC |
| `examples/invalid/invalid_terminal_with_transition.rfs` (+ `.rfs-validation.err`) | new | a terminal state with an outgoing transition - pinned validation error |
| `examples/invalid/invalid_initial_is_terminal.rfs` (+ `.rfs-validation.err`) | new | the initial state declared terminal - pinned validation error |
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | changed | regenerated: the IR JSON schema gains the optional `terminal_states` array key |

## Changed functionality
- Exact mode (`ref_mc_exact.rs`): a reachable configuration with no surviving successor is a deadlock ONLY if it is not a declared terminal state; a terminal configuration's unmatched inputs are no longer counted as unexpected terminations.
- Fuzz mode (`ref_mc_fuzz.rs`): a run that reaches a declared terminal state ends as a NORMAL completion (status_completed stays true) instead of an unexpected termination or a "stuck" run - the `unexpected=` statistic is not inflated by terminal-state inputs.
- Generated MC runtimes (Rust + C): mirror the exact-mode terminal exclusion byte-for-byte (the deadlock check and the unexpected count both gate on `is_terminal_state`), emitted only for specs that declare terminal states.

## Removed functionality
- The treatment of a no-exit state as an unconditional deadlock when it is declared `terminal` - now a normal end. (A no-exit state that is NOT declared terminal still deadlocks, unchanged.)

## New functionality
- The `terminal <State>` module-level declaration (multiple allowed): a state in which traces may END normally.
- Additive optional IR field `Module.terminal_states` (no version bump; omitted from JSON when empty so pre-existing artifacts stay byte-identical).
- Validator rules: terminal-with-transition = error, initial-terminal = error, unreachable-terminal = warning.
- Per-mode terminal-end semantics: exact/generated deadlock exclusion + unexpected suppression + weak/vacuous liveness; fuzz normal-completion; SMT-bounded classification via the existing `alive[]` gate.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `src/lang/parser.rs::tests::parses_terminal_declaration` / `parses_multiple_terminals` | new | single + multiple `terminal` parse into the field, order preserved, round-trip |
| `src/lang/ir.rs::terminal_states_json_tests::*` (2) | new | JSON round-trip (key present) + absent-key tolerance (old document -> empty vec) |
| `src/lang/validator.rs::tests::*` (5) | new | terminal-with-transition error, initial-terminal error, multiple-terminals-allowed, unreachable-terminal specific warning, legal-spec-clean |
| `src/mc/ref_mc_exact.rs::tests::*` (4) | new | terminal no-exit = PASS not deadlock (unexpected=0), same-machine-without-declaration deadlocks, bounded_eventually past a terminal end is vacuous, multiple terminals all normal ends |
| `src/mc/ref_mc_fuzz.rs::tests::*` (2) | new | terminal end completes the run (completed=runs, unexpected=0) + the non-terminal contrast (stuck, completed=0) |
| `tests/backend_parity_test.rs::mc_terminal_inline_variants_parity` | new | both generated MC backends agree (exit + byte-identical stdout) AND match exact mode on PASS-complete / deadlock / vacuous-liveness; C gcc -Wall clean |
| `tests/ref_mc_smt_test.rs::task5d_terminal_state_pass_within_bound_all_engines` | new | all three SMT engines report PASS WITHIN BOUND (exit 0, identical stdout) on a terminal spec at every bound |
| `src/codegen/test_plan.rs` corpus pins (x2), `tests/codegen_test.rs` no_std sweep pin, `tests/info_format_test.rs` invalid-corpus (x3) + rule-count pins | changed | 52->53 valid / 15->17 invalid / 61->62 rules - bookkeeping for the new examples + grammar rule |

## Tests run status

| Name | Status |
|---|---|
| `cargo build` | OK |
| `cargo test` (root, all suites) | OK - 314 lib + all integration suites green; the only non-green item is `diagram_render_parity_test::parity_external_mmd_pinned_subset`, a PRE-EXISTING environmental failure (mmdc's puppeteer cache absent from the ephemeral sandbox HOME) that passes with `PUPPETEER_CACHE_DIR=/workspace/host/.cache/puppeteer` - unrelated to this task |
| `cargo test --workspace --features smt` (full env: PUPPETEER_CACHE_DIR + z3 5.3.1) | OK - all 13 suites green, zero failures |
| `cargo test-generated-code` | OK - 1741 passed / 0 failed (the +count over the Phase 17 baseline is the new valid example auto-included from examples/valid; every pre-existing module byte-identical) |
| `cargo clippy --all-targets` | OK - no new warnings in any touched file (remaining = pre-existing dead-code baseline in test files) |
| `cargo fmt --check` | OK - clean |
| `rfs-dev inventory audit` | EXACT - SRC 1046 fns / 217 types, TEST 1185 fns / 35 types, zero per-file diffs |
| `rfs-dev sync-check` | OK - clean |
| `cargo test --test dev_docs_test` | OK - 9 passed / 0 failed |
| `cargo test --test docs_md_test` | OK - 5 passed / 0 failed |

Live verification before pinning (all modes agree):
- `rfs mc-ref --mode exact` on a no-exit state declared terminal: `PASS (complete)`, `unexpected terminations: 0`; the same machine WITHOUT the declaration: `reason=deadlock`, `unexpected terminations: 1`.
- Generated Rust + C MC binaries: both compile clean (C gcc -Wall warning-free) and report PASS complete on the terminal spec / deadlock on the control, byte-identical to each other and to exact mode.
- `rfs mc-ref --mode fuzz`: terminal spec `completed=20 unexpected=0`; non-terminal control `completed=0` (stuck).
- `rfs mc-ref --mode smt-bounded`: PASS WITHIN BOUND on the terminal spec, all three engines.

## Found problems/issues/mismatches
- Emitting `terminal_states` unconditionally in to_json (even as `[]`) changed the whole-file IR JSON hash for EVERY module, moving the line-1 artifact header off its pinned value and failing the no_std e2e header test. Fixed by omitting the key when empty (the version/on_error convention) - recorded as a task correction.
- The 5C research claim "specgen.rs needs no change" was imprecise: specgen.rs constructs `Module` literally (not via `Default`), so it needed `terminal_states: Vec::new()` or the build broke with E0063. Caught and fixed; recorded in the task file Context.
- Adding "terminal" to KEYWORDS required a matching `terminal_decl` production in BOTH the ebnf_grammar model and DESIGN.md section 6 (the info_format parity tests machine-check them) - initially missed, added after the first info_format run.

## Other important findings/information
- Byte-identity is preserved for all pre-existing artifacts: specs without terminal states emit no `is_terminal_state` helper, no `terminal_states` JSON key, and the original deadlock-check forms (verified: spec 01's line-1 hash restored to `0929208e6691b540`; `cargo test-generated-code` 1741/0 with every pre-existing module byte-identical).
- Liveness at a terminal end needs NO new algorithm: exact mode's bounded_eventually countdown is stepped only on taken edges, so a terminal sink (no edges) never decrements it to 0 -> the obligation stays unconfirmed (weak/vacuous); SMT-bounded's `alive[]` gate already treats a dead end identically. Both fall out of the existing trace-death semantics.
- The generated-runtime terminal handling is placeholder-driven (`__UNEXPECTED_INCREMENT__` / `__DEADLOCK_TERM_GUARD__` in EXACT_RUN, `_C` variants in EXACT_RUN_C) so the no-terminal engine stays byte-identical; the explanatory comments were kept OUT of the static templates (a `.replace()` also rewrites the token inside a comment, which broke the first generated build).
- Training-set updates are deliberately NOT part of this task (that is Phase 18 task 9's scope); the new valid example is auto-covered by `cargo test-generated-code` via examples/valid.

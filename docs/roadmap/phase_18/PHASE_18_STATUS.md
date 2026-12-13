# Phase 18 - Implementation status

> Written once when all exit criteria of `PHASE_18.md` are reached. Not rewritten
> afterwards; later fixes go into `TASKS.md` entries and follow-up phase plans.

## Added source files

| Name | Description |
|---|---|
| (none new at the top level) | all source work landed in existing files (the smt-bounded unification arc extended `src/mc/smt_plan.rs`, `src/mc/smt_emit.rs`, `src/mc/ref_mc*.rs`, both codegen backends, and the validator/parser); the phase's new artifacts are example projects, corpus specs, docs, and training data |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `src/lang/parser.rs` | changed | the smt-bounded property-language extension (task 1A: renamed event parameters in patterns), formula-pattern structural validation (4B - the Group(_) trap closed at validation), terminal-state parsing (5D), and the `value_at(time, expr)` operator with all four designators (8C/8D) |
| `src/lang/validator.rs` | changed | typing for the extended pattern forms, the formula-vs-guard legality boundary for value_at (rejected in init/guard/set/emit with pinned diagnostics), the no-nesting rule, and the obligation-scoping rule for trigger/trigger_prev (8D.1) with its expr walkers |
| `src/lang/ir.rs` | changed | terminal_states field (5D, omitted-when-empty JSON convention), the ValueAt IR node + all four ValueAtTime variants (8C) |
| `src/mc/smt_plan.rs`, `src/mc/smt_emit.rs` | changed | the full smt-bounded unification: property-language extension (1A), trace-death soundness D1+D2 (3A), assumptions + on_error (3C), enum/wildcard/pattern encodings (3D), top-level forms (3G), var-init folding (3H/3L), the unified sample-0 assumption check (3M), anchored-BE path-death fix + phantom-enum fix + one-shot/reactive unification (8B), and value_at encoding for all four designators with vacuity gates (8C/8D) |
| `src/mc/ref_mc.rs` (+ ref_mc_exact/fuzz/smt split files) | changed | the reference MC: carried previous-sample valuation (8C), trigger snapshots + usage-gated configuration keys (8D.3, 8D.8's over-encoding fix), CE verification threading prev/trig contexts (8D.6), and the guarded exact-ref test helpers (8D.8) |
| `src/codegen/backends/rust/*.rs`, `src/codegen/backends/c/*.rs` | changed | generated monitors carrying prev + trigger snapshot fields (8C/8D.4, provider-gated so trigger-free generations stay byte-identical), the C fused-path accessor fixes (8C's prev, 8D.4's trigger-only signals), and the generated SMT runtimes' anchor-0 drops + vacuity gates (8C/8D.2) |
| `src/cli/info_format/mod.rs`, `src/cli/info_format/ebnf_grammar.rs` | changed | the machine-checked grammar models: value_at rule terminals + spec-json time enum for all four designators (8C, extended by 8D.1/8D.5) |
| `crates/examples/json_schema_ci/work/schemas/spec-json.json` | changed | the committed schema regenerated from the extended model (8D.5) |
| `ide/textmate/rfs.json` | changed | the value_at keyword match extended to all four designators (8C, 8D.1) |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/user/EXAMPLES.md` | changed | the "Other examples" section: all 50 example-project rows, each linking to a resolvable README |
| `docs/user/PROPERTIES.md` | changed | the temporal-operator visualizations (8A - section 11 with the teaching set), the value_at operator reference entry + walkthroughs 11.8/11.9 (8C/8D.7), and section 13 "value_at: reading other samples, visualized" covering all four designators with every nuance (8E) |
| `docs/user/MODEL_CHECKING.md` | changed | the smt-bounded unification documentation: per-mode treatment for the extended property language, assumptions/on_error, enums/wildcards, value_at for all four designators, and the residual-differences section (3J's end-of-arc pass) |
| `docs/user/LANGUAGE.md` | changed | terminal states (5D), the expression-language entry for value_at with the formula-vs-guard boundary (8C/8E) |
| `docs/user/FAQ.md`, `docs/user/USAGE.md` | changed | stale-guidance sweeps + CLI usage for the new surfaces |
| `docs/SEMANTICS.md` | changed | the normative semantics: terminal states, formula binding under evaluation-order dominance (5B), cross-sample captures (8B), value_at for all four designators with vacuity rules + scoping rule + SMT encoding notes (8C/8D/8E) |
| `INEXPRESSIBLE.md` | changed | the C1-C15 Other-FSMs inexpressibility survey; C1 marked RESOLVED by value_at(prev) (8C), the 8D-landed note (new capability, no row flipped) |
| `docs/llm/SRC_STRUCTURE.md`, `docs/llm/TEST_STRUCTURE.md` | changed | inventory rows for every new fn/type/test across the phase + budget bumps as rows landed |
| `docs/roadmap/phase_18/tasks/*` (88 files) | new | the per-task files + status reports for tasks 1-9 and all correction subtasks (1A, 1B, 3A-3M, 4A, 4B, 5A-5E, 6A, 7, 8A-8D.8, 8E, 9) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `crates/examples/<50 FSM projects>/` | new | the real-world-FSM catalogue: Group-A protocol FSMs (tcp_full_states, tls13_handshake, quic_loss_recovery, bgp_fsm, ospf_neighbor, iscsi_login, kerberos_auth, oauth2_authcode, sip_call_signaling, ppp_lcp_ipcp, fibrechannel_login, stp_port_states, pcie_ltssm, sata_link_power, usb_device_link, dns_resolver, dhcp_client, coap_retransmit, mqtt_qos_session, nvme_controller, two_phase_commit, circuit_breaker, token_bucket_limiter, arp_resolution, bus_arbiter, fw_conntrack), Group-B control FSMs (bms_protection, hvac_thermostat, solar_inverter, wind_turbine_ctrl, vehicle_power_modes, atm_transaction, uav_flight_modes, cnc_tool_change, printer_thermal, plc_conveyor_seq, watchdog_reset, vending_machine, washing_machine, game_ai_fsm, media_player, approval_workflow), and the Other-FSMs C1-C15 (raft_election_log, cache_writeback, blc_motor_foc, bt_gatt_session, login_lockout, update_rollout, ...) - each with pass/fail/fixed specs, a run script, pinned captures, and a template-conformant README |
| `crates/examples/tcp_full_states/`, `bms_protection/`, `uart_i2c_line/` (+ sync_handler, async_handler, c_sync_handler members) | new | the task-7 REAL-protocol workspace-member integration crates: full TCP over all four rfs-adapters, BMS protection with property monitors, UART/I2C line in a genuinely no_std crate |
| `examples/valid/*.rfs` (+10), `examples/invalid/*.rfs` (+37) | new | the corpus additions: benchmark specs 47-49 (HTTP/2-like stream, USB-like control transfer, CAN-like arbitration), the lifted-syntax spec 52, terminal-states 53, formula-bindings 54, cast-assignment 55, output-capture 56, temporal-bind-use 57, cross-sample-correlation 58, value_at demos 59/60, and the invalid set (pattern-trap controls, width-check controls, value_at scoping/nesting/guard-boundary controls) |
| `training/<4 categories>/rfs_training.jsonl` + snippets + `all_rfs_training.jsonl` | changed | the training-set sync: real-FSM modelling breadth entries (task 9) on top of the phase's earlier additions; final totals 144 valid / 128 invalid snippets, 277 aggregate entries |
| `Cargo.toml` (workspace members) | changed | the three REAL-protocol member crates + the handler/adapter integration crates joined the workspace |

## Changed functionality
- None at the language-behavior level for pre-existing specs: every change is an extension (new syntax forms, new MC-mode unification, new operator) with byte-identity pins proving pre-existing generated artifacts and verdicts are unchanged. The one deliberate behavior change is the closure of declared gaps: the Group(_) formula-pattern trap now rejects at validation (4B), out-of-range init literals now fail the rule-4 fit check (3L/6A), and the smt-bounded mode now checks the full property language instead of omitting it (the 1A-3M arc).

## Removed functionality
- The `append_advanced` witness variable in raft_election_log (all three variants) - retired by value_at(prev) stating the invariant natively (8C, INEXPRESSIBLE.md C1 RESOLVED).
- The obsolete restrictions V17 + S3 (removed in 3F) and the smt-bounded mode's declared omissions of temporal properties / expensive assumptions without flags (closed by the 1A-3M unification arc - `--full-properties` / `--full-assumptions` now gate only what genuinely cannot be encoded cheaply).

## New functionality
- The real-world-FSM example catalogue: 50 pinned example projects (26 Group-A protocol FSMs, 15 Group-B control FSMs, C1-C15 Other FSMs) each with pass/fail/fixed specs, run scripts, pinned captures, and READMEs; five large-state-space twins checked via smt-bounded + fuzz (not exact MC); three REAL-protocol workspace-member integration crates (full TCP over all four adapters, BMS protection with property monitors, UART/I2C in no_std).
- The smt-bounded unification arc: the bounded SMT mode checks the full property language (temporal operators, assumptions, on_error, enums/wildcards/patterns, top-level forms, constant-expression var inits) faithful to exact mode, with trace-death soundness and the unified sample-0 assumption check.
- The `value_at(time, expr)` operator for all four designators (now/prev/trigger/trigger_prev): the pre-step referent (retiring C1's witness), the obligation-trigger-sample referent (generalizing 8B's payload capture to state variables), with vacuity rules, the scoping rule, and five-surface parity.
- Terminal states (5D), formula binding under evaluation-order dominance (5B), cross-sample payload captures (8A/8B), exact arithmetic/conversion semantics with constant folding + the explicit bit<N>(expr) cast (3L), and the meaningful anonymous-payload parser error (4A).
- The documentation surface: PROPERTIES.md section 11 (temporal operators visualized) + section 13 (value_at visualized, all four designators), the MODEL_CHECKING.md residual-differences treatment, the INEXPRESSIBLE.md C1-C15 survey, and the EXAMPLES.md catalogue section.
- The training-set breadth: real-FSM modelling entries across examples_explain / model_checking / codegen_rust / project_tooling.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` | changed | one pinned leg per new FSM (run.sh exit 0, pinned PASS summary with state count, pinned FAIL reason/label/step + CE defect step line, pinned JSON label, both-backend parity, both-backends production compile) - the phase's 50+ legs on top of the pre-existing 14 |
| `tests/backend_parity_test.rs`, `tests/ref_mc_sweep_test.rs`, `tests/ref_mc_diff_test.rs`, `tests/prod_parity_test.rs` | changed | the differential soundness suites extended over the new corpus + example projects (byte-parity sweeps, forced-violation parity, production cross-backend parity) |
| `tests/ref_mc_smt_test.rs` | changed | the smt-bounded unification pins: property-language extension, trace-death soundness, assumptions/on_error, enum/wildcard encodings, top-level forms, var-init folding, sample-0 assumption check, and the value_at five-surface parity pins (all four designators + vacuity + scoping) with 8D.8's calibrated explosion guards |
| `tests/smt_bounded_test.rs` | changed | the generated SMT backends' compile + verdict pins for the extended property language + value_at |
| `tests/value_at_prev_test.rs` | new | the comprehensive value_at(prev/now) pattern-class suite (8D.6): 27 tests covering every prev/now shape with PASS/FAIL pins |
| `tests/toolchain_fuzz_test.rs`, `fuzz/*` | changed | the parser/validator fuzz targets extended for the new syntax forms |
| member-crate inline tests (tcp_full_states, bms_protection, uart_i2c_line, sync_handler, async_handler) | new | the integration crates' own test suites (adapter behavior, monitor wiring, no_std build) |

## Tests run status

| Name | Status |
|---|---|
| `cargo build` (root) | OK - clean |
| `cargo test` (root, 754) | OK - at/above the Phase 17 close-out floor of 584 (+170 from the phase's test additions) |
| `cargo test --workspace` (906) | OK - above the Phase 17 floor of 720; exactly the 8D.7 close-out value (no movement since) |
| `cargo test --features smt` (root, 815) | OK - above the Phase 17 floor of 594 (+221); z3 env per TOOLCHAIN.md section 5.2 |
| `cargo test --workspace --features smt` (967) | OK - the dual-workspace-run bar established by 8D.7 (= 957 pristine + 7 from 8D.3 + 3 from 8D.4, fully accounted); includes the generated C SMT runtime compilation |
| `cargo test-generated-code` (1825 / 208 modules) | OK - above the Phase 17 floor of 1720/194; the +105 tests / +14 modules are the phase's new valid corpus specs (52-60) and task 9's four fenced teaching specs, all pre-existing modules byte-identical (the suite asserts it) |
| `cargo test --test docs_md_test` (5) | OK - every repo .md passes, including the 50 new example READMEs + the EXAMPLES.md "Other examples" section |
| `cargo test --test dev_docs_test` (9) | OK - sync gate + Class B budgets hold at the bumped values |
| `cargo clippy --all-targets` (87 warning lines) | OK - the pre-existing baseline, zero new warnings |
| `cargo fmt --check` | OK - clean |
| `rfs-dev inventory audit` | EXACT - SRC 1175 fns / 228 types, TEST 1317 fns / 35 types, zero per-file diffs |
| `cargo test-training` (4) | OK - aggregate fresh, categories valid, snippets parse as expected (144 valid / 128 invalid, 277 aggregate entries) |

## Found problems/issues/mismatches
- **Engine gaps found and fixed by the phase's pins** (each recorded in its task's status file): the C fused-path prev accessors missing (8C); the generated SMT backends not dropping anchor 0 for prev-bearing universals (8C); three pre-existing SMT-mode gaps - anchored-BE path-death false-fails, phantom enum payload values, reactive-vs-one-shot top-level implications (8B); the C fused path rejecting trigger-only signals (8D.4); a latent width-0 bug in the C ValueAtPrev neutral branch (8D.2); the exact-mode trig_prev key over-encoding that OOMed the bit<8> demo at ~71 min (8D.8); a stray task-8D WIP line shipped into the generated C SMT template by 8D.6's single-run close-out (found and fixed, the dual-workspace-run bar established as the correction); the PSL translation evaluator confirming trace-clipped BE deadlines that are unconfirmable (8B); the rule-4 negative-constant warning being unreachable + both engines mishandling two's-complement-fitting negative inits (3L); a dropped side effect in 3M's helper extraction (assumption monitors stepped in place) caught by a pre-existing pin.
- **Pre-existing breakage found at HEAD and fixed**: the IDE grammar's missing "terminal" keyword match (task 6, failing before the phase's first commit touched it); task 5D's unconditional terminal_states JSON emission moving every artifact's line-1 hash (fixed by the omitted-when-empty convention).
- **Environment findings**: the sandbox's /dev/null device node is intermittently corrupted (a regular file instead of a char device), breaking rustc's target probe mid-run - root-caused and made immune by the committed RUSTC_WRAPPER (3K); the coap_retransmit exact-mode OOM that motivated its quarantine on the analysis branch did NOT reproduce on master (memory-pressure dependent, recorded for future investigation).
- **Task-file corrections** (all recorded in their task files' Task corrections tables): 8D.1's grammar-model sync pulled forward (its own exit criterion required it); 8D.5's spec-json enum sync pulled forward (the first trigger-using corpus spec created the test dependency); 8D.8's guard calibration per user-chosen option (a) and the bit<4> corpus-demo decision; 3H/3I's empirically-wrong premises about init-width rejection and formula-pattern field typing; 7's bms_protection "reuse pass.rfs" premise unreachable (the crate generates from the one-defect fail.rfs variant instead).

## Other important findings/information
- The phase's verification bar is the DUAL-workspace run (plain AND --features smt, both mandatory) - the standing correction to 8D.6's single-run close-out; future phases inherit it.
- The five-surface parity convention (exact ref == fuzz ref == smt ref == generated Rust SMT == generated C SMT, plus the generated exact test monitors) is the phase's soundness backbone: every new language feature lands with pins on all surfaces before its task closes.
- The example catalogue's state-space discipline: corpus demos stay small (tens to low-thousands of states) so exact MC is fast and deterministic under the differential sweeps' measured budgets; the five large-state-space twins are checked via smt-bounded + fuzz with README subsections explaining why exact MC is infeasible for them.
- The training set's final totals: 144 valid / 128 invalid snippets, 277 aggregate entries (the START.md snapshot's "138 valid / 267 entries" predates the phase's additions).

<!-- llm-budget: 400 -->
# RFS Task Map (Class B)

Functionality to files/functions for EVERY CLI command, subsystem, and test
suite; the "read this fragment for this task" index extending `START.md`
section 6.

**How to use.** Find your task type below -> read the named Class A fragment
(docs/dev/) -> locate code via the file::function references -> before
editing, check llm:change-impact for affected files/tests/fragments. The
`START.md` section 6 table stays the workflow authority (read/do/verify);
this map is the locator.

<a id="llm:task-map"></a>
## Map

### CLI commands (dispatch `src/main.rs::main`; deep dive dev:cli-commands-overview)

Shared infrastructure: external tools `src/cli/ext_tool.rs::ExtTool` / `resolve`
/ `Script` (dev:cli-commands-ext-tool); logging `src/cli/log.rs::Logger` /
`LogLevel`; library API surface `src/lib.rs` (dev:cli-commands-library).

| Command | Read fragment | Files/functions |
|---|---|---|
| parse / validate | dev:cli-commands-frontend | `src/cli/utils.rs::run_conversion`, `plan_conversion`, `run_validate`, `run_validate_structured`, `render_validate_json`; dispatch `src/cli/commands/parse.rs::run_cli` / `cmd_validate` |
| info | dev:cli-commands-info | `src/cli/commands/info.rs::run_info`, `render_text`, `render_json`, `monitor_status`; dispatch `src/cli/commands/info.rs::run_cli` |
| info format | dev:cli-commands-info | `src/cli/info_format/mod.rs::FORMATS`, `find`, `list_markdown`, `render`; dispatch `src/cli/commands/info.rs::run_info_format` |
| test | dev:cli-commands-test | `src/cli/commands/test.rs::run_test`, `run_unit_suite`, `run_fuzz_c`, `run_fuzz_rust`, `render_script`; dispatch `src/cli/commands/test.rs::run_cli` |
| diagram | dev:cli-commands-diagram | `src/cli/commands/diagram/mod.rs::run_diagram`, `DIAGRAMS`, `DiagramPlugin`; plugins `src/cli/commands/diagram/dot.rs::DOT_PLUGIN`, `src/cli/commands/diagram/plantuml.rs::PUML_PLUGIN`, `src/cli/commands/diagram/mermaid.rs::MMD_PLUGIN`, `src/cli/commands/diagram/tables.rs::TABLE_PLUGIN` / `MD_PLUGIN`; dispatch `src/cli/commands/diagram/mod.rs::run_cli` |
| codegen | dev:codegen-plugin-api | `src/codegen/mod.rs::parse_codegen_args`, `get_backend`, `list_backends`, `CodegenCommandKind::run`; backends `src/codegen/backends/rust/mod.rs` / `src/codegen/backends/c/mod.rs`; dispatch + Phase 14 write loop (naming resolution, take-or-emit, stdout mode) `src/cli/commands/codegen.rs::run_cli`, `write_artifacts` |
| mc-ref | dev:cli-commands-mc-ref-gen-spec + dev:mc-engine-exact/fuzz/smt | `src/cli/commands/mc_ref.rs::run_mc_ref` (mode dispatch, D-P16-4), `exit_code_for`, `run_cli`; engines `src/mc/ref_mc.rs::run` / `run_fuzz` / `run_smt` delegating to `ref_mc_exact` / `ref_mc_fuzz` / `ref_mc_smt` |
| gen-spec | dev:cli-commands-mc-ref-gen-spec | `src/cli/commands/gen_spec.rs::run_cli`, `generate_random`, `mutate_base`; engine `src/lang/specgen.rs::SpecGen`, `mutate_traced` |

### Frontend core (source -> IR -> validation)

| Concern | Read fragment | Files/functions |
|---|---|---|
| Parsing RFS v0 | dev:parser-overview (+ -grammar / -expressions / -entry-error / -ebnf-model) | `src/lang/parser.rs::parse_source`, `parse_file`; grammar model `src/cli/info_format/ebnf_grammar.rs` (canonical text of DESIGN.md section 6) |
| Semantic validation | dev:validator-overview (+ -fatal-pass / -typing / -warnings) | `src/lang/validator.rs::validate_ir`, `validate_module`, `module_warnings`; constant folding `src/lang/fold.rs::is_const_expr`, `fold_const`, `fold_tree` (task 3L rule 1/4) |
| IR + wire format | dev:ir-model, dev:ir-wire-format | `src/lang/ir.rs::Ir`, `to_json`, `from_json`; `IR_VERSION` read policy {0,1} (D-P5-2) |
| JSON reader/writer | dev:json-rw | `src/json/json_rw.rs::parse`, `Json` (hand-rolled; the only JSON impl in the toolchain) |
| JSON Schema emitter | dev:json-schema | `src/json/json_schema.rs` (draft-07 emitter + markdown renderer + sync walker, used by rfs info format) |
| Printing IR -> source | dev:code-map-frontend (file entry) | `src/lang/printer.rs::print_ir` (unparser; round-trip pinned in tests) |
| Spans / parse errors | dev:code-map-frontend (file entry) | `src/lang/error.rs::ParseError`, `Span` |
| Spec hash | dev:spec-hash | `src/utils/hash.rs` (hand-rolled SHA-256; generated artifact headers) |
| Shared LCG generator | dev:code-map-utils, dev:codegen-test-plan | `src/utils/rng.rs::Rng` (single RNG family: specgen + test planning + both generated runtimes) |

### Codegen (registry + shared plans + backends)

| Concern | Read fragment | Files/functions |
|---|---|---|
| Plugin API + registry | dev:codegen-plugin-api, dev:codegen-core-overview | `src/codegen/mod.rs::BACKENDS`, `get_backend`, `list_backends`, `parse_codegen_args`, `BackendOptions`, `CodegenCommandKind` |
| Production FSM helpers | dev:codegen-fsm-helpers | `src/codegen/fsm.rs` (variants, representative values shared by both backends) |
| MC concepts | dev:codegen-mc-concepts | `src/codegen/mc_concepts.rs` (ExactStatus taxonomy, EXACT_DEFAULT_* constants, report wire format) |
| Test planning | dev:codegen-test-plan | `src/codegen/test_plan.rs` (TestPlan shared by both backends + fuzz skeletons) |
| Rust backend | dev:backend-rust-overview (+ -plugin / -fsm / -mc / -test) | `src/codegen/backends/rust/mod.rs`, `rust_fsm.rs`, `rust_mc.rs`, `rust_test.rs` (aggregate crate: `generate_aggregate_test_crate`, `write_generated_crate`) |
| C backend | dev:backend-c-overview (+ -plugin / -fsm / -mc / -test) | `src/codegen/backends/c/mod.rs`, `c_fsm.rs`, `c_mc.rs`, `c_test.rs` (same wire format as Rust) |

### Model-checking engines + monitor compiler

| Concern | Read fragment | Files/functions |
|---|---|---|
| Codegen-time plan | dev:mc-engine-plan | `src/mc/plan.rs::McPlan::compute` (pure function of module + assumption selection; config encoding = the visited-set buffer) |
| Exact bounded checker (reference) | dev:mc-engine-exact | engine `src/mc/ref_mc_exact.rs::run` (entry point `src/mc/ref_mc.rs::run` delegates, D-P16-1), `render_text`, `to_json_report` (ground truth, D-P6-5) |
| Seeded fuzz mode (reference) | dev:mc-engine-fuzz | engine `src/mc/ref_mc_fuzz.rs::run` (entry point `src/mc/ref_mc.rs::run_fuzz` delegates, D-P16-1), the generated runtimes' exact draw sequence via `utils::rng`, byte-parity summary line + per-run violation report |
| Liveness analysis | dev:mc-engine-liveness | `src/mc/ref_mc_exact.rs` (position graph, product automaton, SCCs, lasso witness) |
| Counterexample verification | dev:mc-engine-verify | `src/mc/ref_mc.rs::verify_counterexample`, minimal violation labels (`src/mc/ref_mc_exact.rs::minimal_violation_labels`) |
| SMT bounded mode | dev:mc-engine-smt | `src/mc/smt_plan.rs` (k-step unrolling spec), `src/mc/smt_emit.rs` (Rust z3 + C libz3 emitter), in-process executor `src/mc/ref_mc_smt.rs::run` (entry point `src/mc/ref_mc.rs::run_smt` delegates, D-P16-1; third consumer of the shared model, D-P16-3). Phase 18 arc map (task -> files): 1A property-language extension + renamed event parameters (`smt_plan.rs`); 3A trace-death liveness gate (`ref_mc_smt.rs`, `smt_emit.rs`, `backends/{rust,c}/mc.rs`); 3C assumptions + on_error (`smt_plan.rs`, `ref_mc_smt.rs`, `smt_emit.rs`, `backends/{rust,c}/mc.rs`, `src/cli/commands/mc_ref.rs`); 3D enum/wildcard index encoding (`smt_plan.rs`, `smt_emit.rs`, `ref_mc_smt.rs`); 3F V17/S3 removal (`src/lang/validator.rs`, `smt_plan.rs`); 3G bare/next top-form desugaring (`smt_plan.rs`); 3H constant-expression inits (`smt_plan.rs`); 3L typing/cast rules (`src/lang/fold.rs` + the typing mirrors in `validator.rs`, `ref_mc.rs`, `smt_plan.rs`, both `backends/*/fsm.rs`) |
| PSL -> monitor compiler | dev:monitor-compiler-overview (+ -signals / -nodes / -compile / -reference) | `src/codegen/monitor.rs::compile_formula`, `MonitorPlan`, `ReferenceMonitor` |

### Workspace crates (deep dive dev:workspace-crates-overview)

| Concern | Read fragment | Files/functions |
|---|---|---|
| build.rs helper | dev:workspace-crates-build | `crates/rfs-build/src/lib.rs::RfsBuild`, `resolve_rfs_bin` (RFS_BIN > PATH); real end-to-end in `crates/rfs-build/tests/integration.rs` |
| ProtocolFsm + adapters | dev:workspace-crates-adapters | `crates/rfs-adapters/src/lib.rs::ProtocolFsm`; `minimal.rs::Minimal`, `callback.rs::drive`, `channel.rs::ChannelFsm`, `async_adapter.rs::AsyncFsm`; tests `crates/rfs-adapters/tests/adapters.rs` (mock FSM), `crates/rfs-adapters/tests/nostd_minimal.rs` (no_std compile checks) |
| Examples (Rust + C) | dev:workspace-crates-examples | `crates/examples/sync_handler/src/lib.rs::run`, `crates/examples/async_handler/src/lib.rs::run` (same scripted ARQ scenario, pinned ArqReport); `crates/examples/no_std_fsm/src/lib.rs::run_session` (#![no_std] lib around the spec-03 artifact); `crates/examples/monitors_production/src/lib.rs::run_violating_session` (spec-41 online monitors: debug violation + release zero-cost); `crates/examples/callback_minimal_adapters/src/lib.rs::run_callback_completion` (callback driver + minimal wrapper over spec 03); `crates/examples/tcp_full_states/src/lib.rs::run_channel_session` (the full TCP state machine over all four rfs-adapters, Phase 18 task 7.1); `crates/examples/bms_protection/src/lib.rs::run_violating_session` (real-controller online monitors: debug over-voltage violation + release zero-cost, Phase 18 task 7.2); `crates/examples/uart_i2c_line/src/lib.rs::run_session` (#![no_std] lib around a real bit-level protocol artifact, Phase 18 task 7.3); `crates/examples/fuzz_rust/build.rs` (adapted fuzz skeleton + detached cargo-fuzz workspace); C projects c_sync_handler / fuzz_c are Makefile-driven, NOT cargo members |

### Fuzz + training + code-test harness (deep dive dev:toolchain-fuzz-overview)

| Concern | Read fragment | Files/functions |
|---|---|---|
| Fast fuzz layer | dev:toolchain-fuzz-targets | `fuzz/fuzz_targets/common.rs::RandSpec` (+ `HEAD_LEN`, `split_head_rest`, `rand_spec`); targets `parser.rs`, `validator.rs`, `ir_roundtrip.rs`, `codegen.rs` (detached cargo-fuzz workspace; nightly) |
| Slow CI fuzz layer | dev:toolchain-fuzz-targets | `tests/toolchain_fuzz_test.rs` (seeded; compiles all six artifacts; ref_mc ground truth) |
| Training pipeline | dev:toolchain-fuzz-training | `src/training.rs::aggregate_training_sets`, `validate_training_line`, `extract_category_snippets`; bins `src/bin/build_training.rs`, `src/bin/extract_training_snippets.rs` |
| Generated-code harness | dev:toolchain-fuzz-code-tests | `src/bin/generate_code_tests.rs`, `src/bin/test_generated_code.rs` (aggregate crate under target/rfs_codegen_tests) |

## Test suites (what each pins)

| Suite | Pins | Related fragments |
|---|---|---|
| tests/example_corpus_test.rs | file-driven valid/invalid example suite (adding examples needs no test-code change) | dev:parser-overview, dev:validator-overview |
| tests/utils_test.rs | parse/validate/diagram/test-script byte pins + .err side files | dev:cli-commands-frontend / -diagram / -test |
| tests/info_format_test.rs | D-P7-9 sync walk: real tool output vs the embedded format models | dev:cli-commands-info |
| tests/codegen_test.rs | per-command generation (all backends x commands) | dev:codegen-plugin-api |
| tests/backend_parity_test.rs | forced-violation parity + production-FSM cross-backend parity | dev:backend-rust-overview, dev:backend-c-overview |
| tests/c_compiler_agnostic_test.rs | generated-C compiler agnosticism: warning-free gcc+clang -O2 compiles of every variant, no double-paren equality guards, byte-identical forced-violation runs across compilers | dev:backend-c-overview, dev:backend-c-fsm |
| tests/prod_parity_test.rs | production-FSM cross-backend byte parity | dev:backend-rust-fsm, dev:backend-c-fsm |
| tests/benchmark_mc_test.rs | MC benchmark specs 43/44/45 + 47/48/49 (peak_rss_kb / ce_steps) | dev:mc-engine-exact |
| tests/liveness_mc_test.rs | liveness eventually/until + lasso counterexamples | dev:mc-engine-liveness |
| tests/smt_bounded_test.rs | SMT bounded mode (feature-gated) | dev:mc-engine-smt |
| tests/ref_mc_sweep_test.rs | ref-MC byte-parity sweep | dev:mc-engine-exact |
| tests/ref_mc_diag_test.rs | ref-MC diagnostic companion | dev:mc-engine-exact |
| tests/ref_mc_diff_test.rs | ref-MC vs generated-MC differential (no false pass) | dev:mc-engine-verify |
| tests/ref_mc_fuzz_test.rs | ref-MC fuzz vs BOTH generated fuzz binaries: byte-parity summary lines + per-run reports, exit-code mirroring | dev:mc-engine-fuzz |
| tests/monitor_integration_test.rs | monitor compiler integration | dev:monitor-compiler-overview |
| tests/monitor_ref_test.rs | hand-written monitor references | dev:monitor-compiler-reference |
| tests/psl_translation_test.rs | PSL translation pins | dev:monitor-compiler-compile |
| tests/wide_ops_parity_test.rs | wide-ops cross-backend pins | dev:backend-rust-overview, dev:backend-c-overview |
| tests/diagram_render_parity_test.rs | internal vs external renderer syntax parity | dev:cli-commands-diagram |
| tests/example_projects_test.rs | workspace examples + C projects (wall-clean gcc, scenario parity, fuzz layouts) | dev:workspace-crates-examples |
| tests/endpoint_protocol_test.rs | Phase 2 exit criterion: realistic endpoint protocol -> production Rust + mpsc driver | dev:backend-rust-fsm |
| tests/toolchain_fuzz_test.rs | slow fuzz layer (seeded compile-and-run vs ref_mc) | dev:toolchain-fuzz-targets |
| tests/training_test.rs | training tree: JSONL validity, snippet classification, aggregate sum | dev:toolchain-fuzz-training |
| tests/dev_docs_test.rs | the doc sync gate (this tracker; manifest-driven) | dev:index |
| tests/docs_md_test.rs | mdr-stack doc-quality gate over docs/user/ | dev:index |
| tests/parser_comparison_test.rs | parser-library comparison (nom vs chumsky smoke) - records the decision | dev:parser-overview |

## Coverage (all 87 manifest files)

Sync-gate requirement: every source file listed in tests/dev_docs_manifest.txt
must appear below as a doc→code reference (tests/dev_docs_test.rs enforces
this). One-line role per file; for functionality-level pointers use the Map
above.

- `src/lib.rs` - crate root: module tree, public API surface
- `src/main.rs` - pure command dispatcher (resolves the command name to its plugin's `run_cli`)
- `src/cli/args.rs` - shared CLI argument processing (global usage text, flag takers, error conventions)
- `src/cli/mod.rs` - module root of the CLI surface (args + log + utils + ext_tool + commands)
- `src/cli/log.rs` - minimal stderr logging for the new CLI commands
- `src/cli/utils.rs` - conversion/format utilities (RFS/JSON conversion, file collection)
- `src/cli/commands/validate.rs` - validation dispatch + the `rfs validate` plugin
- `src/cli/info_format/mod.rs` - rfs info format: machine-readable input/output format descriptions
- `src/cli/info_format/ebnf_grammar.rs` - EBNF grammar model + renderers for IDE/tooling output
- `src/cli/ext_tool.rs` - external-tool resolution, invocation, deterministic script emission
- `src/cli/commands/mod.rs` - command registry (`ALL_COMMANDS` + `find`) + one plugin per top-level command (parse, validate, codegen, info, test, diagram, mc-ref, gen-spec)
- `src/cli/commands/diagram/mod.rs` - rfs diagram: registry + shared label helpers (merged from diagrams/mod.rs)
- `src/cli/commands/diagram/dot.rs` - Graphviz DOT state diagrams (pure-Rust generation)
- `src/cli/commands/diagram/plantuml.rs` - PlantUML state diagrams (verified syntax subset)
- `src/cli/commands/diagram/mermaid.rs` - Mermaid state diagrams (verified syntax subset)
- `src/cli/commands/diagram/tables.rs` - transition tables + variable/event summaries (table/md formats)
- `src/cli/commands/test.rs` - rfs test: generate + compile + run test suites in one invocation
- `src/cli/commands/gen_spec.rs` - rfs gen-spec: write a random spec (two modes)
- `src/cli/commands/mc_ref.rs` - rfs mc-ref: run the reference model checker in-process
- `src/cli/commands/info.rs` - rfs info: static spec introspection
- `src/lang/error.rs` - shared source spans and parse-error types
- `src/lang/fold.rs` - shared full-precision constant folding (task 3L): is_const_expr / fold_const / fold_tree
- `src/lang/printer.rs` - IR-to-RFS source printer (unparser) and round-trip helpers
- `src/lang/parser.rs` - RFS v0 source parser (nom-based): spec text to IR
- `src/lang/validator.rs` - semantic validation and expression typing for RFS IR
- `src/lang/mod.rs` - module root of the language core (parser + error + ir + printer + validator + specgen)
- `src/lang/ir.rs` - IR types + hand-written JSON (de)serialization (pinned wire format)
- `src/json/mod.rs` - module root of the JSON substrate (json_rw + json_schema)
- `src/json/json_rw.rs` - hand-rolled JSON reader/writer (only JSON impl in the toolchain)
- `src/json/json_schema.rs` - draft-07 JSON-Schema emitter + markdown renderer + sync walker
- `src/utils/mod.rs` - module root of the cross-cutting substrate (hash + rng)
- `src/utils/rng.rs` - the project's single LCG generator (shared constants, top-53-bit mapping)
- `src/codegen/mod.rs` - codegen backend API + plugin registry (language-agnostic core)
- `src/codegen/ident.rs` - identifier mangling shared by both backends (snake, rust_ident, rust_binding_ident)
- `src/codegen/fsm.rs` - shared production-FSM codegen helpers (variants, rep values)
- `src/codegen/mc_concepts.rs` - bounded model-checker concepts shared by all backends
- `src/codegen/test_plan.rs` - unit-test planning (TestPlan) shared by all backends
- `src/codegen/backends/mod.rs` - backend plugin modules: registration entries per target language
- `src/codegen/backends/rust/mod.rs` - Rust backend: plugin registration + shared Rust helpers
- `src/codegen/backends/rust/fsm.rs` - Rust backend: production FSM source generation
- `src/codegen/backends/rust/mc.rs` - Rust backend: model-checker executable generation
- `src/codegen/backends/rust/test.rs` - Rust backend: unit-test / fuzz / aggregate-crate generation
- `src/codegen/backends/c/mod.rs` - C backend: plugin registration + shared C helpers
- `src/codegen/backends/c/fsm.rs` - C backend: production FSM source generation
- `src/codegen/backends/c/mc.rs` - C backend: model-checker executable generation (same wire format as Rust)
- `src/codegen/backends/c/test.rs` - C backend: unit-test / fuzz-target generation
- `src/mc/mod.rs` - module root of the model-checking cluster (plan + smt pair + ref_mc)
- `src/mc/plan.rs` - codegen-time plan for the exact MC engine (embedded in both binaries)
- `src/mc/smt_plan.rs` - backend-neutral SMT spec for k-step unrolling over z3 bitvectors
- `src/mc/smt_emit.rs` - shared SMT emitter: renders the spec into Rust (z3 crate) and C (libz3)
- `src/mc/ref_mc.rs` - brute-force reference model checker common core + entry points (ground truth, rfs mc-ref; no intra-mc/ imports)
- `src/mc/ref_mc_exact.rs` - the exact-mode engine (BFS + liveness + minimal labels), moved out of ref_mc.rs in Phase 16 task 1
- `src/mc/ref_mc_fuzz.rs` - the seeded fuzz-mode engine (Phase 16 task 3): the generated runtimes' exact draw sequence, byte-parity reports
- `src/mc/ref_mc_smt.rs` - the in-process SMT-bounded executor (Phase 16 task 4): third consumer of the shared SmtSpec model over z3, feature-gated
- `src/codegen/monitor.rs` - PSL-to-monitor compiler: formulas to MonitorPlan
- `src/lang/specgen.rs` - seeded random spec generator + incremental mutation
- `crates/rfs-build/src/lib.rs` - rfs-build: the build.rs helper API for RFS codegen
- `crates/rfs-build/tests/integration.rs` - rfs-build end-to-end test against a real spec
- `crates/rfs-adapters/src/lib.rs` - rfs-adapters root: ProtocolFsm trait + generic adapter core
- `crates/rfs-adapters/src/async_adapter.rs` - futures-based async adapter (submit inputs, await outputs)
- `crates/rfs-adapters/src/callback.rs` - callback-based adapter: driving loop with per-event callbacks
- `crates/rfs-adapters/src/channel.rs` - sync channel-based adapter: FSM on its own thread
- `crates/rfs-adapters/src/minimal.rs` - no_std-minimal adapter: pure step-forwarding surface
- `crates/rfs-adapters/tests/adapters.rs` - adapter tests over an in-crate mock FSM
- `crates/rfs-adapters/tests/nostd_minimal.rs` - no_std-minimal compile checks
- `crates/examples/async_handler/build.rs` - example build script: spec-43 ARQ sender via rfs-build
- `crates/examples/async_handler/src/lib.rs` - async_handler example lib (generated sliding-window FSM)
- `crates/examples/async_handler/src/main.rs` - async_handler demo binary (futures stream)
- `crates/examples/bms_protection/build.rs` - example build script: Phase 18 B2 one-defect spec with --with-property-monitors
- `crates/examples/bms_protection/src/lib.rs` - production online monitors on a real controller: debug over-voltage violation + release zero-cost (Phase 18 task 7.2)
- `crates/examples/callback_minimal_adapters/build.rs` - example build script: spec-03 timeout/retry machine with --with-protocol-fsm
- `crates/examples/callback_minimal_adapters/src/lib.rs` - callback driver + minimal wrapper over a real generated FSM (Phase 17 task 7.3)
- `crates/examples/monitors_production/build.rs` - example build script: spec-41 property showcase with --with-property-monitors
- `crates/examples/monitors_production/src/lib.rs` - production online monitors: debug violation + release zero-cost (Phase 17 task 7.2)
- `crates/examples/no_std_fsm/build.rs` - example build script: spec-03 timeout/retry machine with --no-std
- `crates/examples/no_std_fsm/src/lib.rs` - #![no_std] lib around the generated artifact (Phase 17 task 7.1)
- `crates/examples/tcp_full_states/build.rs` - example build script: Phase 18 A1 full-TCP spec with --with-protocol-fsm
- `crates/examples/tcp_full_states/src/lib.rs` - the full TCP state machine driven over all four rfs-adapters (Phase 18 task 7.1)
- `crates/examples/uart_i2c_line/build.rs` - example build script: Phase 18 C7 UART/I2C spec with --no-std
- `crates/examples/uart_i2c_line/src/lib.rs` - #![no_std] lib around a real bit-level protocol artifact (Phase 18 task 7.3)
- `crates/examples/sync_handler/build.rs` - example build script: spec-43 ARQ sender via rfs-build
- `crates/examples/sync_handler/src/lib.rs` - sync_handler example lib (generated sliding-window FSM)
- `crates/examples/sync_handler/src/main.rs` - sync_handler demo binary (std mpsc channels)
- `crates/examples/fuzz_rust/build.rs` - example build script: ARQ sender + libFuzzer skeleton wiring
- `crates/examples/fuzz_rust/src/lib.rs` - fuzz_rust root crate: generated spec-43 ARQ body
- `fuzz/fuzz_targets/parser.rs` - fuzz target: the RFS v0 parser
- `fuzz/fuzz_targets/validator.rs` - fuzz target: semantic validation + IR JSON deserialization
- `fuzz/fuzz_targets/ir_roundtrip.rs` - fuzz target: IR JSON serialization stability
- `fuzz/fuzz_targets/codegen.rs` - fuzz target: the code generators
- `fuzz/fuzz_targets/common.rs` - shared helpers for the toolchain fuzz targets
- `src/training.rs` - training-set utilities (valid/invalid snippet extraction)
- `src/bin/build_training.rs` - CLI entry: build the training dataset
- `src/bin/extract_training_snippets.rs` - CLI entry: extract training snippets from examples
- `src/bin/generate_code_tests.rs` - CLI entry: generate code tests for all valid examples
- `src/bin/test_generated_code.rs` - CLI entry: compile + run the generated code tests

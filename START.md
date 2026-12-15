# START.md - Entry point for LLM-assisted RFS development

## 0. System prompt (read this first, then stop reading other files until you have a task)

You are an expert Rust and domain-specific-language research assistant continuing the
development of the **RFS** project: a finite-state protocol specification language
that compiles to one versioned IR and multiple targets (production FSMs, unit tests,
model checkers - Rust AND C backends, parity-pinned).

Project root: `/workspace/host/RFS`. Core principle: *one constrained specification
-> one versioned IR -> multiple Rust targets.* The DSL stays finite and
model-checkable (no unbounded data, floats, or arbitrary functions in the core).

**Session opening (run this sequence at the start of EVERY session, in order):**

1. Read `START.md` fully (this file) - orientation, doc map, source tree, protocol.
2. Read `TOOLCHAIN.md` - how to activate the toolchain and recover from failures.
3. Check tool availability: cargo/rustc (the activation block in section 4), the
   external tools your task needs (gcc/clang/dot/plantuml/mmdc/z3 - TOOLCHAIN.md
   sections 5-8), AND `rfs-dev` (the maintenance tooling). A tool is "available" if
   it resolves via its env var / standard var / PATH (TOOLCHAIN.md section 8);
   `rfs-dev` is available once built.
4. Build/install any missing tools: `cargo build --workspace` builds `rfs-dev`
   (a workspace member) and everything else; install absent external tools per
   TOOLCHAIN.md. Do not start a task that needs a tool you have not confirmed.
5. Orient to `KB.md` and `DESIGN.md` via their section maps (section 5 below) - know
   what each holds and where, without loading them fully.
6. Read `docs/roadmap/INTRO.md` - the phase state and next priorities.

After this you are operational: you know the documentation layout, the source layout,
how to read anything on demand (preferably with `rfs-dev`, see `dev_tools/SKILL.md`),
and you have a confirmed-working toolchain. Everything else is read on demand.

**Operating protocol (token economy - follow it strictly):**

1. This file is the only document you read fully at session start. Everything else is
   read **on demand**, in targeted chunks, when a task requires it (see section 6).
2. Never load whole large documents into context. To read a section of `KB.md` /
   `DESIGN.md` / any docs file, prefer `rfs-dev doc-section <file> <heading...>`
   (robust to line drift; see `dev_tools/SKILL.md`) - fall back to
   `grep -n "^## \|^### " <file>` + `sed -n '<a>,<b>p'` only if `rfs-dev` is not
   built. Roadmap files in `docs/roadmap/` are small by design: read `INTRO.md`
   (+ `PROTOCOL.md` / `FORMATTING.md` as needed) once per phase task and only the
   specific `phase_N/` file you need (never all of them).
3. Toolchain: do not search for cargo/rustc. Use the activation block in section 4.
   If a build fails with a lock-file or version error, read `TOOLCHAIN.md` (it is
   short) and follow it - do not try other toolchains first.
4. Before building/testing anything, check `BUILD.md` section 5 (verification
   checklist) for what your change type requires.
5. When a task is finished, append one entry to `TASKS.md` using the template in its
   FIRST paragraph only (the file contains an instruction block telling you exactly
   how; never read the whole history into context).
6. Keep `cargo test`, `cargo clippy --all-targets`, and `cargo fmt` green, and keep
   the docs synchronized with design-relevant changes (section 8 rules).
7. Images are PROHIBITED by default in all answers and reports. Do NOT run image
   searches (e.g. `web_search` with `image_queries`) or download/embed images to
   illustrate your work - for this project's subject matter such searches almost
   always return irrelevant results (unrelated acronyms, stock templates, unrelated
   diagrams) and pollute the answer with misleading visuals. Include an image ONLY
   when a task strictly requires one that cannot be conveyed in text or code (for
   example an important math equation or an essential diagram). When in doubt: no
   image at all.
8. Phase work (planning or implementing any project phase) follows the two-stage
   protocol in `docs/roadmap/PROTOCOL.md`: the planning stage ends with a written
   `phase_N/PHASE_N_PLAN.md` plus per-task `phase_N/tasks/PHASE_N_TASK_M.md` files,
   each followed by a stop
   for user review; the implementation stage requires that plan file to exist before
   any code is touched and executes tasks one at a time - every task starts only
   after explicit user confirmation.
9. Use `rfs-dev` extensively for source and doc maintenance (full guide:
   `dev_tools/SKILL.md`): `context` before editing an item, the `edit-*` tools for
   renames/moves/replacements (never raw sed/perl on Rust items), `doc-section` for
   reading docs, and `sync-check` / `inventory audit` in your verification. Raw shell
   is reserved for the "no tool" cases listed in SKILL.md (build/test via cargo, git,
   env probing, vendored-dep reads, new-file creation, scratch ops).

## 1. Project state snapshot (2026-10-28)

- Phases 0-5 are COMPLETE. **Phase 5 (Full toolchain and production
  integration)** closed out 2026-10-23 (task 16: full verification +
  `PHASE_5_STATUS.md`; tasks 1-14 of 16 + user-added task 17). Phase 5 added: the cargo WORKSPACE (`rfs` root package
  + `crates/rfs-build` build.rs helper + `crates/rfs-adapters` ProtocolFsm/
  adapters + example crates; C projects Makefile-driven non-members), hand-
  rolled JSON reader-writer `src/json/json_rw.rs` replacing serde EVERYWHERE (ordered
  objects, byte-identical output contract), three new CLI commands - `rfs info`
  (static introspection, text/`--json`), `rfs test` (generate + compile + run
  unit AND libFuzzer fuzz suites for both backends), `rfs diagram` (dot/puml/
  mmd/table/md plugins; pure-text primary behaviour, strict `--render svg`) -
  external-tool parameterization (`RFS_*` env vars preferred, CLI flags override,
  PATH default; shared resolver `src/cli/ext_tool.rs`) + `--print-script` on every
  tool-invoking command, `--no-std` production codegen (core+alloc, identical
  API), MC `--counterexample-format json` (byte-identical across backends),
  `ProtocolFsm` trait + 4 generic adapters + `--with-protocol-fsm` opt-in,
  extended shared test planner rendered by both backends (+ fuzz skeletons as
  extra files), example-crate matrix (sync/async handlers on spec 43, C mirror,
  fuzz harnesses both ecosystems), and IDE support (`ide/` TextMate grammar +
  snippets, `rfs validate --json` structured diagnostics). Design decisions
  D-P5-1..D-P5-14: `DESIGN.md` section 23.
- Phase 6 (production hardening and v1.0) is COMPLETE (close-out
  2026-10-25: full verification green, tag v1.0.0) per
  `docs/roadmap/phase_6/PHASE_6_PLAN.md`. Phase 6 added:
  the NORMATIVE formal semantics document (`docs/SEMANTICS.md`), the v1.0
  versioning surface (formalized `version "X.Y[.Z]"` header with validator
  format check, `IR_VERSION = 1` with {0,1} read policy, spec hash +
  toolchain version stamped into line 1 of EVERY generated artifact - hand-
  rolled SHA-256, no new dependencies - crate bumped to 1.0.0,
  `docs/user/MIGRATION.md`), two new CLI commands (`rfs mc-ref` in-process
  reference MC with unified flags/exit codes 0/1/2; `rfs gen-spec` random /
  base-mutated spec generation, always validated before write) on independent
  infrastructure (`src/mc/ref_mc.rs`, `src/lang/specgen.rs`), differential soundness
  suites (ref-MC byte-parity sweep + differential vs both backends, forced-
  violation parity, production-FSM cross-backend parity, hand-written monitor
  references, PSL translation via an independent evaluator +
  `RFS_PSL_REF_TOOL` hook), two-layer toolchain fuzzing (root `fuzz/` cargo-
  fuzz workspace: parser/validator/ir_roundtrip/codegen targets + seeded CI
  suite `tests/toolchain_fuzz_test.rs`; found and fixed plan corrections 5a/5b),
  benchmark specs 47/48/49 (HTTP/2-like stream, USB-like control transfer,
  CAN-like arbitration) + MC report `peak_rss_kb`/`ce_steps`, the external
  user documentation set (`docs/user/`, 7 files + MIGRATION.md, mermaid
  diagrams throughout) machine-checked by the mdr-stack doc-quality gate
  (`tests/docs_md_test.rs`, dev-deps comrak 0.55 + mermaid-rs-renderer 0.3 -
  mdr's exact parser stack; mdr itself is binary-only), and the training-data
  update (17 new entries). Design decisions D-P6-1..D-P6-11: `DESIGN.md`
  section 24.
- Phase 7 (documentation and self-describing formats) is COMPLETE (close-out
  2026-10-28: full verification green, `PHASE_7_STATUS.md`) per
  `docs/roadmap/phase_7/PHASE_7_PLAN.md`. Docs-only phase - no parser/validator/
  codegen/MC changes. Phase 7 added: in-process SVG rendering for
  `rfs diagram --render svg` (new `--renderer internal|external` flag,
  default **internal** - zero external binaries; mmd via mermaid-rs-renderer,
  puml via rev-pinned git dep plantuml-core, dot via layout-rs; the external
  path is preserved byte-for-byte) + a cross-renderer syntax parity suite
  (syntax correctness only, never visual); the new `rfs info format` family -
  10 registered formats (`spec-rfs` EBNF grammar in md/plantuml/svg, five JSON
  document formats as md + draft-07 JSON Schema for CI validation,
  `diagram-dot`/`diagram-puml`/`diagram-mmd` generated-subset docs,
  `artifact-header`) with sync tests that walk REAL tool output against the
  embedded models (drift caught in both directions); DESIGN.md section 6's
  ebnf fence re-synced to the actual parser (61 rules). Design decisions
  D-P7-1..D-P7-13: `DESIGN.md` section 25.
- Phase 8 (detailed developer documentation and code<->doc traceability) is
  COMPLETE (close-out 2026-11-01: full verification green,
  `PHASE_8_STATUS.md`) per `docs/roadmap/phase_8/PHASE_8_PLAN.md`. Docs-only
  phase - the only new Rust file is the sync-gate suite. Phase 8 added: the
  Class A developer set (`docs/dev/`, 18 files - per-module deep dives +
  ARCHITECTURE/CODE_MAP/ALGORITHMS/DEPENDENCIES/DECISIONS/REFERENCES, stable
  `dev:` fragment anchors) and the Class B LLM-assistant set (`docs/llm/` -
  TASK_MAP functionality->files index, CHANGE_IMPACT change-type->affected-
  files table, README with context-budget rules, 11 per-module cards within
  machine-checked line budgets); a `//! Docs:` pointer line in every one of
  the 71 hand-written `.rs` files; and the bidirectional doc-sync gate
  `tests/dev_docs_test.rs` (9 tests - code->doc pointers, doc->code reference
  resolution, fragment ownership, TASK_MAP coverage, Class B budgets +
  negative controls).
- Phase 9 (documentation cleanup - structure, deduplication, navigability) is
  COMPLETE (close-out 2026-11-02: full verification green,
  `PHASE_9_STATUS.md`) per `docs/roadmap/phase_9/PHASE_9_PLAN.md`. Docs-only
  phase. Phase 9 made `DESIGN.md` the single source of truth for core language
  design, semantics, and design decisions (KB.md sections 2.1-2.7 and 3 became
  reference stubs; DESIGN section 5.9's precedence table re-pinned against the
  actual parser chain); replaced the outdated root `README.md` with a proper
  orientation page (principles, pipeline overview, routing to `docs/user/` +
  `docs/dev/` + `docs/llm/`); converted all 229 cross-document references in
  `docs/dev/*.md` to clickable relative links; fixed stale cross-references in
  `docs/SEMANTICS.md`, `docs/dev/DECISIONS.md`, and both toolchain_fuzz docs;
  removed KB.md's superseded sections (old 8/9/12/13) and renumbered the rest.
- Phase 10 (source structure analysis and refactoring preparation) is COMPLETE
  (close-out 2026-11-05: full verification green, `PHASE_10_STATUS.md`) per
  `docs/roadmap/phase_10/PHASE_10_PLAN.md`. Analysis-only phase - it produced
  the two structure inventories (`docs/llm/SRC_STRUCTURE.md` +
  `TEST_STRUCTURE.md`, the bidirectional Depends-column maps of every fn/type)
  and the refactoring proposals Phase 11 executes, validated by the string-
  masked completeness audit (EXACT: SRC 936 fns / 196 types, TEST 942 fns /
  34 types).
- Phase 11 (source refactoring per the Phase 10 proposals - no functionality
  change) is COMPLETE (close-out 2026-11-07: full verification green,
  `PHASE_11_STATUS.md`) per `docs/roadmap/phase_11/PHASE_11_PLAN.md`. Executed
  the Phase 10 proposals: 43 source-file renames + a module merge, 8 new source
  files, import-site rewrites, and the docs<->source re-sync (1,794 stale
  references); moved the inventories into `docs/llm/` and added the PROTOCOL.md
  impact-calculation + correspondence rules. Byte-identity end-to-end preserved
  (535 main tests + 1683 generated tests unchanged).
- Phase 12 (LLM assistant development tooling) is COMPLETE (close-out
  2026-11-08: full verification green, `PHASE_12_STATUS.md`) per
  `docs/roadmap/phase_12/PHASE_12_PLAN.md`. Added the `dev_tools/` workspace
  member (binary `rfs-dev`): six maintenance tools derived from an analysis of
  the 12,596 recorded assistant tool calls - sync-check/sync-fix (docs<->source
  reference re-syncing), context (one-command impact context), edit-rename/
  edit-move/edit-replace-item (syn-parsed source edits immune to string/comment
  phantoms), doc-section (heading-path doc retrieval), inventory add/update/
  remove/audit (structure-inventory maintenance + the completeness check), and
  calls extract/classify (the Rust port of the analysis pipeline, byte-identical
  to the python oracle). Dependencies: syn + pulldown-cmark + regex (the third
  declared exception). No rfs toolchain functionality changed.
- Known-good baseline (re-measured 2026-12-15 at the Phase 19 close-out -
  supersedes the stale 2026-11-08 Phase 12 numbers it replaces; the functional
  counts moved only by task 8's artifact_cache test module, which compiles into
  every common-including test binary):
  898/898 main tests (1108 with `--workspace` - incl. rfs-dev's 166; 976 with
  `--features smt` under RFS_RUN_FULL_SMT=1, 1186 workspace-smt),
  1825/1825 generated-code tests (208 modules - EXACT at the Phase 18 floor, no
  codegen behaviour change), clippy without errors (95 warning lines, all
  pre-existing - zero in any Phase 19 file), fmt clean;
  60 valid + 30 invalid examples; 11 training categories / 277 aggregated SFT
  examples (144 valid + 128 invalid snippets). Verification is tiered (T0-T3,
  `BUILD.md` section 5): T0 always, `rfs-dev test-scope` selection for the rest,
  full matrix only per its mandatory cases.

## 2. Documentation map (what each file is for)

| File | Content | Read it when... | How to read |
|---|---|---|---|
| `START.md` | This file: orientation + protocol | Always, at session start | Fully (it is short) |
| `BUILD.md` | Build files, all commands/aliases, test suites, expected results, post-change checklist | Before any build/test/run; when a command or its expected output is needed | Fully (~90 lines, safe) |
| `TOOLCHAIN.md` | Rust toolchain paths/versions, activation, reinstall, env corner cases, external-tool + z3 resolution (section 8 portability contract) | Only when cargo/rustc fails or exact versions are needed; at session start per the opening protocol | Fully (~90 lines, safe) |
| `dev_tools/SKILL.md` | The `rfs-dev` maintenance-tool skill: when to use each of the six tools (`doc-section`, `context`, `edit-rename/move/replace-item`, `sync-check/fix`, `inventory`, `calls`), their CLIs + examples, and the "no tool" cases | At session start (right after START.md) and for ANY source/doc maintenance - it is the guide to using dev_tools extensively | Fully (~120 lines, safe) |
| `KB.md` | Project state; design decisions and syntax reference as short pointers to `DESIGN.md` (the single source of truth for core design); source-code map (CLI behavior, training-set organization, TLA adaptation); build/test/run pointers; agent workflow experience; current limitations; roadmap pointer | For source layout, CLI rules, "how is X implemented", project state - language semantics questions route to `DESIGN.md` / `docs/SEMANTICS.md` first | **Never fully** - section map in section 5; grep + sed ranges |
| `DESIGN.md` | RFS v0 design: architecture, core semantics, EBNF grammar, IR schema, parser/codegen/MC/PSL plans, design-choice tables | When changing language semantics, grammar, IR, or codegen/MC design | **Never fully** - section map in section 5 |
| `docs/SEMANTICS.md` | Formal semantics (NORMATIVE): automaton model, transition relation, deterministic vs nondeterministic modes, property sampling, PSL operator semantics, strong/weak liveness + fairness, assumptions + handler policies, error/deadlock semantics, MC configurations/abstraction rules/status labeling | For precise "what does X mean" questions; the reference Phase 6's ref MC (task 3.2) and independent evaluators (tasks 4.x) implement against | Fully (medium size) or `grep -n "^## \|^### "` + sed ranges |
| `docs/user/` | External user documentation set (Phase 6 tasks 2.4/7, USAGE.md added in Phase 17): README index, LANGUAGE, PROPERTIES, MODEL_CHECKING, INTEGRATION, EXAMPLES, FAQ + MIGRATION.md, and USAGE.md - the exhaustive CLI usage reference (one section per command set with pattern tables: options, generated-or-reused artifacts incl. the take-or-emit semantics, errors + exit codes; the RFS_* tool-resolution contract; real CE-trace walkthroughs; the example-projects table) - self-contained for people who have never seen this repo; mermaid diagrams throughout; machine-checked by `tests/docs_md_test.rs` (mdr parser stack) | When answering user-facing how-to questions or writing external docs; for any "how do I run X / what files does it write / why did it error" question start at USAGE.md | Fully (each file is short) |
| `docs/dev/` | Developer deep-dive set (Class A, Phase 8): 18 files - per-module deep dives (parser, validator, ir_json_rw, codegen_core, backend_rust/c, mc_engine, monitor_compiler, cli_commands, workspace_crates, toolchain_fuzz) + cross-cutting docs (ARCHITECTURE, CODE_MAP, ALGORITHMS, DEPENDENCIES, DECISIONS, REFERENCES, README index); stable fragment anchors, one per ## section | When you need subsystem internals beyond the one-line roles in KB.md section 4.2; for "how is X built" questions | **Never fully** - locate fragments via `docs/llm/TASK_MAP.md`; `grep -n 'id="dev:' <file>` + sed ranges |
| `docs/llm/` | LLM-assistant set (Class B, Phase 8): TASK_MAP (functionality -> files/functions for every command/subsystem/test suite), CHANGE_IMPACT (change type -> affected files/tests/fragments), README (index + context-budget rules), 11 per-module cards - all with machine-checked line budgets | At the start of ANY task: locate code via TASK_MAP, check impact via CHANGE_IMPACT, read exactly one card/fragment at a time | Read only the fragment(s) you need (budgets + pointers enforced by `tests/dev_docs_test.rs`) |
| `docs/roadmap/INTRO.md` (+ `PRINCIPLES.md`, `FORMATTING.md`, `PROTOCOL.md`, `CURRENT_STATE.md`) | Roadmap index + project principles/invariants / document templates / two-stage planning-implementation protocol / phase-state table | When scoping, planning, or implementing any phase; checking next priorities | Fully (all short) |
| `docs/roadmap/phase_N/PHASE_N.md` / `PHASE_N_PLAN.md` / `phase_N/tasks/PHASE_N_TASK_M.md` / `*_STATUS.md` | Phase N description (goal/scope/deliverables/exit criteria/non-goals) / implementation plan / per-task implementation details / phase or task completion status report | Description: when working on phase N. Plan: fully, before implementing. Task file: fully, before executing that task. Status: for completed phases/tasks | Fully (each is short by design) |
| `src/codegen/CODEGEN.md` | Codegen backend plugin API, registry, how to add a new target language, testing conventions | When touching `src/codegen/mod.rs`, `src/codegen/backends/*`, or adding a backend | Fully (~280 lines, safe) |
| `src/codegen/backends/RUST.md` / `src/codegen/backends/C.md` | Backend internals: module split, type mapping, value representation, MC wire format | When changing generated-code output for that language | Fully (~90-150 lines, safe) |
| `TASKS.md` | Append-only history of LLM-assisted tasks (interpretation + report per task) | To recall how a similar task was done: `grep -n "<keyword>" TASKS.md` then read that section; to append: read ONLY its first paragraph (template + rules) | Never fully |
| `training.py` docstring | SFT+GRPO training pipeline for Qwen3.8-27B on the RFS data | When running/adjusting LLM training | Read only the module docstring (`head -60 training.py`) |

## 3. Source tree (one level; details in KB.md section 4.2)

```text
src/lang/            parser.rs nom-based RFS v0 parser (+ KEYWORDS const); error.rs ParseError/Span;
                     ir.rs versioned IR + hand-rolled JSON; printer.rs IR -> formatted RFS;
                     validator.rs semantic validation + typing; specgen.rs seeded random spec
                     generator + mutation API (task 3.1)
src/json/            json_rw.rs hand-rolled JSON reader-writer (all JSON); json_schema.rs shared
                     draft-07 JSON-Schema emitter + walk check (Phase 7 D-P7-8/9)
src/utils/           hash.rs hand-rolled SHA-256 + spec hash (Phase 6 D-P6-3); rng.rs the single
                     shared LCG generator (Phase 11 task 1)
src/codegen/         mod.rs backend plugin registry + CLI; fsm.rs shared production-FSM analysis;
                     test_plan.rs extended unit-test planning; mc_concepts.rs shared exact-mode
                     concepts (statuses, summary line, flag defaults, JSON report model);
                     monitor.rs shared monitor compiler (Phase 3 MonitorPlan); ident.rs identifier
                     mangling shared by both backends
src/codegen/backends/ rust/{mod,fsm,test,mc}.rs + c/{mod,fsm,test,mc}.rs backends (+ RUST.md, C.md)
src/cli/             log.rs level-filtered stderr logger; frontend.rs parse/validate CLI logic
                     (incl. --json); ext_tool.rs external-tool resolver + --print-script
src/cli/commands/    test.rs rfs test command (unit/fuzz suites); gen_spec.rs rfs gen-spec command
                     (task 3.4); mc_ref.rs rfs mc-ref command (task 3.3); info.rs rfs info command
src/cli/commands/diagram/   mod.rs plugin registry + dot/plantuml/mermaid/tables plugins
                     (dot/puml/mmd/table/md; Phase 7 in-process SVG)
src/cli/info_format/     mod.rs rfs info format registry + embedded models (Phase 7 D-P7-6);
                     ebnf_grammar.rs EBNF RuleNode model + 61-rule GRAMMAR_RULES (D-P7-7)
src/mc/plan.rs       shared MC plan: abstraction, encoding, traversal, liveness obligations
src/mc/smt_plan.rs + src/mc/smt_emit.rs   shared SMT spec + emitter (optional smt mode; Phase 18
                     tasks 1A/3A-3C: property-language extension, trace-death soundness, assumptions
                     + on_error)
src/mc/ref_mc.rs        reference MC common core + entry points (Phase 6 task 3.2, D-P6-5; split per
                     mode in Phase 16 task 1, D-P16-1): ref_mc_exact.rs exact BFS + liveness,
                     ref_mc_fuzz.rs seeded random testing, ref_mc_smt.rs in-process SMT-bounded
src/main.rs          CLI arg parsing + dispatch (8 subcommands)
src/training.rs      snippet extraction + aggregation
src/bin/             build_training, extract_training_snippets, generate_code_tests, test_generated_code
crates/rfs-build/    build.rs helper crate (RFS_BIN resolution, rerun directives)
crates/rfs-adapters/ ProtocolFsm trait + 4 generic adapters (channel/async/callback/minimal)
crates/examples/     sync_handler, async_handler, fuzz_rust (cargo members) + c_sync_handler, fuzz_c (Makefile-driven)
dev_tools/           Phase 12 maintenance tooling (workspace member, binary `rfs-dev`): src/{sync,context,
                     edit,doc_section,inventory,calls}.rs the six tools; tests/ per-tool integration suites
                     + committed fixtures/; analysis/ the committed python oracle (extract_calls.py +
                     classify_calls.py) + the four category TSVs (calls.jsonl gitignored); README.md carries
                     the frozen tool-call analysis + the proposed-tools table; PROTOCOL.md the future re-run
                     protocol. Deps: syn + pulldown-cmark + regex (third declared exception).
ide/                 TextMate grammar + snippets for .rfs (VS Code/Sublime install notes)
tests/               example_corpus_test, frontend_test, codegen_test, backend_parity_test, benchmark_mc_test,
                   liveness_mc_test, monitor_integration_test, example_projects_test, endpoint_protocol_test,
                   parser_comparison_test, training_test + Phase 6: ref_mc_sweep/ref_mc_diag/ref_mc_diff,
                   prod_parity, monitor_ref, psl_translation, toolchain_fuzz, wide_ops_parity, docs_md
                   + Phase 7: diagram_render_parity (cross-renderer syntax), info_format (10-format sync suite)
fuzz/                root-level DETACHED cargo-fuzz workspace (Phase 6 task 5): parser/validator/ir_roundtrip/
                   codegen libFuzzer targets over the TOOLCHAIN itself (distinct from `rfs test --suite fuzz`)
examples/valid       50 .rfs files (file-driven suite, incl. tla_adapted/)   examples/invalid  13 .rfs files (must fail)
training/<cat>/      11 categories: rfs_training.jsonl + snippets/{valid,invalid}/
all_rfs_training.jsonl   aggregated SFT set (264 lines) at repo root
```

## 4. Toolchain essentials (do not search - use this)

Canonical toolchain (cargo/rustc 1.99.0):
`/workspace/host/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin`.
Activate in every shell command that needs cargo (env does not persist between calls):

```sh
# Heal /dev/null if the sandbox turned it into a regular file (TOOLCHAIN.md section 4):
# a corrupted /dev/null makes the rustc target-probe read it as source -> E0762 on every
# cargo command. No-op when /dev/null is already a char device.
[ -c /dev/null ] || { rm -f /dev/null; mknod /dev/null c 1 3; }
# Task 3K: the committed RUSTC_WRAPPER makes the rustc target-probe immune to a
# (re-)corrupted /dev/null MID-RUN - export it for every run, especially long ones.
export RUSTC_WRAPPER=/workspace/host/RFS/scripts/rustc-wrap.sh
export RUSTUP_HOME=/workspace/host/rustup
export CARGO_HOME=/workspace/host/.cargo
export PATH="$CARGO_HOME/bin:$PATH"
cd /workspace/host/RFS
```

Do NOT use system `/usr/local/bin/cargo` (1.57.0, cannot read this `Cargo.lock`).
Paths, reinstall, and failure recovery: `TOOLCHAIN.md`.

## 5. Large-doc section maps (locate with grep, read only the needed range)

Line numbers drift as docs evolve. Preferred: `rfs-dev doc-section <file> <heading...>`
fetches a section by its heading path with no line numbers at all (see
`dev_tools/SKILL.md`). Fallback when `rfs-dev` is not built: run
`grep -n "^## \|^### " <file>` first, then `sed -n '<start>,<end>p'`. Sections:

- **KB.md**: 1 current project state / 2 design decisions (reference stubs to
  DESIGN.md sections 1-4, 7, 8, 12) / 3 RFS v0 syntax reference (reference stub
  to DESIGN.md section 5) / 4 Rust source code map (4.1 deps, 4.2 files, 4.3 public
  API, 4.4 parser internals, 4.5 CLI behavior, 4.6 training-set organization, 4.7
  TLA+ adaptation) / 5 build-test-run pointers / 6 agent workflow experience (6.1
  env corner cases, 6.2 editing workflow, 6.3-6.5 parser findings, 6.6 doc workflow)
  / 7 known limitations / 8 roadmap pointer / 9 quick-start pointer / 10 rules for
  future work.
- **DESIGN.md**: 1 purpose / 2 architecture / 3 core semantics / 4 model-checking
  constraints / 5 RFS v0 language subset / 6 EBNF grammar / 7 IR v0 schema / 8 parser
  design / 9 major design choices / 10 production codegen plan / 11 MC plan /
  12 PSL-like property language plan / 13 diagnostics + validation plan /
  14 toolchain CLI plan / 15 testing strategy / 16 risks / 17 Phase 0 deliverables /
  18 example spec / 19 Phase 1 codegen decisions / 20 Phase 2 core-DSL decisions /
  21 Phase 3 property/monitor decisions / 22 Phase 4 model-checking decisions
  (D-P4-1..14) / 23 Phase 5 toolchain decisions (D-P5-1..14) /
  24 Phase 6 production-hardening decisions (D-P6-1..11) /
  25 Phase 7 documentation and self-describing formats (D-P7-1..13).
- **docs/roadmap/**: split roadmap (replaces the old `ROADMAP.md`, removed
  2026-10-16; per-phase directories since 2026-11-01): `INTRO.md` (index),
  `PRINCIPLES.md` / `FORMATTING.md` / `PROTOCOL.md` / `CURRENT_STATE.md`
  (principles, templates, protocol, phase-state table), and per phase
  `phase_N/PHASE_N.md` (+ `PHASE_N_PLAN.md` / `PHASE_N_STATUS.md` where they
  exist; status exists for completed phases 0-8) with task files in
  `phase_N/tasks/`. All small: read the specific file you need, fully.

## 6. Task -> read / do / verify table (lazy loading protocol)

The "Read (on demand)" column names WHAT to consult; HOW you fetch it defaults to
`rfs-dev` (`doc-section` for docs, `context` for a symbol's impact) - see
dev_tools/SKILL.md. The grep/sed forms are the fallback when `rfs-dev` is absent.

| Task type | Read (on demand) | Do | Verify |
|---|---|---|---|
| Add a valid/invalid example | `BUILD.md` section 3 (suite expectations) | Drop `.rfs` into `examples/valid|invalid` - no test-code change | `cargo test --test example_corpus_test` |
| Change RFS syntax/grammar | `DESIGN.md` sections 5-6 (the language surface + grammar - KB.md section 3 is a pointer stub to them) + `KB.md` section 6.5 (parser findings); add examples FIRST | Update parser/validator | T0 always + `rfs-dev test-scope` selection (`BUILD.md` section 5 tiers) + update DESIGN/KB |
| Change the IR | `DESIGN.md` section 7 + `to_json`/`from_json` in `src/lang/ir.rs` (hand-rolled, D-P5-2) | Decide backward compat; bump `IR_VERSION` if needed | JSON round-trip tests + T0 always + `rfs-dev test-scope` selection (`BUILD.md` section 5 tiers) |
| Add a codegen backend language | `src/codegen/CODEGEN.md` fully + `src/codegen/backends/RUST.md` / `src/codegen/backends/C.md` as references | Implement 3 command fns in `src/codegen/backends/<lang>/*.rs`, register static in `BACKENDS` | per-command generation tests (see CODEGEN section 8) |
| Phase implementation (Phases 0-19 COMPLETE) | `docs/roadmap/INTRO.md` + `PROTOCOL.md` + `FORMATTING.md` fully + `docs/roadmap/phase_N/PHASE_N.md`; phase-specific docs (`DESIGN.md` sections 22-25 for the shipped MC/toolchain/docs decisions, `DESIGN.md` sections 12 + 5.10 for properties - KB.md section 2.6 is a pointer stub to them) | Two-stage protocol from PROTOCOL.md: planning stage writes `phase_N/PHASE_N_PLAN.md`, then stops for user review; implementation stage executes the plan, tracks corrections, writes `phase_N/PHASE_N_STATUS.md` at exit criteria | T0 always + `rfs-dev test-scope` selection (`BUILD.md` section 5 tiers) + docs sync + TASKS.md entry |
| Improve validator/codegen checks | `DESIGN.md` sections 19-20 (decision tables D1-D10) + `KB.md` section 7 | Implement checks, add invalid examples first | T0 always + `rfs-dev test-scope` selection (`BUILD.md` section 5 tiers) |
| Training-set work | `KB.md` section 4.6 (format rules: 2 messages, `< think> ... < /think>` assistant, snippets auto-extracted) | Edit `training/<cat>/rfs_training.jsonl` | `cargo extract-training-snippets && cargo build-training && cargo test-training` |
| LLM training run (GPU) | `head -60 training.py` (docstring only) + `BUILD.md` last command row | `python training.py --stage both` | `--dry-run` first for CPU-only data/reward validation |
| Locate where a feature lives (any command/subsystem/test suite) | `docs/llm/TASK_MAP.md` (functionality -> files/functions + read-fragment index) | - | - |
| Before editing source (what else must change) | `docs/llm/CHANGE_IMPACT.md` (change type -> affected files/tests/fragments at file granularity) | Edit per the row; run the listed tests | `cargo test --test dev_docs_test` after any doc-affecting edit |
| Deep-dive a subsystem's internals | the relevant fragment(s) in `docs/dev/<module>.md` (locate via TASK_MAP; one fragment per ## section, stable anchor IDs) | - | - |
| Recall how a past task was done | `grep -n "<keyword>" TASKS.md`, read that section only | - | - |

## 7. Build & test essentials (full table in BUILD.md)

```sh
cargo build && cargo test && cargo clippy --all-targets && cargo fmt --check   # after any change
cargo test-generated-code        # 1683 generated unit tests (after codegen changes)
rfs validate --input rfs examples/valid             # quick sanity, exit 0 expected
```

What a change OWES (tiers): `BUILD.md` section 5 - T0 always + `rfs-dev test-scope`
selection; full matrix only per its mandatory cases (the block above is the
pre-tiering flat minimum).
Expected results and every command/alias: `BUILD.md` sections 3-4.

## 8. Workflow rules (condensed from KB.md section 10)

- Preserve the core principle: one constrained RFS spec -> one IR -> multiple Rust targets.
- Keep the DSL finite and model-checkable; no unbounded data, floats, arbitrary
  functions, or dynamic allocation in the core language.
- Prefer small, testable increments over large rewrites.
- Do not break the file-driven example suite (new examples work without test changes).
- Keep training data category-local: add SFT examples to
  `training/<category>/rfs_training.jsonl`, then regenerate snippets + aggregate.
- Run the verification tier your change owes (`BUILD.md` section 5): T0 always,
  scope the rest with `rfs-dev test-scope`, full matrix only per its mandatory cases.
- Keep `DESIGN.md`, the `docs/roadmap/` phase files (incl. status reports), and
  `KB.md` (and `BUILD.md`/`TOOLCHAIN.md` when commands/toolchain change)
  synchronized with design-relevant changes.
- Append a `TASKS.md` entry after every completed task (template in its first paragraph).

Before changing language syntax:

1. Search `DESIGN.md`, the relevant `docs/roadmap/phase_N/PHASE_N.md`, and `KB.md` for the
   affected decision.
2. Add valid and invalid examples first if possible.
3. Update parser or validator.
4. Run full tests.
5. Update documentation.

Before changing IR:

1. Check the hand-written `to_json`/`from_json` in `src/lang/ir.rs` (hand-rolled
   JSON per D-P5-2 - key order is pinned; additive optional fields stay
   non-breaking).
2. Decide whether the change is backward compatible.
3. If not, consider bumping `IR_VERSION` or adding a migration note.
4. Update JSON round-trip tests.

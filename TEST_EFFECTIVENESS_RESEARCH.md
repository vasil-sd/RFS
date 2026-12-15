# RFS Testing Effectiveness - Research and Proposals (pre-Phase 19)

> Research performed 2026-12-13, before scoping the next phase. Goal: cut the
cost of verifying small changes from "the full matrix" (hours) to a provably
related subset (minutes), by building a sources<->tests map into `rfs-dev`
(the same way docs<->source is already handled) and by restructuring the
verification process around it. All timings below were MEASURED on this
machine, warm `target/` cache, 2026-12-13.

---

## 1. Where the time actually goes (measured)

The "full verification" a change currently owes is the BUILD.md section-5
checklist plus the Phase 18 dual-workspace bar:
`cargo test` (root, 754) + `cargo test --workspace` (906) +
`cargo test --features smt` (815 root / 967 workspace) +
`cargo test-generated-code` (1825 tests, 208 modules) +
`cargo clippy --all-targets` + `cargo fmt --check`.

Measured wall times per suite (warm cache; a cold tree adds minutes of
compilation on top of every one of these):

| Suite | Wall time (before, 2026-12-13) | Wall time (after, Phase 19 close-out 2026-12-15, warm cache) | Notes |
|---|---|---|---|
| `example_projects_test` (67 legs) | **40m48s** | 41m10s (2469.77 s) - UNCHANGED | 85% of the entire root suite. Each leg builds a nested cargo project or compiles C from scratch; the compilation is script-internal, which the artifact cache cannot wrap (correction 8.2). Per-leg filtering (task 9) is the mitigation: a one-project change runs exactly its leg(s) in seconds |
| `docs_md_test` | 2m41s | 2m43s unfiltered / **0.6 s** with `RFS_DOCS_MD_ONLY=<file>` (task 9) | parses every repo .md + renders every mermaid block (comrak + mermaid-rs-renderer); the filter scopes a T1 doc change to the edited file, the full walk stays at T2/T3/scheduled |
| SMT suites (`smt_bounded_test`, `ref_mc_smt_test`) | **~17 min EACH** | `ref_mc_smt_test`: 16m52s (1012 s) with `RFS_RUN_FULL_SMT=1` / **7m08s (428 s)** without it (task 9 split - the ~990 s full pass-complete leg moves to T3-only); `smt_bounded_test` unchanged | the bounded remainder is NOT seconds as originally projected - the multi-bound five-surface parity tests dominate; the split still saves ~9.5 min per sub-T3 invocation |
| `ref_mc_diag_test` | 94s | 94.18 s | non-fail-fast sweep over all eligible examples |
| `ref_mc_diff_test` | 79s | 78.80 s | differential vs both backends + specgen seeds |
| `backend_parity_test` | 53s | **3.44 s** (task 8 persistent artifact cache) | compiles ALL property-bearing examples x both backends; unchanged specs cost a hash lookup, not a recompile |
| `ref_mc_fuzz_test` | 44s | 43.87 s | seeded random testing, both backends |
| `toolchain_fuzz_test` | 30s | 31.45 s | six artifacts generated + compiled + run vs ref_mc |
| `c_compiler_agnostic_test` | 26s | 28.65 s | gcc+clang -O2 over every variant |
| `info_format_test` | 24s | 23.81 s | walks ALL valid examples against 10 embedded format models |
| `ref_mc_sweep_test` | 24s | 23.20 s | byte-parity sweep vs generated Rust MC |
| `benchmark_mc_test` | 15s | 16.27 s | six benchmarks x both backends + threads parity |
| `utils_test` | 14s | 14.90 s | 114 tests incl. real-tool e2e (mmdc/plantuml/dot) |
| `psl_translation_test` | 7s | 7.27 s | independent evaluator over all property-bearing examples |
| `diagram_render_parity_test` | 5s | 5.50 s | internal half always; external half serialized (two mmdc must not run concurrently) |
| `cargo test --lib` (360 tests) | 3s | 3.11 s | inline #[cfg(test)] modules of 35 files |
| everything else (corpus, liveness, monitor, training, dev_docs, value_at, wide_ops, endpoint, parser_comparison) | <2s each | <1 s each (measured 0.00-0.93 s) | - |

**Root `cargo test` total: ~48 min before / 50m20s (3020 s) measured at the
Phase 19 close-out. Full T3 matrix via `scripts/full_matrix.sh`: ~4h18m end-to-end
(T0 ~1 min + root 50m20s + workspace 51m27s + smt-root 67m35s + smt-workspace
67m21s + generated-code 5 s warm; the fuzz smoke is availability-gated and skips
without nightly+clang).** The distribution is extremely skewed: one suite
(example_projects) is 85% of the root time; the two SMT invocations are another
~34 min (now ~12 min in sub-T3 tiers after the task-9 split); docs_md is 2.7 min
(0.6 s filtered at T1); everything else combined is under 6 min - and the two
cache-adopted parity suites dropped from 55 s combined to under 4 s.

Consequences that drive the proposals below:

1. **Most changes do not touch what the slow suites pin.** A validator tweak,
a CLI flag change, a diagram-plugin fix, or a doc update currently still pay
the 41-minute example_projects bill and the 34-minute SMT bill.
2. **The slow suites are corpus-driven, not change-driven.** They walk ALL 50
valid examples / all 67 project legs regardless of which one changed. Their
legs are independent `#[test]` functions - filterable today, unfiltered by
default.
3. **Compilation is re-paid on every run.** All generated-code binary caches
(`tests/backend_parity_test.rs::cached_binary`, the example_projects build
dirs, the aggregate crate) are in-memory or wiped; nothing persists across
`cargo test` invocations except cargo's own `target/` for the rfs crate itself.
4. **Doc-only changes are common** (Phases 7, 8, 9, 17 were docs/training-
centric; most individual tasks in TASKS.md touch no src/) yet owe the full
matrix today.

---

## 2. What mapping already exists (and its gaps)

Four layers of source<->test knowledge exist today:

| Layer | File | Granularity | Maintained by |
|---|---|---|---|
| Symbol inventory | `docs/llm/SRC_STRUCTURE.md` (1325 rows) + `TEST_STRUCTURE.md` (1346 rows, 1262 runnable test fns) | per fn/type; Depends column = direct call edges, test rows point at src identifiers (387 distinct src ids referenced by tests) | `rfs-dev inventory add/update/remove/audit` - the string-masked audit enforces row COMPLETENESS per commit (PROTOCOL.md section 5), not edge correctness |
| Suite index | `docs/llm/TASK_MAP.md` "Test suites" table | per test binary, one line of what it pins | manual |
| Change-type table | `docs/llm/CHANGE_IMPACT.md` + BUILD.md section 5 | per change TYPE ("touched parser/validator -> run X") | manual |
| Impact context | `rfs-dev context <sym>` | one symbol: inventory row + FORWARD Depends closure + doc fragments | automatic, but forward-only |

**The gaps, found by prototyping scope computation on the real inventories:**

1. **No reverse closure anywhere.** Blast radius of a change = everything that
   (transitively) DEPENDS ON the changed symbol - the incoming edges of the
   Depends column. PROTOCOL.md section 4 already mandates this ("a row's own
   dependencies AND every row that depends on it define the change's blast
   radius"), but `rfs-dev context` implements only the forward direction
   (`depends_closure` in `dev_tools/src/context.rs` walks `row.depends`, never
   the incoming index). No tool computes the reverse side at all.
2. **Dynamic-dispatch boundaries break the graph.** Tests reach codegen
   backends through the plugin registry (`get_backend("c")` +
   `CodegenCommandKind::run` - trait dispatch), so no inventory edge connects
   a test row to `backends/c/fsm.rs` internals. Measured: reverse closure of
   all of c/fsm.rs selects only 4 tests (codegen_test) - massively
   under-selecting, since the parity/MC/compiler-agnostic suites all exercise
   that file through the registry. Same class of break: CLI subcommand
dispatch in `src/main.rs`, diagram plugin registry.
3. **Binary-mediated e2e is invisible.** `example_projects_test` legs shell out
to the built `rfs` binary (run.sh scripts, nested cargo builds); their
inventory rows depend on helpers, not on src symbols. A change to c/fsm.rs
changes those legs' byte-pinned captures, but no edge says so.
4. **Data dependencies are not in the graph at all.** Corpus files
   (`examples/valid/*.rfs`, `training/*`, `docs/*.md`) are walked by whole
   suites (example_corpus, info_format, diagram_render_parity, docs_md,
dev_docs, training). Changing one .rfs file affects every walking suite -
   statically knowable, currently unencoded.
5. **No tool turns a diff into a test set.** BUILD.md section 5 and
   CHANGE_IMPACT.md are manual change-TYPE tables; nothing consumes the actual
   changed files/symbols of a commit.

---

## 3. Prototype results (scope computation on the real inventories)

A throwaway prototype (reverse BFS over the Depends column of both
inventories, runnable-test filter, file->binary mapping) was run against the
committed inventories. Results:

| Change | Reverse-closure scope | Assessment |
|---|---|---|
| `src/lang/parser.rs::parse_source` | 389 runnable tests / 20 suites | CORRECTLY global - the parser is the pipeline root; every suite parses+validates first. Scoping must know when a change is truly global and say so |
| all of `src/lang/validator.rs` | 181 tests / 12 suites (lib, codegen, corpus, ref_mc_*, utils, info_format, training) | reasonable; excludes example_projects (41 min), docs gates, SMT, generated-code |
| `src/codegen/monitor.rs` | 75 tests (64 lib + codegen_test + info_format + utils) | precise |
| `src/mc/plan.rs` | 49 tests (20 lib + 27 ref_mc_smt + codegen) | precise |
| `src/cli/ext_tool.rs` | 94 tests / 10 suites (all e2e real-tool suites) | correct - tool resolution touches every e2e path |
| `src/cli/commands/diagram/mermaid.rs` | **9 tests** (diagram_render_parity 6 + info_format 1 + utils 2) | the win case: a diagram-plugin fix costs ~10 s of test time instead of ~48 min |
| `src/lang/specgen.rs` | 22 tests (lib + ref_mc_diff/fuzz + toolchain_fuzz + utils) | precise |
| all of `backends/c/fsm.rs` WITHOUT dispatch bridge | 4 tests | WRONG - under-selects (gap 2) |
| all of `backends/c/fsm.rs` WITH dispatch bridge (registry roots depend on backend-file symbols) | 160 tests / 21 suites (all parity/MC/codegen/compiler-agnostic + ref_mc_* + smt legs) | conservative-correct; still excludes example_projects unless the binary bridge is added, docs gates, training |

The prototype also confirmed the runnable/helper split: 1262 of 1346 test rows
are runnable `#[test]` fns; the rest are `tests/common/*` helpers that must be
traversed but never executed. And it confirmed the file->command mapping rules:
`tests/<n>_test.rs` -> `cargo test --test <n>`; `src/*.rs::tests::*` and
crate-inline tests -> `--lib` / `-p <member>`; `fuzz/fuzz_targets/*` -> not
cargo-testable (CI layer is `toolchain_fuzz_test`).

**Conclusion: the inventories already contain ~90% of the needed map. What is
missing is (a) a reverse-closure computation, (b) two small explicit bridge
tables for dispatch boundaries, (c) data-dependency rules, and (d) a tool that
drives all of it from a git diff.** All four are finite, machine-checkable,
and fit the existing rfs-dev architecture.

---

## 4. Proposal A - `rfs-dev test-scope`: diff -> minimal test set (the core)

A seventh rfs-dev tool, same architecture as the other six (module in
`dev_tools/src/`, dispatch in `main.rs`, integration suite + committed
fixtures, plan-first read-only).

### 4.1 Interface

```sh
rfs-dev test-scope                          # scope of `git diff --name-only HEAD` (staged+unstaged vs HEAD)
rfs-dev test-scope --base <ref>             # scope of a named base (branch/commit/tag)
rfs-dev test-scope --files a.rs b.rfs ...   # explicit file list (no git needed)
rfs-dev test-scope --symbol src/x.rs::foo   # one symbol's blast radius
rfs-dev test-scope --strict                 # minimal set (drop conservative bridges)
rfs-dev test-scope --json                   # machine-readable scope document
```

Output: a rationale table (changed item -> reached roots -> selected suites),
then the exact commands to run, grouped by workspace:

```text
scope: 3 changed files, 14 affected symbols, 2 dispatch bridges, 1 data rule
  src/cli/commands/diagram/mermaid.rs::render_mmd  -> diagram plugin registry -> diagram_render_parity_test, utils_test, info_format_test
  examples/valid/57_coap.rfs                       -> corpus walk rule        -> example_corpus_test, info_format_test, diagram_render_parity_test, backend_parity_test, prod_parity_test, benchmark_mc_test, liveness_mc_test + generated-code module m056
run:
  cargo test --test example_corpus_test --test info_format_test --test diagram_render_parity_test \
             --test backend_parity_test --test prod_parity_test --test benchmark_mc_test --test liveness_mc_test
  cargo test --lib
  cargo test-generated-code   # only if codegen output or corpus changed
always (any scope):
  cargo build && cargo fmt --check && cargo clippy --all-targets
```

### 4.2 Algorithm

1. **Changed items.** From the diff: for each changed `.rs` file, parse with
   syn (already a dev_tools dependency; `edit.rs` has the item-extraction
   machinery) and map changed line ranges to fn/type rows - symbol-level
   granularity. Non-Rust files (`.rfs`, `.md`, training JSONL, captures,
   Makefiles) pass through as data-file entries.
2. **Blast radius.** Reverse BFS over the incoming Depends index of BOTH
   inventories (src and test rows in one graph - a test helper depending on a
   src fn is an edge just like any other). Unbounded depth by default; the
   graph is small (2671 rows) so this is instant.
3. **Dispatch bridges** (explicit, finite, machine-checked tables - see 4.4):
   - codegen registry: `CodegenCommandKind::run`/`run_module` + `get_backend`
     depend on every symbol of the eight backend files;
   - CLI dispatch: each subcommand's command fn is a root (tests reach
     commands through the built binary or through `src/cli/*` helpers);
   - diagram registry: format -> plugin file.
4. **Binary-mediated e2e bridge.** If the blast radius reaches ANY CLI command
   root or any codegen backend symbol, add `example_projects_test` (filtered
to the legs whose data rule fired, if any corpus/example file changed; all 67
legs otherwise) and the frontend e2e tests in utils_test.
5. **Data rules** (static table, see 4.4): corpus/training/docs files map to
   the suites that walk them, plus per-example leg filters
   (`examples/valid/57_coap.rfs` -> the coap leg of example_projects_test).
6. **Selection.** Runnable test fns inside the blast radius (helper rows are
   traversed, never selected). Group by binary; emit commands.
7. **Modes.** `--strict` drops bridges 3-5 (pure inventory edges only) -
   under-selects at dispatch boundaries, useful for measuring bridge value.
   Default is CONSERVATIVE: over-selection costs minutes, under-selection
   costs a missed regression. The rationale table makes every inclusion
   explainable, so a user can see WHY a suite was pulled in and trim it.
8. **Global-change detection.** If the scope reaches `parse_source` /
   `validate_ir` / IR wire format (the pipeline roots), the tool prints an
   explicit "GLOBAL CHANGE - full matrix required" verdict instead of a list,
   so nobody mistakes a 389-test scope for a small one.

### 4.3 The sources<->tests map as a first-class artifact

The reverse index is derived data, but the project's convention (PROTOCOL.md
section 5) is that maps are LIVING DOCUMENTS maintained in-commit. Two options:

- **A1 (recommended): derive, don't store.** `test-scope` computes the reverse
  index from the two inventories at run time (milliseconds). No new document
to keep in sync; the inventories' existing audit stays the single freshness
check. A `--dump-reverse` flag prints the map for inspection/audit.
- **A2: store a third inventory** (`docs/llm/TEST_COVERAGE.md`: src file ->
  suites, with per-suite test counts and measured wall times). Useful as a
  human-readable "what tests my file" reference and as input to the debt check
  (Proposal F), but it duplicates derivable data and needs its own audit row.
  If wanted, generate it from A1's dump and gate it with a sync test, exactly
  like the info_format models are gated against real tool output.

Either way the map is bidirectional by construction: tests->sources already
exists (Depends column); sources->tests is its reverse index.

### 4.4 The two bridge tables (finite, machine-checked)

Both tables are small and stable; each gets a sync test that walks the REAL
registry source (the pattern `info_format_test` already uses for the 10 format
models):

| Bridge | Content | Checked against |
|---|---|---|
| dispatch map | backend name -> 4 files; CLI subcommand -> command fn; diagram format -> plugin file | `src/codegen/mod.rs` BACKENDS static, `src/main.rs` dispatch, `src/cli/commands/diagram/mod.rs` registry |
| data rules | `examples/valid/*.rfs` -> [corpus-walking suites + generated-code module]; `examples/invalid/*` -> [corpus + utils validate-json]; `crates/examples/<proj>` -> [its example_projects leg(s)]; `training/*` -> [test-training + snippet modules]; `docs/**.md` -> [docs_md, dev_docs, info_format DESIGN-sec-6 parity] | the suites' own file-walk code (each walker's directory constant) |

### 4.5 Freshness: how the map stays correct (the docs<->src analogy)

The docs<->source sync works because `sync-check`/`dev_docs_test` FAIL when a
pointer goes stale, and PROTOCOL.md section 5 makes inventory updates part of
the SAME commit. The same discipline transfers directly:

- **Edge completeness** is already enforced: `rfs-dev inventory audit`
  (string-masked extraction) runs in verification; a new fn/type without a row
  fails the commit.
- **Edge correctness** is the new risk (a wrong Depends entry silently
  mis-scopes). Mitigations: (1) the conservative default means a MISSING edge
  over-selects (safe); a WRONG edge can under-select, so `test-scope` prints
  the exact edges it used per selected suite - auditable in the rationale
  table; (2) a periodic (phase-close-out) negative-control sweep: pick N
  random src symbols, verify their scope contains the suites that TASK_MAP.md
  says pin them (the suite index becomes the oracle, like the python oracle
  for `calls`); (3) fixture-based integration tests in dev_tools (a mini
  inventory with a known wrong edge must produce the known-wrong scope - the
  dev_docs_test negative-control pattern).
- **src-changed / test-not-changed sync** is Proposal F below.

---

## 5. Proposal B - tiered verification matrix (replace "always everything")

Today every change owes the full matrix. Replace with explicit tiers, each a
named command, with the tier REQUIRED by a change class stated in BUILD.md
section 5 (the checklist becomes: run `rfs-dev test-scope`, then run the tier
it names):

| Tier | Content | Warm cost | Required when |
|---|---|---|---|
| T0 | `cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib` | ~1-2 min | EVERY change (universal row) |
| T1 | T0 + `test-scope` selection (scoped integration suites) | minutes | any src/ or data-file change - the default for small changes |
| T2 | full root `cargo test` (754) + `--workspace` (906) | ~50 min | phase close-out; any GLOBAL-change verdict (parser/validator-root/IR); any change that touched a dispatch-bridge table or a data rule |
| T3 | T2 + `--features smt` (815/967) + `cargo test-generated-code` (1825) + bounded fuzz smoke | ~1.5-2 h | codegen/MC/SMT changes; generated-output changes; phase close-out |

Rules that make this safe:

- The tier is a FLOOR, not a target: T1 never replaces T3 for a codegen
  change - `test-scope`'s global-change verdict and the bridge tables force
  the higher tier explicitly.
- **Scheduled full runs:** T3 runs at every phase close-out (already the
  convention) AND on a schedule independent of changes (e.g. weekly, or on a
  clean-tree CI job) so that drift in un-scoped corners (a stale capture, an
  environment regression like the recurring puppeteer-cache loss) is caught
  even when no change "deserves" it. The mmdc/puppeteer incident class
  (documented six times in TASKS.md) is exactly what a scheduled full run
  catches before a phase close-out does.
- **Skip-never-fail preserved:** availability-gated tests (real tools, z3,
  nightly) keep their skip semantics inside every tier.

Expected effect on the common cases (measured numbers):

| Change class | Today | With T1 scoping |
|---|---|---|
| doc-only (Phases 7/8/9/17 style) | ~2 h | docs_md + dev_docs + info_format parity = **~3 min** |
| one example spec (.rfs) | ~48 min root + T3 | corpus suites + that leg + generated-code module = **~5-8 min** |
| diagram/CLI plugin fix | ~2 h | 9 tests = **~10 s** + T0 |
| validator check tweak | ~2 h | 181 tests / 12 suites, no example_projects, no SMT = **~4 min** |
| backend FSM lowering | ~2 h | 160 tests + filtered legs + generated-code = **~15-20 min** (still large - correctly so) |
| parser/IR root | ~2 h | full matrix (global verdict) - unchanged, but now EXPLICIT rather than accidental |

---

## 6. Proposal C - persistent artifact cache for generated-code binaries

Every parity/e2e suite recompiles the same generated artifacts on every run:
`backend_parity_test::cached_binary` is a per-process HashMap; example_projects
build dirs are wiped; the aggregate crate rebuilds when its inputs change.
The 41-minute example_projects bill is mostly re-paying compilation of legs
whose spec+capture+codegen-fingerprint did not change.

Design: a content-addressed cache under `target/rfs_artifact_cache/`:

- key = SHA-256 over (spec file bytes, codegen command, backend, relevant
  BackendOptions, rfs binary fingerprint - the binary's own spec-hash stamping
  machinery from Phase 6 D-P6-3 already computes a canonical hash; reuse it),
- value = the compiled binary (and for example legs: the built project tree),
- shared by ALL suites through one helper in `tests/common/` (replacing each
  suite's private cache),
- invalidated automatically when any input changes (content addressing); a
  `rfs-dev cache-clean` verb for manual resets.

Effect: unchanged legs cost a hash lookup instead of a nested cargo build.
After the first full run, a doc-only or validator change re-runs
example_projects in seconds for the 66 untouched legs. This is orthogonal to
scoping (Proposal A) and multiplies it: scoped selection + cached artifacts =
the small subset runs at near-zero compile cost.

Caveat to design around: the cache must NOT hide a stale rfs binary - the key
must include the rfs binary's own version+spec-hash line-1 stamp (already
emitted into every artifact), so a rebuilt toolchain invalidates everything.

---

## 7. Proposal D - per-leg filtering and capture-based skipping

`example_projects_test`'s 67 legs are independent `#[test]` fns with stable,
descriptive names (one per example project). Two mechanisms:

1. **Name-filtered runs.** The data rules (Proposal A, section 4.4) already map
   `crates/examples/<proj>` -> its leg name(s); `test-scope` emits
   `cargo test --test example_projects_test <leg-filter>` instead of the whole
   binary when only some example projects changed.
2. **Capture-fingerprint skipping (optional, inside a leg).** Each leg pins
   byte captures (PASS summaries, CE traces, JSON labels). A leg whose spec,
   captures, run script AND artifact-cache key are all unchanged could skip
   with a note - but this weakens the "run.sh exit 0" guarantee, so it should
   be OPT-IN (`--skip-unchanged-legs`) and never the default. The safe default
   is mechanism 1: run exactly the legs whose inputs changed, in full.

The same pattern applies to the corpus-walking suites where a per-example
filter exists (info_format and diagram_render_parity walk all 50 valid
examples internally; a `--only-example N` test-arg would let a single-spec
change skip the other 49 walks - ~20 s saved on info_format, small but free).

---

## 8. Proposal E - attack the long poles directly

Independent of scoping, three specific time sinks have direct fixes:

1. **The 990-second SMT test** (`ref_mc_smt_test::task8d_trigger_pass`, full
   pass-complete bit<8>). It is a soundness proof, not a regression test - it
   does not need to run on every SMT-touching change. Split it: the bounded
   version (200k-state cap, seconds) stays in the default SMT tier; the full
   pass-complete leg moves to T3/close-out only (and to the scheduled full
   run). The six small trigger specs keep their 300 s guards in-tier.
2. **docs_md_test's 2m41s** parses EVERY repo .md on every run. It is a
doc-quality gate: scope it to changed .md files (the data rules already map
   docs -> this suite; add a per-file filter argument). Full-tree parse stays
   at T3/scheduled runs. Note the mdr-stack must still see cross-file links -
   the filter changes which files are parsed, not how.
3. **Serialized mmdc** (two Chrome launches fail nondeterministically in this
   container - TOOLCHAIN.md 6.5). The external diagram half already serializes
   under a static mutex; keep that, but note it caps parallelism of any future
   multi-renderer suite. No action beyond documenting the constraint for CI.

Also: `cargo test` runs test BINARIES sequentially by default only when they
share the target dir lock - they do not; binaries already run in parallel
within one `cargo test` invocation. The skew is intra-binary (one 41-min
binary), which scoping + caching address; no nextest-style runner is needed.
(If adopted later, cargo-nextest would add per-test timing reports for free -
useful to keep this document's table honest - but it changes no semantics and
is not required by any proposal above.)

---

## 9. Proposal F - src<->test change sync (the docs<->src analogy, completed)

docs<->source sync has two halves: `sync-check`/`sync-fix` repair stale
REFERENCES, and PROTOCOL.md section 5 forces inventory updates in the same
commit. The test side gets the analogous pair:

1. **`rfs-dev test-scope --check` (the gate).** In verification, after any
   commit that touches `src/`: compute the scope; if the scope is non-empty and
   NO test file in the scope was touched by the same change AND no scoped run
   is recorded, print a WARNING list ("these suites cover your change but were
   neither updated nor run"). Warning, not failure - a src fix that needs no
   test change is normal; the point is to make the decision VISIBLE and
   recorded in the TASKS.md entry ("scope: N suites, ran M, skipped K with
   reason"). This mirrors how `sync-check` output "IS the update list".
2. **Test-coverage debt report.** `rfs-dev test-scope --debt`: for every src
   file, the count of runnable tests in its reverse closure (with dispatch
   bridges). Files with zero reachable tests are debt. Measured today this
   flags exactly the dispatch-boundary files (backend internals look untested
   without the bridge) - so the report must use the bridged graph, and it
   doubles as the audit that the bridge tables are complete: a backend file
   showing 0 tests is a broken bridge, not a clean bill.
3. **Same-commit rule.** Extend PROTOCOL.md section 5: a commit that adds or
   renames a TEST fn/type updates TEST_STRUCTURE.md rows (already true via the
   audit); NEW - a commit that changes a src symbol's observable behavior is
   expected to touch at least one test in its scope, or record why not in the
   TASKS.md entry. Enforced by review convention + the `--check` warning, not
   by a hard gate (hard gates on "tests must change" produce ritual test
   edits).

---

## 10. Reliability analysis (why this is safe)

- **Failure mode of scoping is under-selection** (a missed regression ships).
  Every mechanism above biases the other way: conservative bridges, global-
  change verdicts, tier floors, scheduled full runs, and the rationale table
  that makes each inclusion/exclusion inspectable. The only deliberate
  under-selection is `--strict` mode, which is opt-in and labeled.
- **The map's freshness is bounded by the inventories',** which are already
  audit-enforced per commit (string-masked extraction, zero per-file diffs or
  the commit is not done - PROTOCOL.md section 5). Edge-correctness risk is
  new but mitigated by the negative-control sweep (4.5) and by the fact that a
  wrong edge degrades scope to "slightly too small" while the tier floor (T0
  always; T2/T3 at close-out) still runs the global suites periodically.
- **Nothing changes test SEMANTICS.** No test is weakened, skipped-by-default,
or re-pinned. The generated-code byte-identity contract, the parity pins, the
  capture pins all run exactly as today - just not on every change.
- **The bridges are the only new trusted data**, and both are machine-checked
  against the real registries by sync tests (the info_format pattern), so a
  registry change that desynchronizes a bridge fails T0's test run, not a
  future regression hunt.

---

## 11. Phase 19 shape (ALIGNED with the user's two protocol notes)

The phase plan (`docs/roadmap/phase_19/PHASE_19_PLAN.md`) adopts this task
list. Two user-directed documentation updates are first-class tasks, aligned
with the tooling proposals: PROTOCOL.md gains an explicit testing-scope section
(different scopes exist; details in dev_tools/SKILL.md), and SKILL.md gains the
detailed test-execution algorithm (when/what to run - full matrix only when
really needed) plus the deep-refactoring data-sync algorithm (a comprehensive
multi-dimensional sync after EVERY atomic refactoring operation - split, move,
rename, deletion - rather than ad-hoc incremental syncing or one giant end-of-
refactor sync; slower, but each checkpoint is clean and verifiable).

1. **Task 1 - reverse index + `test-scope` core** (Proposal A, sections 4.1-
   4.3): the tool, the runnable filter, the file->command mapping, rationale
   table, `--json`, `--dump-reverse`. No bridges yet (`--strict` behavior is
   the default until task 2).
2. **Task 2 - dispatch + data bridge tables** (4.4) with their sync tests
   against the real registries; global-change verdict.
3. **Task 3 - PROTOCOL.md testing-scope section** (user note 1): a new explicit
   section stating that DIFFERENT TESTING SCOPES exist (T0-T3), how the scope
   for a change is determined (`rfs-dev test-scope`), when the FULL matrix is
   mandatory (global-change verdict, phase close-out, scheduled runs), with the
   details referenced to `dev_tools/SKILL.md`. PROTOCOL.md states the rule;
   SKILL.md carries the algorithm.
4. **Task 4 - SKILL.md test-execution algorithm** (user note 2a + Proposals A+B):
   the detailed decision procedure from change class to tier, the scoping
   algorithm, and the full-matrix-only-when-truly-needed rule, with worked
   examples. This is where the "details" that PROTOCOL.md points to live.
5. **Task 5 - SKILL.md deep-refactoring data-sync algorithm** (user note 2b):
   the per-operation comprehensive sync discipline - after each atomic
   refactoring operation (file split, move, rename, deletion) issue a FULL
   multi-dimensional data sync (inventories via `rfs-dev inventory`, docs<->
   source via `sync-check`/`sync-fix`, tests<->sources scope via `test-scope
   --check`) as one verifiable checkpoint. Rationale: ad-hoc incremental syncing
   is error-prone; a single end-of-refactor sync is too big to verify; per-
   operation comprehensive syncs are slower but keep every checkpoint clean and
   greatly reduce the chance of messing everything up. The exact command
   sequence per operation type (rename/move/split/delete) is specified.
6. **Task 6 - tiered matrix in BUILD.md + START.md** (Proposal B): BUILD.md
   section 5 rewritten as T0-T3 with the required-tier rules; START.md task
   table + workflow rules updated; the "always" row becomes T0.
7. **Task 7 - persistent artifact cache** (Proposal C) in tests/common, shared
   by backend_parity/prod_parity/example_projects; invalidation via the line-1
   stamp.
8. **Task 8 - per-leg filtering + long-pole splits** (Proposals D + E):
   data-rule leg filters; the 990 s SMT leg moved to T3; docs_md per-file
   filter.
9. **Task 9 - sync gate + debt report** (Proposal F): `--check` warning in
   verification, `--debt` report, PROTOCOL.md section 5 extension, negative-
   control fixtures for the scope computation itself.
10. **Task 10 - measured baseline re-pin**: re-measure every suite with caching
    on, update BUILD.md section 3's expected-results table and this document's
    timing table; record the before/after in PHASE_19_STATUS.md.

Non-goals for the phase: no test-semantic changes, no new test frameworks,
no CI infrastructure (the scheduled full run is a convention + a script, not a
new system), no weakening of any existing pin or gate.

---

## 12. Environment note from this research session

The recurring mmdc/puppeteer gap (TOOLCHAIN.md section 6.4) recurred in THIS
session's sandbox: `~/.cache/puppeteer` was empty, failing
`utils_test::e2e_diagram_render_mmd_real_tool` +
`diagram_mmd_negative_control_parse_error` on the pristine tree. Fixed with the
documented remedy (symlink `~/.cache/puppeteer` -> the persistent
`/workspace/host/.cache/puppeteer`, which holds chrome-headless-shell
156/157/158); utils_test then 114/114. This is the sixth recorded occurrence -
a standing argument for Proposal B's scheduled full run: environment
regressions like this are invisible to scoped runs and only surface when the
real-tool suites actually execute.

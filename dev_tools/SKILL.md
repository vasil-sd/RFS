# SKILL.md - using `rfs-dev` (the LLM-assistant maintenance skill)

**Read this at session start, after START.md.** It is the operating guide for the
`dev_tools/` crate (binary `rfs-dev`). The single governing rule:

> For any of the operations below, reach for `rfs-dev` FIRST - it is deterministic,
> plan-first, and immune to the string/comment "phantom" failures that make hand
> `grep`/`sed`/`perl` edits unreliable. Fall back to raw shell only for the cases
> listed under *No tool* at the end.

`rfs-dev` is a workspace member, so it builds with the project toolchain and is on
the same activation as everything else (see BUILD.md "Building dev_tools" and
TOOLCHAIN.md). Verify it is present before relying on it:

```sh
export RUSTUP_HOME=/workspace/host/rustup CARGO_HOME=/workspace/host/.cargo PATH="$CARGO_HOME/bin:$PATH"
cd /workspace/host/RFS
cargo build -p rfs-dev          # builds the binary (fast; deps: syn + pulldown-cmark + regex)
./target/debug/rfs-dev --help   # full self-contained CLI reference (exit 0)
```

CLI conventions for every tool: compact structured stdout (tables/JSON, never raw
file dumps); exit `0` success / `1` operational failure / `2` usage error; `--root`
defaults to the repo root (walked up from the cwd to `tests/dev_docs_manifest.txt`);
mutating tools print the exact edit plan first and accept `--dry-run`. Invoke via
`cargo run -q -p rfs-dev -- <tool> ...` (no build step needed if already built) or
the built binary directly. `-h`/`--help` works at top level and after any
subcommand/subverb; the CLI reference below is complete, so you never need to read
the `rfs-dev` sources to learn its usage.

## CLI reference (complete)

### `sync-check`
```
usage: rfs-dev sync-check [--root DIR]
```
Read-only. Cross-checks every manifest-listed source file's `//! Docs:` pointer line
against the fragment definitions under docs/dev/ + docs/llm/ and prints one line per
stale/missing/orphan reference. Exit 0 when clean, 1 if any problem is listed.

### `sync-fix`
```
usage: rfs-dev sync-fix [--map OLD=NEW ...] [--dry-run] [--root DIR]
```
Rewrites stale doc references per the given mappings (repeatable `OLD=NEW` pairs)
across docs/dev/ + docs/llm/. Prints the exact edit plan first; `--dry-run` writes
nothing. After applying, re-runs the check and prints any remaining problems. Exit 0
only when nothing remains stale, 1 otherwise.

### `context`
```
usage: rfs-dev context <name> [--file F] [--depth N] [--root DIR]
```
One-command impact context for a fn/type: its inventory row, its bounded Depends
closure, the doc fragments that describe it, and related design decisions.
- `<name>` - bare item name (letters/digits/underscore), never a full identifier.
- `--file F` - restrict the search to one file (disambiguates same-named items).
- `--depth N` - widen the dependency closure (positive integer, default 1).
Read-only; the rendered template goes to stdout. Exit 1 on no match or ambiguity.

### `edit-rename`
```
usage: rfs-dev edit-rename <old> <new> [--dry-run] [--root DIR]
```
syn-parsed rename of a fn/type across all Rust files. String literals and comments
that merely contain the old name survive untouched (the "phantom" failure class).
Both arguments must be bare item names. Plan-first; `--dry-run` writes nothing.
Exit 1 if the symbol is missing or ambiguous.

### `edit-move`
```
usage: rfs-dev edit-move <from> <to> [--dry-run] [--root DIR]
```
Moves a module file and rewrites every import site to the new path. Plan-first;
`--dry-run` writes nothing. Exit 1 if the source file or its imports are not found.

### `edit-replace-item`
```
usage: rfs-dev edit-replace-item <file> <item> --new-from FILE [--dry-run] [--root DIR]
```
Replaces one item (fn/type) in `<file>` by name with the content of FILE. `<item>`
must be a bare item name; `--new-from` is required and given once. Plan-first;
`--dry-run` writes nothing. Exit 1 if the item is missing or ambiguous in `<file>`.

### `doc-section`
```
usage: rfs-dev doc-section <file|all> <heading...> [--root DIR]
```
Prints the content of the section addressed by the heading path. Each positional
after the file is ONE heading element (quote multi-word headings); the path walks
from a top-level match into strictly deeper children. `all` searches every docs file
and prefixes each hit with its file name. Read-only; exit 1 if no section matches.

### `inventory add|update|remove|audit`
```
usage: rfs-dev inventory audit [--root DIR]
       rfs-dev inventory add --doc SRC|TEST --kind fn|type --id <file.rs::name>
                             [--depends D] [--component C] [--functionality F]
                             [--description T] [--documented D] [--dry-run] [--root DIR]
       rfs-dev inventory update --doc SRC|TEST --kind fn|type --id <file.rs::name>
                                --set COLUMN=VALUE [--dry-run] [--root DIR]
       rfs-dev inventory remove --doc SRC|TEST --kind fn|type --id <file.rs::name>
                                [--dry-run] [--root DIR]
```
Maintains the `docs/llm/SRC_STRUCTURE.md` / `TEST_STRUCTURE.md` rows (never
hand-edit the tables).
- `audit` - read-only completeness check: extracts every fn/type identifier from
  source (strings masked) and diffs against the inventory rows per file. Prints
  `EXACT: ...` and exits 0 when clean; one line per file's missing/stale items and
  exit 1 otherwise. Takes no row arguments.
- `add` - inserts a new row, keeping file grouping (after the last row of the same
  file, else at the end of the table). `--id` is the full `<file>.rs::<name>`
  identifier; the optional columns fill the remaining cells, missing ones stay
  empty. Exit 1 if the row already exists or the target table is not found.
- `update` - replaces one cell of an existing row. COLUMN is one of
  depends|component|functionality|description|documented (the identifier column is
  immutable - a rename is a remove+add). Exit 1 if the row is absent or the column
  is unknown.
- `remove` - deletes the row with the given identifier. Exit 1 if absent.
The row ops are plan-first; `--dry-run` prints the plan and writes nothing.

### `calls extract` / `calls classify`
```
usage: rfs-dev calls extract <commands.md> --out FILE
       rfs-dev calls classify <calls.jsonl> --kind terminal|edit_file|python|misc [--out FILE]
```
The Rust ports of the python oracle scripts (must stay byte-identical to them).
`extract` parses the recorded tool-call log and writes one JSON row per call plus
the reconciliation summary to `--out` (required); read-only over the input.
`classify` categorizes the extracted calls and writes one TSV per kind; default
output is `<kind>_categories.tsv` in the current directory, `--out` overrides it.
Neither takes `--root`.

### `test-scope`
```
usage: rfs-dev test-scope [--base REF] [--files F ...] [--symbol FILE.rs::name]
                            [--strict] [--json] [--dump-reverse] [--root DIR]
       rfs-dev test-scope --check [--base REF|--files F...|--symbol ID] [--strict] [--json]
       rfs-dev test-scope --debt [--json] [--root DIR]
       rfs-dev test-scope --verify-edges [--base REF|--files F...|--symbol ID] [--root DIR]
```
The minimal related test set for a change (Phase 19 tasks 1-2): reverse Depends
closure over both structure inventories -> runnable tests -> cargo commands,
AUGMENTED by the two bridge tables under `dev_tools/data/` (the conservative
default - an unbridged scope is never silent, the `bridges:` line reports what
was applied):
- `dispatch_map.tsv` - virtual edges across registry/trait dispatch boundaries
  the static call graph cannot see (codegen backend registry, CLI subcommand
dispatch, diagram plugin registry): "root depends on every symbol of these
files", so a change inside a backend file selects every test that reaches it
through the registry.
- `data_rules.tsv` - pattern -> suite mappings for the corpus-driven walkers
  (suites that walk DATA files, not code): changed `examples/valid/*.rfs`
  select the corpus suites + `cargo test-generated-code` (the rationale line
  names the spec's generated-code module filter); `crates/examples/<proj>/**`
emits the per-leg cargo name filter; `training/**`, `docs/**/*.md`,
  `examples/invalid/*.rfs`, `DESIGN.md` likewise.
Exactly one seed mode: `--base REF` (default HEAD - git diff, syn item
extraction with hunk intersection), `--files F ...` (explicit list, whole-file
seeds for `.rs`, data-rule post-selection otherwise), or `--symbol
FILE.rs::name` (one inventory row). Prints a rationale table (changed item ->
reached roots -> test count; data files -> the rules that fired) and the
grouped run commands; a change reaching a pipeline root (`parse_source`,
IR wire format) prints the GLOBAL CHANGE verdict instead of a list. `--strict`
selects the PURE inventory edges only (both bridges skipped) and warns on
stderr that dispatch boundaries are unbridged - use it to see what the static
graph alone would have selected. `--json` emits the machine-readable form;
`--dump-reverse` prints the full reverse edge list (inventory + virtual
edges).
The three sync-discipline verbs (Phase 19 task 3) - exactly one output mode per
invocation (scope / `--dump-reverse` / `--check` / `--debt` / `--verify-edges`):
- `--check` - the src<->test change GATE. Computes the bridged scope; if it is
  non-empty and NO in-scope test file was touched by the change, prints a WARNING
  naming every affected suite and the items/data that reach it ("these suites
  cover your change but were neither updated nor run - record the decision in the
  TASKS.md entry"). A touched in-scope test file prints the covered line; an empty
  scope over changed data files warns about a missing data rule. Exit 0 ALWAYS
  (warning, never failure - a hard gate would produce ritual test edits). It also
  runs `--verify-edges` automatically on the changed `.rs` files.
- `--debt` - per-src-file coverage report on the BRIDGED graph: for every file in
  SRC_STRUCTURE.md, the count of runnable tests in its reverse closure. Zero
  coverage under a backend path is tagged "possible broken bridge - check
  dispatch_map.tsv" (the report doubles as the bridge-completeness audit). Takes
  no seed mode; `--json` for the machine-readable form.
- `--verify-edges` - the edge-CORRECTNESS cross-check (complements the inventory
  audit's row-COMPLETENESS check): syn-extracts each changed file's referenced
  names (calls, type refs, macro-arg idents; bare primitive types and single
  lowercase letters filtered as local noise) and diffs against the inventory
  Depends column - MISSING EDGE (called, not in Depends), STALE EDGE (in Depends,
  never called), AMBIGUOUS (resolves to multiple rows - informational only).
Both tables are machine-checked against the live registries and corpus
walkers by sync tests inside `cargo test -p rfs-dev` (T0) - drift in either
direction fails the universal tier, so extend a table in the same commit as
the registry change it mirrors. Read-only.

## The seven tools - when to use each

### 1. `doc-section` - read a doc section by heading (replaces grep+sed range reads)

The largest single win: instead of `grep -n '^## ' FILE` then `sed -n 'a,bp'`, ask for
the section by its heading path.

```sh
rfs-dev doc-section KB.md 4.2                 # one section of a known file
rfs-dev doc-section DESIGN.md 5 5.10          # a range of sibling headings
rfs-dev doc-section all "production codegen"  # search EVERY docs file, prefix matches with the file name
```
Use it for KB.md / DESIGN.md / docs/dev / docs/llm / any markdown. It walks real
headings (pulldown-cmark), so it is robust to line-number drift that breaks sed ranges.

### 2. `context` - one-command impact context for a fn/type (replaces the grep+sed+read hunt)

Before editing any function or type, get its inventory row, its bounded Depends
closure, the doc fragments that describe it, and related design decisions in ONE call:

```sh
rfs-dev context build_smt_spec            # default depth 1
rfs-dev context parse --depth 2           # widen the dependency closure
```
This operationalizes the PROTOCOL.md impact-calculation rule: you see exactly what
depends on the item and where it is documented before you touch it.

### 3. `edit-rename` / `edit-move` / `edit-replace-item` - syn-parsed source edits

Never rename/move/replace a Rust item with `sed`/`perl` - those rewrite string
literals and comments that merely CONTAIN the pattern (the "phantom" failure class).
These tools parse with `syn` and touch only real use-declarations and path references:

```sh
rfs-dev edit-rename old_name new_name --dry-run     # rename a fn/type across all .rs
rfs-dev edit-move src/a.rs src/b/c.rs --dry-run     # move a file + rewrite every import site
rfs-dev edit-replace-item src/x.rs some_fn --new-from /tmp/new_fn.rs --dry-run
```
Always `--dry-run` first, review the plan, then run for real. Exit 1 if the symbol is
missing or ambiguous - that is the tool telling you the edit is unsafe.

### 4. `sync-check` / `sync-fix` - docs<->source reference re-syncing

After any rename/move/refactor, doc pointers and the `//! Docs:` lines go stale.
Check, then fix:

```sh
rfs-dev sync-check                 # read-only; lists every stale/missing/orphan pointer, exit 1 if any
rfs-dev sync-fix --dry-run         # print the exact edit plan
rfs-dev sync-fix                   # apply it
```
Run `sync-check` whenever `cargo test --test dev_docs_test` fails - the fix-list names
exactly what to repair instead of manual triage.

### 5. `inventory` - maintain the structure inventories + completeness audit

The `docs/llm/SRC_STRUCTURE.md` / `TEST_STRUCTURE.md` Depends maps must stay
mechanically valid. Use the row operations (never hand-edit the tables) and the audit:

```sh
rfs-dev inventory add --doc SRC --kind fn --id src/x.rs::foo --description '...'   # add a row
rfs-dev inventory update --doc TEST --kind fn --id tests/y.rs::bar --set documented='dev:example'
rfs-dev inventory remove --doc SRC --kind fn --id src/x.rs::gone
rfs-dev inventory audit          # string-masked completeness check; exit 1 on any source/inventory diff
```
`audit` is the Phase 10/11 completeness method: it extracts every fn/type identifier
from source (strings masked) and diffs against the inventory rows per file.

### 6. `calls extract` / `calls classify` - the analysis pipeline (maintenance of dev_tools itself)

Only needed when re-running the tool-call analysis on a new `commands.md` (see
`dev_tools/PROTOCOL.md`). It is the Rust port of the python oracle and must stay
byte-identical to it:

```sh
rfs-dev calls extract commands.md --out /tmp/calls.jsonl
rfs-dev calls classify /tmp/calls.jsonl --kind terminal
```

### 7. `test-scope` - the minimal related test set for a change (the tiered protocol's engine)

Run it BEFORE verifying any change: it computes the reverse-Depends closure of
the diff and prints exactly which suites to run and why. It is also the gate at
every refactoring checkpoint (the "Deep refactoring" section's `--check` step)
and answers the standing "what tests my file?" question via `--debt`. The full
when/what decision procedure - tiers, the full-matrix-only-when-really-needed
rule, worked examples on measured numbers - is the "Test execution" section below.

## Test execution - when and what to run (the tiered protocol)

> The detail that PROTOCOL.md section 6 ("Testing scopes and verification")
> points to. Costs below are WARM-CACHE wall times on this machine - read them as
> relative, not absolute; a cold tree adds compilation on top of every one.

**The full matrix is owed ONLY when really needed.** A change owes the full
matrix (T2/T3) in exactly five cases: a GLOBAL CHANGE verdict from `test-scope`;
a bridge table (`dev_tools/data/*.tsv`) or data-rule change (T2); a codegen / MC /
SMT / generated-output change (T3 floor); phase close-out (T3); or the scheduled
full run (T3). Every other change owes T0 + its scoped T1 selection - nothing more.

**The decision procedure, in order:**

1. **Run T0 always**: `cargo build && cargo fmt --check && cargo clippy
   --all-targets && cargo test --lib` (~1-2 min warm). No change is verified
   without it - the universal floor.
2. **Run `rfs-dev test-scope` on the diff** (default `--base HEAD`). Read its
   verdict FIRST: if it printed `GLOBAL CHANGE - full matrix required (reached
   pipeline roots: ...)`, stop reasoning and run the full matrix (T2 or T3 per
   step 5's class rule).
3. **Otherwise run EXACTLY the emitted scoped commands** (T1) - never more, never
   less, unless the user directs otherwise. The rationale table names every
   selected suite and the changed item that reached it; if a suite looks wrong the
   table shows why - trim or widen only with that evidence, and record the
   deviation in the TASKS.md entry.
4. **Run `rfs-dev test-scope --check`**: if it warns ("these suites cover your
   change but were neither updated nor run"), either run the warned suites or
   record the reason in the TASKS.md entry - the warning is the record-keeping
   trigger, not a blocker.
5. **Apply the tier FLOOR by change class** (scoping never goes below this):
   codegen / MC / SMT / generated-output changes owe T3 (the bridges force it - a
   backend-file scope includes the parity/MC/smt suites); a bridge-table or
   data-rule change owes T2; phase close-out owes T3 regardless of scope;
   everything else owes T1. A session may always run MORE than owed, never less.
6. **The scheduled full run**: independent of any change, the full matrix (T3 via
   `scripts/full_matrix.sh`, task 7) runs at phase close-outs and on a manual
   schedule - it catches environment regressions scoped runs cannot see (the
   recurring mmdc/puppeteer cache loss is the standing example: scoped runs never
   execute the real-tool suites, so only the scheduled full run sees that failure).

**Worked examples** (command lists verified against `test-scope` on the matching
diff; costs are warm-cache sums of the selected suites' measured times):

- **Doc-only change** (`docs/user/LANGUAGE.md`): scope = `dev_docs_test` +
  `docs_md_test` (~3 min, vs ~2 h for the full matrix). A `DESIGN.md` edit adds
  `info_format_test`'s grammar-parity walk.
- **One valid example spec** (`examples/valid/01_trivial_two_state.rfs`): the
  seven corpus-walking suites (`example_corpus`, `info_format`,
  `diagram_render_parity`, `backend_parity`, `prod_parity`, `benchmark_mc`,
  `liveness_mc`) + `cargo test-generated-code` filtered to that spec's module
  (`_01_trivial_two_state`) + its `example_projects` leg if it has one (~5-8 min).
- **A diagram plugin fix** (`src/cli/commands/diagram/mermaid.rs`): exactly 9
  tests - `diagram_render_parity_test` (6) + `info_format_test` (1) +
  `utils_test` (2) - ~10 s of test time.
- **A validator check tweak** (`src/lang/validator.rs::contradictory_equalities`,
  a leaf check): 19 tests / 2 suites - `cargo test --lib` (6) + `utils_test` (13),
  NO SMT, NO example_projects - ~20 s. Broader validator symbols (and the whole
  file) DO reach the SMT suites, because smt-bounded mode validates - the scope
  tracks which symbol you touch, and the rationale table shows it.
- **A backend FSM lowering change** (`src/codegen/backends/c/fsm.rs`): 161 tests /
  22 suites including `backend_parity_test`, `ref_mc_smt_test`,
  `smt_bounded_test` + filtered example legs + generated-code - ~15-20 min, still
  large, correctly so; the rationale table shows why each suite is in. This is a
  T3-floor change.

**Cross-references:** PROTOCOL.md section 6 (the rule this implements), BUILD.md
section 5 (the tier table with required-tier rules - task 7), the "Deep
refactoring - per-operation data sync" section below (task 6 - checkpoints invoke
`test-scope --check`), and `TEST_EFFECTIVENESS_RESEARCH.md` section 1 (the source
of the measured suite times).

## Deep refactoring - per-operation data sync

> The refactoring-mode sibling of the "Test execution" section above: that one is
> the daily verification protocol, this one is the checkpoint discipline for
> multi-operation refactors (rename / move / split / delete). Both invoke
> `test-scope --check`. Activation preamble: the block at the top of this file.

**The Phase 11 precedent (why this exists).** Phase 11 executed 43 source-file
renames/moves + import-site rewrites + the docs<->source re-sync (1,794 stale
references) - the scale at which ad-hoc incremental sync becomes unmanageable and
an end-of-refactor mega-sync becomes unverifiable. Its byte-identity preservation
(535 main + 1,683 generated tests unchanged on the final tree) was heroic; this
discipline exists to make that outcome routine rather than heroic.

**The three strategies compared.** Keeping the data dimensions (inventories,
docs<->source pointers, tests<->sources scopes) in sync during a refactor has
three possible shapes:

1. *Ad-hoc incremental sync* - fix references piecemeal as edits happen, no fixed
   checkpoint. Error-prone: a rename half-done leaves doc pointers, inventory
   rows, and test scopes all stale at once; nothing is verifiable until the whole
   refactor is finished, by which time the error space is huge.
2. *One giant end-of-refactor sync* - plow through every operation, then reconcile
   everything at the end. The reconciliation is too big to verify: a single missed
   edge among hundreds of changed references is invisible, and the final audit
   failure gives no clue WHICH operation introduced it.
3. *Per-operation comprehensive sync (this section)* - each atomic operation is
   followed by ONE full multi-dimensional checkpoint; the operation + its clean
   sync are committed together. Slower (every operation pays the sync cost), but
   each checkpoint is small enough to verify completely, an error is attributed to
   the exact operation that introduced it, and no staleness ever carries forward
   into the next operation's context.

**The four dimensions - every checkpoint runs all four** ("comprehensive" means
none is skipped):

1. *Inventories* - `rfs-dev inventory add/update/remove` for every identifier the
   operation created/renamed/deleted (the identifier column is immutable - a
   rename is remove+add), plus `update` on the test rows whose Depends edge moved.
   Then `rfs-dev inventory audit`. Clean = `EXACT: ... zero per-file diffs`,
   exit 0.
2. *Docs<->source pointers* - `rfs-dev sync-check` lists every stale/missing/
   orphan `//! Docs:` pointer and doc reference (file + span, exactly). Fix the
   listed references with the fixer that covers their shape (each sequence below
   says which), then `sync-check` again. Clean = no output, exit 0.
3. *Tests<->sources scope* - `git add -A` FIRST (untracked new files are invisible
   to the diff-based check - a freshly created file gets no edge verification
   until staged), then `rfs-dev test-scope --check`: warns if the operation's test
   scope was neither updated nor run, and auto-runs `--verify-edges` on every
   touched row (a rename that missed a call site surfaces here as a missing/stale
   edge). For behavior-preserving refactors the expectation is "scope covered" -
   a WARNING here means an edge was dropped and the refactor is NOT
   behavior-preserving. Clean = quiet, or its warning explicitly accepted and
   recorded.
4. *The build floor (T0)* - `cargo build && cargo fmt --check && cargo clippy
   --all-targets && cargo test --lib`. The tree must compile and the lib tests
   must pass for any sync output to mean anything, so the sequences run it LAST as
   the final gate before commit: a failure there voids the checkpoint (fix, then
   re-run the failed dimension). `clippy --all-targets` compiles the test targets,
   so a half-done move - a call site still naming the old module - fails HERE as
   E0433. Item removals can also leave blank-line residue that `fmt --check`
   catches: run `cargo fmt` before the checkpoint.

**The checkpoint-done rule (binding).** A checkpoint is DONE only when ALL FOUR
dimensions are clean: T0 green, audit EXACT, sync-check empty, test-scope
--check quiet (or its warning explicitly accepted and recorded). If any dimension
reports problems, fix them BEFORE the next operation - never carry staleness
forward. The operation + its clean checkpoint are ONE commit (PROTOCOL.md section
5's same-commit rule at refactoring granularity; message per FORMATTING.md
section 7).

**RENAME** (`rfs-dev edit-rename old new`) - verified sequence:

```sh
rfs-dev edit-rename beta_fn beta_two --dry-run      # review the plan first
rfs-dev edit-rename beta_fn beta_two                # declaration + every reference site (incl. tests)
rfs-dev inventory remove --doc SRC --kind fn --id src/beta.rs::beta_fn
rfs-dev inventory add --doc SRC --kind fn --id src/beta.rs::beta_two \
    --component Beta --functionality b --description 'returns two' --documented dev:beta-overview
rfs-dev inventory update --doc TEST --kind fn --id tests/t_test.rs::t_beta --set depends=src/beta.rs::beta_two
rfs-dev sync-check                                  # lists the stale doc refs (file + span, exactly)
# rewrite each listed ref BY HAND in docs/dev/ + docs/llm/ - sync-fix --map is PATH-ONLY:
# a `path::old=path::new` map matches nothing ("no stale references match the given mappings")
rfs-dev sync-check                                  # clean (exit 0, no output) or the checkpoint fails
git add -A
rfs-dev test-scope --check                          # expect "scope covered" + verify-edges clean
rfs-dev inventory audit                             # EXACT or the checkpoint fails
cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib   # T0
git commit -am "rename beta_fn -> beta_two + checkpoint sync (all four dimensions clean)"
```

**MOVE** (`rfs-dev edit-move from to`) - verified sequence:

```sh
rfs-dev edit-move src/beta.rs src/two.rs --dry-run
rfs-dev edit-move src/beta.rs src/two.rs           # moves the file, rewrites the mod declaration + use-tree imports
# inline fully-qualified call sites (walkfix::beta::x()) are NOT rewritten - T0's clippy
# --all-targets names every survivor as E0433; rewrite them by hand now
sed -i 's/walkfix::beta::/walkfix::two::/' tests/t_test.rs
sed -i 's|^src/beta\.rs$|src/two.rs|' tests/dev_docs_manifest.txt    # the manifest is tool-less
rfs-dev inventory remove --doc SRC --kind fn --id src/beta.rs::beta_two
rfs-dev inventory remove --doc SRC --kind fn --id src/beta.rs::gamma_fn
rfs-dev inventory add --doc SRC --kind fn --id src/two.rs::beta_two \
    --component Beta --functionality b --description 'returns two' --documented dev:beta-overview
rfs-dev inventory add --doc SRC --kind fn --id src/two.rs::gamma_fn \
    --component Beta --functionality g --description 'returns three' --documented dev:beta-overview
rfs-dev inventory update --doc TEST --kind fn --id tests/t_test.rs::t_beta --set depends=src/two.rs::beta_two
rfs-dev inventory update --doc TEST --kind fn --id tests/t_test.rs::t_gamma --set depends=src/two.rs::gamma_fn
rfs-dev sync-check                                  # lists the stale path refs
rfs-dev sync-fix --map 'src/beta.rs=src/two.rs' --dry-run
rfs-dev sync-fix --map 'src/beta.rs=src/two.rs'     # rewrites every stale ref, ::item suffixes preserved
# KNOWN ARTIFACT (correction 6a): rewritten spans end double-backticked (`x``) - check the
# plan's lines and repair the doubled closing backtick by hand; a blanket sed breaks code fences
rfs-dev sync-check                                  # clean or the checkpoint fails
git add -A
rfs-dev test-scope --check                          # covered + verify-edges on every touched file incl. the new one
rfs-dev inventory audit
cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib   # T0
git commit -am "move src/beta.rs -> src/two.rs + checkpoint sync (all four dimensions clean)"
```

**SPLIT** (create new file(s), move items out) - verified sequence:

```sh
# create the new file BY HAND (brand-new files are design work - the No-tool rule),
# with its own //! Docs: line + fragments; add the mod declaration + manifest line
cat > src/three.rs <<'EOF'
//! Docs: dev:three-overview, llm:three
pub fn gamma_fn() -> i32 {
    3
}
EOF
printf 'pub mod three;\n' >> src/lib.rs
printf 'src/three.rs\n' >> tests/dev_docs_manifest.txt
# (create docs/dev/three.md + docs/llm/three.md with the anchors, as for any new fragment)
: > /tmp/empty_item.rs
rfs-dev edit-replace-item src/two.rs gamma_fn --new-from /tmp/empty_item.rs --dry-run
rfs-dev edit-replace-item src/two.rs gamma_fn --new-from /tmp/empty_item.rs   # empty --new-from = item removal
sed -i 's/walkfix::two::gamma_fn/walkfix::three::gamma_fn/' tests/t_test.rs   # the moved item's call sites
rfs-dev inventory add --doc SRC --kind fn --id src/three.rs::gamma_fn \
    --component Beta --functionality g --description 'returns three' --documented dev:three-overview
rfs-dev inventory remove --doc SRC --kind fn --id src/two.rs::gamma_fn
rfs-dev inventory update --doc TEST --kind fn --id tests/t_test.rs::t_gamma --set depends=src/three.rs::gamma_fn
# the old file's fragment CONTENT may need dividing too (beta.md's gamma sentence -> three.md)
# - a normal doc edit inside the operation; sync-check verifies it
rfs-dev sync-check                                  # clean or fix the listed refs by hand
git add -A
rfs-dev test-scope --check                          # covered + verify-edges incl. the new file
rfs-dev inventory audit
cargo fmt                                           # item removal can leave a blank line - T0's fmt --check catches it
cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib   # T0
git commit -am "split gamma_fn out to src/three.rs + checkpoint sync (all four dimensions clean)"
```

**DELETE** (remove a file or item) - verified sequence:

```sh
git rm src/three.rs
sed -i '/pub mod three;/d' src/lib.rs
rfs-dev inventory remove --doc SRC --kind fn --id src/three.rs::gamma_fn
rfs-dev sync-check                                  # dangling doc pointers die here: stale refs + orphan fragments + manifest entry
# delete the listed fragment files, the manifest line, and any ref naming the vanished file - by hand
rm docs/dev/three.md docs/llm/three.md
sed -i '/^src\/three\.rs$/d' tests/dev_docs_manifest.txt
rfs-dev sync-check                                  # clean or the checkpoint fails
git add -A
rfs-dev test-scope --check                          # WARNING expected: the untouched test file still holds the orphaned test
# the warning forces the deliberate decision: delete the orphaned test (its only dependency
# vanished) or re-point it - record the decision in the commit message (FORMATTING.md section 7)
# <delete tests/t_test.rs::t_gamma by hand>
rfs-dev inventory remove --doc TEST --kind fn --id tests/t_test.rs::t_gamma
git add -A
rfs-dev test-scope --check                          # now "scope covered"
rfs-dev inventory audit
cargo fmt && cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib   # T0
git commit -am "delete src/three.rs (gamma_fn) + checkpoint sync; orphaned test t_gamma deleted with its row (decision recorded)"
```

**Cross-references:** the "Test execution" section above (the daily protocol whose
`--check` step the checkpoints reuse), PROTOCOL.md sections 4-5 (impact
calculation + the same-commit correspondence rule this discipline operationalizes
at refactoring granularity), and entry 3 of "The seven tools" (the `edit-*`
commands the sequences start from - plan-first, `--dry-run` first).

## No tool - use the normal mechanism instead

These operation classes deliberately have NO `rfs-dev` wrapper (wrapping them would
duplicate a better tool or add no determinism). Use the plain command:

- **build / test / run** -> `cargo ...` (cargo IS the build tool; see BUILD.md).
- **version control** -> `git ...` (the system of record).
- **environment probing** -> live shell (`command -v`, `--version`) - it differs per sandbox.
- **reading vendored dependency sources** -> read them directly (they change with dep versions; a cache would go stale).
- **creating brand-new files** (new docs, new source modules) -> this is design work, not a mechanical rewrite; write the file, then let `sync-check`/`inventory` keep references valid.
- **scratch file ops** (`/tmp` mv/rm/cp) -> plain shell.

## Session integration

The session-opening protocol in START.md builds `rfs-dev` if it is missing (it is a
workspace member, so `cargo build --workspace` covers it). From then on, default to
`doc-section` for reading docs, `context` before editing, the `edit-*` tools for source
rewrites, and `sync-check`/`inventory audit` as part of your verification - that is what
"use dev_tools extensively" means in practice.

# Phase 19, Task 8 - Implementation status

> Written once when all exit criteria of `PHASE_19_TASK_8.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up phase plans.

## Added source files

| Name | Description |
|---|---|
| `tests/common/artifact_cache.rs` | the persistent content-addressed artifact cache: key construction (spec bytes + command + backend + the 15 byte-affecting BackendOptions fields + rfs line-1 stamp + source-tree build fingerprint + compiler version + sorted caller extras), get_or_make/get_or_make_in with private-scratch compile + atomic-rename publish, one-line .meta sidecars, clean()/clean_dir(), RFS_ARTIFACT_CACHE_LOG=1 hit/miss logging, 8 unit tests |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `tests/common/mod.rs` | changed | `pub mod artifact_cache;` |
| `tests/common/prod_driver.rs` | changed | build_drivers' compile halves extracted into compile_rust_driver/compile_c_driver (behavior unchanged); new production_options() + build_drivers_cached() (the cached twin) + stage_artifacts() (copies the generated .rs/.c/.h into the private cache scratch so the C driver's `#include` of its generated .c resolves) |
| `tests/backend_parity_test.rs` | changed | in-memory BIN_CACHE mutex + cached_binary removed (with the now-dead HashMap/LazyLock/Mutex imports); new standard_options() shared by codegen and the cache key; generate_full/generate_inline take &BackendOptions; all five compile sites (mc/test/liv-mc/mcjson-file/mcjson-inline) now go through artifact_cache::get_or_make |
| `tests/prod_parity_test.rs` | changed | run_one routes through prod_driver::build_drivers_cached (spec bytes + driver sources in the key) |
| `tests/example_projects_test.rs` | unchanged | adoption VACUOUS - see correction 8.2: all 67 legs compile inside run.sh scripts, the c_sync_handler Makefiles, rfs subprocesses (`rfs test`/`rfs codegen` invoke the compilers themselves), or nested cargo builds (cargo's own cache); none compiles generated artifacts in the test fn. Recorded per the task's escape clause and left untouched |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/llm/TEST_STRUCTURE.md` | changed | 34 new rows (26 artifact_cache fns + KeyInputs type, 5 prod_driver fns, standard_options) + 1 stale row removed (cached_binary); audit EXACT |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `docs/roadmap/phase_19/PHASE_19_PLAN.md` | changed | corrections 8.1 (key components) + 8.2 (example_projects vacuity) |
| `docs/roadmap/phase_19/tasks/PHASE_19_TASK_8.md` | changed | Task corrections table filled |

## Changed functionality

None user-visible: the cache changes WHEN an artifact is compiled, never WHAT - a hit serves byte-identical output to a fresh compile (same inputs, same rfs build, same compiler). No parity assertion changed; no generated code, backend, or pin touched.

## Removed functionality

- The per-process in-memory binary cache of backend_parity_test (BIN_CACHE +
  cached_binary) - replaced by the persistent helper. Its task-3K poisoned-mutex
  recovery became unnecessary for THIS cache (the file-based cache has no shared
  mutex); no other lock in the suite was touched.

## New functionality

- Unchanged specs cost a hash lookup instead of a recompile on every test run:
  backend_parity_test warm 53s (research record) -> 3.28s measured; prod_parity_test
  recompiles all ~120 drivers per run -> 0.22s warm. The cache is shared on disk
  (target/rfs_artifact_cache, gitignored) and content-addressed: no expiry, no
  size cap, total invalidation on any rfs source change or compiler change.

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/common/artifact_cache.rs` unit tests (8) | added | key stability; spec/command/backend sensitivity; all 15 byte-affecting option fields sensitive; spec_hash-alone ignored (derived from spec bytes); hit/miss + .meta sidecar; 8-thread race with a polling reader proving no partial artifact is ever observed; stamp = fresh probe artifact's line 1 (committed half of the invalidation proof); clean_dir idempotence |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --test backend_parity_test` (20) | OK - cold cache 20.99s, warm 3.28s; 393 HIT / 0 MISS on the suite's artifacts in a warm run (the only misses are the helper's own unit tests in private temp dirs); parity assertions pass identically on cached runs |
| `cargo test --test prod_parity_test production_drivers` (1) | OK - cold 2.00s, warm 0.22s; 120 HIT / 0 MISS warm (50+ examples x 2 backends) |
| Invalidation proof (manual, checkpoint) | OK - trivial src/lib.rs change + `cargo build` -> 0 HIT / 120 MISS (total invalidation); revert + rebuild -> 120 HIT / 0 MISS (cache recovers exactly) |
| `rfs-dev inventory audit` | EXACT: SRC 1175 fns / 228 types, TEST 1348 fns / 36 types - zero per-file diffs |
| T0 (`cargo build && cargo fmt --check && cargo clippy --all-targets && cargo test --lib`) | GREEN (clippy 0 errors) |

## Found problems/issues/mismatches

- The task's stamp premise was factually wrong for this tree: the line-1 stamp's
  version component is `env!("CARGO_PKG_VERSION")`, frozen at 1.0.0 since Phase 6
  (verified in git history - no bump since). Rebuilding rfs does NOT change the
  stamp, so hashing it alone could never meet the mandatory rebuild->miss exit
  criterion. Fixed by adding the source-tree build fingerprint + compiler version
  to the key (correction 8.1); the stamp stays in the key as specified.
- First cached run of prod_parity FAILED on the C side: the C driver `#include`s
  its generated .c BY FILE NAME, and the private cache scratch dir did not contain
  it (the Rust side inlines its code, so only C broke). This is the task's STOP
  condition - investigated before proceeding: it was a scratch-dir staging gap,
  NOT a missing key component (no stale artifact could be served - the compile
  simply failed). Fixed with stage_artifacts(); no key change needed.
- example_projects_test adoption is vacuous (correction 8.2) - the task assumed
  some legs "compile C" in the test fn; in reality every leg shells out
  (run_script / make / run_rfs / cargo run). The 40m48s bill is script-internal
  and rfs-subprocess-internal compilation, which this cache cannot wrap without
  editing scripts or the rfs binary (both out of scope).

## Other important findings/information

- Wall times (this machine, warm cargo): backend_parity cold-cache 20.99s /
  warm 3.28s (research-record warm baseline: 53s - ~16x); prod_parity cold 2.00s /
  warm 0.22s. example_projects unchanged (vacuous adoption).
- The .meta sidecars are one line each, human-readable, listing every key
  component (spec path, command, backend, full options encoding, stamp version,
  fingerprint prefix, compiler version, unix timestamp) - "why did this miss?"
  debugging without any parser.
- RFS_ARTIFACT_CACHE_LOG=1 logs HIT/MISS to stderr (the harness captures test
  stderr by default - use `-- --nocapture` to see it).

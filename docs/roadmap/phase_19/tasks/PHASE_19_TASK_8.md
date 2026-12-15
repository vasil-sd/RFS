# Phase 19, Task 8 - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Add a persistent content-addressed artifact cache for generated-code binaries so
that unchanged specs cost a hash lookup instead of a recompile on every test run.
Today every parity/e2e suite re-pays all compilation: `backend_parity_test::
cached_binary` is a per-process HashMap (lost between runs), `prod_parity_test`
compiles inline, and `example_projects_test` rebuilds its legs' artifacts each
run - the 40m48s example_projects bill is mostly re-compiling legs whose spec +
capture + codegen fingerprint did not change. The cache is a shared `tests/
common/` helper adopted by the three suites, invalidated by the rfs binary's
line-1 stamp so a rebuilt toolchain invalidates everything.

## Context

- **The measured problem.** Warm-cache suite timings (research record, section 1):
  example_projects_test 40m48s, backend_parity_test 53s, ref_mc_diff 79s, ref_mc_
  diag 94s - all of them compile generated Rust/C artifacts from scratch on every
  `cargo test` invocation because their caches are in-memory. After the first full
  run, a doc-only or validator change re-runs these suites paying the same
  compilation for 100% unchanged specs. The cache makes the second-and-later runs
  cost hash lookups for the unchanged fraction - orthogonal to scoping (tasks 1-3)
  and multiplicative with it: scoped selection + cached artifacts = the small
  subset at near-zero compile cost.
- **Cache location + layout.** `target/rfs_artifact_cache/` (gitignored - target/
  is already ignored; verify .gitignore). Layout: `<key>.bin` (the compiled
  artifact) alongside `<key>.meta` (a one-line JSON-ish record of the key inputs,
  for debugging cache hits/misses). The key is a SHA-256 hex string; the helper
  exposes `get_or_make(key_inputs, make) -> PathBuf` mirroring the existing
  `cached_binary(key, make)` signature so adoption is a drop-in replacement.
- **The key (the correctness-critical part).** SHA-256 over the concatenation of:
  (1) the spec file bytes; (2) the codegen command kind (production/test/mc);
  (3) the backend name (rust/c); (4) the relevant BackendOptions fields that
  change generated output (assumptions selection, steps, with_property_monitors,
  no_std, with_protocol_fsm - read `src/codegen/mod.rs::BackendOptions` and include
  exactly the fields that affect bytes; an option that does not change output must
  NOT be in the key or unrelated runs would needlessly miss); (5) THE RFS BINARY
  STAMP - the line-1 header every generated artifact already carries ("Generated-
  by-RFS <toolchain-version> | <spec-sha256-hash16> | <module>", Phase 6 D-P6-3):
  capture it by running the rfs binary's version surface (or reading the stamp a
  one-line probe artifact generates) and hashing it in. Consequence: rebuilding
  rfs changes the stamp -> every key changes -> total invalidation. A stale-cache
  false positive (serving an artifact built by an older rfs) would silently break
  byte-parity pins - this is why the stamp is MANDATORY in the key, and why the
  invalidation test (rebuild rfs -> cache miss) is a mandatory exit criterion,
  not optional.
- **Adoption points (read each suite's compile path before editing).**
  - `tests/backend_parity_test.rs`: replace the in-memory `cached_binary` +
    `BIN_CACHE` mutex with the persistent helper (same key strings it already
    uses, plus the stamp component). The poisoned-mutex recovery from task 3K
    (`unwrap_or_else(PoisonError::into_inner)`) becomes unnecessary for this cache
    - the file-based cache has no shared mutex; keep any OTHER mutexes the suite
    has (the mmdc serialization lock is unrelated).
  - `tests/prod_parity_test.rs`: it compiles inline (rustc driver per spec) -
    route its compile step through the helper's get_or_make.
  - `tests/example_projects_test.rs`: its legs call `run_rfs` (the rfs binary)
    for codegen/mc-ref and some legs build nested cargo projects or compile C -
    adopt the cache where a leg compiles GENERATED code (the gcc/rustc steps over
    rfs-generated artifacts); the nested-cargo member builds (tcp_full_states etc.)
    are cargo's own territory (cargo already caches them in their target dirs) -
    do NOT wrap those. Identify the exact make-closures by reading the legs; cache
    only the generated-artifact compilations.
- **Concurrency safety.** `cargo test` runs test binaries in parallel and tests
  within a binary in parallel threads: two threads may race on the same key. The
  helper must make get_or_make race-safe: write to a temp file in the cache dir
  then atomic rename into place (rename is atomic on POSIX) - a reader seeing
  either the absent or the complete file, never a partial one. No locks needed.
- **cache-clean.** A `clean()` fn (and a note in the helper's doc comment) that
  removes the cache dir - for manual resets when a key-component bug is suspected.
  No automatic expiry: content addressing makes expiry unnecessary (an unchanged
  input is forever cache-valid; a changed input is a different key).
- **Inventory discipline.** The new helper fns are TEST-source items - they get
  `docs/llm/TEST_STRUCTURE.md` rows in the same commit (`rfs-dev inventory add
  --doc TEST ...`); audit EXACT at the checkpoint. The three adopted suites' test
  fns do not change identity (same names) - no TEST row churn beyond the new
  helper rows, unless a suite's internal helper fns are renamed during adoption
  (then remove+add per the inventory contract).
- **No semantic change.** The cache changes WHEN an artifact is compiled, never
  WHAT: a cache hit serves byte-identical output to a fresh compile (same inputs,
  same rfs binary). The parity assertions are untouched - they compare artifacts
  that may now come from the cache. If a parity test ever fails on a cached run
  but passes on a clean-cache run, the key is missing an input - that is a cache
  bug to fix in this task, not a codegen regression.

## Scope

### Depends on tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| - | none | independent of tasks 1-7 (the cache is test-infrastructure, not scoping) - ordered after them only for checkpoint discipline; it could run in parallel |

### Dependent tasks

| # | Task | Description + explanation |
|---|------|----------------------------|
| 10. | Close-out: measured baseline re-pin | the re-measured suite times (the before/after record) require the cache ON - task 10's numbers are meaningless without this task landed |

### Affected source files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/common/artifact_cache.rs` | new | the shared persistent content-addressed cache: key construction (incl. the rfs stamp), get_or_make with atomic-rename race safety, clean() |
| `tests/common/mod.rs` | change | `pub mod artifact_cache;` |

### Affected test files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `tests/backend_parity_test.rs` | change | replace in-memory cached_binary/BIN_CACHE with the persistent helper (same key strings + stamp) |
| `tests/prod_parity_test.rs` | change | route its inline compile through get_or_make |
| `tests/example_projects_test.rs` | change | cache the generated-artifact compilations in the legs that do them (not the nested-cargo builds) |

### Affected documentation files

| File | Operation | Brief description |
|------|-----------|-------------------|
| `docs/llm/TEST_STRUCTURE.md` | change | inventory rows for the new helper fns/types |

## Planned actions

### Action 8.1 - the cache helper
Write `tests/common/artifact_cache.rs`: the key constructor (spec bytes + command
+ backend + output-affecting BackendOptions fields + rfs stamp - read Backend-
Options first and include exactly the byte-affecting fields), get_or_make with
temp-file + atomic rename, the .meta sidecar, clean(). Unit tests in the module's
`#[cfg(test)]`: key stability (same inputs -> same key), key sensitivity (each
key component flipped -> different key), race safety (N threads, one key, all
readers get a complete file), hit/miss behavior.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/common/artifact_cache.rs` | new | the shared helper - one implementation adopted by three suites instead of three private in-memory caches; the stamp in the key is the stale-cache defense |
| `tests/common/mod.rs` | change (`pub mod` line) | export for the adopting suites |

### Action 8.2 - adopt in backend_parity_test
Replace `cached_binary`/`BIN_CACHE` with the helper (same key strings + stamp
component). Remove the now-dead mutex + poisoned-recovery code for THIS cache only
(keep unrelated locks). Run the suite twice: first run populates, second run must
show zero rustc/gcc invocations for unchanged specs (verify by strace-free means:
the .meta sidecars exist and the suite's wall time drops; or a debug env var that
logs hits/misses - add `RFS_ARTIFACT_CACHE_LOG=1` support to the helper for exactly
this verification).

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/backend_parity_test.rs` | change (cache adoption) | the 53s suite becomes a hash-lookup suite on warm cache - and its parity assertions now also prove cache-served artifacts are byte-identical to fresh ones |

### Action 8.3 - adopt in prod_parity_test + example_projects_test
Route prod_parity's inline compile through get_or_make. In example_projects, read
each leg's compile path and wrap ONLY the generated-artifact compilations (the
gcc/rustc steps over rfs output) - leave nested-cargo member builds to cargo's own
cache. Verify with RFS_ARTIFACT_CACHE_LOG=1 that the wrapped legs hit on a second
run.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `tests/prod_parity_test.rs` | change (cache adoption) | same drop-in replacement |
| `tests/example_projects_test.rs` | change (selective adoption) | the 40m48s suite's generated-artifact compilations become cache hits - the largest single win of the phase; nested-cargo builds deliberately untouched (cargo already caches them) |

### Action 8.4 - invalidation proof + inventory + checkpoint
The MANDATORY invalidation test: record a cache hit, rebuild rfs (`cargo build`),
re-run - every key must miss (the stamp changed). Add it as a committed test where
practical (a test that builds a probe artifact, caches it, and asserts the key
contains the current stamp - a full rfs rebuild inside a unit test is too slow, so
the rebuild->miss leg is verified manually at the checkpoint and recorded in the
TASKS.md entry). Add TEST inventory rows for the helper; audit EXACT; T0 green;
run all three adopted suites twice and record the before/after wall times.

#### Affected files

| File | Operation | Description + rationale |
|------|-----------|-------------------------|
| `docs/llm/TEST_STRUCTURE.md` | change (new rows) | same-commit inventory rule for the new test-source items |

## Task deliverables
- `tests/common/artifact_cache.rs` - the persistent content-addressed cache with
  stamp-in-key invalidation, atomic-rename race safety, .meta sidecars, clean(),
  and RFS_ARTIFACT_CACHE_LOG=1 hit/miss logging.
- Adoption in backend_parity_test, prod_parity_test, example_projects_test
  (generated-artifact compilations only).
- The invalidation proof (rebuild rfs -> total miss) recorded.
- TEST inventory rows; audit EXACT; before/after wall times for the three suites.

## Task exit criteria
- [ ] Two consecutive runs of each adopted suite: the second shows cache hits for
      every unchanged spec (RFS_ARTIFACT_CACHE_LOG=1 evidence) and a materially
      lower wall time; the parity assertions pass identically on cached runs.
- [ ] Rebuilding rfs invalidates the entire cache (every key misses) - the stamp
      is provably in the key.
- [ ] A flipped BackendOptions field that affects output changes the key (unit
      test); one that does not affect output does not (unit test - the field list
      is exactly the byte-affecting set).
- [ ] Parallel-thread race safety proven (N threads, one key, complete files only).
- [ ] Nested-cargo member builds are NOT wrapped (cargo's own cache untouched);
      no parity assertion changed; T0 green; inventory audit EXACT.

## Non-goals
- No scoping interaction: the cache is transparent to test-scope (a scoped run
  benefits from it automatically; an unscoped full run benefits too).
- No cache of rfs's own build artifacts (cargo's target/ already does that) -
  only the GENERATED-code compilations the suites drive directly.
- No automatic expiry or size cap: content addressing makes both unnecessary at
  this scale (a few hundred artifacts, tens of MB); revisit only if the cache dir
  ever grows past ~1 GB.
- No changes to the generated code itself, the codegen backends, or any pin -
  the cache serves bytes, it does not produce them.

## Task corrections

| Correction | Description + rationale |
|------------|-------------------------|
| 8.1 (change) | the key carries two components beyond the specified set: a source-tree build fingerprint (SHA-256 over src/** + Cargo.toml + .cargo/config.toml) and the compiler version string. Rationale: the line-1 stamp's version is env!("CARGO_PKG_VERSION"), frozen at 1.0.0 since Phase 6 - a rebuild does not change it, so the mandatory rebuild->miss criterion is met by the fingerprint, with the stamp retained as specified. Verified: source change + rebuild -> 120/120 MISS; revert + rebuild -> 120/120 HIT. See PHASE_19_PLAN.md correction 8.1. |
| 8.2 (change) | example_projects_test adoption is vacuous - all 67 legs compile inside run.sh scripts, Makefiles, rfs subprocesses, or nested cargo builds; none compiles generated artifacts in the test fn. Recorded per the task's own escape clause and left untouched. See PHASE_19_PLAN.md correction 8.2. |

## Other information

- If a parity test fails on a cached run but passes with the cache cleaned, STOP:
  that is a missing key component (an input that changes output but is not hashed)
  - fix the key in this task before proceeding. Shipping a cache that can serve a
  stale artifact would silently corrupt every byte-parity pin downstream.
- The .meta sidecar exists for debugging ("why did this miss?") - keep it one line,
  human-readable, listing the key components; it is not parsed by anything.
- example_projects' run.sh-driven legs (the Phase 18 FSMs) compile inside their
  own scripts - if a leg's compilation happens INSIDE run.sh rather than in the
  test fn, the cache cannot wrap it without editing the script; record which legs
  are script-internal compilations in the TASKS.md entry and leave them (cargo/gcc
  recompile cost there is bounded by the leg count that actually changes).

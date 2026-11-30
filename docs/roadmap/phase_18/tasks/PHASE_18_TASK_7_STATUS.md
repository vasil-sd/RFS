# Phase 18, Task 7 - Implementation status

> Written once when all exit criteria of `PHASE_18_TASK_7.md` are reached. Not
> rewritten afterwards; later fixes go into `TASKS.md` entries and follow-up
> phase plans.

## Added source files

| Name | Description |
|---|---|
| `crates/examples/tcp_full_states/{Cargo.toml,build.rs,src/lib.rs}` | the full TCP state machine (Phase 18 A1) as a workspace-member crate: generated with `.with_protocol_fsm(true)` and driven over ALL FOUR rfs-adapters - channel (FIFO ordering + error survival), async stream (ordering, Pending-until-close, error carry-through), callback driver (completion/failure/step-limit), minimal wrapper (forwarding + composition) |
| `crates/examples/bms_protection/{Cargo.toml,build.rs,src/lib.rs}` | the BMS protection machine (Phase 18 B2) as a workspace-member crate: generated with `.with_property_monitors(true)` from the ONE-DEFECT variant; a correct session keeps the four monitors quiet, an over-charged session surfaces `never_above_vmax` at the step API in debug, and the release twin is zero-cost |
| `crates/examples/uart_i2c_line/{Cargo.toml,build.rs,src/lib.rs}` | the UART/I2C line machine (Phase 18 C7) as a genuinely `#![no_std]` + `extern crate alloc` workspace-member crate: generated with `.no_std(true)`, identical public API, full frame session (valid frame -> byte, I2C ack, framing-error frame -> no byte) |

## Changed/removed source files

| Name | Operation | Description |
|---|---|---|
| `Cargo.toml` | changed | workspace members +3 (the three integration crates) |

## Added/changed/extended documentation files

| Name | Type | Description |
|---|---|---|
| `docs/llm/SRC_STRUCTURE.md` | changed | +18 fn rows (3 build.rs mains, 15 driver fns) + 2 type rows (MonitorReport, SessionReport); llm-budget 1879 -> 1899 |
| `docs/llm/TEST_STRUCTURE.md` | changed | +16 rows (3 example_projects legs, 13 inline tests) + the task-6A SMT parity row found missing by the audit; llm-budget 1560 -> 1577 |
| `docs/llm/TASK_MAP.md` | changed | Examples row + file list cover the six new source files (sync-gate requirement) |

## Other file changes

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs` | changed | 3 nested-cargo build+test legs (tcp_full_states over all four adapters; bms_protection debug + release suites; uart_i2c_line no_std session) - suite 64 -> 67 |
| `tests/dev_docs_manifest.txt` | changed | +6 entries (the three crates' build.rs + src/lib.rs) |

## Changed functionality
- None in the rfs toolchain itself - the crates exercise the EXISTING adapter/monitor/no_std surface on real Phase 18 machines.

## Removed functionality
- None.

## New functionality
- Three WORKSPACE-MEMBER integration crates demonstrating production codegen + integration on REAL machines:
  - `tcp_full_states`: a full TCP-like session (connect -> exchange -> clean teardown to CLOSED) driven over all four rfs-adapters; the spec's `env_tick` assumption (a Tick within every 3 samples) is enforced at runtime by the generated FSM, so every driver interleaves Ticks.
  - `bms_protection`: online property monitors on a real controller - a correct session (charge to exactly VMAX, thermal shutdown, cooldown) stays quiet; one Tick past VMAX surfaces `never_above_vmax` as `StepError::PropertyViolation` in debug builds and compiles out entirely in release.
  - `uart_i2c_line`: a bit-level protocol in a genuinely `#![no_std]` crate with the identical public API (frame atomicity: one byte on a valid stop, no byte on a framing error).

## Tests add/change/remove

| Name | Operation | Description |
|---|---|---|
| `tests/example_projects_test.rs::tcp_full_states_drives_the_session_over_all_four_adapters` | new | nested-cargo leg pinning the channel-ordering, async-stream, callback-completion and minimal-composition tests |
| `tests/example_projects_test.rs::bms_protection_tests_debug_violation_and_release_quiet` | new | nested-cargo leg pinning the debug over-voltage violation test AND the release zero-cost test |
| `tests/example_projects_test.rs::uart_i2c_line_tests_the_nostd_frame_session` | new | nested-cargo leg pinning the full-frame-session-through-the-no_std-artifact test |
| 13 inline tests across the three crates' `src/lib.rs` | new | one per driver outcome (see SRC/TEST inventory rows) |

## Tests run status

| Name | Status |
|---|---|
| `cargo test --workspace --no-fail-fast` (70 suites) | OK - 67/67 example_projects legs (2200 s), all three crates' inline suites green, every other suite at its baseline |
| `cargo test --test dev_docs_test` (9) | OK (after the manifest + TASK_MAP coverage additions) |
| `cargo clippy --all-targets` | OK - 0 errors, zero warnings in the three new crates (baseline unchanged elsewhere) |
| `cargo fmt --check` | OK |

## Found problems/issues/mismatches
- The task file's "reuse their pass.rfs content" was unreachable for bms_protection: with pass.rfs's over-voltage guard, `never_above_vmax` holds on every reachable path, so no violation could be injected through the step API. The crate generates from the checked-in ONE-DEFECT variant (`fail.rfs`, guard removed) instead - recorded as a task correction.
- tcp_full_states' first session draft starved the spec's `env_tick` assumption (a Tick within every 3 samples), which the generated FSM enforces at runtime with a panic ("RFS assumption violated: env_tick") - six of nine tests failed on it. Every driver now interleaves Ticks (no run of more than two non-Tick inputs).
- The task-6A SMT parity test (`task6a_cast_assignments_pass_within_bound_all_engines`) was missing its TEST_STRUCTURE row - the inventory audit caught it during this task; the row was added here.

## Other important findings/information
- Generated production FSMs enforce `assume` properties at runtime (debug builds panic on violation) - any driver of a spec with environment assumptions must respect them, not just the transition guards.

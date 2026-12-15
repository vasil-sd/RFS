//! Phase 4 backend-parity differential suite (task 4, D-P4-14): the backend
//! parity principle made executable - Rust and C model checkers run in EXACT
//! mode on identical specs must produce indistinguishable results, and both
//! backends' generated test executables must agree on every example.
//!
//! Scope: ALL valid examples carrying `prop`/`assume` declarations, enumerated
//! DYNAMICALLY (including `examples/valid/tla_adapted/`) so future additions
//! are covered automatically. Exact mode is seedless and deterministic: the
//! traversal order pins which violation/deadlock is reported first, so the
//! expected VALUES below were re-pinned from actual engine output (task 4,
//! action 2) - they deliberately differ from the Phase 3 fuzz-era pins.
//!
//! Phase 6 task 4 (4.2) adds forced-violation parity: seeded `--mode fuzz`
//! runs with `--violate` directives over all assumption-bearing examples must
//! be byte-identical across backends (same seed => same exit code + stdout).
//!
//! Task 7 adds explicit liveness coverage: example 43 in exact mode must be
//! byte-identical across backends, and inline liveness variants (pass,
//! eventually/until/skeleton FAILs, input_is edge labels, --nondet fairness,
//! truncated-mode soundness, safety precedence) must agree on exit code and
//! full stdout - counterexample trace included.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rustc() -> String {
    std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string())
}

/// All valid examples carrying `prop `/`assume ` declarations (dynamic set).
fn property_bearing_examples() -> Vec<PathBuf> {
    let files = rfs::collect_rfs_files(root().join("examples/valid")).expect("collect .rfs files");
    let out: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            let src = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read {:?}: {e}", p));
            src.lines().any(|l| {
                let t = l.trim_start();
                t.starts_with("prop ") || t.starts_with("assume ")
            })
        })
        .collect();
    assert!(
        !out.is_empty(),
        "dynamic enumeration found no property-bearing examples"
    );
    // Anchor both traversal levels (top-level + tla_adapted subdirectory).
    let names: Vec<String> = out
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.contains(&"41_property_monitors.rfs".to_string()),
        "top-level examples covered: {names:?}"
    );
    assert!(
        names.contains(&"33_german_transfer_tla.rfs".to_string()),
        "tla_adapted subdirectory covered: {names:?}"
    );
    out
}

fn example_name(spec: &Path) -> String {
    spec.file_name().unwrap().to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------
// Generation + compilation (persistently cached across runs:
// tests/common/artifact_cache - unchanged specs cost a hash lookup instead of
// a recompile; the key carries the spec bytes, command, backend, the
// byte-affecting options, the rfs stamp, a source-tree fingerprint and the
// compiler version, so any input that changes the compiled bytes misses)
// ---------------------------------------------------------------------------

/// The fixed options every file-based generation in this suite uses (the same
/// values the old inline constructions carried) - shared by codegen AND the
/// cache key so the two can never drift apart.
fn standard_options() -> rfs::codegen::BackendOptions {
    rfs::codegen::BackendOptions {
        assumptions: rfs::codegen::AssumptionSelection::All,
        steps: 4,
        with_property_monitors: false,

        ..rfs::codegen::BackendOptions::default()
    }
}

fn generate_full(
    backend_name: &str,
    command: rfs::codegen::CodegenCommandKind,
    spec: &Path,
    options: &rfs::codegen::BackendOptions,
) -> rfs::codegen::CodegenOutput {
    let src = std::fs::read_to_string(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    let ir = rfs::parse_source(&src)
        .unwrap_or_else(|e| panic!("{:?} must parse ({backend_name}): {e}", spec));
    assert_eq!(ir.modules.len(), 1);
    let backend = rfs::codegen::get_backend(backend_name)
        .unwrap_or_else(|| panic!("backend {backend_name} registered"));
    command
        .run(backend, &ir, options)
        .unwrap_or_else(|e| panic!("codegen {backend_name} {:?} must succeed: {e:?}", spec))
}

fn compile_rust(src: &Path, bin: &Path, as_test: bool) {
    let mut cmd = Command::new(rustc());
    cmd.args(["--edition", "2021"]);
    if as_test {
        // The `test` command emits a single file with a #[cfg(test)] module;
        // --test builds the harness executable from it.
        cmd.arg("--test");
    }
    let out = cmd
        .arg(src)
        .arg("-o")
        .arg(bin)
        .output()
        .expect("run rustc on generated code");
    assert!(
        out.status.success(),
        "rustc failed on {}:\n{}",
        src.display(),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn mc_binary(spec: &Path, backend_name: &str) -> PathBuf {
    let stem = spec.file_stem().unwrap().to_string_lossy().into_owned();
    let options = standard_options();
    let spec_bytes = std::fs::read(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    common::artifact_cache::get_or_make(
        &common::artifact_cache::KeyInputs {
            spec_bytes: &spec_bytes,
            spec_label: spec.to_str().unwrap_or("?"),
            command: "mc",
            backend: backend_name,
            options: &options,
            extra: &[],
        },
        |dir| {
            let bin = dir.join(format!("{stem}_mc_{backend_name}"));
            if backend_name == "c" {
                // Phase 14 task 3: the C MC is a header/source pair that references
                // the separately generated fsm pair - build via object+link.
                let out = generate_full(
                    backend_name,
                    rfs::codegen::CodegenCommandKind::ModelChecker,
                    spec,
                    &options,
                );
                common::prod_driver::build_c_mc_binary(&out, dir, &bin);
            } else {
                // Phase 14 task 5: the Rust mc references the fsm via include!.
                // Many stems share this dir, so the default `rfs_fsm.rs` would
                // collide - give each a per-stem fsm file and rewrite the include!.
                let out = generate_full(
                    backend_name,
                    rfs::codegen::CodegenCommandKind::ModelChecker,
                    spec,
                    &options,
                );
                let mut src_code = out.primary_code().to_string();
                if let Some(fsm) = out.fsm_code.as_deref() {
                    let fsm_name = format!("{stem}_mc_fsm.rs");
                    std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
                    src_code = src_code.replace(
                        "include!(\"rfs_fsm.rs\")",
                        &format!("include!(\"{fsm_name}\")"),
                    );
                }
                let src = dir.join(format!("{stem}_mc.rs"));
                std::fs::write(&src, src_code).expect("write MC source");
                compile_rust(&src, &bin, false);
            }
            bin
        },
    )
}

fn test_binary(spec: &Path, backend_name: &str) -> PathBuf {
    let stem = spec.file_stem().unwrap().to_string_lossy().into_owned();
    let options = standard_options();
    let spec_bytes = std::fs::read(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    common::artifact_cache::get_or_make(
        &common::artifact_cache::KeyInputs {
            spec_bytes: &spec_bytes,
            spec_label: spec.to_str().unwrap_or("?"),
            command: "test",
            backend: backend_name,
            options: &options,
            extra: &[],
        },
        |dir| {
            let bin = dir.join(format!("{stem}_test_{backend_name}"));
            let out = generate_full(
                backend_name,
                rfs::codegen::CodegenCommandKind::UnitTests,
                spec,
                &options,
            );
            if backend_name == "c" {
                // Phase 14 task 4: the test source references the fsm header - build
                // via object+link (write the fsm pair + test source, compile both,
                // link). The standalone default header name is used (`rfs test` /
                // this helper stamp no custom reference names).
                let fsm_h = dir.join("rfs_fsm.h");
                let fsm_c = dir.join("rfs_fsm.c");
                let test_c = dir.join(format!("{stem}_test.c"));
                std::fs::write(
                    &fsm_h,
                    out.fsm_header
                        .as_deref()
                        .expect("c test fills the fsm-header slot"),
                )
                .expect("write fsm header");
                std::fs::write(
                    &fsm_c,
                    out.fsm_code
                        .as_deref()
                        .expect("c test fills the fsm-code slot"),
                )
                .expect("write fsm source");
                std::fs::write(&test_c, out.primary_code()).expect("write test source");
                common::prod_driver::compile_c_object(&fsm_c, &dir.join("rfs_fsm.o"), dir);
                common::prod_driver::compile_c_object(
                    &test_c,
                    &dir.join(format!("{stem}_test.o")),
                    dir,
                );
                let linked = std::process::Command::new(common::toolchain::gcc())
                    .arg(dir.join("rfs_fsm.o"))
                    .arg(dir.join(format!("{stem}_test.o")))
                    .arg("-o")
                    .arg(&bin)
                    .output()
                    .expect("link test objects");
                assert!(
                    linked.status.success(),
                    "link of c test objects failed:\n{}",
                    String::from_utf8_lossy(&linked.stderr)
                );
            } else {
                // Phase 14 task 5: the Rust test artifact references the fsm via
                // include!. Many stems share this dir, so the default `rfs_fsm.rs`
                // would collide - give each a per-stem fsm file and rewrite it.
                let mut src_code = out.primary_code().to_string();
                if let Some(fsm) = out.fsm_code.as_deref() {
                    let fsm_name = format!("{stem}_test_fsm.rs");
                    std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
                    src_code = src_code.replace(
                        "include!(\"rfs_fsm.rs\")",
                        &format!("include!(\"{fsm_name}\")"),
                    );
                }
                let src = dir.join(format!("{stem}_test.rs"));
                std::fs::write(&src, src_code).expect("write test source");
                compile_rust(&src, &bin, true);
            }
            bin
        },
    )
}

// ---------------------------------------------------------------------------
// Run + parse helpers (identical wire format in both backends)
// ---------------------------------------------------------------------------

struct McOutcome {
    exit_code: Option<i32>,
    stdout: String,
}

fn run_mc(spec: &Path, backend_name: &str, extra_args: &[String]) -> McOutcome {
    let bin = mc_binary(spec, backend_name);
    // Exact mode is the default (D-P4-7): seedless, deterministic traversal.
    let mut args: Vec<String> = Vec::new();
    args.extend_from_slice(extra_args);
    let out = Command::new(&bin)
        .args(&args)
        .output()
        .unwrap_or_else(|e| panic!("run MC binary {:?}: {e}", bin));
    McOutcome {
        exit_code: out.status.code(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
    }
}

/// One exact-mode run, fully parsed: status, summary-line fields and the
/// counterexample fields (D-P4-4 wire format; identical in both backends).
#[derive(Debug, Clone, PartialEq, Eq)]
struct McExact {
    exit_code: i32,
    /// `status=` field of the machine line.
    status: String,
    states: usize,
    transitions: usize,
    max_depth: usize,
    /// Fail suffix fields (None on pass/unknown).
    reason: Option<String>,
    label: Option<String>,
    step: Option<usize>,
    /// Human-line counterexample fields.
    trigger_step: Option<usize>,
    violation_step: Option<usize>,
    deadlock_depth: Option<usize>,
}

fn parse_exact(stdout: &str, exit_code: i32) -> McExact {
    let mut status = String::new();
    let mut states = 0usize;
    let mut transitions = 0usize;
    let mut max_depth = 0usize;
    let mut reason = None;
    let mut label = None;
    let mut step = None;
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("model-check summary: ") {
            for tok in rest.split_whitespace() {
                if let Some((k, v)) = tok.split_once('=') {
                    match k {
                        "status" => status = v.to_string(),
                        "states" => states = v.parse().unwrap_or(0),
                        "transitions" => transitions = v.parse().unwrap_or(0),
                        "max_depth" => max_depth = v.parse().unwrap_or(0),
                        "reason" => reason = Some(v.to_string()),
                        "label" => label = Some(v.to_string()),
                        "step" => step = Some(v.parse().unwrap_or(0)),
                        _ => {}
                    }
                }
            }
        }
    }
    let mut trigger_step = None;
    let mut violation_step = None;
    let mut deadlock_depth = None;
    for line in stdout.lines() {
        let t = line.trim_start();
        if let Some(n) = t.strip_prefix("trigger step: ") {
            trigger_step = n.parse().ok();
        } else if let Some(n) = t.strip_prefix("violation step: ") {
            violation_step = n.parse().ok();
        } else if let Some(rest) = t.strip_prefix("deadlock: configuration at depth ") {
            deadlock_depth = rest.split_whitespace().next().and_then(|d| d.parse().ok());
        }
    }
    McExact {
        exit_code,
        status,
        states,
        transitions,
        max_depth,
        reason,
        label,
        step,
        trigger_step,
        violation_step,
        deadlock_depth,
    }
}

// ---------------------------------------------------------------------------
// Action 1: exact-mode differential runs over all property-bearing examples
// ---------------------------------------------------------------------------

#[test]
fn mc_exact_runs_parity_all_property_bearing_examples() {
    for spec in property_bearing_examples() {
        let name = example_name(&spec);
        let rust = run_mc(&spec, "rust", &[]);
        let c = run_mc(&spec, "c", &[]);
        assert_eq!(
            rust.exit_code, c.exit_code,
            "[{name}] exit codes must match (same spec, deterministic traversal)"
        );
        let re = parse_exact(&rust.stdout, rust.exit_code.unwrap_or(-1));
        let ce = parse_exact(&c.stdout, c.exit_code.unwrap_or(-1));
        assert_eq!(
            re, ce,
            "[{name}] exact-mode results must be field-identical across backends\n[rust]\n{}\n[c]\n{}",
            rust.stdout, c.stdout
        );
    }
}

// ---------------------------------------------------------------------------
// Action 2: re-pinned exact-mode values (D-P4-14)
// ---------------------------------------------------------------------------

/// One pinned exact-mode expectation per property-bearing example.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pinned {
    exit_code: i32,
    status: &'static str,
    states: usize,
    transitions: usize,
    max_depth: usize,
    reason: Option<&'static str>,
    label: Option<&'static str>,
    step: Option<usize>,
    trigger_step: Option<usize>,
    violation_step: Option<usize>,
}

fn pinned(name: &str) -> Pinned {
    // Re-pinned from ACTUAL exact-mode output (task 4, action 2). Exact BFS
    // reports the first bad event in deterministic traversal order - deadlocks
    // at terminal states now surface on several examples that the fuzz walk
    // never reported. Old fuzz-era pins: natural violations only on
    // 13_properties_safety (no_bad) and 41_property_monitors
    // (fin_acked_bounded, forced trigger=1/violation=5).
    match name {
        // Task 5E: Established is now a declared terminal state, so this spec
        // passes complete (it deadlocked before the terminal declaration).
        "04_tcp_handshake_like.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 20,
            transitions: 20,
            max_depth: 11,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "13_properties_safety.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 1,
            transitions: 2,
            max_depth: 0,
            reason: Some("property-violation"),
            label: Some("no_bad"),
            step: Some(1),
            trigger_step: None,
            violation_step: Some(1),
        },
        // Re-pinned after the config-key fix: obligation `remaining` is now
        // packed only while pending (ref_mc's mon_key_node treats a stale
        // remaining on a non-pending obligation as irrelevant), so these four
        // obligation-bearing specs count exactly ref_mc's configurations.
        "14_assumptions_tick.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 257,
            transitions: 257,
            max_depth: 256,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 5E: Complete is now a declared terminal state (passes complete).
        "15_bounded_eventually.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 3,
            transitions: 2,
            max_depth: 2,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 5E: B is now a declared terminal state (passes complete).
        "16_next_property.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 2,
            transitions: 1,
            max_depth: 1,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "24_event_no_payload_properties.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 1,
            transitions: 1,
            max_depth: 0,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "37_assumption_demo.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 2,
            transitions: 3,
            max_depth: 1,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "41_property_monitors.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 7,
            transitions: 6,
            max_depth: 3,
            reason: Some("deadlock"),
            label: Some("-"),
            step: Some(3),
            trigger_step: None,
            violation_step: None,
        },
        // Task 5E: Done is now a declared terminal state (passes complete).
        "42_bounded_liveness_protocol.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 2051,
            transitions: 2051,
            max_depth: 1026,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // First liveness-bearing example (task 6): Rust checks the
        // eventually/until properties on the completed graph; C (until task 7)
        // skips them as out-of-subset. Both backends agree on status and the
        // deterministic BFS metrics because liveness adds no monitor state.
        // Task 5E: Done is now a declared terminal state - the two absorbing
        // self-loop arms were removed, dropping the BFS metrics.
        "43_sliding_window.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 90,
            transitions: 178,
            max_depth: 21,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Phase 4 benchmark specs (task 8). The token ring is the first spec
        // whose bit<2> arithmetic WRAPS (holder 3 -> 0): it exposed and pinned
        // the C backend's missing sub-byte modular mask on +,-,* (c_fsm.rs),
        // which previously let holder run past 3 in generated C.
        "44_token_ring.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 26113,
            transitions: 104452,
            max_depth: 268,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "45_elevator.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 8082,
            transitions: 72738,
            max_depth: 22,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "31_traffic_light_tla.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 3,
            transitions: 3,
            max_depth: 2,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "32_tcp_endpoint_tla.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 11,
            transitions: 14,
            max_depth: 3,
            reason: Some("deadlock"),
            label: Some("-"),
            step: Some(3),
            trigger_step: None,
            violation_step: None,
        },
        "33_german_transfer_tla.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 4,
            transitions: 3,
            max_depth: 2,
            reason: Some("deadlock"),
            label: Some("-"),
            step: Some(2),
            trigger_step: None,
            violation_step: None,
        },
        "34_single_lane_bridge_tla.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 3,
            transitions: 4,
            max_depth: 1,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "35_bounded_buffer_tla.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 3,
            transitions: 4,
            max_depth: 2,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "36_echo_node_tla.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 5,
            transitions: 4,
            max_depth: 2,
            reason: Some("deadlock"),
            label: Some("-"),
            step: Some(2),
            trigger_step: None,
            violation_step: None,
        },
        // Phase 6 task 2 (D-P6-1): the version-header example - pass-complete
        // (re-pinned from actual exact-mode output, both backends agree).
        "46_version_header.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 17,
            transitions: 33,
            max_depth: 16,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Phase 6 task 2a: the wide-ops example (variable shifts k >= width,
        // bit<16> product above INT_MAX) - pass-complete; re-pinned from
        // actual exact-mode output, both backends agree.
        "50_wide_ops.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 148,
            transitions: 76072,
            max_depth: 6,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Phase 6 task 6: the three new benchmark specs - pass-complete;
        // pinned from actual exact-mode output (Rust = C = ref_mc agree).
        "47_http2_stream.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 434,
            transitions: 21857,
            max_depth: 7,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "48_usb_control_transfer.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 104,
            transitions: 340,
            max_depth: 15,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        "49_can_arbitration.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 240,
            transitions: 448,
            max_depth: 41,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Phase 18 task 3I: the lifted-syntax example (named-field input_is,
        // bare/next top forms, constant-expression init) - re-pinned from the
        // actual exact-mode output.
        "51_lifted_syntax.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 7,
            transitions: 7,
            max_depth: 6,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Phase 18 task 3L: the explicit-casts example (full-precision constants,
        // masked constants, shift refinement) - re-pinned from actual output.
        "52_explicit_casts.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 2752,
            transitions: 24768,
            max_depth: 13,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 5B: the bound payload field is CONCRETE (used in `x < 0`), so
        // each state enumerates all 256 bit<8> payloads - 2 x 256 transitions.
        "54_formula_bindings.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 2,
            transitions: 512,
            max_depth: 1,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 6A: the explicit-cast-assignment example. The tick payload is CONCRETE
        // (used through the bit<2>(tick) cast - the ref_mc collect_paths Cast arm), so
        // each of the 7 countdown values x 8 ticks enumerates - re-pinned from output.
        "55_cast_assignment.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 33,
            transitions: 232,
            max_depth: 8,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 8B: output-pattern capture - the emitted payload must be echoed by
        // the NEXT request. The model echoes arbitrary payloads, so consecutive
        // distinct requests violate it (delayed check: no trigger step to report).
        "56_formula_output_capture.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 258,
            transitions: 258,
            max_depth: 2,
            reason: Some("property-violation"),
            label: Some("echo_next"),
            step: Some(2),
            trigger_step: None,
            violation_step: Some(2),
        },
        // Task 8B: cross-sample input capture - every request's payload must be 5,
        // checked at the next sample against this sample's capture. The model
        // accepts any payload, so a non-5 request violates it.
        "57_formula_temporal_bind_use.rfs" => Pinned {
            exit_code: 1,
            status: "fail",
            states: 257,
            transitions: 257,
            max_depth: 1,
            reason: Some("property-violation"),
            label: Some("five_only"),
            step: Some(2),
            trigger_step: None,
            violation_step: Some(2),
        },
        // Task 8B.6: the flagship cross-sample correlation - an Evt(x,y) must be
        // followed within 5 steps by an Evt2(y,x). The machine's Await state
        // accepts exactly that swapped payload, so every trace satisfies it.
        "58_formula_cross_sample_correlation.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 512,
            transitions: 65792,
            max_depth: 2,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 8C: the corpus prev-demo - the counter advances by exactly one
        // from its pre-step value on every increment, stated natively with
        // value_at(prev, ...). Holds on every trace (the wrap 255 -> 0 is +1 mod
        // 256), so it passes complete.
        "59_value_at_prev.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 256,
            transitions: 256,
            max_depth: 255,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        // Task 8D.5 (re-verified by 8D.8): the corpus trigger-demo - a payload
        // must correlate with a STATE VARIABLE at the trigger moment
        // (value_at(trigger, counter)), expressible only via the trigger
        // designator (8B captures payloads, not vars). Authored at bit<4>:
        // 8D.8's trig_prev key over-encoding fix makes mc-ref agree with the
        // generated MC exactly (513/32 - pre-fix mc-ref reported 4369), and the
        // bit<8> form of this machine now completes pass-complete at 131073
        // states in all three exact engines. The corpus demo stays at bit<4>
        // because the differential sweeps' measured 60 s budgets cannot carry a
        // 131k-state / ~17-min machine deterministically (the full bit<8>
        // regression pin lives in task8d_trigger_pass's guarded exact-ref leg;
        // see the example's width note).
        // Passes complete: every fired obligation is confirmed by the correlated
        // Evt2 or the trace dies in Armed before the deadline (weak at trace
        // death, task 3A).
        //
        // Pinned from the GENERATED MC engine (what this suite runs); mc-ref
        // agrees exactly since 8D.8 - verified by the ref_mc_diff/sweep legs.
        "60_value_at_trigger.rfs" => Pinned {
            exit_code: 0,
            status: "pass-complete",
            states: 513,
            transitions: 4368,
            max_depth: 32,
            reason: None,
            label: None,
            step: None,
            trigger_step: None,
            violation_step: None,
        },
        other => panic!(
            "no pinned exact-mode expectation for {other} - add one (re-pin from actual output)"
        ),
    }
}

#[test]
fn mc_exact_results_match_re_pinned_values() {
    let mut n_pass = 0usize;
    let mut n_fail = 0usize;
    for spec in property_bearing_examples() {
        let name = example_name(&spec);
        let rust = run_mc(&spec, "rust", &[]);
        let c = run_mc(&spec, "c", &[]);
        let pin = pinned(&name);
        for (backend, out) in [("rust", &rust), ("c", &c)] {
            assert_eq!(
                out.exit_code,
                Some(pin.exit_code),
                "[{backend} {name}] exit code drifted from the re-pinned value; stdout:\n{}",
                out.stdout
            );
            let e = parse_exact(&out.stdout, pin.exit_code);
            assert_eq!(e.status, pin.status, "[{backend} {name}] status drifted");
            assert_eq!(
                (e.states, e.transitions, e.max_depth),
                (pin.states, pin.transitions, pin.max_depth),
                "[{backend} {name}] summary fields drifted; stdout:\n{}",
                out.stdout
            );
            assert_eq!(
                (e.reason.as_deref(), e.label.as_deref(), e.step),
                (pin.reason, pin.label, pin.step),
                "[{backend} {name}] fail-suffix fields drifted; stdout:\n{}",
                out.stdout
            );
            assert_eq!(
                (e.trigger_step, e.violation_step),
                (pin.trigger_step, pin.violation_step),
                "[{backend} {name}] counterexample fields drifted; stdout:\n{}",
                out.stdout
            );
        }
        if pin.status == "pass-complete" {
            n_pass += 1;
        } else {
            n_fail += 1;
        }
    }
    // Pinned current state: 21 pass-complete, 5 fail (1 property violation on
    // 13_properties_safety, 4 deadlocks at non-terminal sinks). Task 5E declared
    // the sinks of examples 04/15/16/42 terminal, moving them from deadlock-fail
    // to pass-complete (the split was 16/9 before). Example 43 is the first
    // liveness-bearing spec (task 6): pass-complete in both backends; examples
    // 44/45 are the Phase 4 benchmark specs (task 8): pass-complete; examples
    // 47/48/49 are the Phase 6 task 6 benchmark specs: pass-complete; example 51
    // is the Phase 18 task 3I lifted-syntax spec: pass-complete; example 52 is
    // the Phase 18 task 3L explicit-casts spec: pass-complete; example 54 is the
    // Phase 18 task 5B formula-bindings spec: pass-complete; example 55 is the
    // Phase 18 task 6A explicit-cast-assignment spec: pass-complete; examples 56/57
    // are the Phase 18 task 8B cross-sample-binding specs: fail (pinned CEs);
    // example 58 is the Phase 18 task 8B.6 flagship correlation spec:
    // pass-complete; example 59 is the Phase 18 task 8C value_at(prev) corpus
    // demo: pass-complete; example 60 is the Phase 18 task 8D.5 value_at(trigger)
    // corpus demo: pass-complete.
    assert_eq!((n_pass, n_fail), (25, 7), "pass/fail split drifted");
}

// ---------------------------------------------------------------------------
// Action 3: generated test executables both pass (identical results)
// ---------------------------------------------------------------------------

/// Per-test results from a Rust libtest executable (normal run): the lines
/// `test tests::<name> ... ok|FAILED` normalized to `<name> PASS|FAIL`.
fn parse_rust_test_results(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("test ")?;
            let (name, result) = rest.rsplit_once(" ... ")?;
            if result != "ok" && result != "FAILED" {
                return None;
            }
            let name = name.strip_prefix("tests::").unwrap_or(name);
            Some(format!(
                "{name} {}",
                if result == "ok" { "PASS" } else { "FAIL" }
            ))
        })
        .collect()
}

/// Per-test results from the C plain-assert harness: the `PASS <name>` /
/// `FAIL <name>` lines normalized to `<name> PASS|FAIL`.
fn parse_c_test_results(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            let (result, name) = line.split_once(' ')?;
            if result != "PASS" && result != "FAIL" {
                return None;
            }
            Some(format!("{name} {result}"))
        })
        .collect()
}

/// The deterministic random-trace coverage line (`random_trace seed=...
/// steps=... ok=... unexpected=... assumption=... property=...
/// states_visited=...`), wherever it appears in the output.
fn extract_coverage_line(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|l| {
        let i = l.find("random_trace seed=")?;
        Some(l[i..].to_string())
    })
}

#[test]
fn generated_test_executables_parity_all_property_bearing_examples() {
    let mut failing: Vec<String> = Vec::new();
    for spec in property_bearing_examples() {
        let name = example_name(&spec);
        // Fuzz skeletons must exist in BOTH backends (Phase 14 task 1: the
        // named fuzz-target slot, one per backend).
        let options = standard_options();
        let rfull = generate_full(
            "rust",
            rfs::codegen::CodegenCommandKind::UnitTests,
            &spec,
            &options,
        );
        let cfull = generate_full(
            "c",
            rfs::codegen::CodegenCommandKind::UnitTests,
            &spec,
            &options,
        );
        assert!(rfull.fuzz_target.is_some(), "[{name}] rust fuzz skeleton");
        assert!(cfull.fuzz_target.is_some(), "[{name}] c fuzz skeleton");

        let rbin = test_binary(&spec, "rust");
        let cbin = test_binary(&spec, "c");
        let r = Command::new(&rbin)
            .output()
            .unwrap_or_else(|e| panic!("run rust test binary: {e}"));
        let c = Command::new(&cbin)
            .output()
            .unwrap_or_else(|e| panic!("run c test binary: {e}"));
        assert_eq!(
            r.status.success(),
            c.status.success(),
            "[{name}] pass/fail must match across backends (rust stdout: {}, c stdout: {})",
            String::from_utf8_lossy(&r.stdout),
            String::from_utf8_lossy(&c.stdout)
        );
        if !r.status.success() {
            failing.push(name.clone());
        }

        // The full per-test result lists (names + outcomes) must be identical
        // across backends - same plan, same stable names. Sorted to canonical
        // order: libtest does not run tests in declaration order.
        let mut r_tests = parse_rust_test_results(&String::from_utf8_lossy(&r.stdout));
        let mut c_tests = parse_c_test_results(&String::from_utf8_lossy(&c.stdout));
        assert!(
            !r_tests.is_empty(),
            "[{name}] rust test run produced no per-test lines"
        );
        r_tests.sort();
        c_tests.sort();
        assert_eq!(
            r_tests,
            c_tests,
            "[{name}] per-test results must be identical across backends\n[rust]\n{}\n[c]\n{}",
            r_tests.join("\n"),
            c_tests.join("\n")
        );

        // The random-trace coverage line must be byte-identical. Rust prints
        // it only with --nocapture (libtest captures stdout otherwise), so
        // re-run just that test; C prints it unconditionally.
        let rt_name = r_tests
            .iter()
            .find(|t| t.starts_with("random_trace_seed"))
            .and_then(|t| t.rsplit_once(' '))
            .map(|(n, _)| n.to_string())
            .unwrap_or_else(|| panic!("[{name}] random-trace test missing"));
        let rt_test = Command::new(&rbin)
            .args(["--exact", &format!("tests::{rt_name}"), "--nocapture"])
            .output()
            .unwrap_or_else(|e| panic!("run rust random-trace test: {e}"));
        let r_cov = extract_coverage_line(&String::from_utf8_lossy(&rt_test.stdout))
            .unwrap_or_else(|| panic!("[{name}] rust coverage line missing"));
        let c_cov = extract_coverage_line(&String::from_utf8_lossy(&c.stdout))
            .unwrap_or_else(|| panic!("[{name}] c coverage line missing"));
        assert_eq!(
            r_cov, c_cov,
            "[{name}] random-trace coverage lines must be byte-identical"
        );
    }
    // Pinned current state: no example fails its own generated test in either
    // backend. (Task 24 resolved the former 13_properties_safety failure -
    // see PHASE_3_TASK_24_STATUS.md.)
    assert!(failing.is_empty(), "unexpected failing set: {failing:?}");
}

// ---------------------------------------------------------------------------
// Task 7: liveness parity coverage (C mirror of task 6's analysis)
//
// The inline specs below are the same ones used in tests/liveness_mc_test.rs
// (task 6, Rust only). Here BOTH backends must agree on exit code and
// byte-identical stdout - status, reason, label, step and the full lasso
// counterexample trace (prefix + one cycle iteration) included.
// ---------------------------------------------------------------------------

const LIV_PASS_SPEC: &str = r#"
module liv_pass {
  enum State { A, B }
  initial A
  event Go
  var d: bool init false
  transition A on Go { next B; set d = true; }
  transition B on Go { next A; }
  prop ev : eventually (d) ;
}
"#;

const LIV_FAIL_EV_SPEC: &str = r#"
module liv_fail_ev {
  enum State { A, B }
  initial A
  event Go
  var d: bool init false
  transition A on Go { next B; }
  transition B on Go { next A; }
  prop ev : eventually (d) ;
}
"#;

const LIV_FAIL_UNTIL_SPEC: &str = r#"
module liv_fail_until {
  enum State { A, B }
  initial A
  event Go
  var p: bool init true
  var q: bool init false
  transition A on Go { next B; set p = false; }
  transition B on Go { next A; }
  prop p_until_q : (p until q) ;
}
"#;

const LIV_FAIL_SKEL_SPEC: &str = r#"
module liv_fail_skel {
  enum State { A, B, C }
  initial A
  event Go
  var s: bool init true
  var d: bool init false
  transition A on Go { next B; set s = false; }
  transition B on Go { next C; set d = true; }
  transition C on Go { next B; }
  prop skel : (s && eventually (d)) ;
}
"#;

const LIV_FAIL_INPUT_IS_SPEC: &str = r#"
module liv_fail_input_is {
  enum State { A }
  initial A
  event Ping
  event Pong
  transition A on Ping { next A; }
  transition A on Pong { next A; }
  prop eventually_ping : eventually (input_is(Ping)) ;
}
"#;

const LIV_NONDET_DISC_SPEC: &str = r#"
module liv_nondet_disc {
  enum State { A, B }
  initial A
  event Stay
  event Esc
  var d: bool init false
  transition A on Stay { next A; }
  transition A on Esc { next B; set d = true; }
  transition B on Stay { next B; }
  transition B on Esc { next B; }
  prop ev_d : eventually (d) ;
}
"#;

const LIV_TRUNC_FAIL_SPEC: &str = r#"
module liv_trunc_fail {
  enum State { A, B, C }
  initial A
  event Go
  event Other
  var d: bool init false
  transition A on Go { next A; }
  transition A on Other { next B; }
  transition B on Go { next C; }
  transition C on Go { next C; }
  prop ev_d : eventually (d) ;
}
"#;

const LIV_SAFETY_PRECEDENCE_SPEC: &str = r#"
module liv_safety_precedence {
  enum State { A, B }
  initial A
  event Go
  var d: bool init false
  transition A on Go { next B; }
  transition B on Go { next A; }
  prop safe : always (d) ;
  prop ev : eventually (d) ;
}
"#;

/// MC codegen for an inline spec (the file-based twin of [`generate_full`]).
fn generate_inline(
    backend_name: &str,
    src: &str,
    options: &rfs::codegen::BackendOptions,
) -> rfs::codegen::CodegenOutput {
    let ir = rfs::parse_source(src)
        .unwrap_or_else(|e| panic!("inline liveness spec must parse ({backend_name}): {e}"));
    assert_eq!(ir.modules.len(), 1);
    let backend = rfs::codegen::get_backend(backend_name)
        .unwrap_or_else(|| panic!("backend {backend_name} registered"));
    rfs::codegen::CodegenCommandKind::ModelChecker
        .run(backend, &ir, options)
        .unwrap_or_else(|e| panic!("MC codegen ({backend_name}) must succeed: {e:?}"))
}

fn liv_mc_binary(tag: &str, backend_name: &str, src: &str) -> PathBuf {
    let options = standard_options();
    common::artifact_cache::get_or_make(
        &common::artifact_cache::KeyInputs {
            spec_bytes: src.as_bytes(),
            spec_label: &format!("inline:{tag}"),
            command: "mc",
            backend: backend_name,
            options: &options,
            extra: &[],
        },
        |dir| {
            let b = dir.join(format!("liv_{tag}_mc_{backend_name}"));
            let out = generate_inline(backend_name, src, &options);
            if backend_name == "c" {
                common::prod_driver::build_c_mc_binary(&out, dir, &b);
            } else {
                // Phase 14 task 5: the Rust mc references the fsm via include!.
                // Many tags share this dir, so the default `rfs_fsm.rs` would
                // collide - give each a per-tag fsm file and rewrite the include!.
                let mut src_code = out.primary_code().to_string();
                if let Some(fsm) = out.fsm_code.as_deref() {
                    let fsm_name = format!("liv_{tag}_mc_fsm.rs");
                    std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
                    src_code = src_code.replace(
                        "include!(\"rfs_fsm.rs\")",
                        &format!("include!(\"{fsm_name}\")"),
                    );
                }
                let s = dir.join(format!("liv_{tag}_mc.rs"));
                std::fs::write(&s, src_code).expect("write MC source");
                compile_rust(&s, &b, false);
            }
            b
        },
    )
}

fn run_bin(bin: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("run MC binary {:?}: {e}", bin));
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
    )
}

#[test]
fn mc_liveness_example_43_exact_parity() {
    // Explicit liveness coverage on the first liveness-bearing example:
    // exact-mode status, reason and full stdout must be identical across
    // backends (pass-complete, no counterexample).
    let spec = property_bearing_examples()
        .into_iter()
        .find(|p| p.file_name().and_then(|f| f.to_str()) == Some("43_sliding_window.rfs"))
        .expect("example 43 must be in the dynamic set");
    let rust = run_mc(&spec, "rust", &[]);
    let c = run_mc(&spec, "c", &[]);
    assert_eq!(rust.exit_code, Some(0), "{}", rust.stdout);
    assert_eq!(c.exit_code, Some(0), "{}", c.stdout);
    assert_eq!(
        rust.stdout, c.stdout,
        "example 43 exact-mode stdout must be byte-identical across backends"
    );
    let e = parse_exact(&rust.stdout, 0);
    assert_eq!(e.status, "pass-complete");
    assert!(
        e.reason.is_none() && e.label.is_none() && e.step.is_none(),
        "no counterexample expected on pass-complete: {e:?}"
    );
}

#[test]
fn mc_liveness_inline_variants_parity() {
    // Both backends must agree on exit code and byte-identical stdout for
    // every liveness variant - status, reason, label, step and the full
    // lasso counterexample trace (prefix + one cycle iteration) included.
    let variants: &[(&str, &str, &[&str])] = &[
        ("pass", LIV_PASS_SPEC, &[]),
        ("fail_ev", LIV_FAIL_EV_SPEC, &[]),
        ("fail_until", LIV_FAIL_UNTIL_SPEC, &[]),
        ("fail_skel", LIV_FAIL_SKEL_SPEC, &[]),
        ("fail_input_is", LIV_FAIL_INPUT_IS_SPEC, &[]),
        ("nondet_det", LIV_NONDET_DISC_SPEC, &[]),
        ("nondet_fair", LIV_NONDET_DISC_SPEC, &["--nondet"]),
        ("trunc_fail", LIV_TRUNC_FAIL_SPEC, &["--max-states", "2"]),
        ("trunc_unknown", LIV_FAIL_EV_SPEC, &["--max-states", "1"]),
        ("safety_prec", LIV_SAFETY_PRECEDENCE_SPEC, &[]),
    ];
    for (tag, src, args) in variants {
        let rust = run_bin(&liv_mc_binary(tag, "rust", src), args);
        let c = run_bin(&liv_mc_binary(tag, "c", src), args);
        assert_eq!(
            rust.0, c.0,
            "[liv {tag}] exit codes must match\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
        assert_eq!(
            rust.1, c.1,
            "[liv {tag}] stdout must be byte-identical across backends"
        );
    }
}

// Task 5D terminal-state specs for the both-backend parity leg.
const TERM_PASS_SPEC: &str =
    "module m { enum State { A, T } initial A terminal T event Go transition A on Go { next T; } }";
const TERM_DEAD_SPEC: &str =
    "module m { enum State { A, T } initial A event Go transition A on Go { next T; } }";
const TERM_LIV_VACUOUS_SPEC: &str = "module m { enum State { A, T } initial A terminal T event Go output X transition A on Go { next T; } prop x_soon : bounded_eventually[5] (output_has(X)) ; }";

#[test]
fn mc_terminal_inline_variants_parity() {
    // Task 5D: both generated MC backends must agree with each other (exit code
    // + byte-identical stdout) AND with the pinned terminal-state semantics:
    // a no-exit state DECLARED terminal is PASS complete (not a deadlock); the
    // same machine WITHOUT the declaration deadlocks; and a bounded_eventually
    // obligation past a terminal end is weak/vacuous (PASS, not a violation).
    let variants: &[(&str, &str, i32, &str)] = &[
        ("term_pass", TERM_PASS_SPEC, 0, "pass-complete"),
        ("term_dead", TERM_DEAD_SPEC, 1, "deadlock"),
        (
            "term_liv_vacuous",
            TERM_LIV_VACUOUS_SPEC,
            0,
            "pass-complete",
        ),
    ];
    for (tag, src, want_exit, want_status) in variants {
        let rust = run_bin(&liv_mc_binary(tag, "rust", src), &[]);
        let c = run_bin(&liv_mc_binary(tag, "c", src), &[]);
        assert_eq!(
            rust.0, c.0,
            "[term {tag}] exit codes must match\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
        assert_eq!(
            rust.1, c.1,
            "[term {tag}] stdout must be byte-identical across backends"
        );
        assert_eq!(rust.0, *want_exit, "[term {tag}] exit code\n{}", rust.1);
        let e = parse_exact(&rust.1, rust.0);
        if *want_exit == 0 {
            assert_eq!(e.status, *want_status, "[term {tag}] status\n{}", rust.1);
        } else {
            assert_eq!(
                e.reason.as_deref(),
                Some(*want_status),
                "[term {tag}] reason\n{}",
                rust.1
            );
        }
    }
}

#[test]
fn mc_liveness_counterexample_fields_pinned() {
    // Pinned lasso counterexample fields on the eventually-fail variant
    // (task 7 exit criterion: counterexample fields test-pinned): the cycle
    // starts at the initial configuration, has length 2, and the trace is
    // prefix + one cycle iteration.
    for (backend, bin) in [
        ("rust", liv_mc_binary("pin_ev", "rust", LIV_FAIL_EV_SPEC)),
        ("c", liv_mc_binary("pin_ev", "c", LIV_FAIL_EV_SPEC)),
    ] {
        let (code, out) = run_bin(&bin, &[]);
        assert_eq!(code, 1, "{backend}: {out}");
        assert!(out.contains("status=fail"), "{backend}: {out}");
        assert!(
            out.contains("reason=liveness-violation"),
            "{backend}: {out}"
        );
        assert!(out.contains("label=ev"), "{backend}: {out}");
        assert!(out.contains("step=0"), "{backend}: {out}");
        assert!(out.contains("liveness violation: ev"), "{backend}: {out}");
        assert!(out.contains("violation step: 0"), "{backend}: {out}");
        assert!(out.contains("cycle length: 2"), "{backend}: {out}");
    }
}

#[test]
fn mc_liveness_truncated_mode_sound() {
    // Bounded mode (task 7 exit criterion): with the bad cycle inside the
    // explored part both backends must report a sound FAIL; with it cut off
    // both must stay UNKNOWN - never a false pass-complete.
    let cases: &[(&str, &str, &[&str], &str)] = &[
        (
            "trunc_fail",
            LIV_TRUNC_FAIL_SPEC,
            &["--max-states", "2"],
            "fail",
        ),
        (
            "trunc_unknown",
            LIV_FAIL_EV_SPEC,
            &["--max-states", "1"],
            "unknown-state-limit",
        ),
    ];
    for (tag, src, args, want_status) in cases {
        for (backend, bin) in [
            ("rust", liv_mc_binary(tag, "rust", src)),
            ("c", liv_mc_binary(tag, "c", src)),
        ] {
            let (code, out) = run_bin(&bin, args);
            let e = parse_exact(&out, code);
            assert_eq!(e.status, *want_status, "[{backend} {tag}] {out}");
            assert_ne!(
                e.status, "pass-complete",
                "[{backend} {tag}] false pass-complete in truncated mode: {out}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Task 10: JSON counterexample report - byte-identical across backends
// ---------------------------------------------------------------------------

fn json_options() -> rfs::codegen::BackendOptions {
    rfs::codegen::BackendOptions {
        counterexample_format: rfs::codegen::mc_concepts::CounterexampleFormat::Json,
        ..rfs::codegen::BackendOptions::default()
    }
}

fn generate_spec_json(backend_name: &str, spec: &Path) -> rfs::codegen::CodegenOutput {
    let src = std::fs::read_to_string(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    let ir = rfs::parse_source(&src)
        .unwrap_or_else(|e| panic!("{:?} must parse ({backend_name}): {e}", spec));
    assert_eq!(ir.modules.len(), 1);
    let backend = rfs::codegen::get_backend(backend_name)
        .unwrap_or_else(|| panic!("backend {backend_name} registered"));
    rfs::codegen::CodegenCommandKind::ModelChecker
        .run(backend, &ir, &json_options())
        .unwrap_or_else(|e| {
            panic!(
                "MC codegen ({backend_name}) must succeed for {:?}: {e:?}",
                spec
            )
        })
}

fn mc_json_binary(spec: &Path, backend_name: &str) -> PathBuf {
    let stem = spec.file_stem().unwrap().to_string_lossy().into_owned();
    let options = json_options();
    let spec_bytes = std::fs::read(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    common::artifact_cache::get_or_make(
        &common::artifact_cache::KeyInputs {
            spec_bytes: &spec_bytes,
            spec_label: spec.to_str().unwrap_or("?"),
            command: "mc",
            backend: backend_name,
            options: &options,
            extra: &[],
        },
        |dir| {
            let bin = dir.join(format!("{stem}_mc_json_{backend_name}"));
            let out = generate_spec_json(backend_name, spec);
            if backend_name == "c" {
                common::prod_driver::build_c_mc_binary(&out, dir, &bin);
            } else {
                // Phase 14 task 5: the Rust mc references the fsm via include!.
                // Many stems share this dir, so the default `rfs_fsm.rs` would
                // collide - give each a per-stem fsm file and rewrite the include!.
                let mut src_code = out.primary_code().to_string();
                if let Some(fsm) = out.fsm_code.as_deref() {
                    let fsm_name = format!("{stem}_mc_json_fsm.rs");
                    std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
                    src_code = src_code.replace(
                        "include!(\"rfs_fsm.rs\")",
                        &format!("include!(\"{fsm_name}\")"),
                    );
                }
                let src = dir.join(format!("{stem}_mc_json.rs"));
                std::fs::write(&src, src_code).expect("write MC source");
                compile_rust(&src, &bin, false);
            }
            bin
        },
    )
}

fn generate_inline_json(backend_name: &str, src: &str) -> rfs::codegen::CodegenOutput {
    let ir = rfs::parse_source(src)
        .unwrap_or_else(|e| panic!("inline spec must parse ({backend_name}): {e}"));
    assert_eq!(ir.modules.len(), 1);
    let backend = rfs::codegen::get_backend(backend_name)
        .unwrap_or_else(|| panic!("backend {backend_name} registered"));
    rfs::codegen::CodegenCommandKind::ModelChecker
        .run(backend, &ir, &json_options())
        .unwrap_or_else(|e| panic!("MC codegen ({backend_name}) must succeed: {e:?}"))
}

fn mc_json_binary_for(tag: &str, backend_name: &str, src: &str) -> PathBuf {
    let options = json_options();
    common::artifact_cache::get_or_make(
        &common::artifact_cache::KeyInputs {
            spec_bytes: src.as_bytes(),
            spec_label: &format!("inline:{tag}"),
            command: "mc",
            backend: backend_name,
            options: &options,
            extra: &[],
        },
        |dir| {
            let b = dir.join(format!("{tag}_mc_json_{backend_name}"));
            let out = generate_inline_json(backend_name, src);
            if backend_name == "c" {
                common::prod_driver::build_c_mc_binary(&out, dir, &b);
            } else {
                // Phase 14 task 5: the Rust mc references the fsm via include!.
                // Many tags share this dir, so the default `rfs_fsm.rs` would
                // collide - give each a per-tag fsm file and rewrite the include!.
                let mut src_code = out.primary_code().to_string();
                if let Some(fsm) = out.fsm_code.as_deref() {
                    let fsm_name = format!("{tag}_mc_json_fsm.rs");
                    std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
                    src_code = src_code.replace(
                        "include!(\"rfs_fsm.rs\")",
                        &format!("include!(\"{fsm_name}\")"),
                    );
                }
                let s = dir.join(format!("{tag}_mc_json.rs"));
                std::fs::write(&s, src_code).expect("write MC source");
                compile_rust(&s, &b, false);
            }
            b
        },
    )
}

/// The statistics block of a TEXT run: (unexpected terminations, monitor size
/// bits, memory estimate bytes).
fn parse_text_stats(stdout: &str) -> (usize, usize, usize) {
    let mut unexpected = 0usize;
    let mut monitors = 0usize;
    let mut mem = 0usize;
    for line in stdout.lines() {
        let t = line.trim_start();
        if let Some(n) = t.strip_prefix("unexpected terminations: ") {
            unexpected = n.parse().unwrap_or(0);
        } else if let Some(n) = t.strip_prefix("monitor size: ") {
            monitors = n
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
        } else if let Some(n) = t.strip_prefix("memory estimate: ") {
            mem = n
                .split_whitespace()
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
        }
    }
    (unexpected, monitors, mem)
}

/// Number of `step N` lines in a TEXT run's counterexample trace.
fn text_step_count(stdout: &str) -> usize {
    stdout
        .lines()
        .filter(|l| l.trim_start().starts_with("step "))
        .count()
}

#[test]
fn mc_json_report_parity_all_property_bearing_examples() {
    // For EVERY property-bearing example: the JSON report must be
    // (1) byte-identical across backends, (2) strict-parseable and in
    // canonical compact form (round-trips through the toolchain reader),
    // (3) value-agreeing with the TEXT run's parsed fields.
    for spec in property_bearing_examples() {
        let name = example_name(&spec);
        let rust = run_bin(&mc_json_binary(&spec, "rust"), &[]);
        let c = run_bin(&mc_json_binary(&spec, "c"), &[]);
        assert_eq!(
            rust.0, c.0,
            "[{name}] JSON exit codes must match\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
        // Byte-identity modulo the informational peak_rss_kb field (actual
        // RSS is machine-dependent; zeroed on both sides - task 6).
        assert_eq!(
            common::mc_json::zero_peak_rss(&rust.1),
            common::mc_json::zero_peak_rss(&c.1),
            "[{name}] JSON stdout must be byte-identical across backends (modulo peak_rss_kb)\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
        let rust_out = &rust.1;
        // Strict parse + canonical form (key order is the contract). The
        // document is one line; stdout carries the trailing newline.
        let doc_text = rust.1.strip_suffix('\n').unwrap_or(&rust.1);
        let doc = rfs::json::json_rw::parse(doc_text)
            .unwrap_or_else(|e| panic!("[{name}] JSON must strict-parse: {e}\n{}", rust.1));
        // The informational peak_rss_kb field is present and non-negative in
        // BOTH backends' documents (structural parity; value not asserted).
        for (be, out) in [("rust", &rust.1), ("c", &c.1)] {
            let d = rfs::json::json_rw::parse(out.trim_end())
                .unwrap_or_else(|e| panic!("[{name}] {be}: {e}"));
            let rss = d
                .get("statistics")
                .and_then(|s| s.get("peak_rss_kb"))
                .and_then(|v| v.as_int());
            assert!(
                rss.is_some_and(|v| v >= 0),
                "[{name}] {be}: peak_rss_kb missing or negative"
            );
        }
        assert_eq!(
            doc.to_string_compact(),
            doc_text,
            "[{name}] JSON must be in canonical compact form"
        );

        // Value agreement with the text run (same engine, same data).
        let text = run_mc(&spec, "rust", &[]);
        assert_eq!(
            text.exit_code,
            Some(rust.0),
            "[{name}] text/JSON exit codes diverge"
        );
        let e = parse_exact(&text.stdout, rust.0);
        assert_eq!(
            doc.get("status").and_then(|v| v.as_str()),
            Some(e.status.as_str()),
            "[{name}] status must agree with the text run: {rust_out}"
        );
        let metrics = doc.get("metrics").expect("[{name}] metrics object missing");
        assert_eq!(
            metrics.get("states").and_then(|v| v.as_int()),
            Some(e.states as i64)
        );
        assert_eq!(
            metrics.get("transitions").and_then(|v| v.as_int()),
            Some(e.transitions as i64)
        );
        assert_eq!(
            metrics.get("max_depth").and_then(|v| v.as_int()),
            Some(e.max_depth as i64)
        );
        match e.reason {
            Some(ref r) => assert_eq!(doc.get("reason").and_then(|v| v.as_str()), Some(r.as_str())),
            None => assert!(
                doc.get("reason").is_none(),
                "[{name}] reason on non-fail: {rust_out}"
            ),
        }
        match e.label {
            Some(l) => assert_eq!(doc.get("label").and_then(|v| v.as_str()), Some(l.as_str())),
            None => assert!(
                doc.get("label").is_none(),
                "[{name}] label on non-fail: {rust_out}"
            ),
        }
        match e.step {
            Some(s) => assert_eq!(doc.get("step").and_then(|v| v.as_int()), Some(s as i64)),
            None => assert!(
                doc.get("step").is_none(),
                "[{name}] step on non-fail: {rust_out}"
            ),
        }
        let (unexpected, monitors, mem) = parse_text_stats(&text.stdout);
        let stats = doc
            .get("statistics")
            .expect("[{name}] statistics object missing");
        assert_eq!(
            stats
                .get("unexpected_terminations")
                .and_then(|v| v.as_int()),
            Some(unexpected as i64)
        );
        assert_eq!(
            stats.get("monitor_size_bits").and_then(|v| v.as_int()),
            Some(monitors as i64)
        );
        assert_eq!(
            stats.get("memory_estimate_bytes").and_then(|v| v.as_int()),
            Some(mem as i64)
        );

        // Counterexample: present iff fail; kind matches the reason; the
        // step data agrees with the text trace.
        if e.status == "fail" {
            let ce = doc
                .get("counterexample")
                .expect("[{name}] fail must carry a counterexample");
            let kind = ce.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            match e.reason.as_deref() {
                Some("property-violation") => assert_eq!(kind, "trace", "[{name}] {rust_out}"),
                Some("liveness-violation") => assert_eq!(kind, "lasso", "[{name}] {rust_out}"),
                Some("deadlock") => assert_eq!(kind, "deadlock-config", "[{name}] {rust_out}"),
                other => panic!("[{name}] unexpected reason {other:?} in fail run"),
            }
            let n_text_steps = text_step_count(&text.stdout);
            match kind {
                "trace" => assert_eq!(
                    ce.get("steps").and_then(|v| v.as_arr()).map(|a| a.len()),
                    Some(n_text_steps),
                    "[{name}] trace step count must match the text run"
                ),
                "lasso" => {
                    let prefix = ce
                        .get("prefix")
                        .and_then(|v| v.as_arr())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let cycle = ce
                        .get("cycle")
                        .and_then(|v| v.as_arr())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    assert_eq!(
                        prefix + cycle,
                        n_text_steps,
                        "[{name}] lasso steps must match the text run"
                    );
                    let cl = ce
                        .get("cycle_length")
                        .and_then(|v| v.as_int())
                        .unwrap_or(-1);
                    assert_eq!(
                        cl as usize, cycle,
                        "[{name}] cycle_length must equal |cycle|"
                    );
                }
                "deadlock-config" => {
                    let depth = ce.get("depth").and_then(|v| v.as_int()).unwrap_or(-1);
                    assert_eq!(
                        depth,
                        e.deadlock_depth.map(|d| d as i64).unwrap_or(-2),
                        "[{name}] deadlock depth must match the text run"
                    );
                }
                other => panic!("[{name}] unknown counterexample kind {other:?}"),
            }
        } else {
            assert!(
                doc.get("counterexample").is_none(),
                "[{name}] non-fail must not carry a counterexample: {rust_out}"
            );
        }
    }
}

#[test]
fn mc_json_five_status_reason_cases() {
    // Action 4: the five status/reason combinations, byte-identical JSON
    // across backends in each:
    //   pass-complete          - example 43 (liveness-bearing, passes)
    //   fail/property-violation- example 13 (no_bad at step 1)
    //   fail/liveness-violation - inline eventually-fail spec (lasso)
    //   fail/deadlock           - example 41 (non-terminal Closed sink, depth 3)
    //   unknown-state-limit     - example 43 truncated to 1 state
    let root = root();
    let ex43 = root.join("examples/valid/43_sliding_window.rfs");
    let ex13 = root.join("examples/valid/13_properties_safety.rfs");
    // Task 5E: example 04's Established is now a declared terminal state (it
    // passes), so the deadlock case moves to example 41, whose Closed sink is
    // NOT declared terminal and still deadlocks.
    let ex04 = root.join("examples/valid/41_property_monitors.rfs");

    // One status/reason combination to verify.
    struct JsonCase {
        tag: &'static str,
        spec: PathBuf,
        args: &'static [&'static str],
        want_status: &'static str,
        want_reason: Option<&'static str>,
    }

    let cases = vec![
        JsonCase {
            tag: "pass",
            spec: ex43.clone(),
            args: &[],
            want_status: "pass-complete",
            want_reason: None,
        },
        JsonCase {
            tag: "prop_fail",
            spec: ex13.clone(),
            args: &[],
            want_status: "fail",
            want_reason: Some("property-violation"),
        },
        JsonCase {
            tag: "deadlock",
            spec: ex04.clone(),
            args: &[],
            want_status: "fail",
            want_reason: Some("deadlock"),
        },
        // (ex04 is example 41 - a genuine deadlock at its non-terminal Closed sink)
        JsonCase {
            tag: "unknown",
            spec: ex43,
            args: &["--max-states", "1"],
            want_status: "unknown-state-limit",
            want_reason: None,
        },
    ];
    for case in cases {
        let want_code = match case.want_status {
            "pass-complete" => 0,
            "unknown-state-limit" => 2,
            _ => 1,
        };
        for backend in ["rust", "c"] {
            let bin = mc_json_binary(&case.spec, backend);
            let (code, out) = run_bin(&bin, case.args);
            assert_eq!(code, want_code, "{backend} {}: {out}", case.tag);
            let doc = rfs::json::json_rw::parse(&out)
                .unwrap_or_else(|e| panic!("{backend} {}: JSON must parse: {e}\n{out}", case.tag));
            assert_eq!(
                doc.get("status").and_then(|v| v.as_str()),
                Some(case.want_status),
                "{backend} {}: {out}",
                case.tag
            );
            match case.want_reason {
                Some(r) => assert_eq!(doc.get("reason").and_then(|v| v.as_str()), Some(r)),
                None => assert!(doc.get("reason").is_none(), "{backend} {}: {out}", case.tag),
            }
        }
        // Cross-backend byte identity.
        let r = run_bin(&mc_json_binary(&case.spec, "rust"), case.args);
        let c = run_bin(&mc_json_binary(&case.spec, "c"), case.args);
        assert_eq!(
            common::mc_json::zero_peak_rss(&r.1),
            common::mc_json::zero_peak_rss(&c.1),
            "{} JSON must be byte-identical across backends (modulo peak_rss_kb)",
            case.tag
        );
    }

    // fail/liveness-violation (lasso) on the inline eventually-fail spec.
    for backend in ["rust", "c"] {
        let bin = mc_json_binary_for("pin_liv", backend, LIV_FAIL_EV_SPEC);
        let (code, out) = run_bin(&bin, &[]);
        assert_eq!(code, 1, "{backend}: {out}");
        let doc =
            rfs::json::json_rw::parse(&out).unwrap_or_else(|e| panic!("{backend}: {e}\n{out}"));
        assert_eq!(doc.get("status").and_then(|v| v.as_str()), Some("fail"));
        assert_eq!(
            doc.get("reason").and_then(|v| v.as_str()),
            Some("liveness-violation")
        );
        let ce = doc.get("counterexample").expect("lasso missing");
        assert_eq!(ce.get("kind").and_then(|v| v.as_str()), Some("lasso"));
        assert_eq!(ce.get("cycle_length").and_then(|v| v.as_int()), Some(2));
    }
    let r = run_bin(
        &mc_json_binary_for("pin_liv", "rust", LIV_FAIL_EV_SPEC),
        &[],
    );
    let c = run_bin(&mc_json_binary_for("pin_liv", "c", LIV_FAIL_EV_SPEC), &[]);
    assert_eq!(
        common::mc_json::zero_peak_rss(&r.1),
        common::mc_json::zero_peak_rss(&c.1),
        "lasso JSON must be byte-identical across backends (modulo peak_rss_kb)"
    );
}

/// Golden full-document pin (task 10): a small spec exercising enum vars,
/// an enum input field and an enum output field in ONE trace counterexample.
/// The exact bytes are the cross-backend contract - any drift in key order,
/// escaping or value rendering breaks this.
const JSON_GOLDEN_SPEC: &str = r#"
module rich {
  enum State { A, B }
  initial A
  enum Color { Red, Green }
  event Go(G(c: Color))
  output Done(D(c: Color))
  var color: Color init Color::Red
  transition A on Go(G(c)) where c == Color::Green { next B; set color = c; emit Done(D(c)); }
  prop p : always (state != B) ;
}
"#;
// Phase 6 task 6: the golden document carries peak_rss_kb = 0 (the actual
// run's machine-dependent value is normalized away by zero_peak_rss before
// comparison) and ce_steps = 1 (one-step trace counterexample).
const JSON_GOLDEN_DOC: &str = "{\"status\":\"fail\",\"metrics\":{\"states\":1,\"transitions\":1,\"max_depth\":0},\"reason\":\"property-violation\",\"label\":\"p\",\"step\":1,\"statistics\":{\"unexpected_terminations\":1,\"monitor_size_bits\":0,\"memory_estimate_bytes\":33,\"peak_rss_kb\":0},\"counterexample\":{\"kind\":\"trace\",\"initial_state\":\"State::A\",\"initial_vars\":{\"color\":\"Color::Red\"},\"steps\":[{\"input\":{\"variant\":\"Go_G\",\"fields\":{\"c\":\"Color::Green\"}},\"outputs\":[{\"variant\":\"Done_D\",\"fields\":{\"c\":\"Color::Green\"}}],\"from_state\":\"State::A\",\"to_state\":\"State::B\",\"vars\":{\"color\":\"Color::Green\"}}],\"ce_steps\":1}}";

#[test]
fn mc_json_golden_document_pin() {
    for backend in ["rust", "c"] {
        let bin = mc_json_binary_for("golden", backend, JSON_GOLDEN_SPEC);
        let (code, out) = run_bin(&bin, &[]);
        assert_eq!(code, 1, "{backend}: {out}");
        // peak_rss_kb is informational (machine-dependent): normalize it to
        // the pinned 0 before the byte comparison.
        let normalized = common::mc_json::zero_peak_rss(out.trim_end());
        assert_eq!(
            normalized, JSON_GOLDEN_DOC,
            "{backend}: golden JSON document drifted\n[actual]\n{out}"
        );
    }
}

// ---------------------------------------------------------------------------
// Phase 6 task 4 (4.2): cross-backend MC forced-violation parity.
// Seeded fuzz-mode runs with `--violate` directives must be byte-identical
// across backends (PHASE_6.md explicitly lists "forced violations" for the
// cross-backend comparison; exact mode is already covered by action 1 above).
// ---------------------------------------------------------------------------

/// Pinned seed + run shape of the forced-violation parity runs.
const FV_SEED: &str = "777";
const FV_RUNS: &str = "5";
const FV_BOUND: &str = "10";

/// All valid examples carrying `assume ` declarations (dynamic set, same
/// enumeration style as the rest of this suite).
fn assumption_bearing_examples() -> Vec<PathBuf> {
    let files = rfs::collect_rfs_files(root().join("examples/valid")).expect("collect .rfs files");
    let out: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            let src = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read {:?}: {e}", p));
            src.lines().any(|l| l.trim_start().starts_with("assume "))
        })
        .collect();
    assert!(
        !out.is_empty(),
        "dynamic enumeration found no assumption-bearing examples"
    );
    // Anchor: the Phase 4/5 showcase specs must be in the set.
    let names: Vec<String> = out
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.contains(&"43_sliding_window.rfs".to_string()),
        "covered: {names:?}"
    );
    out
}

/// The assumption labels of one spec (declaration order).
fn assume_labels(spec: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(spec).unwrap_or_else(|e| panic!("read {:?}: {e}", spec));
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("assume ") else {
            continue;
        };
        // `assume label : formula ;` - the label ends at the first ':'.
        let label = rest.split(':').next().unwrap_or("").trim().to_string();
        assert!(!label.is_empty(), "unparseable assume line: {line:?}");
        out.push(label);
    }
    out
}

fn fv_args(directive: &str) -> Vec<String> {
    vec![
        "--mode".to_string(),
        "fuzz".to_string(),
        "--runs".to_string(),
        FV_RUNS.to_string(),
        "--bound".to_string(),
        FV_BOUND.to_string(),
        "--seed".to_string(),
        FV_SEED.to_string(),
        "--violate".to_string(),
        directive.to_string(),
    ]
}

#[test]
fn mc_forced_violation_parity_all_assumption_bearing_examples() {
    for spec in assumption_bearing_examples() {
        let name = example_name(&spec);
        let labels = assume_labels(&spec);
        assert!(!labels.is_empty(), "[{name}] no assumption labels parsed");

        // One forced-violation run per assumption label: same seed + same
        // directive => identical exit code + full stdout across backends.
        for label in &labels {
            let directive = format!("{label}:1.0:100%");
            let args = fv_args(&directive);
            let rust = run_bin(
                &mc_binary(&spec, "rust"),
                &args.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            );
            let c = run_bin(
                &mc_binary(&spec, "c"),
                &args.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            );
            assert_eq!(
                rust.0, c.0,
                "[{name}/{label}] forced-violation exit codes diverge\n[rust]\n{}\n[c]\n{}",
                rust.1, c.1
            );
            assert_eq!(
                rust.1, c.1,
                "[{name}/{label}] forced-violation stdout must be byte-identical across backends\n[rust]\n{}\n[c]\n{}",
                rust.1, c.1
            );
        }

        // One combined run with ALL labels in a single --violate list.
        let directive = labels
            .iter()
            .map(|l| format!("{l}:1.0:100%"))
            .collect::<Vec<_>>()
            .join(",");
        let args = fv_args(&directive);
        let rust = run_bin(
            &mc_binary(&spec, "rust"),
            &args.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
        let c = run_bin(
            &mc_binary(&spec, "c"),
            &args.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
        assert_eq!(
            rust.0, c.0,
            "[{name}/all-labels] forced-violation exit codes diverge\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
        assert_eq!(
            rust.1, c.1,
            "[{name}/all-labels] forced-violation stdout must be byte-identical across backends\n[rust]\n{}\n[c]\n{}",
            rust.1, c.1
        );
    }
}

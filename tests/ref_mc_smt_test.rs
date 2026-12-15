//! Phase 16 task 4 - SMT-bounded mode for `rfs mc-ref` (feature-gated:
//! `--features smt`).
//!
//! Cross-backend byte-parity gate for the in-process z3 executor
//! (`src/mc/ref_mc_smt.rs`, the third consumer of the shared `SmtSpec`
//! encoding model): the spec family mirrors `smt_bounded_test`'s inline specs
//! (fail-at-initial / liveness-cycle / pass-within-bound - wide bitvectors,
//! shifts, oversized-literal comparisons) and is checked by ref-mc in-process
//! AND by BOTH generated SMT binaries at multiple bounds (incl. bound 1 and
//! bounds beyond the violation depth), byte-comparing the FULL stdout (human
//! lines + witness trace + summary line) and the exit code.
//!
//! Solver versions: the executor links whatever z3-sys resolved at rfs build
//! time (pkg-config - the system z3 on this host, the nix unified prefix under
//! `nix develop`); the generated binaries link the unified resolver's prefix
//! (`RFS_Z3_DIR` > `Z3_SYS_Z3_DIR` > pkg-config, loadability-probed). When the
//! two differ (host: system z3 vs project-local 5.3.1) this suite pins
//! CROSS-solver-version parity - the Phase 15 task-2b lesson: parity must hold
//! under ANY solver version. The versions are embedded in every assertion
//! message so a failure names both sides.

#![cfg(feature = "smt")]

use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

// ---------------------------------------------------------------------------
// Spec family (mirrors smt_bounded_test's inline specs, defined locally per
// the task file - that suite is not restructured)
// ---------------------------------------------------------------------------

/// FAIL variant: `flag_or_counter` is violated in the INITIAL configuration
/// (flag=false, counter=0), so SMT must report a property-violation at step 0.
const SMT_FAIL_SRC: &str = r#"
module smt_fail {
  enum State { A, B }
  initial A

  event Go(F(x: bit<8>, y: bit<16>, ok: bool))
  event Noop

  var counter: bit<8> init 0
  var flag: bool init false
  var big: bit<16> init 256

  transition A on Go(F(x, y, ok)) where x > 10 && ok {
    next B;
    set counter = counter + x;
    set flag = true;
  }
  transition A on Noop where counter < 4 {
    next A;
    set counter = counter << 2;
    set big = big >> 1;
  }
  transition B on Go(F(x, y, ok)) where !(x == 0) || x <= 3 {
    next A;
    set counter = counter - 1;
    set flag = false;
    set big = big * y;
  }

  prop counter_bounded : always (counter < 256) ;
  prop flag_or_counter : always (flag == true || counter > 0) ;
}
"#;

/// LIVENESS variant: the machine is stuck in A, so `eventually (state == B)`
/// is violated - k-liveness must report a cycle.
const SMT_LIV_SRC: &str = r#"
module smt_liv {
  enum State { A, B }
  initial A

  event E

  transition A on E { next A; }

  prop reach_b : eventually (state == B) ;
}
"#;

/// PASS variant: both properties hold within the bound.
const SMT_PASS_SRC: &str = r#"
module smt_pass {
  enum State { A, B }
  initial A

  event Go(F(x: bit<8>, y: bit<16>, ok: bool))
  event Noop

  var counter: bit<8> init 0
  var flag: bool init false
  var big: bit<16> init 256

  transition A on Go(F(x, y, ok)) where x > 10 && ok {
    next B;
    set counter = counter + x;
    set flag = true;
  }
  transition A on Noop where counter < 4 {
    next A;
    set counter = counter << 2;
    set big = big >> 1;
  }
  transition B on Go(F(x, y, ok)) where !(x == 0) || x <= 3 {
    next A;
    set counter = counter - 1;
    set flag = false;
    set big = big * y;
  }

  prop counter_bounded : always (counter < 256) ;
  prop big_in_range : always (big < 65536) ;
}
"#;

// ---------------------------------------------------------------------------
// z3 resolution + build helpers (mirror smt_bounded_test's - the task file
// pins them locally so that suite is not restructured)
// ---------------------------------------------------------------------------

/// The z3 prefix usable in THIS environment + whether it came from an explicit
/// var (`true`) or pkg-config auto-discovery (`false`). An explicit install is
/// PROBED before being trusted (the host-local RFS_Z3_DIR default cannot load
/// under a nix develop shell's glibc); on probe failure we fall back to the
/// pkg-config tier. All consumers share this one resolution, so both generated
/// backends always link and run the SAME solver (Phase 15 task-2b guarantee).
fn resolved_z3() -> &'static (String, bool) {
    static RESOLVED: std::sync::OnceLock<(String, bool)> = std::sync::OnceLock::new();
    RESOLVED.get_or_init(|| {
        let (z3, explicit) =
            common::toolchain::z3().expect("z3 availability checked at test entry");
        if !explicit || z3_prefix_runs(&z3) {
            return (z3, explicit);
        }
        if let Ok(out) = Command::new("pkg-config")
            .args(["--variable=prefix", "z3"])
            .output()
        {
            if out.status.success() {
                let prefix = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let d = Path::new(&prefix);
                let install_ok = !prefix.is_empty()
                    && (d.join("include").join("z3.h").is_file()
                        || d.join("bin").is_dir()
                        || d.join("lib").is_dir());
                if install_ok && z3_prefix_runs(&prefix) {
                    return (prefix, false);
                }
            }
        }
        (z3, explicit)
    })
}

/// True when a no-op program linked against `prefix`'s libz3 actually RUNS in
/// this environment (exit 0).
fn z3_prefix_runs(prefix: &str) -> bool {
    let dir = root().join("target").join("rfs_ref_mc_smt");
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    let src = dir.join("z3_probe.c");
    std::fs::write(&src, "int main(void){return 0;}\n").expect("write probe source");
    let bin = dir.join("z3_probe");
    let out = Command::new(common::toolchain::gcc())
        .arg("-O1")
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .arg(format!("-L{prefix}/lib"))
        .arg(format!("-L{prefix}/bin"))
        .args(["-lz3", "-lm"])
        .output()
        .expect("run gcc on z3 probe");
    if !out.status.success() {
        return false;
    }
    let existing = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
    let run = Command::new(&bin)
        .env(
            "LD_LIBRARY_PATH",
            format!("{prefix}/lib:{prefix}/bin:{existing}"),
        )
        .output()
        .expect("run z3 probe binary");
    run.status.code() == Some(0)
}

/// z3 compile+link flags from the unified resolver (same rules as
/// smt_bounded_test's `z3_compile_args`).
fn z3_compile_args() -> Vec<String> {
    let (z3, explicit) = resolved_z3().to_owned();
    let prefix_flags = vec![
        format!("-I{z3}/include"),
        format!("-L{z3}/lib"),
        format!("-L{z3}/bin"),
        "-lz3".to_string(),
    ];
    let mut args = if explicit {
        prefix_flags
    } else if let Ok(out) = Command::new("pkg-config")
        .args(["--cflags", "--libs", "z3"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            let pc: Vec<String> = s.split_whitespace().map(str::to_string).collect();
            if !pc.is_empty() {
                pc
            } else {
                prefix_flags
            }
        } else {
            prefix_flags
        }
    } else {
        prefix_flags
    };
    args.push("-lm".to_string());
    args
}

fn compile_c(src: &Path, bin: &Path) {
    let out = Command::new(common::toolchain::gcc())
        .args(["-Wall", "-O2"])
        .arg(src)
        .arg("-o")
        .arg(bin)
        .args(z3_compile_args())
        .output()
        .expect("run gcc on generated C");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "gcc failed on {}:\n{stderr}",
        src.display()
    );
    assert!(
        !stderr.lines().any(|l| l.contains("warning:")),
        "gcc -Wall emitted warnings on {} (generated C must be warning-free):\n{stderr}",
        src.display()
    );
}

/// Scratch cargo project for the generated Rust binaries (offline build from
/// the local registry cache; z3-sys links the resolved prefix).
fn rust_e2e_project(tag: &str) -> PathBuf {
    let dir = root().join("target").join(format!("ref_mc_smt_e2e_{tag}"));
    std::fs::create_dir_all(dir.join("src")).expect("create scratch project");
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"smt_gen\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[dependencies]\nz3 = \"0.21\"\n\n[profile.release]\nopt-level = 2\n",
    )
    .expect("write scratch Cargo.toml");
    dir
}

fn build_rust(project: &Path, src_code: &str) -> PathBuf {
    let src = project.join("src").join("main.rs");
    std::fs::write(&src, src_code).expect("write generated Rust");
    let (z3, explicit) = resolved_z3().to_owned();
    let lib_override = format!("{z3}/bin");
    let mut cmd = Command::new(common::toolchain::cargo());
    cmd.args(["build", "--release", "--offline", "--quiet"]);
    cmd.current_dir(project);
    cmd.env("Z3_SYS_Z3_DIR", &z3);
    cmd.env("Z3_LIBRARY_PATH_OVERRIDE", &lib_override);
    if explicit {
        cmd.env("Z3_NO_PKG_CONFIG", "1");
        cmd.env("Z3_SYS_Z3_VERSION", "5.3.1");
    }
    let out = cmd.output().expect("run cargo in scratch project");
    assert!(
        out.status.success(),
        "cargo build failed on generated Rust:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    project.join("target").join("release").join("smt_gen")
}

fn run_bin(bin: &Path, args: &[&str]) -> (i32, String) {
    let (code, out, _err) = run_bin_full(bin, args);
    (code, out)
}

/// Like `run_bin` but also returns stderr (the omission warnings land there -
/// task 1A pins them byte-for-byte against the ref engine's warning list).
fn run_bin_full(bin: &Path, args: &[&str]) -> (i32, String, String) {
    let (z3, _) = resolved_z3().to_owned();
    let existing = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
    let out = Command::new(bin)
        .args(args)
        .env("LD_LIBRARY_PATH", format!("{z3}/lib:{z3}/bin:{existing}"))
        .output()
        .expect("run generated SMT binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

// ---------------------------------------------------------------------------
// Per-process binary cache + codegen
// ---------------------------------------------------------------------------

static BIN_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, PathBuf>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn cached_binary(key: &str, build: impl FnOnce() -> PathBuf) -> PathBuf {
    // Task 3K: recover from a poisoned mutex instead of cascading. A build-closure
    // panic (e.g. rustc's target-probe dying on a corrupted /dev/null - the
    // 2026-11-23 mid-run re-corruption incident) used to poison this lock and kill
    // every remaining parity test with PoisonError (14 instant failures, 0.11 s).
    // into_inner() degrades that to "rebuild the binary for this one test".
    let mut cache = BIN_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(p) = cache.get(key) {
        return p.clone();
    }
    let p = build();
    cache.insert(key.to_string(), p.clone());
    p
}

/// Generate + compile one backend's SMT binary for a spec (cached per
/// (backend, spec-tag)). The runtime `--bound` flag overrides the baked-in
/// default, so one binary serves every bound under test.
fn smt_binary(backend: &str, src: &str, tag: &str) -> PathBuf {
    cached_binary(&format!("{backend}:{tag}"), || {
        let ir = rfs::parse_source(src).unwrap_or_else(|e| panic!("{tag} must parse: {e}"));
        assert_eq!(ir.modules.len(), 1);
        let backend_impl = rfs::codegen::get_backend(backend)
            .unwrap_or_else(|| panic!("backend {backend} registered"));
        let options = rfs::codegen::BackendOptions {
            mc_mode: rfs::codegen::McMode::SmtBounded,
            mc_smt_bound: 3,
            ..rfs::codegen::BackendOptions::default()
        };
        let code = rfs::codegen::CodegenCommandKind::ModelChecker
            .run(backend_impl, &ir, &options)
            .unwrap_or_else(|e| panic!("smt-bounded codegen {backend} for {tag}: {e:?}"))
            .primary_code()
            .to_string();
        let dir = root()
            .join("target")
            .join(format!("ref_mc_smt_{backend}_{tag}"));
        std::fs::create_dir_all(&dir).expect("create output dir");
        if backend == "c" {
            let src_path = dir.join("main.c");
            std::fs::write(&src_path, &code).expect("write generated C");
            let bin = dir.join("smt_bin");
            compile_c(&src_path, &bin);
            bin
        } else {
            let project = rust_e2e_project(&format!("{backend}_{tag}"));
            build_rust(&project, &code)
        }
    })
}

/// Run ref-mc's in-process SMT executor on a spec source at one bound.
/// `full_properties` mirrors the generated binaries' `--full-properties`
/// flag (task 1A): without it, FULL-class properties are omitted with a
/// per-property warning (returned as the third tuple element).
/// `full_assumptions` is the DISTINCT gate for the FULL assumption class
/// (task 3C); `assumes_arg` is the `--assumes` wire string (`all` / `none` /
/// comma-separated labels).
fn ref_smt(
    src: &str,
    bound: usize,
    full_properties: bool,
    full_assumptions: bool,
    assumes_arg: &str,
) -> (i32, String, Vec<String>) {
    let ir = rfs::parse_source(src).unwrap_or_else(|e| panic!("spec must parse: {e}"));
    assert_eq!(ir.modules.len(), 1);
    let module = &ir.modules[0];
    let out = rfs::mc::ref_mc::run_smt(
        module,
        bound,
        full_properties,
        full_assumptions,
        assumes_arg,
    )
    .unwrap_or_else(|e| panic!("ref-mc smt run failed: {e}"));
    (out.exit_code, out.output, out.warnings)
}

/// The solver versions under test, embedded in every assertion message so a
/// failure names both sides (in-process = what z3-sys linked at rfs build
/// time; generated = the unified resolver's prefix).
fn version_note() -> String {
    format!(
        "[in-process z3 {} | generated binaries: {}]",
        rfs::mc::ref_mc_smt::z3_version(),
        resolved_z3().0
    )
}

// ---------------------------------------------------------------------------
// The parity suite
// ---------------------------------------------------------------------------

/// Multiple bounds: 1 (the minimum - the liveness cycle query is vacuous), 3
/// (the codegen default), and 5 (beyond any violation depth in the family).
const BOUNDS: [usize; 3] = [1, 3, 5];

#[test]
fn ref_smt_vs_generated_fail_spec() {
    // Violated at the INITIAL configuration: every bound >= 1 fails at step 0.
    let note = version_note();
    for &bound in &BOUNDS {
        let (ref_code, ref_out, _warnings) = ref_smt(SMT_FAIL_SRC, bound, false, false, "all");
        assert_eq!(ref_code, 1, "ref exit {note}");
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_FAIL_SRC, "fail");
            let (gen_code, gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

#[test]
fn ref_smt_vs_generated_liveness_spec() {
    // Bound 1: no a<b pair exists -> the cycle query is vacuous -> pass.
    // Bounds >= 2: the stuck-in-A cycle is found -> liveness fail at step 0.
    let note = version_note();
    for &bound in &BOUNDS {
        let (ref_code, ref_out, _warnings) = ref_smt(SMT_LIV_SRC, bound, false, false, "all");
        let expected = if bound == 1 { 0 } else { 1 };
        assert_eq!(ref_code, expected, "ref exit at bound {bound} {note}");
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_LIV_SRC, "liv");
            let (gen_code, gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

#[test]
fn ref_smt_vs_generated_pass_spec() {
    let note = version_note();
    for &bound in &BOUNDS {
        let (ref_code, ref_out, _warnings) = ref_smt(SMT_PASS_SRC, bound, false, false, "all");
        assert_eq!(ref_code, 0, "ref exit at bound {bound} {note}");
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_PASS_SRC, "pass");
            let (gen_code, gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

// Task 5D: a terminal-state spec under smt-bounded. The no-exit state is a
// declared normal end - the alive[] gate classifies it exactly like any trace
// death, so all three SMT engines report PASS WITHIN BOUND (exit 0), matching
// exact mode's PASS complete (no spurious deadlock/failure). (The vacuous-
// liveness-at-terminal-end semantics are pinned separately by the exact-mode
// and both-backend legs; this spec stays output-free so the generated C emit
// table is non-empty and warning-free.)
const SMT_TERMINAL_SRC: &str =
    "module m { enum State { A, T } initial A terminal T event Go transition A on Go { next T; } }";

#[test]
fn task5d_terminal_state_pass_within_bound_all_engines() {
    // Every bound: ref + both generated backends agree on exit 0 and identical
    // stdout (PASS WITHIN BOUND) - the terminal end is not a failure and the
    // pending liveness obligation is vacuous, parity-pinned across all three.
    parity_task1a(SMT_TERMINAL_SRC, "term5d", false, |_| 0);
}

#[test]
fn task6a_cast_assignments_pass_within_bound_all_engines() {
    // Task 6A: explicit-cast assignments (`set low_bits = bit<2>(tick)`) and
    // cast-bearing properties must run on ALL THREE smt-bounded engines with
    // byte-identical output. Before the Cast-arm fix, every engine panicked in
    // z3 (bvand across mismatched widths) on exactly these specs - spec 52 has
    // been latent since task 3L, spec 55 is the new cast-assignment example.
    for name in ["52_explicit_casts.rfs", "55_cast_assignment.rfs"] {
        let src = std::fs::read_to_string(root().join("examples/valid").join(name))
            .unwrap_or_else(|e| panic!("read {name}: {e}"));
        parity_task1a(&src, name, false, |_| 0);
    }
}

#[test]
fn ref_smt_accepts_assumption_and_on_error_specs() {
    // Task 3C: the old shared rejections are gone - specs with assumptions or
    // on_error blocks now run. The pre-3C error strings must not resurface.
    let assume_src = r#"
module smt_ref_cli_assume {
  enum State { A }
  initial A
  event E
  assume a1 : always (true) ;
  transition A on E { next A; }
}
"#;
    let ir = rfs::parse_source(assume_src).expect("parses");
    let out = rfs::mc::ref_mc::run_smt(&ir.modules[0], 3, false, false, "all")
        .expect("assumption specs are accepted now");
    assert_eq!(out.exit_code, 0);
    assert!(!out.output.contains("does not support assumptions"));

    let onerr_src = r#"
module smt_ref_cli_onerr {
  enum State { A }
  initial A
  event E
  transition A on E { next A; }
  on_error { next A; }
}
"#;
    let ir = rfs::parse_source(onerr_src).expect("parses");
    let out = rfs::mc::ref_mc::run_smt(&ir.modules[0], 3, false, false, "all")
        .expect("on_error specs are accepted now");
    assert_eq!(out.exit_code, 0);
    assert!(!out.output.contains("does not support on_error"));
}

// ---------------------------------------------------------------------------
// Task 1A - extended property language: input_is / output_has / next are
// default-class; the FULL class (until, nested temporals) is behind
// --full-properties with per-property omission warnings; renamed event
// parameters encode unconditionally. Every spec below is parity-pinned
// against BOTH generated backends exactly like the family above.
// ---------------------------------------------------------------------------

/// input_is PASS: a Go with ok=false can only be consumed from B (A's guard
/// blocks it), and that transition lands in A - so every sample whose just-
/// taken transition was such a Go is in state A. Wildcard x and literal
/// ok=false exercise constraining field patterns in an input_is atom.
const SMT_II_PASS_SRC: &str = r#"
module smt_ii_pass {
  enum State { A, B }
  initial A

  event Go(F(x: bit<8>, ok: bool))
  event Noop

  var counter: bit<8> init 0

  transition A on Go(F(x, ok)) where ok {
    next B;
    set counter = x;
  }
  transition A on Noop {
    next A;
    set counter = counter + 1;
  }
  transition B on Go(F(x, ok)) {
    next A;
    set counter = counter + 1;
  }

  prop bad_go_lands_in_a : always (input_is(Go(F(_, false))) -> state == A) ;
}
"#;

/// input_is FAIL: in state B a Go (any payload) fires, so the implication is
/// violated at the first such step.
const SMT_II_FAIL_SRC: &str = r#"
module smt_ii_fail {
  enum State { A, B }
  initial A

  event Go

  var counter: bit<8> init 0

  transition A on Go {
    next B;
    set counter = counter + 1;
  }
  transition B on Go {
    next A;
  }

  prop no_go_in_b : always (state == B -> !input_is(Go)) ;
}
"#;

/// output_has PASS: every emitted Ans carries a nonzero value. Emit arguments
/// read OLD values (SEMANTICS 3.2), so `emit Ans(counter)` in A emits the
/// pre-assignment counter (init 1); B emits Ans(counter + 1) = 6. Unit event,
/// no guards: every transition is always enabled, so the unrolled path is
/// fully forced (no solver freedom in the witness tail).
const SMT_OH_PASS_SRC: &str = r#"
module smt_oh_pass {
  enum State { A, B }
  initial A

  event Req
  output Ans(Value(y: bit<8>))

  var counter: bit<8> init 1

  transition A on Req {
    next B;
    set counter = 5;
    emit Ans(Value(counter));
  }
  transition B on Req {
    next A;
    emit Ans(Value(counter + 1));
  }

  prop no_zero_ans : always (!output_has(Ans(Value(0)))) ;
}
"#;

/// output_has FAIL: the first Req consumed in A emits `Ans(counter)` with the
/// OLD counter (0) - a literal-argument output_has atom catches it. Unit
/// event, no guards: the path is fully forced after the violation too.
const SMT_OH_FAIL_SRC: &str = r#"
module smt_oh_fail {
  enum State { A, B }
  initial A

  event Req
  output Ans(Value(y: bit<8>))

  var counter: bit<8> init 0

  transition A on Req {
    next B;
    set counter = 5;
    emit Ans(Value(counter));
  }
  transition B on Req {
    next A;
    emit Ans(Value(counter + 1));
  }

  prop no_zero_ans : always (!output_has(Ans(Value(0)))) ;
}
"#;

/// next PASS - the boundary-skip negative control. The machine only visits
/// A/B, so `next (state == A || state == B)` holds at every evaluable anchor
/// (0..k-2). Anchor k-1 would evaluate state(k) - a GHOST constant outside
/// the unrolling that the solver could set to C (or an out-of-range value);
/// only the next-depth clip keeps this spec green. Three states make the
/// ghost detectable (STATE_BITS >= 2).
const SMT_NEXT_PASS_SRC: &str = r#"
module smt_next_pass {
  enum State { A, B, C }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop state_valid_next : always (next (state == A || state == B)) ;
}
"#;

/// next FAIL: counter(1) = 1 != 0, so the anchor-0 evaluation already fails.
const SMT_NEXT_FAIL_SRC: &str = r#"
module smt_next_fail {
  enum State { A, B }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop counter_zero_next : always (next (counter == 0)) ;
}
"#;

/// Task 8C value_at(prev) PASS - the sample-0 vacuity pin. The counter grows by
/// one every Tick, so at every sample s >= 1 the pre-step value is strictly
/// smaller: `value_at(prev, counter) < counter` holds. At sample 0 there is no
/// previous sample, so the anchor is DROPPED (not checked against a saturating
/// read). This spec stays green at every bound ONLY because anchor 0 is dropped:
/// if it were checked with prev saturating to the initial value (counter = 0),
/// `0 < 0` would false-fail. A broken prev that read the CURRENT value instead
/// would also fail (`counter < counter`).
const SMT_VA_PASS_SRC: &str = r#"
module smt_va_pass {
  enum State { A, B }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop prev_strictly_smaller : always (value_at(prev, counter) < counter) ;
}
"#;

/// Task 8C value_at(prev) FAIL - the pre-step read is real. The counter grows
/// by one every Tick, so at sample s >= 1 `value_at(prev, counter)` (the value
/// at s-1) differs from `counter` (the value at s): the equality fails at the
/// first checked anchor (sample 1). A broken prev that read the CURRENT value
/// would make this PASS - so only a correct pre-step reference yields the
/// pinned violation.
const SMT_VA_FAIL_SRC: &str = r#"
module smt_va_fail {
  enum State { A, B }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop prev_equals_now : always (value_at(prev, counter) == counter) ;
}
"#;

/// Task 8C value_at(now) identity - `value_at(now, e)` is the bare expression
/// `e` (a symmetry no-op). This fails exactly like `always (counter == 0)`
/// would: true at sample 0, false from sample 1 on. A broken `now` that
/// returned a constant or errored would change this verdict.
const SMT_VA_NOW_SRC: &str = r#"
module smt_va_now {
  enum State { A, B }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop now_is_bare : always (value_at(now, counter) == 0) ;
}
"#;

/// Task 8C next(prev(e)) - the prev under a next is NOT vacuous at the top-level
/// anchor: `next` moves the check to sample s+1 and `prev` reads back to sample
/// s, so it compares counter(s) against counter(s+1). The counter grows by one
/// every Tick, so the equality FAILS at the first checked anchor. Two things are
/// pinned: (a) a broken prev that read the CURRENT (post-next) value would check
/// counter(s+1) == counter(s+1) and PASS - so only a correct pre-step reference
/// yields the violation; (b) the prev is under a next, so it is SHIFTED (not
/// unshifted at the anchor) and anchor 0 is NOT dropped - has_prev stays false.
/// next_depth clipping drops the sole anchor at bound 1, so it fails from bound 2.
const SMT_VA_NEXT_PREV_SRC: &str = r#"
module smt_va_next_prev {
  enum State { A, B }
  initial A

  event Tick

  var counter: bit<8> init 0

  transition A on Tick {
    next B;
    set counter = counter + 1;
  }
  transition B on Tick {
    next A;
    set counter = counter + 1;
  }

  prop prev_under_next : always (next (value_at(prev, counter) == counter)) ;
}
"#;

/// Renamed event parameter: the pattern `Reply(R(rk))` renames declared field
/// `rkey` to binding `rk`; the guard `rk == key` must resolve through the
/// alias. A green FAIL pin proves it: if the alias were broken, codegen would
/// die with "unknown identifier 'rk'" (correction 1a's failure mode), and if
/// the guard silently matched nothing, key would never grow and the property
/// would PASS - so only a correct alias yields this pinned violation.
const SMT_RENAME_SRC: &str = r#"
module smt_rename {
  enum State { A, B }
  initial A

  event Reply(R(rkey: bit<8>))

  var key: bit<8> init 0

  transition A on Reply(R(rk)) where rk == key {
    next B;
    set key = key + 1;
  }
  transition B on Reply(R(_)) {
    next A;
    set key = key + 1;
  }

  prop key_bounded : always (key < 3) ;
}
"#;

/// Top-level bounded_eventually is DEFAULT class (no flag needed): the
/// machine reaches B at step 1, inside the window.
const SMT_BE_PASS_SRC: &str = r#"
module smt_be_pass {
  enum State { A, B }
  initial A

  event Tick

  transition A on Tick { next B; }
  transition B on Tick { next B; }

  prop reach_b : bounded_eventually[3] (state == B) ;
}
"#;

/// Top-level bounded_eventually FAIL: B is never reached, so the one-shot
/// obligation is violated at its deadline (step N-1 = 2).
const SMT_BE_FAIL_SRC: &str = r#"
module smt_be_fail {
  enum State { A, B }
  initial A

  event Tick

  transition A on Tick { next A; }

  prop reach_b : bounded_eventually[3] (state == B) ;
}
"#;

// ---------------------------------------------------------------------------
// Task 3A - trace-death soundness controls (D1 next / D2 bounded_eventually).
// Each NEGATIVE control is a spec that FALSE-FAILED before the liveness gate:
// the path dies (an unhandled input freezes the config) before the temporal
// obligation's deadline, so exact mode would leave it weak/vacuous. After 3A
// they PASS. Each POSITIVE control is its alive-path twin: the same obligation
// on a path that survives to the deadline and genuinely misses the target - it
// must STILL FAIL (the gate masks nothing).
// ---------------------------------------------------------------------------

/// D1 negative: `next` body checked at a successor the path never reaches. A
/// consumes Go into B (x=true); B handles NO input, so any step-1 input is
/// unhandled and freezes sample 2 (alive[2]=false). Before 3A the body
/// x(2)==false was checked against the frozen artifact -> false FAIL; after 3A
/// the next-obligation is vacuous (NOT alive[2]) -> PASS at every bound.
const SMT_D1_NEXT_DEATH_SRC: &str = r#"
module d1_next_death {
  enum State { A, B }
  initial A

  event Go

  var x: bool init false

  transition A on Go { next B; set x = true; }
  # B handles no input: every step-1 input is unhandled (frozen self-loop).

  prop p : always (input_is(Go) -> next (x == false)) ;
}
"#;

/// D1 positive: the alive-path twin. B now handles Go (self-loop), so sample 2
/// is a REAL successor with x still true - a genuine violation of next(x==false)
/// at anchor 1. Must FAIL for bound >= 2 (anchor 1 needs k >= 2).
const SMT_D1_NEXT_ALIVE_SRC: &str = r#"
module d1_next_alive {
  enum State { A, B }
  initial A

  event Go

  var x: bool init false

  transition A on Go { next B; set x = true; }
  transition B on Go { next B; }

  prop p : always (input_is(Go) -> next (x == false)) ;
}
"#;

/// D2 negative: a top-level bounded_eventually[3] whose deadline (sample 2) is
/// past path death. No transition handles any input, so the path dies at sample
/// 1 (alive[1]=false). Before 3A the disjunction was evaluated over the frozen
/// tail -> false FAIL; after 3A the violation requires alive[2] (false) -> PASS.
const SMT_D2_BE_DEATH_SRC: &str = r#"
module d2_be_death {
  enum State { A, B }
  initial A

  event Kill
  # No transition handles Kill: the path dies at sample 1.

  prop p : bounded_eventually[3] (state == B) ;
}
"#;

/// D2 positive: the alive-path twin. A Tick self-loop keeps the path alive to
/// the deadline, but B is never reached - a genuine bounded_eventually[3]
/// violation. Must FAIL for bound >= 3 (the deadline sample 2 needs k >= 3).
const SMT_D2_BE_ALIVE_SRC: &str = r#"
module d2_be_alive {
  enum State { A, B }
  initial A

  event Tick

  transition A on Tick { next A; }

  prop p : bounded_eventually[3] (state == B) ;
}
"#;

/// FULL class (until): without --full-properties the until property is
/// OMITTED (pinned warning + properties_omitted=1 suffix) while the default
/// property is still checked; with the flag the expansion runs and passes.
const SMT_UNTIL_PASS_SRC: &str = r#"
module smt_until_pass {
  enum State { A, B }
  initial A

  event Tick

  transition A on Tick { next B; }
  transition B on Tick { next B; }

  prop a_until_b : (state == A) until (state == B) ;
  prop states_ok : always (state == A || state == B) ;
}
"#;

/// FULL class (until) FAIL: the machine cycles A/C forever - `state == A`
/// fails at every C step and `state == B` never holds, so the weak until is
/// false on the infinite path (cycle witness, length 2). Checked only WITH
/// --full-properties; without it the spec passes with the omission suffix.
const SMT_UNTIL_FAIL_SRC: &str = r#"
module smt_until_fail {
  enum State { A, B, C }
  initial A

  event Tick

  transition A on Tick { next C; }
  transition C on Tick { next A; }

  prop a_until_b : (state == A) until (state == B) ;
}
"#;

/// The pinned per-property omission warning (task 1A contract).
fn omit_warning(name: &str) -> String {
    format!(
        "warning: smt-bounded mode omits property '{name}' by default - it uses bounded_eventually/until/nested temporal operators, which greatly affect solver time/memory at large bounds (O(k*N) formula growth). Pass --full-properties to include it."
    )
}

/// Parity helper for the task-1A family: ref vs both generated backends at
/// every bound, full stdout byte-compare + exit code. `full` selects the
/// --full-properties contract on all three surfaces; `expect_exit` is
/// per-bound (a violation deeper than the bound leaves the spec passing -
/// bounded mode is incomplete by construction).
fn parity_task1a(src: &str, tag: &str, full: bool, expect_exit: impl Fn(usize) -> i32) {
    let note = version_note();
    for &bound in &BOUNDS {
        let (ref_code, ref_out, _warnings) = ref_smt(src, bound, full, false, "all");
        assert_eq!(
            ref_code,
            expect_exit(bound),
            "ref exit at bound {bound} {note}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, src, tag);
            let bound_s = bound.to_string();
            let args: Vec<&str> = if full {
                vec!["--bound", &bound_s, "--full-properties"]
            } else {
                vec!["--bound", &bound_s]
            };
            let (gen_code, gen_out) = run_bin(&bin, &args);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} (full={full}) {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} (full={full}) {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Task 8D.4: five-surface parity helpers. The four verdict surfaces (exact ref
// + the three SMT engines) agree on PASS/FAIL; the generated exact test
// monitors (both backends) prove the per-test monitor codegen renders the
// trigger forms and is backend-parity.
// ---------------------------------------------------------------------------

/// Task 8D.8: guarded exact-ref run - the state-space-explosion regression
/// guards (the first of the five surfaces). Every value_at(trigger/trigger_prev,
/// ...) parity test routes its exact-ref leg through here so an over-encoding
/// regression fails fast instead of hanging for an hour (the pre-fix bit<8>
/// demo OOMed at ~71 min):
/// (a) STATE-COUNT CAP - `max_states` bounds the BFS; hitting it yields
///     UnknownStateLimit instead of a completeness claim. Pass-complete callers
///     additionally assert the reported count stays below a soft cap a generous
///     multiple above the measured post-fix count, so even a completed run that
///     inflates the space is caught.
/// (b) WALL-CLOCK TIMEOUT - `timeout_sec` kills the run between levels; a hit
///     yields UnknownStateLimit with `timeout_secs` recorded.
fn exact_ref_guarded(src: &str, max_states: usize, timeout_sec: u64) -> rfs::mc::ref_mc::RefResult {
    let ir = rfs::parse_source(src).unwrap_or_else(|e| panic!("spec must parse: {e}"));
    assert_eq!(ir.modules.len(), 1);
    let cfg = rfs::mc::ref_mc::RefConfig {
        max_states,
        timeout_sec,
        ..rfs::mc::ref_mc::RefConfig::default()
    };
    rfs::mc::ref_mc::run(&ir.modules[0], &cfg)
        .unwrap_or_else(|e| panic!("exact ref run failed: {e}"))
}

/// Task 8D.8: assert a guarded run is pass-complete and its state count stays
/// below the soft cap (a generous multiple above the measured post-fix count -
/// legitimate growth allowed, a 2^w over-encoding caught).
fn assert_pass_complete_capped(out: &rfs::mc::ref_mc::RefResult, soft_cap: usize, note: &str) {
    assert_eq!(
        out.status,
        rfs::codegen::mc_concepts::ExactStatus::PassComplete,
        "{note}: exact ref must be pass-complete (got {:?}, timeout_secs={:?}) - a \n\
         state-space explosion regression hits the cap or the wall-clock guard",
        out.status,
        out.timeout_secs
    );
    assert!(
        out.states <= soft_cap,
        "{note}: state count {} exceeds the soft cap {soft_cap} - over-encoding \n\
         regression (the measured post-fix count is a small fraction of the cap)",
        out.states
    );
}

/// Per-process cache of generated exact test-monitor binaries, keyed by
/// (backend, tag). The test command emits a single file with a #[cfg(test)]
/// module (Rust) or a header/source pair + test source (C); each is compiled to
/// a standalone harness executable and run.
static TESTMON_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, PathBuf>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn testmon_binary(backend: &str, src: &str, tag: &str) -> PathBuf {
    let mut cache = TESTMON_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(p) = cache.get(&format!("{backend}:{tag}")) {
        return p.clone();
    }
    let ir = rfs::parse_source(src).unwrap_or_else(|e| panic!("{tag} must parse: {e}"));
    assert_eq!(ir.modules.len(), 1);
    let backend_impl = rfs::codegen::get_backend(backend)
        .unwrap_or_else(|| panic!("backend {backend} registered"));
    let options = rfs::codegen::BackendOptions {
        steps: 4,
        ..rfs::codegen::BackendOptions::default()
    };
    let out = rfs::codegen::CodegenCommandKind::UnitTests
        .run(backend_impl, &ir, &options)
        .unwrap_or_else(|e| panic!("exact test-monitor codegen {backend} for {tag}: {e:?}"));
    let dir = root()
        .join("target")
        .join(format!("ref_mc_smt_testmon_{backend}_{tag}"));
    std::fs::create_dir_all(&dir).expect("create output dir");
    let bin = dir.join("testmon_bin");
    if backend == "c" {
        // The C test artifact references the fsm header - build via object+link
        // (the standalone default header name; no custom reference names).
        let fh = dir.join("rfs_fsm.h");
        let fc = dir.join("rfs_fsm.c");
        let tc = dir.join("main.c");
        std::fs::write(
            &fh,
            out.fsm_header
                .as_deref()
                .expect("c test fills the fsm-header slot"),
        )
        .expect("write fsm header");
        std::fs::write(
            &fc,
            out.fsm_code
                .as_deref()
                .expect("c test fills the fsm-code slot"),
        )
        .expect("write fsm source");
        std::fs::write(&tc, out.primary_code()).expect("write test source");
        common::prod_driver::compile_c_object(&fc, &dir.join("rfs_fsm.o"), &dir);
        common::prod_driver::compile_c_object(&tc, &dir.join("testmon.o"), &dir);
        let linked = std::process::Command::new(common::toolchain::gcc())
            .arg(dir.join("rfs_fsm.o"))
            .arg(dir.join("testmon.o"))
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("link test-monitor objects");
        assert!(
            linked.status.success(),
            "link of c test-monitor objects failed:\n{}",
            String::from_utf8_lossy(&linked.stderr)
        );
    } else {
        // The Rust test artifact references the fsm via include! - give it a
        // per-tag fsm file so parallel tags do not collide on rfs_fsm.rs.
        let mut code = out.primary_code().to_string();
        if let Some(fsm) = out.fsm_code.as_deref() {
            let fsm_name = format!("{tag}_testmon_fsm.rs");
            std::fs::write(dir.join(&fsm_name), fsm).expect("write fsm file");
            code = code.replace(
                "include!(\"rfs_fsm.rs\")",
                &format!("include!(\"{fsm_name}\")"),
            );
        }
        let srcp = dir.join("main.rs");
        std::fs::write(&srcp, code).expect("write test source");
        let o = std::process::Command::new(common::toolchain::rustc())
            .args(["--edition", "2021", "--test"])
            .arg(&srcp)
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("run rustc on generated test monitor");
        assert!(
            o.status.success(),
            "rustc failed on generated Rust test monitor:\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    cache.insert(format!("{backend}:{tag}"), bin.clone());
    bin
}

/// Parse the per-test outcomes from a generated test-monitor run's stdout as
/// (name, passed) pairs. Rust (libtest) prints `test tests::<name> ... ok|FAILED`;
/// C prints `PASS <name>` / `FAIL <name>`. Both reduce to the same sorted set of
/// (name, passed) - the backend-parity unit. A FAIL spec with an IMMEDIATE
/// violation (body false from sample 0) makes every step record a violation, so
/// `positive_sequence_runs` fails in BOTH backends - parity is agreement, not
/// "both pass".
fn parse_testmon_outcomes(stdout: &str, backend: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = stdout
        .lines()
        .filter_map(|l| {
            if backend == "c" {
                if let Some(n) = l.strip_prefix("PASS ") {
                    Some((n.trim().to_string(), true))
                } else if let Some(n) = l.strip_prefix("FAIL ") {
                    Some((n.trim().to_string(), false))
                } else {
                    None
                }
            } else {
                // `test tests::<name> ... ok` / `... FAILED`
                let rest = l.strip_prefix("test tests::")?;
                let mut parts = rest.split_whitespace();
                let name = parts.next()?.to_string();
                let passed = rest.contains("... ok");
                Some((name, passed))
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The random-trace coverage line - the one stdout artifact directly comparable
/// across backends (both print `random_trace seed=... steps=... ok=... ...`).
fn testmon_coverage_line(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|l| {
        let i = l.find("random_trace seed=")?;
        Some(l[i..].to_string())
    })
}

/// Five-surface leg 5: generate + compile + run BOTH backends' exact test
/// monitors for a spec and assert BACKEND PARITY - the exit codes agree, the
/// per-test outcomes (name, passed) are identical, and the random-trace coverage
/// line is byte-identical. This proves the trigger forms render in the per-test
/// monitor structs (the core of 8D.4) and that Rust/C agree on every planned
/// test - whatever the verdict. A FAIL spec with an immediate violation fails
/// `positive_sequence_runs` in BOTH backends (parity), not just one.
fn testmon_parity(src: &str, tag: &str) {
    let mut outs: Vec<(String, i32, String)> = Vec::new();
    for backend in ["rust", "c"] {
        let bin = testmon_binary(backend, src, tag);
        let r = std::process::Command::new(&bin)
            .output()
            .unwrap_or_else(|e| panic!("run {backend} test monitor: {e}"));
        let code = r.status.code().unwrap_or(-1);
        let stdout = String::from_utf8_lossy(&r.stdout).into_owned();
        outs.push((backend.to_string(), code, stdout));
    }
    let (rb, rc, rout) = &outs[0];
    let (cb, cc, cout) = &outs[1];
    // Compare success/failure, NOT the raw code: a failing Rust test panics
    // (exit 101) while a failing C test returns cleanly (exit 1) - the same
    // backend convention difference backend_parity_test accommodates.
    assert_eq!(
        *rc == 0,
        *cc == 0,
        "{tag}: pass/fail must match across backends (rust={rc} c={cc})\n[rust]\n{rout}\n[c]\n{cout}"
    );
    let r_outcomes = parse_testmon_outcomes(rout, rb);
    let c_outcomes = parse_testmon_outcomes(cout, cb);
    assert!(
        !r_outcomes.is_empty(),
        "rust test monitor produced no per-test lines"
    );
    assert_eq!(
        r_outcomes, c_outcomes,
        "{tag}: per-test outcomes must be identical across backends\n[rust]\n{:?}\n[c]\n{:?}",
        r_outcomes, c_outcomes
    );
    // The random-trace line: Rust prints it only under --nocapture (libtest
    // captures stdout otherwise), so re-run just that test; C prints it
    // unconditionally.
    let rt_name = r_outcomes
        .iter()
        .find(|t| t.0.starts_with("random_trace_seed"))
        .expect("random-trace test missing from the plan")
        .0
        .clone();
    let rbin = testmon_binary("rust", src, tag);
    let rt = std::process::Command::new(&rbin)
        .args(["--exact", &format!("tests::{rt_name}"), "--nocapture"])
        .output()
        .expect("run rust random-trace test");
    let r_cov = testmon_coverage_line(&String::from_utf8_lossy(&rt.stdout))
        .unwrap_or_else(|| "rust coverage line missing".into());
    let c_cov = testmon_coverage_line(cout).unwrap_or_else(|| "c coverage line missing".into());
    assert_eq!(
        r_cov, c_cov,
        "{tag}: random-trace coverage lines must be byte-identical"
    );
}

#[test]
fn task1a_input_is_pass_and_fail() {
    parity_task1a(SMT_II_PASS_SRC, "ii_pass", false, |_| 0);
    // Reaching B needs step 1; a Go consumed IN B lands at sample >= 2.
    // The violation lands at sample 1 (the first ok-Go consumed in A).
    parity_task1a(SMT_II_FAIL_SRC, "ii_fail", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
}

#[test]
fn task1a_output_has_pass_and_fail() {
    parity_task1a(SMT_OH_PASS_SRC, "oh_pass", false, |_| 0);
    // The zero-ans emit lands at sample 1 (the first Req consumed in A).
    parity_task1a(SMT_OH_FAIL_SRC, "oh_fail", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
}

#[test]
fn task1a_next_pass_boundary_skip_and_fail() {
    // The PASS spec is the negative control: it stays green at every bound
    // ONLY because anchor k-1 is clipped (ghost state(k) would fail).
    parity_task1a(SMT_NEXT_PASS_SRC, "next_pass", false, |_| 0);
    // Anchor 0 exists only for k >= 2; counter(1) = 1 != 0 fails it.
    parity_task1a(SMT_NEXT_FAIL_SRC, "next_fail", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
}

/// Task 8C: value_at(prev) five-surface parity - the sample-0 vacuity pin.
/// PASS at every bound (anchor 0 dropped; a saturating or current-value prev
/// would false-fail, see SMT_VA_PASS_SRC).
#[test]
fn task8c_value_at_prev_pass_vacuity() {
    parity_task1a(SMT_VA_PASS_SRC, "va_pass", false, |_| 0);
}

/// Task 8C: value_at(prev) FAIL - the pre-step read is real (the equality
/// fails at the first checked anchor). Bound 1 has only sample 0 (anchor 0 is
/// vacuous for prev), so it passes; from bound 2 on, anchor 1 is checked and
/// counter(0) != counter(1) fails. All five surfaces must agree.
#[test]
fn task8c_value_at_prev_fail() {
    parity_task1a(SMT_VA_FAIL_SRC, "va_fail", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
}

/// Task 8C: value_at(now) is the bare expression - fails exactly like
/// `always (counter == 0)` would (true at sample 0, false from sample 1; bound
/// 1 has only sample 0, so it passes there).
#[test]
fn task8c_value_at_now_identity() {
    parity_task1a(
        SMT_VA_NOW_SRC,
        "va_now",
        false,
        |b| if b >= 2 { 1 } else { 0 },
    );
}

/// Task 8C: next(prev(e)) - the prev under a next is shifted (not unshifted at
/// the anchor), so anchor 0 is NOT dropped and the pre-step read is real:
/// counter(s) != counter(s+1) fails from bound 2 (next_depth clipping drops the
/// sole anchor at bound 1). A current-value prev would PASS - so only a correct
/// pre-step reference yields this pinned violation.
#[test]
fn task8c_next_prev_identity() {
    parity_task1a(SMT_VA_NEXT_PREV_SRC, "va_next_prev", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
}

// ---------------------------------------------------------------------------
// Task 8D: value_at(trigger / trigger_prev, expr) - FIVE-SURFACE parity pins
// (8D.4). Every pin asserts all five surfaces agree: exact ref (in-process
// BFS), smt-bounded ref (in-process), generated Rust SMT, generated C SMT,
// and the generated rust/c exact test monitors (backend-parity). PASS outputs
// byte-compare across the SMT surfaces; FAILs assert exit parity + the pinned
// summary fragment (witness payloads are solver-model-dependent).
// ---------------------------------------------------------------------------

/// The demo correlation (PASS): an input Evt(x) obliges a later input Evt2(y)
/// with y == x + counter-at-trigger. The machine stores the trigger-time
/// counter (trig_counter) and accepts ONLY the correctly-correlated Evt2 in
/// Armed - any other input deadlocks, making the BE obligation unconfirmable
/// (weak at trace death, task 3A) rather than a violation. counter advances at
/// the Evt2 step (post-step), so value_at(trigger, counter) reads the TRIGGER
/// sample's value, not the current one - a now/post-step read would false-fail.
const SMT_TRIG_PASS_SRC: &str = r#"
module smt_trig_pass {
  enum State { Idle, Armed }
  initial Idle

  event Evt(V(x: bit<8>))
  event Evt2(W(y: bit<8>))

  var counter: bit<8> init 5
  var trig_counter: bit<8> init 0
  var pending_x: bit<8> init 0

  transition Idle on Evt(V(x)) {
    next Armed;
    set trig_counter = counter;
    set pending_x = x;
  }
  transition Armed on Evt2(W(y)) where y == pending_x + trig_counter {
    next Idle;
    set counter = counter + 1;
  }

  prop correlate : always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter))) ;
}
"#;

/// The FAIL twin (stale-counter defect): the trigger stores trig_counter = 0
/// instead of the live counter, so the machine accepts Evt2(y = x) but the
/// property demands y == x + counter-at-trigger (= x + 5). The body never holds
/// in the window -> a genuine violation once Evt can fire (bound >= 2).
const SMT_TRIG_FAIL_SRC: &str = r#"
module smt_trig_fail {
  enum State { Idle, Armed }
  initial Idle

  event Evt(V(x: bit<8>))
  event Evt2(W(y: bit<8>))

  var counter: bit<8> init 5
  var trig_counter: bit<8> init 0
  var pending_x: bit<8> init 0

  transition Idle on Evt(V(x)) {
    next Armed;
    set trig_counter = 0;
    set pending_x = x;
  }
  transition Armed on Evt2(W(y)) where y == pending_x + trig_counter {
    next Idle;
    set counter = counter + 1;
  }

  prop correlate : always (input_is(Evt(V(x))) -> bounded_eventually[3](input_is(Evt2(W(y))) && y == x + value_at(trigger, counter))) ;
}
"#;

/// The trigger_prev vacuity pin: the antecedent `state == Start` holds ONLY at
/// sample 0 (the machine leaves Start permanently after the first Tick). The
/// single obligation instance is triggered at sample 0, whose body references
/// trigger_prev - no pre-trigger sample exists, so the instance is VACUOUSLY
/// SATISFIED. A saturating or current-value trigger_prev would read counter(0)
/// = 7 != 100 and false-fail; only the vacuity rule yields PASS at every bound.
/// (The antecedent is state-based, NOT `counter == 7`: a counter-based
/// antecedent re-holds after the bit<8> wraps mod 256 back to 7, triggering a
/// later instance with a REAL trigger_prev read - a genuine deep violation the
/// bounded SMT surfaces cannot see but the complete exact ref can. State-based
/// keeps the antecedent sample-0-only on every path, so all five surfaces agree.)
const SMT_TRIGPREV_VACUOUS_SRC: &str = r#"
module smt_trigprev_vac {
  enum State { Start, Run }
  initial Start

  event Tick

  var counter: bit<8> init 7

  transition Start on Tick {
    next Run;
  }
  transition Run on Tick {
    next Run;
    set counter = counter + 1;
  }

  prop p : always (state == Start -> bounded_eventually[3](value_at(trigger_prev, counter) == 100)) ;
}
"#;

/// trigger-at-0 is WELL-DEFINED (reads the initial configuration), unlike
/// trigger_prev-at-0 (vacuous). A top-level one-shot BE has trigger = sample 0;
/// value_at(trigger, counter) reads counter(0) = 7. The ==7 body holds at the
/// trigger sample -> PASS.
const SMT_TRIG_AT0_PASS_SRC: &str = r#"
module smt_trig_at0_pass {
  enum State { Idle }
  initial Idle

  event Tick

  var counter: bit<8> init 7

  transition Idle on Tick {
    next Idle;
    set counter = counter + 1;
  }

  prop p : bounded_eventually[2](value_at(trigger, counter) == 7) ;
}
"#;

/// The FAIL twin: the same one-shot BE demands value_at(trigger, counter) == 8,
/// but the trigger sample (0) has counter = 7. If trigger-at-0 were wrongly
/// treated as vacuous this would PASS; reading the initial config exactly makes
/// it FAIL at every bound (the body never holds in [0, 2]).
const SMT_TRIG_AT0_FAIL_SRC: &str = r#"
module smt_trig_at0_fail {
  enum State { Idle }
  initial Idle

  event Tick

  var counter: bit<8> init 7

  transition Idle on Tick {
    next Idle;
    set counter = counter + 1;
  }

  prop p : bounded_eventually[2](value_at(trigger, counter) == 8) ;
}
"#;

/// The one-shot trigger_prev skip pin: a TOP-LEVEL one-shot BE whose body
/// references trigger_prev. Its single instance is triggered at sample 0, which
/// has no pre-trigger sample - the whole property is VACUOUSLY SATISFIED and
/// the check site skips it entirely (no solver call). Without the skip the body
/// would evaluate at anchor 0 against the neutral value (0 != 100) and false-
/// FAIL; only the skip yields PASS at every bound.
const SMT_TRIGPREV_ONESHOT_SRC: &str = r#"
module smt_trigprev_oneshot {
  enum State { Idle }
  initial Idle

  event Tick

  var counter: bit<8> init 7

  transition Idle on Tick {
    next Idle;
    set counter = counter + 1;
  }

  prop p : bounded_eventually[2](value_at(trigger_prev, counter) == 100) ;
}
"#;

/// Composition: value_at(prev, ...) and value_at(trigger, ...) coexist in one
/// obligation body. counter is constant, so at the body sample one step after
/// the trigger, prev (body-relative, task 8C) reads the same value as trigger
/// (the trigger sample) - they agree. Pins that the 8D trigger machinery does
/// not disturb 8C's prev semantics inside bodies.
const SMT_PREV_TRIG_COMPOSE_SRC: &str = r#"
module smt_prev_trig_compose {
  enum State { Idle, Armed }
  initial Idle

  event Evt(V(x: bit<8>))
  event Tick

  var counter: bit<8> init 9

  transition Idle on Evt(V(x)) {
    next Armed;
  }
  transition Armed on Tick {
    next Idle;
  }

  prop p : always (input_is(Evt(V(x))) -> bounded_eventually[2](value_at(trigger, counter) == value_at(prev, counter))) ;
}
"#;

/// Persistent consequent (PASS): `always (input_is(E(V(x))) -> always(
/// value_at(trigger, counter) == 9))`. E's step sets counter to 9, so the
/// ACTIVATION SAMPLE's post-step configuration has counter = 9; Tick then
/// advances it, but at every later sample the body must still read the snapshot
/// (9), not the current value - a now-read would false-fail from the next step
/// on. Five-surface: exact ref pass-complete, SMT surfaces PASS, generated test
/// monitors backend-parity.
const SMT_TRIG_PERSIST_PASS_SRC: &str = r#"
module smt_trig_persist_pass {
  enum State { A }
  initial A

  event E(V(x: bit<8>))
  event Tick

  var counter: bit<8> init 5

  transition A on E(V(_)) {
    next A;
    set counter = 9;
  }
  transition A on Tick {
    next A;
    set counter = counter + 1;
  }

  prop p : always (input_is(E(V(x))) -> always(value_at(trigger, counter) == 9)) ;
}
"#;

/// The persistent-consequent FAIL twin: the body demands value_at(trigger,
/// counter) == 8, but the activation sample has counter = 9 - so the body fails
/// at the trigger (activation) sample itself. A now-read would also fail, but
/// for a different reason (it would read the advancing counter); the snapshot
/// read fails immediately and deterministically.
const SMT_TRIG_PERSIST_FAIL_SRC: &str = r#"
module smt_trig_persist_fail {
  enum State { A }
  initial A

  event E(V(x: bit<8>))
  event Tick

  var counter: bit<8> init 5

  transition A on E(V(_)) {
    next A;
    set counter = 9;
  }
  transition A on Tick {
    next A;
    set counter = counter + 1;
  }

  prop p : always (input_is(E(V(x))) -> always(value_at(trigger, counter) == 8)) ;
}
"#;

#[test]
fn task8d_trigger_pass_full() {
    // The trigger-time correlation holds at every bound. FULL class (an
    // always-implication with a BE consequent) - checked via --full-properties
    // on all three SMT surfaces, so the pass is genuine, not an omission.
    // Five-surface (8D.4): the exact ref agrees, and the generated exact test
    // monitors (both backends) render the trigger snapshot + are backend-parity.
    // The body's `input_is(Evt2(W(y))) && y == x + value_at(trigger, counter)`
    // is a bind-bearing fused signal - this pin also exercises the C fused-path
    // trig setup (the 8C fused-correction shape).
    // Task 8D.8: the trig_prev over-encoding is fixed, so the exact-ref leg runs
    // to FULL pass-complete at bit<8> (measured: 131073 states, ~17 min in-process
    // debug; pre-fix this OOMed at ~71 min). Guards calibrated from that
    // measurement: hard cap 1M states (~7.6x), soft cap 500k (~3.8x), wall-clock
    // 2000s (~2x the measured run, well under the pre-fix OOM) - a re-introduced
    // over-encoding fails on one of them in minutes, not after an hour.
    // Phase 19 task 9: this is a SOUNDNESS proof (the trigger-snapshot encoding
    // does not inflate the state space), not a regression test - it runs only at
    // T3 / phase close-out / the scheduled full run, where RFS_RUN_FULL_SMT=1 is
    // set (scripts/full_matrix.sh exports it). Unset -> skip with this note
    // (skip-never-fail, the availability-gated pattern); the bounded twin
    // task8d_trigger_pass_bounded keeps in-tier coverage of the same spec.
    if std::env::var("RFS_RUN_FULL_SMT").ok().as_deref() != Some("1") {
        eprintln!("note: RFS_RUN_FULL_SMT unset - task8d_trigger_pass_full skipped (the ~990 s pass-complete soundness leg runs at T3 / close-out / the scheduled full run, where scripts/full_matrix.sh sets RFS_RUN_FULL_SMT=1)");
        return;
    }
    let out = exact_ref_guarded(SMT_TRIG_PASS_SRC, 1_000_000, 2000);
    assert_pass_complete_capped(&out, 500_000, "trig_pass");
    parity_task1a(SMT_TRIG_PASS_SRC, "trig_pass", true, |_| 0);
    testmon_parity(SMT_TRIG_PASS_SRC, "trig_pass");
}

#[test]
fn task8d_trigger_pass_bounded() {
    // Phase 19 task 9: the in-tier twin of task8d_trigger_pass_full. The
    // bounded SMT surfaces (all three engines at bounds [1,3,5] via
    // --full-properties) + the generated exact test monitors (both backends)
    // keep in-tier coverage of the trigger-snapshot encoding on this spec.
    // The exact-ref pass-complete leg is NOT duplicated here: the measured
    // post-fix graph is 131073 states, which closes under ANY sub-500k cap -
    // so a capped exact-ref run explores the whole graph regardless of the cap
    // (measured 2026-12-15: 200k soft cap -> pass-complete in 942 s, not
    // seconds). Exploration cost scales with state count, not with the cap;
    // the soundness proof therefore lives solely in task8d_trigger_pass_full
    // (T3 / close-out / scheduled run, RFS_RUN_FULL_SMT=1).
    parity_task1a(SMT_TRIG_PASS_SRC, "trig_pass", true, |_| 0);
    testmon_parity(SMT_TRIG_PASS_SRC, "trig_pass");
}

#[test]
fn task8d_trigger_fail_stale_counter() {
    // The stale-counter defect: Evt fires at the earliest at sample 1, and its
    // window [1, 4) only fits the horizon from bound 4 on (at k=3 the anchored
    // obligation is PENDING - window exceeds horizon - so no violation). From
    // bound 4 the body never holds in the window -> a genuine violation.
    // FULL class - the check runs under --full-properties (without it the
    // property is omitted and the spec would pass vacuously).
    //
    // The Evt payload x is unconstrained by the violation (it fails for every
    // x), so the solver's witness model is NOT unique across the in-process and
    // generated z3 builds - a full stdout byte-compare would spuriously fail on
    // the trace. Compare exit code + the pinned violation summary instead (the
    // same convention as the task-8B flagship correlation FAIL).
    let note = version_note();
    for &bound in &BOUNDS {
        let expect_exit = if bound >= 4 { 1 } else { 0 };
        let (ref_code, ref_out, _warnings) = ref_smt(SMT_TRIG_FAIL_SRC, bound, true, false, "all");
        assert_eq!(ref_code, expect_exit, "ref exit at bound {bound} {note}");
        if expect_exit == 1 {
            assert!(
                ref_out.contains("reason=property-violation label=correlate"),
                "pinned FAIL summary missing at bound {bound} {note}:\n{ref_out}"
            );
        }
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_TRIG_FAIL_SRC, "trig_fail");
            let (gen_code, _gen_out) =
                run_bin(&bin, &["--bound", &bound.to_string(), "--full-properties"]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
        }
    }
    // Five-surface (8D.4): exact ref FAILs with the pinned label, and the
    // generated exact test monitors (both backends) render the trigger snapshot
    // + are backend-parity. Task 8D.8: guarded run - the violation is found at
    // depth ~4, long before any explosion; the guards are uniform regression
    // protection.
    let out = exact_ref_guarded(SMT_TRIG_FAIL_SRC, 1_000_000, 300);
    assert_eq!(
        out.status,
        rfs::codegen::mc_concepts::ExactStatus::Fail,
        "exact ref must FAIL the stale-counter defect"
    );
    assert_eq!(
        out.fail.as_ref().map(|f| f.1.clone()),
        Some("correlate".to_string()),
        "pinned exact-ref FAIL label"
    );
    testmon_parity(SMT_TRIG_FAIL_SRC, "trig_fail");
}

#[test]
fn task8d_trigger_prev_vacuous_at_0() {
    // The only instance is triggered at sample 0 with a trigger_prev body -
    // vacuously satisfied, so PASS at every bound (a saturating read would
    // false-fail). FULL class - checked via --full-properties so the pass is
    // the vacuity rule firing, not an omission.
    // Five-surface (8D.4): exact ref is pass-complete (the vacuity gate fires)
    // and the generated exact test monitors are backend-parity. Task 8D.8:
    // guarded run (measured post-fix space ~257 states; soft cap 10k ~40x).
    let out = exact_ref_guarded(SMT_TRIGPREV_VACUOUS_SRC, 1_000_000, 300);
    assert_pass_complete_capped(&out, 10_000, "trigprev_vac");
    parity_task1a(SMT_TRIGPREV_VACUOUS_SRC, "trigprev_vac", true, |_| 0);
    testmon_parity(SMT_TRIGPREV_VACUOUS_SRC, "trigprev_vac");
}

#[test]
fn task8d_trigger_at_0_well_defined() {
    // trigger-at-0 reads the initial configuration (counter = 7): ==7 PASSes,
    // ==8 FAILs at every bound. Together they pin that trigger-at-0 is
    // well-defined (not vacuous like trigger_prev-at-0).
    // The one-shot window is 2: at bound 1 it exceeds the horizon (pending ->
    // PASS), from bound 2 on the full window is checked and ==8 never holds.
    // Five-surface (8D.4): exact ref agrees on both twins (pass-complete /
    // fail) and the generated exact test monitors are backend-parity.
    // Task 8D.8: guarded runs (measured post-fix space ~256 states each;
    // soft cap 10k).
    let out = exact_ref_guarded(SMT_TRIG_AT0_PASS_SRC, 1_000_000, 300);
    assert_pass_complete_capped(&out, 10_000, "trig_at0_pass");
    let out = exact_ref_guarded(SMT_TRIG_AT0_FAIL_SRC, 1_000_000, 300);
    assert_eq!(
        out.status,
        rfs::codegen::mc_concepts::ExactStatus::Fail,
        "trigger-at-0 ==8 must FAIL (well-defined, not vacuous)"
    );
    parity_task1a(SMT_TRIG_AT0_PASS_SRC, "trig_at0_pass", false, |_| 0);
    parity_task1a(SMT_TRIG_AT0_FAIL_SRC, "trig_at0_fail", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    testmon_parity(SMT_TRIG_AT0_PASS_SRC, "trig_at0_pass");
    testmon_parity(SMT_TRIG_AT0_FAIL_SRC, "trig_at0_fail");
}

#[test]
fn task8d_trigger_prev_oneshot_skipped() {
    // A top-level one-shot BE with a trigger_prev body is vacuously satisfied
    // (triggered at sample 0, no pre-trigger sample) - the check site skips it
    // entirely, so PASS at every bound. DEFAULT class (no --full-properties).
    // Five-surface (8D.4): exact ref is pass-complete and the generated exact
    // test monitors are backend-parity. Task 8D.8: guarded run (measured
    // post-fix space ~256 states; soft cap 10k).
    let out = exact_ref_guarded(SMT_TRIGPREV_ONESHOT_SRC, 1_000_000, 300);
    assert_pass_complete_capped(&out, 10_000, "trigprev_oneshot");
    parity_task1a(SMT_TRIGPREV_ONESHOT_SRC, "trigprev_oneshot", false, |_| 0);
    testmon_parity(SMT_TRIGPREV_ONESHOT_SRC, "trigprev_oneshot");
}

#[test]
fn task8d_prev_trigger_compose() {
    // prev and trigger coexist in one body and agree (constant counter) - PASS
    // at every bound. Confirms the 8D machinery leaves 8C's prev semantics
    // intact inside obligation bodies. FULL class - checked via
    // --full-properties so the pass is genuine, not an omission.
    // Five-surface (8D.4): exact ref is pass-complete and the generated exact
    // test monitors are backend-parity. Task 8D.8: guarded run (the counter is
    // constant, so the space is ~2 states; soft cap 10k).
    let out = exact_ref_guarded(SMT_PREV_TRIG_COMPOSE_SRC, 1_000_000, 300);
    assert_pass_complete_capped(&out, 10_000, "prev_trig_compose");
    parity_task1a(SMT_PREV_TRIG_COMPOSE_SRC, "prev_trig_compose", true, |_| 0);
    testmon_parity(SMT_PREV_TRIG_COMPOSE_SRC, "prev_trig_compose");
}

#[test]
fn task8d_persistent_consequent() {
    // Item 5: the persistent always-consequent reads the ACTIVATION sample's
    // post-step configuration at every later sample. PASS twin (==9): exact ref
    // is pass-complete, the SMT surfaces PASS under --full-properties, and the
    // generated exact test monitors are backend-parity. Task 8D.8: guarded run
    // (measured post-fix space ~257 states; soft cap 10k).
    let out = exact_ref_guarded(SMT_TRIG_PERSIST_PASS_SRC, 1_000_000, 300);
    assert_pass_complete_capped(&out, 10_000, "trig_persist_pass");
    parity_task1a(SMT_TRIG_PERSIST_PASS_SRC, "trig_persist_pass", true, |_| 0);
    testmon_parity(SMT_TRIG_PERSIST_PASS_SRC, "trig_persist_pass");

    // FAIL twin (==8): the activation sample has counter = 9, so the body fails
    // at the trigger (activation) sample itself. Exact ref FAILs with the pinned
    // label + step; the SMT surfaces agree on exit parity + the summary fragment
    // (E cannot fire at sample 0, so bound 1 is still pending -> PASS; from
    // bound 2 on the activation is reachable and the body never holds).
    // Task 8D.8: guarded run.
    let out = exact_ref_guarded(SMT_TRIG_PERSIST_FAIL_SRC, 1_000_000, 300);
    assert_eq!(
        out.status,
        rfs::codegen::mc_concepts::ExactStatus::Fail,
        "persistent consequent ==8 must FAIL at the activation sample"
    );
    assert_eq!(
        out.fail.as_ref().map(|f| (f.1.clone(), f.2)),
        Some(("p".to_string(), 1)),
        "pinned exact-ref FAIL (label, step)"
    );
    let note = version_note();
    for &bound in &BOUNDS {
        let expect_exit = if bound >= 2 { 1 } else { 0 };
        let (ref_code, ref_out, _warnings) =
            ref_smt(SMT_TRIG_PERSIST_FAIL_SRC, bound, true, false, "all");
        assert_eq!(ref_code, expect_exit, "ref exit at bound {bound} {note}");
        if expect_exit == 1 {
            assert!(
                ref_out.contains("reason=property-violation label=p"),
                "pinned FAIL summary missing at bound {bound} {note}:\n{ref_out}"
            );
        }
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_TRIG_PERSIST_FAIL_SRC, "trig_persist_fail");
            let (gen_code, _gen_out) =
                run_bin(&bin, &["--bound", &bound.to_string(), "--full-properties"]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
        }
    }
    testmon_parity(SMT_TRIG_PERSIST_FAIL_SRC, "trig_persist_fail");
}

/// Provider-gating proof: a trigger-FREE spec's generated exact test monitor
/// output carries NO trig snapshot fields (the per-node `n{id}_trig_*` / `n{id}_
/// trig_prev_*` fields are emitted only for provider nodes whose body uses a
/// trigger designator). This is the byte-identity guarantee at the codegen level
/// - a trigger-free generation is unchanged by 8D.4.
#[test]
fn task8d_trigger_free_generation_has_no_trig_fields() {
    // A plain always-safety spec with no value_at(trigger, ...) anywhere.
    const TRIG_FREE_SRC: &str = r#"
module trig_free {
  enum State { A, B }
  initial A
  event Go
  var flag: bool init false
  transition A on Go { next B; set flag = true; }
  transition B on Go { next A; set flag = false; }
  prop safe : always (state == A || state == B) ;
}
"#;
    for backend in ["rust", "c"] {
        let ir = rfs::parse_source(TRIG_FREE_SRC).unwrap();
        let b = rfs::codegen::get_backend(backend).unwrap();
        let options = rfs::codegen::BackendOptions {
            steps: 4,
            ..rfs::codegen::BackendOptions::default()
        };
        let out = rfs::codegen::CodegenCommandKind::UnitTests
            .run(b, &ir, &options)
            .unwrap_or_else(|e| panic!("{backend} codegen: {e:?}"));
        let all = format!(
            "{}\n{}",
            out.primary_code(),
            out.fsm_code.as_deref().unwrap_or("")
        );
        assert!(
            !all.contains("_trig_state") && !all.contains("_trig_prev_"),
            "{backend}: a trigger-free generation must emit no trig snapshot fields\n{all}"
        );
    }
}

#[test]
fn task1a_renamed_event_parameter() {
    // key grows by one per matching Reply; reaching 3 needs three increments,
    // i.e. bound >= 4 - so bounds 1 and 3 pass and bound 5 fails (the pinned
    // violation proves the alias resolved: a broken guard would never grow
    // key, an unresolvable binding would die at codegen).
    let note = version_note();
    for &bound in &BOUNDS {
        let expect_exit = if bound >= 4 { 1 } else { 0 };
        let (ref_code, ref_out, _warnings) = ref_smt(SMT_RENAME_SRC, bound, false, false, "all");
        assert_eq!(ref_code, expect_exit, "ref exit at bound {bound} {note}");
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_RENAME_SRC, "rename");
            let (gen_code, gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

#[test]
fn task1a_top_level_bounded_eventually_default_class() {
    parity_task1a(SMT_BE_PASS_SRC, "be_pass", false, |_| 0);
    // The window [0,3) exceeds the horizon for k < 3: pending, no claim.
    parity_task1a(SMT_BE_FAIL_SRC, "be_fail", false, |b| {
        if b >= 3 {
            1
        } else {
            0
        }
    });
}

#[test]
fn task3a_trace_death_negative_and_positive_controls() {
    // D1: the next-obligation is weak at trace death. The death variant PASSES
    // at every bound (before 3A it false-failed on the frozen successor); the
    // alive twin still FAILS for bound >= 2 (a genuine violation is not masked).
    parity_task1a(SMT_D1_NEXT_DEATH_SRC, "d1_next_death", false, |_| 0);
    parity_task1a(SMT_D1_NEXT_ALIVE_SRC, "d1_next_alive", false, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    // D2: a top-level bounded_eventually is unconfirmable past path death. The
    // death variant PASSES at every bound (before 3A it false-failed over the
    // frozen tail); the alive twin still FAILS for bound >= 3 (the deadline is
    // reached and B is genuinely never entered).
    parity_task1a(SMT_D2_BE_DEATH_SRC, "d2_be_death", false, |_| 0);
    parity_task1a(SMT_D2_BE_ALIVE_SRC, "d2_be_alive", false, |b| {
        if b >= 3 {
            1
        } else {
            0
        }
    });
}

#[test]
fn task1a_full_class_omission_and_flag() {
    let note = version_note();
    for &bound in &BOUNDS {
        // WITHOUT the flag: the until property is omitted with the pinned
        // warning; the default property is still checked; the summary line
        // carries properties_omitted=1.
        for (src, tag, expect_exit) in [
            (SMT_UNTIL_PASS_SRC, "until_pass", 0),
            (SMT_UNTIL_FAIL_SRC, "until_fail", 0),
        ] {
            let (ref_code, ref_out, warnings) = ref_smt(src, bound, false, false, "all");
            assert_eq!(ref_code, expect_exit, "ref exit at bound {bound} {note}");
            assert_eq!(
                warnings,
                vec![omit_warning("a_until_b")],
                "ref omission warning at bound {bound} {note}"
            );
            assert!(
                ref_out.contains(&format!(
                    "model-check summary: status=pass-within-bound mode=smt-bounded bound={bound} properties_omitted=1"
                )),
                "missing omission suffix in ref output at bound {bound}:\n{ref_out}"
            );
            for backend in ["rust", "c"] {
                let bin = smt_binary(backend, src, tag);
                let (gen_code, gen_out, gen_err) =
                    run_bin_full(&bin, &["--bound", &bound.to_string()]);
                assert_eq!(
                    ref_code, gen_code,
                    "{backend} exit mismatch at bound {bound} {note}"
                );
                assert_eq!(
                    ref_out, gen_out,
                    "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
                );
                assert_eq!(
                    gen_err,
                    format!("{}\n", omit_warning("a_until_b")),
                    "{backend} stderr (omission warning) mismatch at bound {bound} {note}"
                );
            }
        }
        // WITH the flag: no warnings, no suffix; the expansion runs and its
        // verdict is pinned (pass spec passes, fail spec fails on the cycle -
        // except at bound 1 where no a<b pair exists and the cycle query is
        // vacuous, mirroring the liveness family's pin).
        for (src, tag) in [
            (SMT_UNTIL_PASS_SRC, "until_pass"),
            (SMT_UNTIL_FAIL_SRC, "until_fail"),
        ] {
            let expect_exit = match (src == SMT_UNTIL_FAIL_SRC, bound) {
                (true, 1) => 0, // vacuous cycle query at bound 1
                (true, _) => 1,
                (false, _) => 0,
            };
            let (ref_code, ref_out, warnings) = ref_smt(src, bound, true, false, "all");
            assert_eq!(
                ref_code, expect_exit,
                "ref exit at bound {bound} (full) {note}"
            );
            assert!(
                warnings.is_empty(),
                "no warnings with the flag: {warnings:?}"
            );
            assert!(
                !ref_out.contains("properties_omitted"),
                "no omission suffix with the flag:\n{ref_out}"
            );
            for backend in ["rust", "c"] {
                let bin = smt_binary(backend, src, tag);
                let (gen_code, gen_out, gen_err) =
                    run_bin_full(&bin, &["--bound", &bound.to_string(), "--full-properties"]);
                assert_eq!(
                    ref_code, gen_code,
                    "{backend} exit mismatch at bound {bound} (full) {note}"
                );
                assert_eq!(
                    ref_out, gen_out,
                    "{backend} stdout mismatch at bound {bound} (full) {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
                );
                assert_eq!(gen_err, "", "{backend} stderr must be empty (full)");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Task 3C - on_error blocks (D4) + assumptions (D3): the new contract,
// parity-pinned against BOTH generated backends exactly like the family above.
// ---------------------------------------------------------------------------

/// Parity helper for task 3C: ref vs both generated backends at every bound,
/// with the full-properties / full-assumptions flags and the --assumes
/// selection threaded through. Byte-identical stdout is asserted.
fn parity_task3c(
    src: &str,
    tag: &str,
    full_props: bool,
    full_assumes: bool,
    assumes: &str,
    expect_exit: impl Fn(usize) -> i32,
) {
    let note = version_note();
    for &bound in &BOUNDS {
        let (ref_code, ref_out, _warnings) = ref_smt(src, bound, full_props, full_assumes, assumes);
        assert_eq!(
            ref_code,
            expect_exit(bound),
            "ref exit at bound {bound} (full_props={full_props} full_assumes={full_assumes} assumes={assumes}) {note}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, src, tag);
            let bound_s = bound.to_string();
            let mut args: Vec<&str> = vec!["--bound", &bound_s];
            if full_props {
                args.push("--full-properties");
            }
            if full_assumes {
                args.push("--full-assumptions");
            }
            if assumes != "all" {
                args.push("--assumes");
                args.push(assumes);
            }
            let (gen_code, gen_out) = run_bin(&bin, &args);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} (full_props={full_props} full_assumes={full_assumes} assumes={assumes}) {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} (full_props={full_props} full_assumes={full_assumes} assumes={assumes}) {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

/// (a) on_error PASS variant: the single unhandled input takes the fallback
/// to Safe at every step; the property holds because the fallback IS the
/// only successor. Deterministic PASS at every bound.
const SMT_OE_PASS_SRC: &str = r#"
module smt_oe_pass {
  enum State { A, Safe }
  initial A
  event Weird
  prop weird_lands_safe : always (input_is(Weird) -> next (state == Safe)) ;
  on_error { next Safe; }
}
"#;

/// (a) on_error FAIL variant: the fallback leads to the violation. Single
/// input class -> every step consumes Weird -> the violation is at sample 1
/// for every bound >= 2 (deterministic). The witness trace must carry the
/// [on_error] marker on the fallback step.
const SMT_OE_FAIL_SRC: &str = r#"
module smt_oe_fail {
  enum State { A, Safe }
  initial A
  event Weird
  prop never_safe : always (state != Safe) ;
  on_error { next Safe; }
}
"#;

/// (b) Cheap-assumption pruning: Bad sets x, the property forbids x > 0, the
/// assumption prunes Bad. WITH the assumption: PASS (no input survives
/// pruning - the path dies after the initial sample). WITH --assumes none:
/// FAIL (Bad is available and violates).
/// Bad is the ONLY event, so without the assumption every step consumes it
/// and x becomes 1 at sample 1 - the violation step is deterministic (sample
/// 1), keeping ref/generated stdout byte-identical. WITH the assumption no
/// input survives pruning: the path dies after the initial sample and the
/// property holds vacuously on the only alive sample.
const SMT_ASSUME_PRUNE_SRC: &str = r#"
module smt_assume_prune {
  enum State { A }
  initial A
  event Bad
  var x: bit<8> init 0
  transition A on Bad { next A; set x = 1; }
  prop x_zero : always (x == 0) ;
  assume no_bad : always (!input_is(Bad)) ;
}
"#;

/// The assumption-free TWIN of SMT_ASSUME_PRUNE_SRC: `--assumes none` on the
/// original must reproduce this spec's verdict byte-for-byte.
const SMT_ASSUME_PRUNE_NOASSUME_SRC: &str = r#"
module smt_assume_prune {
  enum State { A }
  initial A
  event Bad
  var x: bit<8> init 0
  transition A on Bad { next A; set x = 1; }
  prop x_zero : always (x == 0) ;
}
"#;

/// (c-FAIL) The assumed input ITSELF leads to a violation: the assumption
/// forces Tick at every input-consuming step (`next(input_is(Tick))` - the
/// `next` shifts the obligation off sample 0, where no input has been
/// consumed yet and a bare `input_is` would be statically false), so x
/// increments forever and `x < 3` fails at sample 3. Deterministic for bound
/// >= 4.
const SMT_ASSUME_FAIL_SRC: &str = r#"
module smt_assume_fail {
  enum State { A }
  initial A
  event Tick
  var x: bit<8> init 0
  transition A on Tick { next A; set x = x + 1; }
  prop x_bounded : always (x < 3) ;
  assume tick_ok : always (next(input_is(Tick))) ;
}
"#;

/// (d/e) Expensive assumption: nested temporal -> FULL class. WITHOUT
/// --full-assumptions it is omitted (warning + assumptions_omitted=1) and the
/// relaxed spec FAILs (NonTick x4 drives c to 4 at sample 4 - bound >= 5).
/// WITH the flag the assumption is asserted and the spec PASSES (c <= 3).
const SMT_ASSUME_FULL_SRC: &str = r#"
module smt_assume_full {
  enum State { A }
  initial A
  event Tick
  event NonTick
  var c: bit<8> init 0
  transition A on Tick { next A; set c = 0; }
  transition A on NonTick { next A; set c = c + 1; }
  prop bounded_counter : always (c < 4) ;
  assume tick_soon : always (bounded_eventually[3] (input_is(Tick))) ;
}
"#;

#[test]
fn task3c_on_error_pass_and_fail() {
    // PASS variant: the fallback is taken at every step and the property holds.
    parity_task3c(SMT_OE_PASS_SRC, "oe_pass", false, false, "all", |_| 0);
    // FAIL variant: deterministic step-1 violation for bound >= 2; the CE must
    // show the [on_error] marker on the fallback step.
    let note = version_note();
    parity_task3c(SMT_OE_FAIL_SRC, "oe_fail", false, false, "all", |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    for &bound in &BOUNDS {
        if bound < 2 {
            continue;
        }
        let (_code, out, _w) = ref_smt(SMT_OE_FAIL_SRC, bound, false, false, "all");
        assert!(
            out.contains("reason=property-violation label=never_safe step=1"),
            "pinned on_error FAIL summary missing at bound {bound} {note}:\n{out}"
        );
        assert!(
            out.contains("[on_error]"),
            "the witness trace must mark the fallback step at bound {bound} {note}:\n{out}"
        );
    }
}

#[test]
fn task3c_assumption_pruning() {
    // WITH the cheap assumption: Bad is pruned, x stays 0 -> PASS.
    parity_task3c(
        SMT_ASSUME_PRUNE_SRC,
        "assume_prune",
        false,
        false,
        "all",
        |_| 0,
    );
    // WITH --assumes none: Bad is available -> FAIL once the Bad step's
    // effect (x = 1) lands inside the checked horizon - bound 1 only sees
    // the initial sample, so it still passes. The violation step is
    // solver-chosen, so pin the reason/label, not the step.
    let note = version_note();
    parity_task3c(
        SMT_ASSUME_PRUNE_SRC,
        "assume_prune_none",
        false,
        false,
        "none",
        |b| {
            if b >= 2 {
                1
            } else {
                0
            }
        },
    );
    for &bound in &BOUNDS {
        let (_code, out, _w) = ref_smt(SMT_ASSUME_PRUNE_SRC, bound, false, false, "none");
        if bound >= 2 {
            assert!(
                out.contains("reason=property-violation label=x_zero"),
                "pinned pruned-assumption FAIL summary missing at bound {bound} {note}:\n{out}"
            );
        }
    }
    // --assumes none reproduces the assumption-free TWIN byte-for-byte (ref AND
    // both generated backends).
    for &bound in &BOUNDS {
        let (_c1, out_none, _w1) = ref_smt(SMT_ASSUME_PRUNE_SRC, bound, false, false, "none");
        let (_c2, out_twin, _w2) =
            ref_smt(SMT_ASSUME_PRUNE_NOASSUME_SRC, bound, false, false, "all");
        assert_eq!(out_none, out_twin, "ref: --assumes none must equal the twin at bound {bound} {note}\n--- none ---\n{out_none}\n--- twin ---\n{out_twin}");
        for backend in ["rust", "c"] {
            let bin_none = smt_binary(backend, SMT_ASSUME_PRUNE_SRC, "assume_prune_none");
            let bin_twin = smt_binary(backend, SMT_ASSUME_PRUNE_NOASSUME_SRC, "assume_prune_twin");
            let bound_s = bound.to_string();
            let (g1, o1) = run_bin(&bin_none, &["--bound", &bound_s, "--assumes", "none"]);
            let (g2, o2) = run_bin(&bin_twin, &["--bound", &bound_s]);
            assert_eq!(
                g1, g2,
                "{backend}: --assumes none exit must equal the twin at bound {bound}"
            );
            assert_eq!(o1, o2, "{backend}: --assumes none stdout must equal the twin at bound {bound}\n--- none ---\n{o1}\n--- twin ---\n{o2}");
        }
    }
}

#[test]
fn task3c_assumed_input_still_fails() {
    // The assumption is satisfied (every input IS Tick) but the assumed input
    // itself drives x past the bound: deterministic FAIL at sample 3 for
    // bound >= 4.
    parity_task3c(
        SMT_ASSUME_FAIL_SRC,
        "assume_fail",
        false,
        false,
        "all",
        |b| {
            if b >= 4 {
                1
            } else {
                0
            }
        },
    );
}

#[test]
fn task3c_expensive_assumption_omission_and_flag() {
    let note = version_note();
    // WITHOUT --full-assumptions: the nested-temporal assumption is omitted
    // (warning + assumptions_omitted=1) and the relaxed spec FAILs at bound >= 5.
    parity_task3c(
        SMT_ASSUME_FULL_SRC,
        "assume_full_off",
        false,
        false,
        "all",
        |b| {
            if b >= 5 {
                1
            } else {
                0
            }
        },
    );
    for &bound in &BOUNDS {
        let (_code, out, warnings) = ref_smt(SMT_ASSUME_FULL_SRC, bound, false, false, "all");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("omits assumption 'tick_soon' by default")),
            "pinned omission warning missing at bound {bound} {note}:\n{warnings:?}"
        );
        assert!(
            out.contains("assumptions_omitted=1"),
            "pinned assumptions_omitted suffix missing at bound {bound} {note}:\n{out}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_ASSUME_FULL_SRC, "assume_full_off");
            let (gen_code, gen_out, gen_err) = run_bin_full(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                gen_code,
                if bound >= 5 { 1 } else { 0 },
                "{backend} exit at bound {bound} (omitted) {note}"
            );
            assert!(
                gen_err.contains("omits assumption 'tick_soon' by default"),
                "{backend} stderr must carry the omission warning:\n{gen_err}"
            );
            assert!(
                gen_out.contains("assumptions_omitted=1"),
                "{backend} summary must carry the suffix:\n{gen_out}"
            );
        }
    }
    // WITH --full-assumptions: the assumption is asserted, c stays <= 3 -> PASS
    // at every bound, no warning, no suffix.
    parity_task3c(
        SMT_ASSUME_FULL_SRC,
        "assume_full_on",
        false,
        true,
        "all",
        |_| 0,
    );
    for &bound in &BOUNDS {
        let (_code, out, warnings) = ref_smt(SMT_ASSUME_FULL_SRC, bound, false, true, "all");
        assert!(
            warnings.is_empty(),
            "no warning with the flag:\n{warnings:?}"
        );
        assert!(
            !out.contains("assumptions_omitted"),
            "no omission suffix with the flag:\n{out}"
        );
    }
}

// ---------------------------------------------------------------------------
// Phase 18 task 3D - enum index encodings + multi-variant wildcards
// ---------------------------------------------------------------------------
// Every encoding is a bijection between an enum value and its
// declaration-order index in bit<ceil_log2(N)> (faithful to exact mode), so
// the pins below assert BOTH the verdict parity (ref vs both generated
// backends, byte-for-byte at every bound) AND that witness traces render the
// variant NAME, not the raw index.

/// (a-FAIL) Enum-typed var: ToGreen is the only input and its guard holds at
/// the initial sample (color=Red), so color becomes Green at sample 1 - the
/// violation step is deterministic (step 1, bound >= 2). The CE must print
/// `color=Green`, not `color=1`.
const SMT_ENUM_VAR_FAIL_SRC: &str = r#"
module smt_enum_var_fail {
  enum State { A }
  initial A
  enum Color { Red, Green, Blue }
  var color: Color init Color::Red
  event ToGreen
  transition A on ToGreen where color != Color::Green {
    next A;
    set color = Color::Green;
  }
  prop never_green : always (color != Color::Green) ;
}
"#;

/// (a-PASS) The var only ever holds Red or Green - Blue is unreachable.
const SMT_ENUM_VAR_PASS_SRC: &str = r#"
module smt_enum_var_pass {
  enum State { A }
  initial A
  enum Color { Red, Green, Blue }
  var color: Color init Color::Red
  event ToGreen
  transition A on ToGreen where color != Color::Green {
    next A;
    set color = Color::Green;
  }
  prop not_blue : always (color != Color::Blue) ;
}
"#;

/// (b-FAIL) Enum-typed concrete payload field: the guard admits only c=Blue
/// and Go is the ONLY transition, so keeping the path alive REQUIRES
/// consuming Go(G(c=Blue)) at step 0 - color becomes Blue at sample 1,
/// deterministic step 1 for bound >= 2. The CE must print the field by name
/// (`Go_G(c=Blue)`) and the var it flows into (`color=Blue`). Noop stays as a
/// second class (it has no transition - consuming it kills the path) so the
/// trace carries the event column.
const SMT_ENUM_FIELD_FAIL_SRC: &str = r#"
module smt_enum_field_fail {
  enum State { A }
  initial A
  enum Color { Red, Green, Blue }
  event Go(G(c: Color))
  event Noop
  var color: Color init Color::Red
  transition A on Go(G(c)) where c == Color::Blue {
    next A;
    set color = c;
  }
  prop never_blue : always (color != Color::Blue) ;
}
"#;

/// (b-PASS) The guard admits only c=Red - Blue never enters the system.
const SMT_ENUM_FIELD_PASS_SRC: &str = r#"
module smt_enum_field_pass {
  enum State { A }
  initial A
  enum Color { Red, Green, Blue }
  event Go(G(c: Color))
  event Noop
  var color: Color init Color::Red
  transition A on Go(G(c)) where c == Color::Red {
    next A;
    set color = c;
  }
  transition A on Noop { next A; }
  prop never_blue : always (color != Color::Blue) ;
}
"#;

/// (c-FAIL) Multi-variant wildcard: the bare `on Msg` pattern at A fires on
/// ANY of the group's variants and moves to B; at B only Good is accepted.
/// The property forbids consuming Bad - the ONLY way to violate is Bad at
/// step 0 (later, B accepts no Bad and Good-only keeps the path alive without
/// violating), so the violation is deterministic: sample 1, bound >= 2. The
/// CE carries `event=Msg_Bad()`.
const SMT_WILDCARD_FAIL_SRC: &str = r#"
module smt_wildcard_fail {
  enum State { A, B }
  initial A
  event Msg(Good)
  event Msg(Bad)
  transition A on Msg { next B; }
  transition B on Msg(Good) { next B; }
  prop bad_never_consumed : always (!input_is(Msg(Bad))) ;
}
"#;

/// (c-PASS) The wildcard's soundness pin: at every live sample EXACTLY ONE of
/// the group's variants came in, so the two input_is atoms are never true at
/// once. Before the per-arm `ev_i == ci` conjunct (task 3D), both arms were
/// driven by the same fires[t] and this spec FALSE-FAILED - the wildcard made
/// input_is(Msg(Ping)) hold while the consumed input was Msg(Pong).
const SMT_WILDCARD_PASS_SRC: &str = r#"
module smt_wildcard_pass {
  enum State { A }
  initial A
  event Msg(Ping)
  event Msg(Pong)
  transition A on Msg { next A; }
  prop not_both : always (!(input_is(Msg(Ping)) && input_is(Msg(Pong)))) ;
}
"#;

/// (d-FAIL, output side) Enum path in a property: the transition emits
/// Painted(P(Color::Green)) and sets color to the same literal; the pattern
/// demands Color::Red. Tick is the only input and fires at step 0, so the
/// mismatch lands at sample 1 - deterministic step 1 for bound >= 2 (single
/// class: fully forced trace). The verdict pins the output_has enum-index
/// constraint (a wrong index on either side would flip it); the CE prints
/// `color=Green` - the enum-literal assignment encoded as an index constant.
const SMT_ENUM_OUT_FAIL_SRC: &str = r#"
module smt_enum_out_fail {
  enum State { A }
  initial A
  enum Color { Red, Green }
  output Painted(P(c: Color))
  var color: Color init Color::Red
  event Tick
  transition A on Tick {
    next A;
    set color = Color::Green;
    emit Painted(P(Color::Green));
  }
  prop only_red : always (input_is(Tick) -> output_has(Painted(P(Color::Red)))) ;
}
"#;

/// (d-PASS, output side) The same machine, pattern demanding the variant that
/// is actually emitted - the enum-index constraint matches on both sides.
const SMT_ENUM_OUT_PASS_SRC: &str = r#"
module smt_enum_out_pass {
  enum State { A }
  initial A
  enum Color { Red, Green }
  output Painted(P(c: Color))
  var color: Color init Color::Red
  event Tick
  transition A on Tick {
    next A;
    set color = Color::Green;
    emit Painted(P(Color::Green));
  }
  prop only_green : always (input_is(Tick) -> output_has(Painted(P(Color::Green)))) ;
}
"#;

/// (d-FAIL, input side) Enum-variant input pattern: the guard admits only
/// c=Green and Go is the ONLY transition, so the machine is FORCED to consume
/// Go(G(c=Green)) at step 0 - the pattern matches at sample 1 and the
/// property is violated there, deterministic for bound >= 2. This pins the
/// enum-index constraint in the input_is arm: if the pattern's Color::Green
/// did not encode as the same index the field carries, the atom would never
/// match and the spec would false-PASS.
const SMT_ENUM_IN_FAIL_SRC: &str = r#"
module smt_enum_in_fail {
  enum State { A }
  initial A
  enum Color { Red, Green }
  event Go(G(c: Color))
  event Noop
  transition A on Go(G(c)) where c == Color::Green { next A; }
  prop never_green_in : always (!input_is(Go(G(Color::Green)))) ;
}
"#;

/// (d-PASS, input side) The guard admits only c=Red - the Green pattern is
/// never matched.
const SMT_ENUM_IN_PASS_SRC: &str = r#"
module smt_enum_in_pass {
  enum State { A }
  initial A
  enum Color { Red, Green }
  event Go(G(c: Color))
  event Noop
  transition A on Go(G(c)) where c == Color::Red { next A; }
  transition A on Noop { next A; }
  prop never_green_in : always (!input_is(Go(G(Color::Green)))) ;
}
"#;

/// Task 3D parity driver: ref in-process vs BOTH generated backends, full
/// stdout byte-comparison + exit code at every listed bound (the specs carry
/// no assumptions and no FULL-class properties, so no flags are needed).
fn parity_task3d(src: &str, tag: &str, bounds: &[usize], expect_exit: impl Fn(usize) -> i32) {
    let note = version_note();
    for &bound in bounds {
        let (ref_code, ref_out, _warnings) = ref_smt(src, bound, false, false, "all");
        assert_eq!(
            ref_code,
            expect_exit(bound),
            "ref exit at bound {bound} {note}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, src, tag);
            let (gen_code, gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
            assert_eq!(
                ref_out, gen_out,
                "{backend} stdout mismatch at bound {bound} {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
            );
        }
    }
}

/// Exit-code-only parity at bounds where the witness trace carries FREE
/// variables (multi-class FAIL specs: after the path dies, the unconstrained
/// ev/fld vars take solver-version-dependent values - the VERDICT stays
/// deterministic, the trace bytes do not). Byte-parity is pinned at the
/// forced-trace bounds by the caller.
fn parity_task3d_exit_only(
    src: &str,
    tag: &str,
    bounds: &[usize],
    expect_exit: impl Fn(usize) -> i32,
) {
    let note = version_note();
    for &bound in bounds {
        let (ref_code, _ref_out, _warnings) = ref_smt(src, bound, false, false, "all");
        assert_eq!(
            ref_code,
            expect_exit(bound),
            "ref exit at bound {bound} {note}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, src, tag);
            let (gen_code, _gen_out) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(
                ref_code, gen_code,
                "{backend} exit mismatch at bound {bound} {note}"
            );
        }
    }
}

#[test]
fn task3d_enum_var_pass_and_fail() {
    // (a-PASS) Blue is unreachable at every bound. Single-class spec: no ev
    // variable, every step forced - full parity at every bound.
    parity_task3d(SMT_ENUM_VAR_PASS_SRC, "enum_var_pass", &BOUNDS, |_| 0);
    // (a-FAIL) deterministic step-1 violation for bound >= 2; the CE prints
    // the variant NAME, not the index. Single-class: fully deterministic
    // trace at every bound.
    let note = version_note();
    parity_task3d(SMT_ENUM_VAR_FAIL_SRC, "enum_var_fail", &BOUNDS, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    for &bound in &BOUNDS {
        if bound < 2 {
            continue;
        }
        let (_code, out, _w) = ref_smt(SMT_ENUM_VAR_FAIL_SRC, bound, false, false, "all");
        assert!(
            out.contains("reason=property-violation label=never_green step=1"),
            "pinned enum-var FAIL summary missing at bound {bound} {note}:\n{out}"
        );
        assert!(
            out.contains("color=Green"),
            "the CE must print the variant name, not the index, at bound {bound} {note}:\n{out}"
        );
        assert!(
            !out.contains("color=1}"),
            "raw index leaked into the witness at bound {bound} {note}:\n{out}"
        );
    }
}

#[test]
fn task3d_enum_field_pass_and_fail() {
    // (b-PASS) only Red is admitted - PASS prints no trace, so full parity
    // holds at every bound.
    parity_task3d(SMT_ENUM_FIELD_PASS_SRC, "enum_field_pass", &BOUNDS, |_| 0);
    // (b-FAIL) step 0's input is forced by the violation requirement
    // (Go+Blue is the only way to both stay alive and violate), so the
    // bound-2 trace is fully deterministic - byte-parity there. Beyond it,
    // the dead path's free vars are version-dependent - exit parity only.
    let note = version_note();
    parity_task3d(SMT_ENUM_FIELD_FAIL_SRC, "enum_field_fail", &[1, 2], |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    parity_task3d_exit_only(SMT_ENUM_FIELD_FAIL_SRC, "enum_field_fail", &[5], |_| 1);
    let (_code, out, _w) = ref_smt(SMT_ENUM_FIELD_FAIL_SRC, 2, false, false, "all");
    assert!(
        out.contains("reason=property-violation label=never_blue step=1"),
        "pinned enum-field FAIL summary missing {note}:\n{out}"
    );
    assert!(
        out.contains("Go_G(c=Blue)"),
        "the CE must print the enum field by name {note}:\n{out}"
    );
    assert!(
        out.contains("color=Blue"),
        "the var fed by the enum field must print by name {note}:\n{out}"
    );
}

#[test]
fn task3d_wildcard_pass_and_fail() {
    // (c-PASS) exactly one variant per live sample - the soundness pin for
    // the per-arm ev_i == ci conjunct. PASS prints no trace: full parity at
    // every bound.
    parity_task3d(SMT_WILDCARD_PASS_SRC, "wildcard_pass", &BOUNDS, |_| 0);
    // (c-FAIL) Bad is forced at step 0 (the only way to violate - later, B
    // accepts no Bad), so the bound-2 trace is fully deterministic -
    // byte-parity there; beyond it the dead path's free ev vars are
    // version-dependent - exit parity only.
    let note = version_note();
    parity_task3d(SMT_WILDCARD_FAIL_SRC, "wildcard_fail", &[1, 2], |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    parity_task3d_exit_only(SMT_WILDCARD_FAIL_SRC, "wildcard_fail", &[5], |_| 1);
    let (_code, out, _w) = ref_smt(SMT_WILDCARD_FAIL_SRC, 2, false, false, "all");
    assert!(
        out.contains("reason=property-violation label=bad_never_consumed step=1"),
        "pinned wildcard FAIL summary missing {note}:\n{out}"
    );
    assert!(
        out.contains("event=Msg_Bad()"),
        "the CE must show the variant that actually came in {note}:\n{out}"
    );
}

#[test]
fn task3d_enum_patterns_pass_and_fail() {
    // (d-PASS, output) the emitted variant matches the pattern's index - PASS
    // prints no trace: full parity at every bound.
    parity_task3d(SMT_ENUM_OUT_PASS_SRC, "enum_out_pass", &BOUNDS, |_| 0);
    // (d-FAIL, output) single-class spec: every step is forced (Tick is the
    // only input and fires everywhere), so the trace is deterministic at all
    // bounds; the CE prints the emitted variant by name.
    let note = version_note();
    parity_task3d(SMT_ENUM_OUT_FAIL_SRC, "enum_out_fail", &BOUNDS, |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    for &bound in &BOUNDS {
        if bound < 2 {
            continue;
        }
        let (_code, out, _w) = ref_smt(SMT_ENUM_OUT_FAIL_SRC, bound, false, false, "all");
        assert!(
            out.contains("reason=property-violation label=only_red step=1"),
            "pinned enum-output FAIL summary missing at bound {bound} {note}:\n{out}"
        );
        assert!(
            out.contains("color=Green"),
            "the enum-literal assignment must print by name at bound {bound} {note}:\n{out}"
        );
    }
    // (d-PASS, input) only Red is admitted - the Green pattern never matches.
    parity_task3d(SMT_ENUM_IN_PASS_SRC, "enum_in_pass", &BOUNDS, |_| 0);
    // (d-FAIL, input) Green is forced at step 0 (Go+Green is the only
    // transition), so the bound-2 trace is fully deterministic - byte-parity
    // there; beyond it the dead path's free vars are version-dependent - exit
    // parity only.
    parity_task3d(SMT_ENUM_IN_FAIL_SRC, "enum_in_fail", &[1, 2], |b| {
        if b >= 2 {
            1
        } else {
            0
        }
    });
    parity_task3d_exit_only(SMT_ENUM_IN_FAIL_SRC, "enum_in_fail", &[5], |_| 1);
    let (_code, out, _w) = ref_smt(SMT_ENUM_IN_FAIL_SRC, 2, false, false, "all");
    assert!(
        out.contains("reason=property-violation label=never_green_in step=1"),
        "pinned enum-input FAIL summary missing {note}:\n{out}"
    );
    assert!(
        out.contains("Go_G(c=Green)"),
        "the consumed enum field must print by name {note}:\n{out}"
    );
}

// ---------------------------------------------------------------------------
// Task 3I: planner-level pins for the 3F-3H lifts (S4 + E4/S1)
// ---------------------------------------------------------------------------

/// Parse a spec and run it through the shared SMT planner - the unit-level
/// view of what build_smt_spec accepts, how it classifies properties, and
/// what constants it folds.
fn plan_spec(src: &str) -> rfs::mc::smt_plan::SmtSpec {
    let ir = rfs::parse_source(src).unwrap_or_else(|e| panic!("spec must parse: {e}"));
    assert_eq!(ir.modules.len(), 1);
    let module = &ir.modules[0];
    let plan = rfs::mc::plan::McPlan::compute(module, &rfs::codegen::AssumptionSelection::All);
    rfs::mc::smt_plan::build_smt_spec(module, &plan)
        .unwrap_or_else(|e| panic!("build_smt_spec failed: {e}"))
}

#[test]
fn task3i_bare_and_next_top_forms_plan_default_class() {
    // S4 (task 3G): a bare boolean top form and a top-level next are desugared
    // to always(...) BEFORE the kind match - they plan without error, take the
    // Always kind with no bound, and are DEFAULT class (no temporal inside the
    // wrapper), so no --full-properties gate applies to them.
    let spec = plan_spec(
        "module m { enum State { A, B } initial A event E \
         transition A on E { next B; } transition B on E { next A; } \
         prop p1 : state == A || state == B ; \
         prop p2 : next (state == A || state == B) ; }",
    );
    assert_eq!(spec.properties.len(), 2);
    for p in &spec.properties {
        assert!(
            matches!(p.kind, rfs::mc::smt_plan::SmtPropKind::Always),
            "{}: lifted top form must take the Always kind, got {:?}",
            p.name,
            p.kind
        );
        assert!(
            p.bound.is_none(),
            "{}: no bound on a desugared always",
            p.name
        );
        assert!(
            !p.full,
            "{}: wrapped bare/next form must be DEFAULT class (gate not weakened)",
            p.name
        );
    }
}

#[test]
fn task3i_wrapped_obligation_stays_full_class() {
    // S4 gate intact: input_is(E) -> bounded_eventually[5] (q) as a top form is
    // wrapped in always(...) but carries a temporal inside the wrapper -> FULL
    // class, omitted without --full-properties and checked with it.
    let spec = plan_spec(
        "module m { enum State { A, B } initial A event E \
         transition A on E { next B; } transition B on E { next A; } \
         prop p : input_is(E) -> bounded_eventually[5] (state == A) ; }",
    );
    assert_eq!(spec.properties.len(), 1);
    let p = &spec.properties[0];
    assert!(matches!(p.kind, rfs::mc::smt_plan::SmtPropKind::Always));
    assert!(p.full, "wrapped obligation must stay FULL class");
}

#[test]
fn task3i_constant_init_folds_and_var_ref_rejected() {
    // E4/S1 (task 3H): a constant-expression init folds to the same constant
    // exact mode produces (5 + 1 -> 6); a var-referencing init is rejected with
    // the exact-mode-identical message.
    let spec = plan_spec(
        "module m { enum State { A, B } initial A event E \
         var a: bit<8> init 5 + 1 ; \
         transition A on E { next B; set a = a + 1; } transition B on E { next A; } }",
    );
    let v = spec
        .vars
        .iter()
        .find(|v| v.name == "a")
        .expect("var a in the plan");
    assert_eq!(v.init, 6, "5 + 1 must fold to the constant 6");

    let ir = rfs::parse_source(
        "module m { enum State { A, B } initial A event E \
         var a: bit<8> init 5 ; var b: bit<8> init a + 1 ; \
         transition A on E { next B; } transition B on E { next A; } }",
    )
    .expect("var-ref init spec must parse");
    let plan =
        rfs::mc::plan::McPlan::compute(&ir.modules[0], &rfs::codegen::AssumptionSelection::All);
    let err = rfs::mc::smt_plan::build_smt_spec(&ir.modules[0], &plan)
        .expect_err("var-referencing init must be rejected");
    assert_eq!(
        err,
        "variable 'b' initializer is not a constant expression (unsupported)"
    );
}

// ---------------------------------------------------------------------------
// Task 3L requirement 5: the task-3H init divergence is eliminated at
// VALIDATION level - both modes reject identically before any engine runs.
// ---------------------------------------------------------------------------

#[test]
fn rule5_task3h_divergent_inits_rejected_identically_at_validation() {
    // The exact specs that diverged before 3L: exact mode carried the
    // unmasked out-of-range value, SMT's width check rejected it. Now BOTH
    // modes surface the identical validation error (validation runs before
    // mode dispatch, so the message is mode-independent by construction).
    for (src, msg) in [
        (
            "module d1 { enum State { A } initial A event E output O var x: bit<1> init 1 + 1 transition A on E { next A; emit O; } }",
            "module 'd1' var 'x' init: constant 2 does not fit in bit<1>; use an explicit cast, e.g. bit<1>(...)",
        ),
        (
            "module d2 { enum State { A } initial A event E output O var x: bit<1> init 3 transition A on E { next A; emit O; } }",
            "module 'd2' var 'x' init: constant 3 does not fit in bit<1>; use an explicit cast, e.g. bit<1>(...)",
        ),
    ] {
        let ir = rfs::parse_source(src).expect("divergent-init spec must parse");
        let errs = rfs::lang::validator::validate_module(&ir.modules[0]);
        assert!(
            errs.iter().any(|e| e.message == msg),
            "pinned rule-5 validation error expected, got: {errs:?}"
        );
    }
}

#[test]
fn rule5_engine_level_divergence_is_gone() {
    // Bypassing validation (defensive path only - the CLI never does this),
    // the two engines now AGREE on the out-of-range init instead of diverging:
    // both mask the folded constant to the var's width (2 -> 0 in bit<1>),
    // so exact mode no longer carries an unmasked 2 and SMT's width check no
    // longer rejects what exact accepted.
    let src = "module d3 { enum State { A } initial A event E output O var x: bit<1> init 1 + 1 transition A on E { next A; emit O; } }";
    let ir = rfs::parse_source(src).expect("parses");
    let module = &ir.modules[0];

    // Exact mode: the init folds to 2 and is masked to bit<1> -> 0.
    let exact = rfs::mc::ref_mc::run(module, &rfs::mc::ref_mc::RefConfig::default())
        .expect("exact mode masks the out-of-range init instead of carrying it");
    assert_eq!(
        exact.status,
        rfs::codegen::mc_concepts::ExactStatus::PassComplete
    );

    // SMT: the same mask applies before the defensive width check, so the
    // old "does not fit in 1 bits" rejection is unreachable for this spec.
    let smt = rfs::mc::ref_mc::run_smt(module, 3, false, false, "all")
        .expect("smt mode masks the out-of-range init identically");
    assert_eq!(smt.exit_code, 0);
}

// ---------------------------------------------------------------------------
// Task 3M - sample-0 assumption violation: all three SMT engines reject a
// selected assumption that is already violated at the initial configuration
// with the byte-identical exact-mode error, before any solver work.
// ---------------------------------------------------------------------------

/// An assumption that is false at sample 0: no input has been consumed yet, so
/// `input_is(Tick)` is statically false there. Exact mode rejects this in its
/// constructor; task 3M makes all three SMT engines do the same instead of
/// returning a vacuous PASS WITHIN BOUND.
const SMT_S0_VIOLATE_SRC: &str = r#"
module smt_s0_violate {
  enum State { A, B }
  initial A
  event Tick
  transition A on Tick { next B; }
  transition B on Tick { next A; }
  assume force_tick : input_is(Tick) ;
}
"#;

/// The documented workaround: `next` shifts the check to sample 1, where a Tick
/// HAS been consumed - the monitor is pending at sample 0, so no violation.
const SMT_S0_WORKAROUND_SRC: &str = r#"
module smt_s0_workaround {
  enum State { A, B }
  initial A
  event Tick
  transition A on Tick { next B; }
  transition B on Tick { next A; }
  assume force_tick : always (next (input_is(Tick))) ;
}
"#;

/// Out-of-monitor-subset assumption (nested temporal -> FULL class): the
/// monitor compiler cannot compile it, so exact mode skips it with a warning
/// and the sample-0 check must skip it too - even with --full-assumptions.
const SMT_S0_OUTOF_SUBSET_SRC: &str = r#"
module smt_s0_outofsubset {
  enum State { A }
  initial A
  event Tick
  transition A on Tick { next A; }
  assume r3 : always (always[2] (input_is(Tick))) ;
}
"#;

/// The byte-identical error line all three engines must surface (exact mode's
/// message, verbatim - the generated binaries prefix it with `error: `).
const S0_ERROR: &str = "assumption 'force_tick' violated at initial configuration (sample 0)";

#[test]
fn ref_smt_vs_generated_sample0_violated_assumption() {
    let note = version_note();
    // In-process: run_smt returns the exact-mode Err before any solver work.
    let ir = rfs::parse_source(SMT_S0_VIOLATE_SRC).expect("parses");
    let err = rfs::mc::ref_mc::run_smt(&ir.modules[0], 5, false, false, "all")
        .expect_err("a sample-0-violating assumption must be rejected");
    assert_eq!(err, S0_ERROR, "in-process error line {note}");

    // Both generated backends: the identical line on stderr, EMPTY stdout,
    // exit 1 - at every bound (the check fires before any solver work).
    for &bound in &BOUNDS {
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_S0_VIOLATE_SRC, "s0_violate");
            let (code, out, err_out) = run_bin_full(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(code, 1, "{backend} exit at bound {bound} {note}");
            assert_eq!(
                out, "",
                "{backend} stdout must be empty at bound {bound}:\n{out}"
            );
            assert_eq!(
                err_out,
                format!("error: {S0_ERROR}\n"),
                "{backend} stderr at bound {bound} {note}"
            );
        }
    }
}

#[test]
fn ref_smt_sample0_negative_controls() {
    let note = version_note();

    // (a) Workaround form: `next` shifts the check to sample 1 - PASS WITHIN
    // BOUND on all three engines, parity-pinned.
    for &bound in &BOUNDS {
        let (code, out, _warnings) = ref_smt(SMT_S0_WORKAROUND_SRC, bound, false, false, "all");
        assert_eq!(code, 0, "workaround form must pass at bound {bound} {note}");
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_S0_WORKAROUND_SRC, "s0_workaround");
            let (gcode, gout) = run_bin(&bin, &["--bound", &bound.to_string()]);
            assert_eq!(code, gcode, "{backend} exit at bound {bound} {note}");
            assert_eq!(out, gout, "{backend} stdout at bound {bound} {note}");
        }
    }

    // (b) --assumes none on the violating spec: the check is selection-gated -
    // PASS WITHIN BOUND, no error.
    let (code, out, _warnings) = ref_smt(SMT_S0_VIOLATE_SRC, 5, false, false, "none");
    assert_eq!(
        code, 0,
        "--assumes none must skip the sample-0 check {note}"
    );
    for backend in ["rust", "c"] {
        let bin = smt_binary(backend, SMT_S0_VIOLATE_SRC, "s0_violate");
        let (gcode, gout) = run_bin(&bin, &["--bound", "5", "--assumes", "none"]);
        assert_eq!(code, gcode, "{backend} --assumes none exit {note}");
        assert_eq!(out, gout, "{backend} --assumes none stdout {note}");
    }

    // (c) Out-of-subset assumption: skipped by the monitor compiler - never a
    // sample-0 error, even with --full-assumptions.
    for full in [false, true] {
        let what = if full {
            "--full-assumptions"
        } else {
            "default"
        };
        let (code, out, _warnings) = ref_smt(SMT_S0_OUTOF_SUBSET_SRC, 5, false, full, "all");
        assert_eq!(
            code, 0,
            "out-of-subset assumption must pass ({what}) {note}"
        );
        assert!(
            !out.contains("violated at initial configuration"),
            "out-of-subset assumption must not trigger the sample-0 error ({what}):\n{out}"
        );
        for backend in ["rust", "c"] {
            let bin = smt_binary(backend, SMT_S0_OUTOF_SUBSET_SRC, "s0_outofsubset");
            let args: &[&str] = if full {
                &["--bound", "5", "--full-assumptions"][..]
            } else {
                &["--bound", "5"][..]
            };
            let (gcode, gout, gerr) = run_bin_full(&bin, args);
            assert_eq!(code, gcode, "{backend} out-of-subset exit ({what}) {note}");
            assert!(
                !gout.contains("violated at initial configuration")
                    && !gerr.contains("violated at initial configuration"),
                "{backend} out-of-subset must not trigger the sample-0 error ({what}):\n{gout}\n{gerr}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Task 8B.6 - cross-sample binding (V2) parity pins: the seven-item list from
// the task file's Context, across ref exact + ref SMT + both generated SMT
// runtimes (the generated exact test-monitor legs ride on the corpus examples
// 56/57/58 via backend_parity_test + the generated-code suite).
// ---------------------------------------------------------------------------

/// The flagship correlation (example 58): an Evt(x,y) must be followed within
/// 5 steps by an Evt2(y,x). The machine's Await state accepts exactly that
/// swapped payload, so every trace satisfies it.
const T8B6_FLAGSHIP_PASS_SRC: &str = r#"
module flagship_pass {
  enum State { Wait, Await } initial Wait
  event Evt(Payload(x: bit<4>, y: bit<4>))
  event Evt2(Payload2(a: bit<4>, b: bit<4>))
  var sx: bit<4> init 0
  var sy: bit<4> init 0
  transition Wait on Evt(Payload(x, y)) { next Await; set sx = x; set sy = y; }
  transition Await on Evt2(Payload2(a, b)) where a == sy && b == sx { next Wait; }
  prop corr : always (input_is(Evt(Payload(x, y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y, x))))) ;
}
"#;

/// The flagship FAIL twin: the Await state accepts Evt2(x,y) - the UNSWAPPED
/// payload - so a trigger with x != y starts an obligation the machine can
/// never satisfy.
const T8B6_FLAGSHIP_FAIL_SRC: &str = r#"
module flagship_fail {
  enum State { Wait, Await } initial Wait
  event Evt(Payload(x: bit<4>, y: bit<4>))
  event Evt2(Payload2(a: bit<4>, b: bit<4>))
  var sx: bit<4> init 0
  var sy: bit<4> init 0
  transition Wait on Evt(Payload(x, y)) { next Await; set sx = x; set sy = y; }
  transition Await on Evt2(Payload2(a, b)) where a == sx && b == sy { next Wait; }
  prop corr : always (input_is(Evt(Payload(x, y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y, x))))) ;
}
"#;

/// Trace-death weak pair (3A/D2): the path dies at the terminal Await state
/// before the deadline - the obligation is unconfirmable, not a violation.
/// nocap: wildcard pattern (no capture); cap: the captured payload is used in
/// the body (the capture exists but the window crosses path death).
const T8B6_DEADPATH_NOCAP_SRC: &str = r#"
module be_deadpath_nocap {
  enum State { Wait, Await } initial Wait
  terminal Await
  event Evt(Payload(x: bit<4>, y: bit<4>))
  event Evt2(Payload2(a: bit<4>, b: bit<4>))
  transition Wait on Evt(Payload(x, y)) { next Await; }
  prop corr : always (input_is(Evt(Payload(_, _))) -> bounded_eventually[5](input_is(Evt2(Payload2(1, 0))))) ;
}
"#;
const T8B6_DEADPATH_CAP_SRC: &str = r#"
module be_deadpath_cap {
  enum State { Wait, Await } initial Wait
  terminal Await
  event Evt(Payload(x: bit<4>, y: bit<4>))
  event Evt2(Payload2(a: bit<4>, b: bit<4>))
  transition Wait on Evt(Payload(x, y)) { next Await; }
  prop corr : always (input_is(Evt(Payload(x, y))) -> bounded_eventually[5](input_is(Evt2(Payload2(y, x))))) ;
}
"#;

/// Sample-0 vacuity (3M): a bind-dependent assumption is false at sample 0
/// (no input consumed) - the unified sample-0 violation error, byte-identical
/// across all three SMT engines.
const T8B6_S0_ASSUME_SRC: &str = r#"
module s0_assume {
  enum State { A } initial A
  event E(V(x: bit<4>))
  transition A on E(V(x)) { next A; }
  prop p : always (state == A) ;
  assume force : input_is(E(V(x))) && x == 5 ;
}
"#;

/// on_error-step capture (3C): the transition admits only x == 5, so any other
/// E payload is consumed by the fallback - and STILL establishes the input
/// capture. The obligation then fails against the captured value; the witness
/// marks the fallback steps [on_error].
const T8B6_OE_INCAP_SRC: &str = r#"
module oe_incap {
  enum State { A } initial A
  event E(V(x: bit<4>))
  transition A on E(V(x)) where x == 5 { next A; }
  prop five_next : always (input_is(E(V(x))) -> next (x == 5)) ;
  on_error { next A; }
}
"#;

/// Enum-payload capture (3D): the captured variant is compared at the next
/// sample; the witness prints the variant NAME, not the index. Three variants
/// in a 2-bit field - value 3 is a phantom the domain constraint excludes.
const T8B6_ENUM_CAP_SRC: &str = r#"
module enum_cap {
  enum State { A } initial A
  enum Color { Red, Green, Blue }
  event E(C(c: Color))
  event Noop
  transition A on E(C(c)) { next A; }
  transition A on Noop { next A; }
  prop red_next : always (input_is(E(C(c))) -> next (c == Color::Red)) ;
}
"#;

/// Persistent always-consequent, top-level form: ONE-SHOT (the trigger is
/// checked at sample 0 only - SEMANTICS 5.5) - no input at sample 0, so the
/// check never activates: PASS.
const T8B6_PERSIST_ONESHOT_SRC: &str = r#"
module persist_fail {
  enum State { A } initial A
  event E(V(x: bit<4>))
  transition A on E(V(x)) { next A; }
  prop five_forever : input_is(E(V(x))) -> always (x == 5) ;
}
"#;

/// Persistent always-consequent, always-wrapped form: REACTIVE - at every
/// sample where the trigger fires, x must stay 5 until trace end. The solver
/// picks a non-5 payload: FAIL.
const T8B6_PERSIST_REACTIVE_SRC: &str = r#"
module persist2_fail {
  enum State { A } initial A
  event E(V(x: bit<4>))
  transition A on E(V(x)) { next A; }
  prop five_forever : always (input_is(E(V(x))) -> always (x == 5)) ;
}
"#;

/// Four-surface SMT parity driver for PASS verdicts: ref in-process vs BOTH
/// generated backends - exit code + full stdout byte-comparison (a PASS prints
/// no witness, so the output is deterministic across solver versions).
fn parity_t8b6_pass(src: &str, tag: &str, bound: usize, full_properties: bool) {
    let note = version_note();
    let (ref_code, ref_out, _warnings) = ref_smt(src, bound, full_properties, false, "all");
    assert_eq!(ref_code, 0, "ref exit {note}");
    for backend in ["rust", "c"] {
        let bin = smt_binary(backend, src, tag);
        let bound_s = bound.to_string();
        let mut args: Vec<&str> = vec!["--bound", &bound_s];
        if full_properties {
            args.push("--full-properties");
        }
        let (gen_code, gen_out) = run_bin(&bin, &args);
        assert_eq!(ref_code, gen_code, "{backend} exit mismatch {note}");
        assert_eq!(
            ref_out, gen_out,
            "{backend} stdout mismatch {note}\n--- ref ---\n{ref_out}\n--- {backend} ---\n{gen_out}"
        );
    }
}

/// Four-surface SMT parity driver for FAIL verdicts: exit-code parity across
/// all four engines + the pinned label fragment in the ref summary. The
/// witness payload values are solver-model-dependent (the in-process and
/// generated engines link different z3 versions), so only the deterministic
/// parts are pinned - the same convention as task 3D's exit-only driver.
fn parity_t8b6_fail(src: &str, tag: &str, bound: usize, full_properties: bool, label: &str) {
    let note = version_note();
    let (ref_code, ref_out, _warnings) = ref_smt(src, bound, full_properties, false, "all");
    assert_eq!(ref_code, 1, "ref exit {note}");
    assert!(
        ref_out.contains(&format!("reason=property-violation label={label}")),
        "pinned FAIL summary missing {note}:\n{ref_out}"
    );
    for backend in ["rust", "c"] {
        let bin = smt_binary(backend, src, tag);
        let bound_s = bound.to_string();
        let mut args: Vec<&str> = vec!["--bound", &bound_s];
        if full_properties {
            args.push("--full-properties");
        }
        let (gen_code, _gen_out) = run_bin(&bin, &args);
        assert_eq!(ref_code, gen_code, "{backend} exit mismatch {note}");
    }
}

/// Item 1: the flagship correlation - PASS variant (exact pass-complete; SMT
/// pass-within-bound, four-surface parity) + FAIL variant (exact fail with the
/// pinned CE step; SMT fail, four-surface parity).
#[test]
fn task8b6_flagship_correlation_parity() {
    let ir = rfs::parse_source(T8B6_FLAGSHIP_PASS_SRC).expect("parses");
    let exact = rfs::mc::ref_mc::run(&ir.modules[0], &rfs::mc::ref_mc::RefConfig::default())
        .expect("exact mode runs");
    assert_eq!(
        exact.status,
        rfs::codegen::mc_concepts::ExactStatus::PassComplete,
        "flagship PASS variant must be pass-complete"
    );
    for &bound in &[3usize, 5] {
        parity_t8b6_pass(T8B6_FLAGSHIP_PASS_SRC, "t8b6_flag_pass", bound, true);
    }

    let ir = rfs::parse_source(T8B6_FLAGSHIP_FAIL_SRC).expect("parses");
    let exact = rfs::mc::ref_mc::run(&ir.modules[0], &rfs::mc::ref_mc::RefConfig::default())
        .expect("exact mode runs");
    assert_eq!(exact.status, rfs::codegen::mc_concepts::ExactStatus::Fail);
    // Pinned CE: the obligation triggered at step 1 (the first Evt) is
    // unsatisfiable - the machine only accepts the unswapped payload.
    assert_eq!(
        exact.fail.as_ref().map(|f| (f.1.as_str(), f.2)),
        Some(("corr", 5)),
        "pinned flagship FAIL CE (label, step)"
    );
    parity_t8b6_fail(T8B6_FLAGSHIP_FAIL_SRC, "t8b6_flag_fail", 6, true, "corr");
}

/// Item 2: trace-death weak pair - both death variants PASS within bound
/// (unconfirmable obligations are not violations); the alive twin (the
/// flagship FAIL variant) FAILS at the same bound.
#[test]
fn task8b6_trace_death_weak_pair() {
    parity_t8b6_pass(T8B6_DEADPATH_NOCAP_SRC, "t8b6_dead_nocap", 6, true);
    parity_t8b6_pass(T8B6_DEADPATH_CAP_SRC, "t8b6_dead_cap", 6, true);
    // The alive twin: the same machine WITHOUT the terminal declaration - the
    // path survives past the deadline and the obligation is confirmable.
    parity_t8b6_fail(T8B6_FLAGSHIP_FAIL_SRC, "t8b6_alive_twin", 6, true, "corr");
}

/// Item 3: sample-0 bind-dependent assumption - the unified violation error,
/// byte-identical across all three SMT engines, exit 1.
#[test]
fn task8b6_sample0_bind_assumption_error() {
    let note = version_note();
    // A bind-dependent assumption (`input_is(E(V(x))) && x == 5`) is false at
    // sample 0 - no input has been consumed, so the trigger cannot hold. The
    // unified sample-0 violation error (task 3M) fires identically for it.
    const ERR: &str = "assumption 'force' violated at initial configuration (sample 0)";
    let ir = rfs::parse_source(T8B6_S0_ASSUME_SRC).expect("parses");
    let err = rfs::mc::ref_mc::run_smt(&ir.modules[0], 3, false, false, "all")
        .expect_err("a sample-0-violating bind-dependent assumption must be rejected");
    assert_eq!(err, ERR, "in-process error line {note}");
    for backend in ["rust", "c"] {
        let bin = smt_binary(backend, T8B6_S0_ASSUME_SRC, "t8b6_s0");
        let (code, out, err_out) = run_bin_full(&bin, &["--bound", "3"]);
        assert_eq!(code, 1, "{backend} exit {note}");
        assert_eq!(out, "", "{backend} stdout must be empty:\n{out}");
        assert_eq!(
            err_out,
            format!("error: {ERR}\n"),
            "{backend} stderr {note}"
        );
    }
}

/// Item 4: on_error-step input capture - the fallback-consumed input still
/// establishes the capture; the obligation fails against it and the witness
/// marks the fallback steps [on_error].
#[test]
fn task8b6_on_error_step_capture() {
    let note = version_note();
    parity_t8b6_fail(T8B6_OE_INCAP_SRC, "t8b6_oe", 4, false, "five_next");
    // Every violating model consumes a non-5 E payload through the fallback
    // (the guard admits only x == 5), so the witness MUST carry an [on_error]
    // marker - stable across solver versions even though the step is not.
    let (_code, out, _w) = ref_smt(T8B6_OE_INCAP_SRC, 4, false, false, "all");
    assert!(
        out.contains("[on_error]"),
        "the witness must mark the fallback steps {note}:\n{out}"
    );
}

/// Item 5: enum-payload capture - the captured variant is compared at the next
/// sample; the witness prints the variant NAME (3D's display rule), and the
/// domain constraint keeps the solver off phantom values.
#[test]
fn task8b6_enum_capture_display() {
    let note = version_note();
    parity_t8b6_fail(T8B6_ENUM_CAP_SRC, "t8b6_enum", 4, false, "red_next");
    // The violating trigger is a non-Red capture - Green or Blue (model-
    // dependent which), but it must print by VARIANT NAME, never as a raw
    // index (3D's display rule).
    let (_code, out, _w) = ref_smt(T8B6_ENUM_CAP_SRC, 4, false, false, "all");
    assert!(
        out.contains("c=Green") || out.contains("c=Blue"),
        "the captured enum must print by variant name {note}:\n{out}"
    );
}

/// Item 6: persistent always-consequent - the top-level form is ONE-SHOT
/// (PASS: no trigger at sample 0); the always-wrapped form is reactive
/// (FAIL: a non-5 payload violates the carried check).
#[test]
fn task8b6_persistent_consequent_pair() {
    // Exact-mode legs: the one-shot form never activates (no trigger at
    // sample 0) -> pass-complete; the reactive form fails on a non-5 payload.
    let ir = rfs::parse_source(T8B6_PERSIST_ONESHOT_SRC).expect("parses");
    let exact = rfs::mc::ref_mc::run(&ir.modules[0], &rfs::mc::ref_mc::RefConfig::default())
        .expect("exact mode runs");
    assert_eq!(
        exact.status,
        rfs::codegen::mc_concepts::ExactStatus::PassComplete,
        "one-shot persistent consequent must be pass-complete"
    );
    let ir = rfs::parse_source(T8B6_PERSIST_REACTIVE_SRC).expect("parses");
    let exact = rfs::mc::ref_mc::run(&ir.modules[0], &rfs::mc::ref_mc::RefConfig::default())
        .expect("exact mode runs");
    assert_eq!(exact.status, rfs::codegen::mc_concepts::ExactStatus::Fail);
    assert_eq!(
        exact.fail.as_ref().map(|f| f.1.as_str()),
        Some("five_forever"),
        "pinned reactive-persistent FAIL label"
    );
    parity_t8b6_pass(T8B6_PERSIST_ONESHOT_SRC, "t8b6_persist_oneshot", 5, true);
    parity_t8b6_fail(
        T8B6_PERSIST_REACTIVE_SRC,
        "t8b6_persist_reactive",
        5,
        true,
        "five_forever",
    );
}

/// Item 7: negative controls - the three invalid shapes are rejected at
/// validation with their pinned diagnostics (inside-out escape,
/// use-before-trigger, cross-sample type mismatch).
#[test]
fn task8b6_negative_controls_rejected() {
    let cases = [
        (
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (bounded_eventually[5](input_is(E(V(x))) && x == 5) -> x == 7) ; }",
            "unknown identifier 'x'",
            "inside-out escape",
        ),
        (
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (next (x == 5) && input_is(E(V(x)))) ; }",
            "unknown identifier 'x'",
            "use-before-trigger",
        ),
        (
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O(W(y: bit<16>)) prop p : always (input_is(E(V(x))) -> next (output_has(O(W(x))))) ; }",
            "bound names require identical types",
            "cross-sample type mismatch",
        ),
    ];
    for (src, diag, what) in cases {
        let ir = rfs::parse_source(src).expect("parses");
        let err = rfs::lang::validator::validate_ir(&ir).unwrap_err();
        assert!(
            err.iter().any(|e| e.message.contains(diag)),
            "{what} must be rejected with the pinned diagnostic, got: {err:?}"
        );
    }
}

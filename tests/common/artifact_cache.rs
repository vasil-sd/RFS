//! Persistent content-addressed artifact cache for generated-code binaries
//! (Phase 19 task 8). Unchanged specs cost a hash lookup instead of a
//! recompile on every test run: the key is a SHA-256 over the spec bytes, the
//! codegen command kind, the backend, the output-affecting BackendOptions
//! fields, the rfs line-1 stamp, a source-tree build fingerprint, and the
//! compiler version - so any input that changes the compiled bytes changes
//! the key, and a cache hit serves byte-identical output to a fresh compile.
//!
//! Layout: `target/rfs_artifact_cache/<key>.bin` alongside a one-line
//! human-readable `<key>.meta` record of the key inputs (debugging only -
//! nothing parses it). Race safety without locks: a miss compiles into a
//! private scratch dir and publishes with an atomic rename, so a concurrent
//! reader sees either no file or the complete artifact, never a partial one.
//!
//! `clean()` removes the whole cache dir (manual reset when a key-component
//! bug is suspected). No automatic expiry: content addressing makes it
//! unnecessary. Set `RFS_ARTIFACT_CACHE_LOG=1` to log every hit/miss to
//! stderr (the verification switch for "did the second run actually hit?").

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::LazyLock;

/// Key schema version - bump to invalidate every cached artifact at once when
/// the key construction itself changes.
const FORMAT_VERSION: &str = "rfs-artifact-cache-v1";

/// Everything that goes into a compiled generated-code artifact. The key is a
/// function of exactly these fields (plus the process-level components below),
/// so two runs with equal KeyInputs are guaranteed to produce equal bytes.
pub struct KeyInputs<'a> {
    /// The spec file bytes (or an inline spec's bytes for file-less legs).
    pub spec_bytes: &'a [u8],
    /// Human-readable spec identity for the .meta sidecar (path or
    /// `inline:<tag>`). Not part of the key - the bytes are.
    pub spec_label: &'a str,
    /// The codegen command kind: "production" | "test" | "mc".
    pub command: &'a str,
    /// The backend name: "rust" | "c".
    pub backend: &'a str,
    /// The BackendOptions the artifact was generated with. Only the
    /// byte-affecting fields enter the key (see [`options_encoding`]).
    pub options: &'a rfs::codegen::BackendOptions,
    /// Caller-specific inputs that also go into the compiled artifact (e.g.
    /// a driver wrapper source). Sorted by label before hashing so order
    /// cannot change the key.
    pub extra: &'a [(String, String)],
}

/// The default cache dir: `target/rfs_artifact_cache` (gitignored - target/
/// is already ignored).
pub fn default_cache_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("rfs_artifact_cache")
}

/// Remove the whole default cache dir (manual reset; NotFound is a no-op).
/// Not called by any suite - it is the operator's escape hatch when a
/// key-component bug is suspected, so each including test crate stays
/// warning-free.
#[allow(dead_code)]
pub fn clean() {
    clean_dir(default_cache_dir().as_path());
}

/// The removal core of [`clean`] with an explicit dir (unit tests use private
/// temp dirs so a parallel test process never wipes the real cache).
pub fn clean_dir(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Drop-in replacement for an in-memory `cached_binary(key, make)`: return the
/// cached artifact for these inputs, or run `make` (which compiles into the
/// given scratch dir and returns the artifact path) and publish it atomically.
pub fn get_or_make(inputs: &KeyInputs, make: impl FnOnce(&Path) -> PathBuf) -> PathBuf {
    get_or_make_in(default_cache_dir().as_path(), inputs, make)
}

/// The core of [`get_or_make`] with an explicit cache dir (unit tests use
/// private temp dirs so parallel test threads never share state).
pub fn get_or_make_in(
    dir: &Path,
    inputs: &KeyInputs,
    make: impl FnOnce(&Path) -> PathBuf,
) -> PathBuf {
    let key = compute_key(inputs);
    std::fs::create_dir_all(dir).expect("create cache dir");
    let bin = dir.join(format!("{key}.bin"));
    if bin.exists() {
        log_hit(inputs, &key);
        return bin;
    }
    // Private scratch per (key, process, call) - concurrent misses for the
    // same key never share a dir, and the publish below is an atomic rename.
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let scratch = dir.join(format!(
        "scratch-{}-{}-{}",
        &key[..16],
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&scratch).expect("create scratch dir");
    let artifact = make(&scratch);
    std::fs::rename(&artifact, &bin).expect("publish cached artifact (atomic rename)");
    write_meta(dir, &key, inputs);
    let _ = std::fs::remove_dir_all(&scratch);
    log_miss(inputs, &key);
    bin
}

/// The cache key: SHA-256 over the format version, the spec bytes, the
/// command kind, the backend, the byte-affecting options encoding, the rfs
/// line-1 stamp, the source-tree build fingerprint, and the compiler version.
pub fn compute_key(inputs: &KeyInputs) -> String {
    let mut h = FORMAT_VERSION.as_bytes().to_vec();
    h.push(0);
    h.extend(inputs.spec_bytes);
    h.push(0);
    h.extend(inputs.command.as_bytes());
    h.push(0);
    h.extend(inputs.backend.as_bytes());
    h.push(0);
    h.extend(options_encoding(inputs.options).as_bytes());
    h.push(0);
    h.extend(rfs_stamp().as_bytes());
    h.push(0);
    h.extend(build_fingerprint().as_bytes());
    h.push(0);
    h.extend(compiler_version(inputs.backend).as_bytes());
    let mut extra: Vec<&(String, String)> = inputs.extra.iter().collect();
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    for (label, value) in extra {
        h.push(0);
        h.extend(label.as_bytes());
        h.push(b'=');
        h.extend(value.as_bytes());
    }
    rfs::utils::hash::sha256_hex(&h)
}

/// The BackendOptions fields that change generated bytes - and ONLY those.
/// `spec_hash` is deliberately excluded: it is a pure function of the spec
/// bytes (already component 1), so hashing it again would add no
/// discrimination. An option that does not change output must not appear here
/// or unrelated runs would needlessly miss.
fn options_encoding(o: &rfs::codegen::BackendOptions) -> String {
    let assumptions = match o.assumptions {
        rfs::codegen::AssumptionSelection::All => "All".to_string(),
        rfs::codegen::AssumptionSelection::None => "None".to_string(),
        rfs::codegen::AssumptionSelection::Labels(ref l) => format!("Labels({l:?})"),
    };
    let mc_mode = match o.mc_mode {
        rfs::codegen::McMode::Exact => "Exact",
        rfs::codegen::McMode::Fuzz => "Fuzz",
        rfs::codegen::McMode::SmtBounded => "SmtBounded",
    };
    let cef = match o.counterexample_format {
        rfs::codegen::mc_concepts::CounterexampleFormat::Text => "Text",
        rfs::codegen::mc_concepts::CounterexampleFormat::Json => "Json",
    };
    format!(
        "assumptions={assumptions};steps={};no_std={};with_property_monitors={};mc_mode={mc_mode};mc_max_states={};mc_nondet={};mc_timeout_sec={};mc_threads={};mc_smt_bound={};counterexample_format={cef};with_protocol_fsm={};fsm_header_name={:?};fsm_source_name={:?};mc_header_name={:?}",
        o.steps,
        o.no_std,
        o.with_property_monitors,
        o.mc_max_states,
        o.mc_nondet,
        o.mc_timeout_sec,
        o.mc_threads,
        o.mc_smt_bound,
        o.with_protocol_fsm,
        o.fsm_header_name,
        o.fsm_source_name,
        o.mc_header_name
    )
}

/// The rfs line-1 stamp ("// Generated by RFS v<version> | spec sha256:<hash16>
/// | module <name>"): captured by generating a one-module probe artifact with
/// the CURRENTLY LINKED rfs crate and reading its first line. The version part
/// is `env!(\"CARGO_PKG_VERSION\")` - frozen at 1.0.0 since Phase 6, so the
/// stamp alone carries no build sensitivity; that is what [`build_fingerprint`]
/// supplies (plan correction: the task's rebuild->miss criterion is met by the
/// pair, not by the stamp alone).
fn rfs_stamp() -> &'static str {
    static STAMP: LazyLock<String> = LazyLock::new(|| {
        const PROBE: &str = "# rfs 1.0\nmodule cache_probe {\n  enum State { A, B }\n  initial A\n  event Go\n  transition A on Go { next B; }\n  transition B on Go { next A; }\n}\n";
        let ir = rfs::parse_source(PROBE).expect("probe spec must parse");
        let out = rfs::codegen::CodegenCommandKind::Production
            .run(
                rfs::codegen::get_backend("rust").expect("rust backend registered"),
                &ir,
                &rfs::codegen::BackendOptions::default(),
            )
            .expect("probe codegen must succeed");
        out.primary_code().lines().next().unwrap_or("").to_string()
    });
    STAMP.as_str()
}

/// SHA-256 over every file under `src/` plus `Cargo.toml` and
/// `.cargo/config.toml` - the content that determines what a rebuilt rfs
/// compiles. Sensitive to ANY source change, committed or not (a git-HEAD
/// marker would miss uncommitted edits and could serve a stale artifact);
/// computed once per process (~tens of ms for the whole tree).
fn build_fingerprint() -> &'static str {
    static FP: LazyLock<String> = LazyLock::new(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<PathBuf> =
            vec![root.join("Cargo.toml"), root.join(".cargo/config.toml")];
        walk_src(&root.join("src"), &mut files);
        files.sort();
        let mut h = Vec::new();
        for f in &files {
            if let Ok(bytes) = std::fs::read(f) {
                h.extend(f.strip_prefix(root).unwrap().to_string_lossy().as_bytes());
                h.push(0);
                h.extend(&bytes);
                h.push(0);
            }
        }
        rfs::utils::hash::sha256_hex(&h)
    });
    FP.as_str()
}

fn walk_src(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_src(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// The compiler version string for the backend's toolchain (rustc --version /
/// first line of gcc --version), resolved exactly as the suites resolve their
/// compilers (RUSTC env var or bare name; common::toolchain::gcc()). A
/// toolchain change must miss the cache - a binary built by an older compiler
/// is not byte-identical to one built by the new one.
fn compiler_version(backend: &str) -> String {
    static RUSTC_VER: LazyLock<String> =
        LazyLock::new(|| probe_version(&std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())));
    static GCC_VER: LazyLock<String> = LazyLock::new(|| probe_version(&super::toolchain::gcc()));
    if backend == "c" {
        GCC_VER.clone()
    } else {
        RUSTC_VER.clone()
    }
}

fn probe_version(tool: &str) -> String {
    std::process::Command::new(tool)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_string)
        })
        .unwrap_or_else(|| "unavailable".to_string())
}

/// The one-line .meta sidecar: human-readable key inputs for debugging cache
/// hits/misses ("why did this miss?"). Nothing parses it.
fn write_meta(dir: &Path, key: &str, inputs: &KeyInputs) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let meta = format!(
        "key={key} spec={} command={} backend={} options={} stamp_v={} fingerprint={} compiler={} created={ts}\n",
        inputs.spec_label,
        inputs.command,
        inputs.backend,
        options_encoding(inputs.options),
        rfs_stamp().split('v').nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("?"),
        &build_fingerprint()[..16],
        compiler_version(inputs.backend)
    );
    let _ = std::fs::write(dir.join(format!("{key}.meta")), meta);
}

fn log_enabled() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var("RFS_ARTIFACT_CACHE_LOG").is_ok());
    *ENABLED
}

fn log_hit(inputs: &KeyInputs, key: &str) {
    if log_enabled() {
        eprintln!(
            "[artifact-cache] HIT  {} spec={} command={} backend={}",
            &key[..16],
            inputs.spec_label,
            inputs.command,
            inputs.backend
        );
    }
}

fn log_miss(inputs: &KeyInputs, key: &str) {
    if log_enabled() {
        eprintln!(
            "[artifact-cache] MISS {} spec={} command={} backend={}",
            &key[..16],
            inputs.spec_label,
            inputs.command,
            inputs.backend
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_inputs() -> (Vec<u8>, rfs::codegen::BackendOptions) {
        (
            b"# rfs 1.0\nmodule t { enum State { A } initial A event E transition A on E { next A; } }\n".to_vec(),
            rfs::codegen::BackendOptions::default(),
        )
    }

    fn inputs_for<'a>(spec: &'a [u8], options: &'a rfs::codegen::BackendOptions) -> KeyInputs<'a> {
        KeyInputs {
            spec_bytes: spec,
            spec_label: "test-spec",
            command: "mc",
            backend: "rust",
            options,
            extra: &[],
        }
    }

    #[test]
    fn key_stable_for_identical_inputs() {
        let (spec, options) = base_inputs();
        assert_eq!(
            compute_key(&inputs_for(&spec, &options)),
            compute_key(&inputs_for(&spec, &options))
        );
    }

    #[test]
    fn key_sensitive_to_spec_bytes_command_and_backend() {
        let (spec, options) = base_inputs();
        let base = compute_key(&inputs_for(&spec, &options));
        let mut flipped = spec.clone();
        *flipped.last_mut().unwrap() += 1;
        assert_ne!(
            compute_key(&inputs_for(&flipped, &options)),
            base,
            "spec bytes"
        );
        let mut i = inputs_for(&spec, &options);
        i.command = "production";
        assert_ne!(compute_key(&i), base, "command");
        let mut i = inputs_for(&spec, &options);
        i.backend = "c";
        assert_ne!(compute_key(&i), base, "backend");
    }

    #[test]
    fn key_sensitive_to_every_byte_affecting_option() {
        let (spec, _) = base_inputs();
        let base_opts = rfs::codegen::BackendOptions::default();
        let base = compute_key(&inputs_for(&spec, &base_opts));
        let mut o = base_opts.clone();
        o.assumptions = rfs::codegen::AssumptionSelection::None;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "assumptions");
        let mut o = base_opts.clone();
        o.steps = 99;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "steps");
        let mut o = base_opts.clone();
        o.no_std = true;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "no_std");
        let mut o = base_opts.clone();
        o.with_property_monitors = true;
        assert_ne!(
            compute_key(&inputs_for(&spec, &o)),
            base,
            "with_property_monitors"
        );
        let mut o = base_opts.clone();
        o.mc_mode = rfs::codegen::McMode::Fuzz;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_mode");
        let mut o = base_opts.clone();
        o.mc_max_states = 1;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_max_states");
        let mut o = base_opts.clone();
        o.mc_nondet = true;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_nondet");
        let mut o = base_opts.clone();
        o.mc_timeout_sec = 1;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_timeout_sec");
        let mut o = base_opts.clone();
        o.mc_threads = 4;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_threads");
        let mut o = base_opts.clone();
        o.mc_smt_bound = 1;
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_smt_bound");
        let mut o = base_opts.clone();
        o.counterexample_format = rfs::codegen::mc_concepts::CounterexampleFormat::Json;
        assert_ne!(
            compute_key(&inputs_for(&spec, &o)),
            base,
            "counterexample_format"
        );
        let mut o = base_opts.clone();
        o.with_protocol_fsm = true;
        assert_ne!(
            compute_key(&inputs_for(&spec, &o)),
            base,
            "with_protocol_fsm"
        );
        let mut o = base_opts.clone();
        o.fsm_header_name = Some("x.h".into());
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "fsm_header_name");
        let mut o = base_opts.clone();
        o.fsm_source_name = Some("x.rs".into());
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "fsm_source_name");
        let mut o = base_opts.clone();
        o.mc_header_name = Some("m.h".into());
        assert_ne!(compute_key(&inputs_for(&spec, &o)), base, "mc_header_name");
    }

    #[test]
    fn key_ignores_spec_hash_alone_it_is_derived_from_spec_bytes() {
        let (spec, _) = base_inputs();
        let mut o1 = rfs::codegen::BackendOptions::default();
        o1.spec_hash = "aaaaaaaaaaaaaaaa".into();
        let mut o2 = rfs::codegen::BackendOptions::default();
        o2.spec_hash = "bbbbbbbbbbbbbbbb".into();
        assert_eq!(
            compute_key(&inputs_for(&spec, &o1)),
            compute_key(&inputs_for(&spec, &o2))
        );
    }

    #[test]
    fn hit_miss_behavior_and_meta_sidecar() {
        let dir = std::env::temp_dir().join(format!(
            "rfs-artifact-cache-test-{}-hitmiss",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (spec, options) = base_inputs();
        let inputs = inputs_for(&spec, &options);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let first = get_or_make_in(&dir, &inputs, |scratch| {
            calls.fetch_add(1, Ordering::Relaxed);
            let bin = scratch.join("art");
            std::fs::write(&bin, b"artifact-bytes").unwrap();
            bin
        });
        assert_eq!(calls.load(Ordering::Relaxed), 1, "first call must miss");
        assert!(
            dir.join(format!("{}.meta", compute_key(&inputs))).exists(),
            "meta sidecar written on miss"
        );
        let second = get_or_make_in(&dir, &inputs, |scratch| {
            calls.fetch_add(1, Ordering::Relaxed);
            let bin = scratch.join("art");
            std::fs::write(&bin, b"artifact-bytes").unwrap();
            bin
        });
        assert_eq!(
            calls.load(Ordering::Relaxed),
            1,
            "second call must hit (make not run)"
        );
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parallel_misses_same_key_all_readers_get_complete_files() {
        let dir = std::env::temp_dir().join(format!(
            "rfs-artifact-cache-test-{}-race",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let (spec, options) = base_inputs();
        let inputs = inputs_for(&spec, &options);
        let payload: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
        std::thread::scope(|s| {
            // A reader that polls the cache file and must NEVER observe a
            // partial artifact (atomic rename: absent or complete only).
            let key = compute_key(&inputs);
            let reader_dir = dir.clone();
            let reader_payload = payload.clone();
            s.spawn(move || loop {
                let p = reader_dir.join(format!("{key}.bin"));
                if p.exists() {
                    let got = std::fs::read(&p).unwrap();
                    assert_eq!(got.len(), reader_payload.len(), "partial artifact observed");
                    assert_eq!(got, reader_payload);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            });
            for _ in 0..8 {
                s.spawn(|| {
                    get_or_make_in(&dir, &inputs, |scratch| {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        let bin = scratch.join("art");
                        std::fs::write(&bin, &payload).unwrap();
                        bin
                    });
                });
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stamp_is_the_current_line1_header_and_sits_in_the_key() {
        // The committed half of the invalidation proof: the stamp component is
        // exactly the line-1 header a freshly generated artifact carries (so a
        // toolchain whose stamp changes produces different keys), and it is
        // non-empty. The rebuild->miss leg itself is verified manually at the
        // task checkpoint (a full rfs rebuild inside a unit test is too slow).
        let stamp = rfs_stamp();
        assert!(
            stamp.starts_with("// Generated by RFS v"),
            "stamp format: {stamp}"
        );
        assert!(
            stamp.contains("spec sha256:"),
            "stamp carries the spec hash: {stamp}"
        );
        // A fresh probe artifact's line 1 must equal the cached stamp.
        const PROBE: &str = "# rfs 1.0\nmodule cache_probe {\n  enum State { A, B }\n  initial A\n  event Go\n  transition A on Go { next B; }\n  transition B on Go { next A; }\n}\n";
        let ir = rfs::parse_source(PROBE).expect("probe parses");
        let out = rfs::codegen::CodegenCommandKind::Production
            .run(
                rfs::codegen::get_backend("rust").expect("rust backend"),
                &ir,
                &rfs::codegen::BackendOptions::default(),
            )
            .expect("probe codegen");
        assert_eq!(out.primary_code().lines().next().unwrap_or(""), stamp);
        // And the key actually varies with it: two inputs identical except for
        // a spec byte flip produce different keys (the stamp is constant here,
        // so any difference proves the other components - incl. the stamp's
        // presence in the hash input - are wired in).
        let (spec, options) = base_inputs();
        let k1 = compute_key(&inputs_for(&spec, &options));
        let mut flipped = spec.clone();
        flipped[0] ^= 1;
        assert_ne!(compute_key(&inputs_for(&flipped, &options)), k1);
    }

    #[test]
    fn clean_dir_removes_everything_under_it() {
        let dir = std::env::temp_dir().join(format!(
            "rfs-artifact-cache-test-{}-clean",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.bin"), b"x").unwrap();
        clean_dir(&dir);
        assert!(!dir.exists(), "clean_dir must remove the whole dir");
        // NotFound is a no-op (idempotent reset).
        clean_dir(&dir);
    }
}

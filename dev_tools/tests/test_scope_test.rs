//! Phase 19 tasks 1-2: test-scope end-to-end on a fixture repo.
//! The fixtures under tests/fixtures/test_scope/ are a committed synthetic
//! mini-repo (two inventories encoding known scopes, the pipeline root, a
//! helper chain, an inline test fn, a data file, and - task 2 - fake
//! codegen/CLI/diagram registries with their own bridge tables) - the tests
//! never touch the real repository tree except the availability-gated
//! registry sync checks (which walk the live registries when run from the
//! committed tree).

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/test_scope")
}

/// Copy the fixture repo to a fresh temp dir (the drift negative controls
/// mutate the copy - the committed fixture must stay in sync).
fn copy_fixture_to_temp(tag: &str) -> PathBuf {
    let src = fixture();
    let dst = std::env::temp_dir().join(format!("rfs-dev-fixture-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)?.flatten() {
            let p = entry.path();
            let t = to.join(entry.file_name());
            if p.is_dir() {
                copy_dir(&p, &t)?;
            } else {
                std::fs::copy(&p, &t)?;
            }
        }
        Ok(())
    }
    copy_dir(&src, &dst).expect("fixture copy must succeed");
    dst
}

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rfs-dev"))
        .args(args)
        .output()
        .expect("rfs-dev binary must exist and run");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn scope(args: &[&str]) -> (i32, String, String) {
    let root = fixture();
    let mut full = vec!["test-scope"];
    full.extend_from_slice(args);
    full.push("--root");
    full.push(root.to_str().unwrap());
    run(&full)
}

/// Seed A: the closure walks A -> helper H -> t_one AND A -> inline_t; the
/// selection is {t_one, inline_t} - the helper is traversed, never selected.
/// The bridges line reports the fixture dispatch map's 3 materialized virtual
/// edges (the three codegen roots x emit_fake_fsm) even though none apply to
/// this seed.
#[test]
fn symbol_alpha_selects_the_helper_chain_and_inline_test() {
    let (code, out, _err) = scope(&["--symbol", "src/a.rs::alpha"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 1 changed items, 4 affected identifiers, 2 runnable tests, 2 suites\n".to_string()
            + "bridges: 3 virtual edges, 0 data rules applied\n"
            + "rationale:\n"
            + "  src/a.rs::alpha -> no root -> 2 test(s)\n"
            + "run:\n"
            + "  cargo test --lib   (1 fns)\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// Seed B: direct edge to t_two only.
#[test]
fn symbol_beta_selects_only_t_two() {
    let (code, out, _err) = scope(&["--symbol", "src/b.rs::beta"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 1 changed items, 2 affected identifiers, 1 runnable tests, 1 suites\n".to_string()
            + "bridges: 3 virtual edges, 0 data rules applied\n"
            + "rationale:\n"
            + "  src/b.rs::beta -> no root -> 1 test(s)\n"
            + "run:\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// Seed the pipeline root: the GLOBAL CHANGE verdict replaces the suite list
/// even though a selection exists (t_three depends on the root) - the verdict
/// wins over the list. The bridges line is printed before the verdict.
#[test]
fn symbol_pipeline_root_prints_global_verdict() {
    let (code, out, _err) = scope(&["--symbol", "src/lang/parser.rs::parse_source"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 1 changed items, 2 affected identifiers, 1 runnable tests, 1 suites\n"
            .to_string()
            + "bridges: 3 virtual edges, 0 data rules applied\n"
            + "GLOBAL CHANGE - full matrix required (reached pipeline roots: src/lang/parser.rs::parse_source)\n"
    );
}

/// --files seeds every inventory row of the named file (no git involved).
#[test]
fn files_mode_seeds_the_whole_file() {
    let (code, out, _err) = scope(&["--files", "src/a.rs"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 2 changed items, 4 affected identifiers, 2 runnable tests, 2 suites\n"
            .to_string()
            + "bridges: 3 virtual edges, 0 data rules applied\n"
            + "rationale:\n"
            + "  src/a.rs::alpha -> no root -> 2 test(s)\n"
            + "  src/a.rs::tests::inline_t -> no root -> 1 test(s)\n" // itself (a seed is always in its own closure)
            + "run:\n"
            + "  cargo test --lib   (1 fns)\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// A changed data file is post-selected by the fixture's data rule
/// (examples/valid/*.rfs -> t_test): the rationale line names the rule and
/// the command, and the suite appears in the run section.
#[test]
fn data_file_selects_via_the_data_rule() {
    let (code, out, _err) = scope(&["--files", "examples/valid/01_fixture.rfs"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 0 changed items, 0 affected identifiers, 0 runnable tests, 1 suites\n".to_string()
            + "bridges: 3 virtual edges, 1 data rules applied\n"
            + "rationale:\n"
            + "  examples/valid/01_fixture.rfs -> data rule: cargo test --test t_test\n"
            + "run:\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// A data file matching NO rule still passes through selecting nothing.
#[test]
fn unmatched_data_file_selects_nothing() {
    let (code, out, _err) = scope(&["--files", "docs/notes.md"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 0 changed items, 0 affected identifiers, 0 runnable tests, 0 suites\n".to_string()
            + "bridges: 3 virtual edges, 0 data rules applied\n"
            + "rationale:\n"
            + "  docs/notes.md -> data file (no tests selected)\n"
            + "run: (none - empty scope)\n"
    );
}

/// --json emits the machine-readable scope document with the pinned key set.
#[test]
fn json_output_is_parseable_and_pinned() {
    let (code, out, _err) = scope(&["--symbol", "src/a.rs::alpha", "--json"]);
    assert_eq!(code, 0);
    assert_eq!(
        out.trim_end(),
        "{\"changed_items\":[\"src/a.rs::alpha\"],\"data_files\":[],\"affected_identifiers\":4,"
            .to_string()
            + "\"global_change\":false,\"roots\":[],"
            + "\"tests\":{\"cargo test --lib\":1,\"cargo test --test t_test\":1},\"runnable_tests\":2}"
    );
}

/// --dump-reverse prints one line per reverse edge (the full index -
/// inventory edges AND the dispatch map's virtual edges).
#[test]
fn dump_reverse_prints_the_edge_list() {
    let (code, out, _err) = scope(&["--dump-reverse"]);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        9,
        "expected exactly nine reverse edges (5 inventory + 1 t_bridge + 3 virtual), got:\n{out}"
    );
    for edge in [
        "src/a.rs::tests::inline_t <- src/a.rs::alpha",
        "tests/common/h.rs::helper <- src/a.rs::alpha",
        "tests/t_test.rs::t_two <- src/b.rs::beta",
        "tests/t_test.rs::t_three <- src/lang/parser.rs::parse_source",
        "tests/t_test.rs::t_one <- tests/common/h.rs::helper",
        "tests/t_test.rs::t_bridge <- src/codegen/mod.rs::CodegenCommandKind::run",
        "src/codegen/mod.rs::CodegenCommandKind::run <- src/codegen/backends/fake/fsm.rs::emit_fake_fsm",
        "src/codegen/mod.rs::CodegenCommandKind::run_module <- src/codegen/backends/fake/fsm.rs::emit_fake_fsm",
        "src/codegen/mod.rs::get_backend <- src/codegen/backends/fake/fsm.rs::emit_fake_fsm",
    ] {
        assert!(lines.contains(&edge), "missing edge `{edge}` in:\n{out}");
    }
}

/// Usage errors: conflicting seed modes and unknown flags exit 2.
#[test]
fn usage_errors_exit_2() {
    let (code, _out, err) = scope(&["--symbol", "src/a.rs::alpha", "--files", "src/b.rs"]);
    assert_eq!(
        code, 2,
        "conflicting seed modes must be a usage error: {err}"
    );
    let (code, _out, err) = scope(&["--bogus"]);
    assert_eq!(code, 2, "unknown flag must be a usage error: {err}");
    let (code, _out, err) = scope(&["--files"]);
    assert_eq!(
        code, 2,
        "--files without arguments must be a usage error: {err}"
    );
}

/// An unknown symbol is an operational failure (exit 1), not a usage error.
#[test]
fn unknown_symbol_exits_1() {
    let (code, _out, err) = scope(&["--symbol", "src/a.rs::nope"]);
    assert_eq!(code, 1, "unknown symbol must exit 1: {err}");
    assert!(
        err.contains("no inventory row for symbol"),
        "pointed message expected: {err}"
    );
}

/// --strict on a NON-bridged file: same selection as the default (a.rs has no
/// virtual edges), but the bridges line says off and stderr carries the
/// unbridged warning.
#[test]
fn strict_on_unbridged_file_keeps_the_selection_and_warns() {
    let (code, out_plain, _e1) = scope(&["--symbol", "src/a.rs::alpha"]);
    let (code2, out_strict, err_strict) = scope(&["--symbol", "src/a.rs::alpha", "--strict"]);
    assert_eq!(code, 0);
    assert_eq!(code2, 0);
    assert!(out_strict.contains("bridges: off (--strict - unbridged inventory scope)"));
    assert!(
        err_strict.contains("warning: --strict"),
        "stderr warning expected: {err_strict}"
    );
    // Same selection: everything after the scope + bridges lines is identical.
    let plain_body = out_plain.lines().skip(2).collect::<Vec<_>>().join("\n");
    let strict_body = out_strict.lines().skip(2).collect::<Vec<_>>().join("\n");
    assert_eq!(plain_body, strict_body);
}

// --- task 2: bridge application + registry sync ----------------------------

/// The dispatch bridge works end-to-end on the fixture: seeding the bridged
/// leaf (emit_fake_fsm) selects t_bridge ONLY through the virtual edge
/// (no inventory row connects them directly).
#[test]
fn bridge_selects_t_bridge_for_the_fake_backend_file() {
    let (code, out, _err) = scope(&["--files", "src/codegen/backends/fake/fsm.rs"]);
    assert_eq!(code, 0);
    assert!(out.contains("1 runnable tests, 1 suites"), "got:\n{out}");
    assert!(out.contains("cargo test --test t_test"), "got:\n{out}");
}

/// The same seed with --strict selects NOTHING (the virtual edge is skipped)
/// - the under-selection the warning exists to make visible.
#[test]
fn strict_on_bridged_file_selects_nothing() {
    let (code, out, err) = scope(&["--files", "src/codegen/backends/fake/fsm.rs", "--strict"]);
    assert_eq!(code, 0);
    assert!(out.contains("0 runnable tests, 0 suites"), "got:\n{out}");
    assert!(out.contains("run: (none - empty scope)"), "got:\n{out}");
    assert!(err.contains("warning: --strict"));
}

/// The dispatch-map sync check passes on the committed fixture (the fake
/// registries and the fixture table agree in both directions).
#[test]
fn dispatch_map_sync_fixture_in_sync() {
    let drift = rfs_dev::test_scope::dispatch_map_drift(&fixture());
    assert!(
        drift.is_ok(),
        "fixture dispatch map drifted: {:?}",
        drift.err()
    );
}

/// The dispatch-map sync check fails when a table row is deleted (missing-row
/// direction) and when the table gains a row with no source counterpart
/// (stale-row direction).
#[test]
fn dispatch_map_drift_detected_both_directions() {
    // Missing row: delete one table row.
    let tmp = copy_fixture_to_temp("dispatch-missing");
    let table = tmp.join("dev_tools/data/dispatch_map.tsv");
    let text = std::fs::read_to_string(&table).unwrap();
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("src/codegen/mod.rs::get_backend"))
        .collect();
    std::fs::write(&table, kept.join("\n") + "\n").unwrap();
    let drift = rfs_dev::test_scope::dispatch_map_drift(&tmp).unwrap_err();
    assert!(
        drift
            .iter()
            .any(|m| m.starts_with("missing row: src/codegen/mod.rs::get_backend")),
        "expected missing-row drift, got: {drift:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);

    // Stale row: add a table row no registry entry supports.
    let tmp = copy_fixture_to_temp("dispatch-stale");
    let table = tmp.join("dev_tools/data/dispatch_map.tsv");
    let mut text = std::fs::read_to_string(&table).unwrap();
    // Insert at the stale row's own sorted position (before the real fakecmd
    // row) so the loader accepts the table and the drift logic sees it.
    let pos = text
        .find("src/cli/commands/fakecmd.rs::run_cli\t")
        .expect("fakecmd row present");
    text.insert_str(
        pos,
        "src/cli/commands/fakecmd.rs::run_cli\tsrc/cli/commands/diagram/fakefmt.rs\n",
    );
    std::fs::write(&table, text).unwrap();
    let drift = rfs_dev::test_scope::dispatch_map_drift(&tmp).unwrap_err();
    assert!(
        drift
            .iter()
            .any(|m| m.starts_with("stale row: src/cli/commands/fakecmd.rs::run_cli")),
        "expected stale-row drift, got: {drift:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);

    // Source-side drift: a new backend module appears in the registry + on
    // disk but the table was not extended.
    let tmp = copy_fixture_to_temp("dispatch-newbackend");
    std::fs::create_dir_all(tmp.join("src/codegen/backends/newfake")).unwrap();
    std::fs::write(
        tmp.join("src/codegen/backends/newfake/mod.rs"),
        "pub static NEW: () = ();\n",
    )
    .unwrap();
    let cg = tmp.join("src/codegen/mod.rs");
    let mut text = std::fs::read_to_string(&cg).unwrap();
    text = text.replace(
        "const ALL_BACKENDS: &[&Backend] = &[&fake::FAKE_BACKEND];",
        "const ALL_BACKENDS: &[&Backend] = &[&fake::FAKE_BACKEND, &newfake::NEW];",
    );
    std::fs::write(&cg, text).unwrap();
    let drift = rfs_dev::test_scope::dispatch_map_drift(&tmp).unwrap_err();
    assert!(
        drift
            .iter()
            .any(|m| m.contains("src/codegen/backends/newfake/mod.rs")),
        "expected drift naming the new backend file, got: {drift:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The data-rules sync check passes on the committed fixture (t_test exists
/// as a test binary; the examples/valid walker constant is covered).
#[test]
fn data_rules_sync_fixture_in_sync() {
    let drift = rfs_dev::test_scope::data_rules_drift(&fixture());
    assert!(
        drift.is_ok(),
        "fixture data rules drifted: {:?}",
        drift.err()
    );
}

/// The data-rules sync check fails when a rule names a suite that does not
/// exist as a test binary, and when a walker's directory constant is not
/// covered by any rule.
#[test]
fn data_rules_drift_detected() {
    // Unknown suite: point the rule at a binary that does not exist.
    let tmp = copy_fixture_to_temp("rules-badsuite");
    let table = tmp.join("dev_tools/data/data_rules.tsv");
    let mut text = std::fs::read_to_string(&table).unwrap();
    text = text.replace(
        "examples/valid/*.rfs\tt_test",
        "examples/valid/*.rfs\tghost_test",
    );
    std::fs::write(&table, text).unwrap();
    let drift = rfs_dev::test_scope::data_rules_drift(&tmp).unwrap_err();
    assert!(
        drift.iter().any(|m| m.contains("ghost_test")),
        "expected unknown-suite drift, got: {drift:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);

    // Uncovered walker: a test file gains a join() constant no rule covers.
    let tmp = copy_fixture_to_temp("rules-uncovered");
    let walker = tmp.join("tests/walk_test.rs");
    std::fs::write(
        &walker,
        "fn root() -> std::path::PathBuf { std::path::PathBuf::from(\".\") }\n\
         #[test]\n\
         fn walks_uncornered() { let _ = root().join(\"examples/uncornered\"); }\n",
    )
    .unwrap();
    let drift = rfs_dev::test_scope::data_rules_drift(&tmp).unwrap_err();
    assert!(
        drift.iter().any(|m| m.contains("examples/uncornered")),
        "expected uncovered-walker drift, got: {drift:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Real-tree sync (availability-gated): when run from the committed tree the
/// live registries must agree with dev_tools/data/dispatch_map.tsv. Skips
/// with a note when dev_tools was copied out of the repository.
#[test]
fn real_tree_dispatch_map_in_sync() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    if !repo.join("src/codegen/mod.rs").is_file() {
        eprintln!("SKIP: not run from the RFS repository root (no src/codegen/mod.rs)");
        return;
    }
    let drift = rfs_dev::test_scope::dispatch_map_drift(&repo);
    assert!(
        drift.is_ok(),
        "live dispatch map drifted: {:?}",
        drift.err()
    );
}

/// Real-tree sync (availability-gated): the live corpus walkers must all be
/// covered by dev_tools/data/data_rules.tsv, and every suite it names must
/// exist. Skips with a note outside the repository.
#[test]
fn real_tree_data_rules_in_sync() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    if !repo.join("src/codegen/mod.rs").is_file() {
        eprintln!("SKIP: not run from the RFS repository root (no src/codegen/mod.rs)");
        return;
    }
    let drift = rfs_dev::test_scope::data_rules_drift(&repo);
    assert!(drift.is_ok(), "live data rules drifted: {:?}", drift.err());
}

// --- task 3: --check / --debt / --verify-edges -----------------------------

fn wrong_edge_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/test_scope/wrong_edge")
}

fn missing_bridge_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/test_scope/missing_bridge")
}

/// --check on a src-only change (beta reaches only tests/t_test.rs, and the
/// diff touches no in-scope test file) prints the WARNING block naming the
/// suite and the reaching item, and exits 0.
#[test]
fn check_warns_on_src_only_change() {
    let (code, out, err) = scope(&["--check", "--files", "src/b.rs"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.starts_with("WARNING: these suites cover your change but were neither updated nor run"),
        "got:\n{out}"
    );
    assert!(
        out.contains("cargo test --test t_test <- items: src/b.rs::beta"),
        "suite + reaching item expected:\n{out}"
    );
}

/// --check when the diff touches an in-scope test file prints the covered line
/// and exits 0.
#[test]
fn check_covered_when_in_scope_test_touched() {
    let (code, out, err) = scope(&["--check", "--files", "src/b.rs", "tests/t_test.rs"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.starts_with("scope covered: 1 in-scope test file(s) touched"),
        "got:\n{out}"
    );
}

/// --check on a data-file change matching no rule prints the empty-scope line
/// plus the data-rule-gap warning, and exits 0.
#[test]
fn check_empty_scope_warns_data_rule_gap() {
    let (code, out, err) = scope(&["--check", "--files", "docs/notes.md"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.starts_with("no test scope (data-only or doc-only change)"),
        "got:\n{out}"
    );
    assert!(
        out.contains("matched no data rule - a task-2 table gap?"),
        "rule-gap warning expected:\n{out}"
    );
}

/// --check --json emits the machine-readable gate document.
#[test]
fn check_json_is_parseable() {
    let (code, out, err) = scope(&["--check", "--files", "src/b.rs", "--json"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("\"empty\":false"), "got:\n{out}");
    assert!(out.contains("\"covered\":false"), "got:\n{out}");
    assert!(out.contains("cargo test --test t_test"), "got:\n{out}");
}

/// The wrong-edge fixture: --verify-edges detects BOTH the missing edge
/// (real_dep called, not in Depends) and the stale edge (ghost_dep in Depends,
/// never called), and reports the clean file as having no mismatches.
#[test]
fn verify_edges_detects_missing_and_stale_on_wrong_edge_fixture() {
    let root = wrong_edge_fixture();
    let (code, out, err) = run(&[
        "test-scope",
        "--verify-edges",
        "--files",
        "tests/we_test.rs",
        "src/we.rs",
        "--root",
        root.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.contains("MISSING EDGE"),
        "expected a missing edge:\n{out}"
    );
    assert!(out.contains("STALE EDGE"), "expected a stale edge:\n{out}");
    assert!(
        out.contains("src/we.rs::real_dep"),
        "missing edge must name real_dep:\n{out}"
    );
    assert!(
        out.contains("src/we.rs::ghost_dep"),
        "stale edge must name ghost_dep:\n{out}"
    );
    assert!(
        out.contains("verify-edges src/we.rs: no edge mismatches"),
        "clean file expected:\n{out}"
    );
}

/// The missing-bridge fixture: --debt shows the unbridged ghost backend with
/// zero reachable tests + the broken-bridge tag, while the bridged fake backend
/// is nonzero.
#[test]
fn debt_tags_unbridged_backend_on_missing_bridge_fixture() {
    let root = missing_bridge_fixture();
    let (code, out, err) = run(&["test-scope", "--debt", "--root", root.to_str().unwrap()]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(
        out.contains("src/codegen/backends/ghost/fsm.rs\t0\t-"),
        "ghost file must show zero tests:\n{out}"
    );
    assert!(
        out.contains("possible broken bridge - check dispatch_map.tsv"),
        "broken-bridge tag expected:\n{out}"
    );
    let fake_line = out
        .lines()
        .find(|l| l.contains("src/codegen/backends/fake/fsm.rs"))
        .unwrap_or("");
    assert!(
        !fake_line.contains("\t0\t"),
        "bridged backend must be nonzero:\n{out}"
    );
}

/// --debt --json emits the machine-readable debt document (the ghost file is
/// flagged broken_bridge).
#[test]
fn debt_json_is_parseable_on_missing_bridge_fixture() {
    let root = missing_bridge_fixture();
    let (code, out, err) = run(&[
        "test-scope",
        "--debt",
        "--json",
        "--root",
        root.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("\"broken_bridge\":true"), "got:\n{out}");
    assert!(
        out.contains("src/codegen/backends/ghost/fsm.rs"),
        "ghost file expected:\n{out}"
    );
}

/// Usage errors: combining two output modes, or --debt with a seed mode, exits 2.
#[test]
fn task3_usage_errors_exit_2() {
    let (code, _o, err) = scope(&["--check", "--dump-reverse"]);
    assert_eq!(code, 2, "two output modes must be a usage error: {err}");
    let (code, _o, err) = scope(&["--debt", "--files", "src/a.rs"]);
    assert_eq!(
        code, 2,
        "--debt with a seed mode must be a usage error: {err}"
    );
    let (code, _o, err) = scope(&["--check", "--debt"]);
    assert_eq!(code, 2, "--check + --debt must be a usage error: {err}");
}

//! Phase 19 task 1: test-scope end-to-end on a fixture repo.
//! The fixtures under tests/fixtures/test_scope/ are a committed synthetic
//! mini-repo (two inventories encoding known scopes, the pipeline root, a
//! helper chain, an inline test fn, and a data file) - the tests never touch
//! the real repository tree (the real-tree spot checks are recorded in the
//! task status file).

use std::path::{Path, PathBuf};
use std::process::Command;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/test_scope")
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
#[test]
fn symbol_alpha_selects_the_helper_chain_and_inline_test() {
    let (code, out, _err) = scope(&["--symbol", "src/a.rs::alpha"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 1 changed items, 4 affected identifiers, 2 runnable tests, 2 suites\n".to_string()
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
            + "rationale:\n"
            + "  src/b.rs::beta -> no root -> 1 test(s)\n"
            + "run:\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// Seed the pipeline root: the GLOBAL CHANGE verdict replaces the suite list
/// even though a selection exists (t_three depends on the root) - the verdict
/// wins over the list.
#[test]
fn symbol_pipeline_root_prints_global_verdict() {
    let (code, out, _err) = scope(&["--symbol", "src/lang/parser.rs::parse_source"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 1 changed items, 2 affected identifiers, 1 runnable tests, 1 suites\n"
            .to_string()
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
            + "rationale:\n"
            + "  src/a.rs::alpha -> no root -> 2 test(s)\n"
            + "  src/a.rs::tests::inline_t -> no root -> 1 test(s)\n" // itself (a seed is always in its own closure)
            + "run:\n"
            + "  cargo test --lib   (1 fns)\n"
            + "  cargo test --test t_test   (1 fns)\n"
    );
}

/// A non-.rs file passes through as a data-file entry selecting nothing
/// (data rules land in task 2).
#[test]
fn data_file_passes_through_selecting_nothing() {
    let (code, out, _err) = scope(&["--files", "examples/valid/01_fixture.rfs"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "scope: 0 changed items, 0 affected identifiers, 0 runnable tests, 0 suites\n".to_string()
            + "rationale:\n"
            + "  examples/valid/01_fixture.rfs -> data file (no tests selected)\n"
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

/// --dump-reverse prints one line per reverse edge (the full index).
#[test]
fn dump_reverse_prints_the_edge_list() {
    let (code, out, _err) = scope(&["--dump-reverse"]);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        5,
        "expected exactly five reverse edges, got:\n{out}"
    );
    for edge in [
        "src/a.rs::tests::inline_t <- src/a.rs::alpha",
        "tests/common/h.rs::helper <- src/a.rs::alpha",
        "tests/t_test.rs::t_two <- src/b.rs::beta",
        "tests/t_test.rs::t_three <- src/lang/parser.rs::parse_source",
        "tests/t_test.rs::t_one <- tests/common/h.rs::helper",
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

/// --strict is accepted in task 1 as a no-op alias of the default (bridges do
/// not exist yet) - same output as without it.
#[test]
fn strict_is_a_no_op_alias_until_bridges_land() {
    let (code, out_plain, _e1) = scope(&["--symbol", "src/a.rs::alpha"]);
    let (code2, out_strict, _e2) = scope(&["--symbol", "src/a.rs::alpha", "--strict"]);
    assert_eq!(code, 0);
    assert_eq!(code2, 0);
    assert_eq!(out_plain, out_strict);
}

//! test-scope - the minimal related test set for a change (Phase 19 task 1).
//!
//! Computes the REVERSE closure over the structure inventories' Depends
//! columns: given the changed identifiers (from a git diff, an explicit file
//! list, or one symbol), select every runnable test that transitively depends
//! on them, map the selection to exact cargo commands, and print an
//! explainable rationale table. A change reaching a pipeline root (parser
//! entry, validator entry, IR wire format) prints the GLOBAL CHANGE verdict
//! instead of a suite list - scoping a pipeline root degenerates to "run
//! everything", and the tool says so explicitly.
//!
//! Task 1 is the pure inventory-edge scope: no dispatch/data bridge tables
//! (task 2), no --check/--debt verbs (task 3). `--strict` is accepted as a
//! no-op alias of the default so the flag surface is stable for task 2.
//! Read-only: never writes anything.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::context::{file_part, load_inventories, Row};

/// Pipeline roots: a change whose reverse closure reaches ANY of these is a
/// GLOBAL change (the full matrix is mandatory). The parser entry and the IR
/// wire format are the two choke points every suite flows through (the
/// prototype measured parse_source -> 389 runnable tests / 20 suites - every
/// suite parses first, so scoping a root IS "run everything"). Validation is
/// deliberately NOT a root: validate_ir's blast radius is already captured by
/// the reverse closure (a leaf-check change reaches only the tests that
/// exercise that check), so keeping it a root would make EVERY validator edit
/// global and defeat scoping for the project's most common change class.
pub const PIPELINE_ROOTS: &[&str] = &[
    "src/lang/parser.rs::parse_source",
    "src/lang/ir.rs::Ir::to_json",
    "src/lang/ir.rs::Ir::from_json",
];

/// The reverse index: dependency identifier -> the (sorted) identifiers that
/// depend on it. Built from BOTH inventories in one graph - a test helper
/// depending on a src fn is an edge exactly like any other.
pub fn reverse_index(rows: &[Row]) -> HashMap<String, BTreeSet<String>> {
    let mut idx: HashMap<String, BTreeSet<String>> = HashMap::new();
    for row in rows {
        for dep in &row.depends {
            idx.entry(dep.clone())
                .or_default()
                .insert(row.identifier.clone());
        }
    }
    idx
}

/// Unbounded reverse BFS from `seeds`: the seeds plus everything that
/// transitively depends on them. Deterministic (BTreeSet). Identifiers not in
/// the inventory are kept in the result (they are reported, just not expanded).
pub fn reverse_closure(rows: &[Row], seeds: &[String]) -> BTreeSet<String> {
    let idx = reverse_index(rows);
    let known: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    let mut closure: BTreeSet<String> = seeds
        .iter()
        .filter(|s| known.contains(s.as_str()))
        .cloned()
        .collect();
    let mut frontier: Vec<String> = closure.iter().cloned().collect();
    while !frontier.is_empty() {
        let mut next = vec![];
        for id in &frontier {
            if let Some(deps) = idx.get(id) {
                for d in deps {
                    if closure.insert(d.clone()) {
                        next.push(d.clone());
                    }
                }
            }
        }
        frontier = next;
    }
    closure
}

/// Runnable-test filter: a test row is runnable iff its identifier is a
/// `tests/<name>_test.rs` fn (NOT tests/common/ helpers), an inline
/// `#[cfg(test)]` module fn (`::tests::` anywhere), or a crate-member test
/// file fn. Everything else in TEST_STRUCTURE.md is a helper - traversed by
/// the closure, never selected.
pub fn is_runnable_test(id: &str) -> bool {
    let file = file_part(id);
    if let Some(rest) = file.strip_prefix("tests/") {
        return rest.ends_with("_test.rs"); // tests/common/*.rs never ends in _test.rs
    }
    if id.contains("::tests::") {
        return true;
    }
    file.starts_with("crates/") && file.split('/').nth(2) == Some("tests")
}

/// The selection: runnable members of the closure, sorted.
pub fn select_tests(closure: &BTreeSet<String>) -> Vec<String> {
    closure
        .iter()
        .filter(|t| is_runnable_test(t))
        .cloned()
        .collect()
}

/// Map one runnable test identifier to its cargo command group key. Fuzz
/// targets are not cargo-testable (libFuzzer, nightly) - they map to the CI-
/// layer note instead of a command.
pub fn command_group(test_id: &str) -> String {
    let file = file_part(test_id);
    if let Some(name) = file.strip_prefix("tests/") {
        return format!("cargo test --test {}", name.trim_end_matches(".rs"));
    }
    if let Some(member) = file
        .strip_prefix("crates/")
        .and_then(|m| m.split('/').next())
    {
        if file.split('/').nth(2) == Some("tests") {
            let t = file.rsplit('/').next().unwrap_or("");
            return format!(
                "cargo test -p {member} --test {}",
                t.trim_end_matches(".rs")
            );
        }
        return format!("cargo test -p {member} --lib"); // inline tests in a member's src
    }
    if file.starts_with("fuzz/") {
        return "(fuzz targets - CI layer: toolchain_fuzz_test, not cargo-testable)".to_string();
    }
    "cargo test --lib".to_string() // inline tests in root src
}

/// Group the selection by command, preserving deterministic order.
pub fn group_by_command(tests: &[String]) -> BTreeMap<String, usize> {
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    for t in tests {
        *groups.entry(command_group(t)).or_insert(0) += 1;
    }
    groups
}

/// The pipeline roots the closure reached (sorted by their canonical order in
/// PIPELINE_ROOTS, not alphabetically - the verdict lists them as declared).
pub fn reached_roots(closure: &BTreeSet<String>) -> Vec<&'static str> {
    PIPELINE_ROOTS
        .iter()
        .copied()
        .filter(|r| closure.contains(*r))
        .collect()
}

/// One changed item's rationale line target: its own reverse closure's test
/// count and the roots IT reached (a per-item view of the global computation).
pub fn item_scope(rows: &[Row], item: &str) -> (usize, Vec<&'static str>) {
    let closure = reverse_closure(rows, &[item.to_string()]);
    (select_tests(&closure).len(), reached_roots(&closure))
}

// --- diff seeding ----------------------------------------------------------

/// 1-based line number of a byte offset (re-exported behavior of edit.rs's
/// line_of - kept local so this module has no edit.rs coupling beyond syn).
pub fn line_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())]
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        + 1
}

/// Extract every inventory-shaped item from a .rs file with its 1-based line
/// range: top-level fns/types (`<file>::<name>`), impl methods
/// (`<file>::<Type>::<method>`), and inline-module fns one level deep
/// (`<file>::tests::<fn>` - the inventory's inline-test convention). Items
/// syn cannot span (should not happen for files parsed from source) are
/// skipped.
pub fn item_line_ranges(text: &str, file: &str) -> Vec<(String, usize, usize)> {
    let Ok(parsed) = syn::parse_str::<syn::File>(text) else {
        return vec![];
    };
    let mut out = vec![];
    for item in &parsed.items {
        match item {
            syn::Item::Fn(f) => {
                let r = f.sig.ident.span().byte_range();
                out.push((
                    format!("{file}::{}", f.sig.ident),
                    line_of(text, r.start),
                    line_of(text, r.end),
                ));
            }
            syn::Item::Struct(s) => push_ident_range(&mut out, text, file, &s.ident),
            syn::Item::Enum(e) => push_ident_range(&mut out, text, file, &e.ident),
            syn::Item::Trait(t) => push_ident_range(&mut out, text, file, &t.ident),
            syn::Item::Type(t) => push_ident_range(&mut out, text, file, &t.ident),
            syn::Item::Impl(i) => {
                let syn::Type::Path(tp) = i.self_ty.as_ref() else {
                    continue;
                };
                let Some(type_name) = tp.path.get_ident() else {
                    continue;
                };
                for ii in &i.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        let r = m.sig.ident.span().byte_range();
                        out.push((
                            format!("{file}::{type_name}::{}", m.sig.ident),
                            line_of(text, r.start),
                            line_of(text, r.end),
                        ));
                    }
                }
            }
            syn::Item::Mod(m) => {
                // One level of inline module (the `mod tests` convention).
                let inner_items: &[syn::Item] = m
                    .content
                    .as_ref()
                    .map(|(_, i)| i.as_slice())
                    .unwrap_or_default();
                for inner in inner_items {
                    if let syn::Item::Fn(f) = inner {
                        let r = f.sig.ident.span().byte_range();
                        out.push((
                            format!("{file}::{}::{}", m.ident, f.sig.ident),
                            line_of(text, r.start),
                            line_of(text, r.end),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn push_ident_range(
    out: &mut Vec<(String, usize, usize)>,
    text: &str,
    file: &str,
    ident: &syn::Ident,
) {
    let r = ident.span().byte_range();
    out.push((
        format!("{file}::{ident}"),
        line_of(text, r.start),
        line_of(text, r.end),
    ));
}

/// The NEW-side changed line numbers from `git diff --unified=0` output:
/// every `@@ -a,b +c,d @@` hunk contributes lines c..c+d-1. Deletion-only
/// hunks (d == 0) contribute nothing (their lines no longer exist).
pub fn changed_lines(diff_output: &str) -> BTreeSet<usize> {
    let mut lines = BTreeSet::new();
    for line in diff_output.lines() {
        if let Some(body) = line.strip_prefix("@@ -") {
            // body: "a,b +c,d @@" (or "a +c @@" for unit hunks)
            let parts: Vec<&str> = body.splitn(2, ' ').collect();
            let _old_side = parts.first().copied().unwrap_or(""); // deletions contribute no NEW-side lines
                                                                  // The new-side token may carry a trailing " @@" (unit hunks) - take
                                                                  // its first space-delimited word, then strip the leading '+'.
            let new_side = parts
                .get(1)
                .and_then(|s| s.split(' ').next())
                .and_then(|s| s.strip_prefix('+'))
                .unwrap_or("");
            let (start, count) = match new_side.split_once(',') {
                Some((s, c)) => (s.parse::<usize>().ok(), c.parse::<usize>().ok()),
                None => (new_side.parse::<usize>().ok(), Some(1)),
            };
            if let (Some(s), Some(c)) = (start, count) {
                for l in s..s + c {
                    lines.insert(l);
                }
            }
        }
    }
    lines
}

/// Seeds from a git diff against `base`: every changed .rs file contributes the
/// inventory rows whose item line range intersects the file's changed hunks;
/// a file with no intersecting item (doc-comment-only change) or a deleted file
/// contributes ALL of its inventory rows (conservative). Non-.rs files are
/// returned as data-file entries (they select nothing in task 1 - data rules
/// land in task 2).
pub fn seeds_from_diff(
    root: &Path,
    base: &str,
    rows: &[Row],
) -> Result<(Vec<String>, Vec<String>), String> {
    let name_only = git(root, &["diff", "--name-only", base])?;
    let mut seeds: BTreeSet<String> = BTreeSet::new();
    let mut data_files: Vec<String> = vec![];
    for path in name_only.lines().filter(|l| !l.trim().is_empty()) {
        if !path.ends_with(".rs") {
            data_files.push(path.to_string());
            continue;
        }
        let file_rows: Vec<&Row> = rows
            .iter()
            .filter(|r| file_part(&r.identifier) == path)
            .collect();
        if file_rows.is_empty() {
            // A changed .rs file with no inventory rows at all (e.g. a brand-new
            // file whose rows are not committed yet) - nothing to seed; the
            // inventory audit owes the rows, not this tool.
            continue;
        }
        let abs = root.join(path);
        let Ok(text) = std::fs::read_to_string(&abs) else {
            // Deleted file: its items are gone from disk but their dependents
            // matter - seed every row of it.
            seeds.extend(file_rows.iter().map(|r| r.identifier.clone()));
            continue;
        };
        let diff_out = git(root, &["diff", "--unified=0", base, "--", path])?;
        let changed = changed_lines(&diff_out);
        let mut hit = false;
        for (ident, start, end) in item_line_ranges(&text, path) {
            if (start..=end).any(|l| changed.contains(&l)) {
                seeds.insert(ident);
                hit = true;
            }
        }
        if !hit {
            // No item intersects the hunks (module docs, //! lines, blank
            // reformat) - conservatively seed the whole file.
            seeds.extend(file_rows.iter().map(|r| r.identifier.clone()));
        }
    }
    Ok((seeds.into_iter().collect(), data_files))
}

/// Run git under `root`, returning stdout. Any failure is an operational error
/// (exit 1), never a panic.
fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("git {args:?}: cannot spawn: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// --- rendering -------------------------------------------------------------

/// The text-mode output: scope line, rationale table, grouped commands - or
/// the GLOBAL CHANGE verdict when a pipeline root was reached.
pub fn render_text(
    changed_items: &[String],
    data_files: &[String],
    rows: &[Row],
    closure: &BTreeSet<String>,
    tests: &[String],
) -> String {
    let groups = group_by_command(tests);
    let roots = reached_roots(closure);
    let mut out = String::new();
    out.push_str(&format!(
        "scope: {} changed items, {} affected identifiers, {} runnable tests, {} suites\n",
        changed_items.len(),
        closure.len(),
        tests.len(),
        groups.len()
    ));
    if !roots.is_empty() {
        out.push_str(&format!(
            "GLOBAL CHANGE - full matrix required (reached pipeline roots: {})\n",
            roots.join(", ")
        ));
        return out;
    }
    out.push_str("rationale:\n");
    for item in changed_items {
        let (count, item_roots) = item_scope(rows, item);
        let root_note = if item_roots.is_empty() {
            "no root".to_string()
        } else {
            format!("roots: {}", item_roots.join(", "))
        };
        out.push_str(&format!("  {item} -> {root_note} -> {count} test(s)\n"));
    }
    for f in data_files {
        out.push_str(&format!("  {f} -> data file (no tests selected)\n"));
    }
    if groups.is_empty() {
        out.push_str("run: (none - empty scope)\n");
        return out;
    }
    out.push_str("run:\n");
    for (cmd, n) in &groups {
        out.push_str(&format!("  {cmd}   ({n} fns)\n"));
    }
    out
}

/// Minimal JSON string escaping (identifiers/paths never contain quotes or
/// backslashes in this repo, but the writer must be total).
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The --json document: the same data as render_text, machine-readable.
pub fn render_json(
    changed_items: &[String],
    data_files: &[String],
    closure: &BTreeSet<String>,
    tests: &[String],
) -> String {
    let groups = group_by_command(tests);
    let roots = reached_roots(closure);
    let items = changed_items
        .iter()
        .map(|i| format!("\"{}\"", json_escape(i)))
        .collect::<Vec<_>>()
        .join(",");
    let data = data_files
        .iter()
        .map(|f| format!("\"{}\"", json_escape(f)))
        .collect::<Vec<_>>()
        .join(",");
    let root_list = roots
        .iter()
        .map(|r| format!("\"{r}\""))
        .collect::<Vec<_>>()
        .join(",");
    let groups_json = groups
        .iter()
        .map(|(cmd, n)| format!("\"{}\":{n}", json_escape(cmd)))
        .collect::<Vec<_>>()
        .join(",");
    // Literal braces in the JSON template are doubled for the format string;
    // `{{{groups_json}}}` renders as `{` + the groups object + `}`.
    format!(
        "{{\"changed_items\":[{items}],\"data_files\":[{data}],\"affected_identifiers\":{ids},\"global_change\":{gc},\"roots\":[{root_list}],\"tests\":{{{groups_json}}},\"runnable_tests\":{n}}}",
        ids = closure.len(),
        gc = !roots.is_empty(),
        n = tests.len()
    )
}

/// The --dump-reverse edge list: one line per reverse edge, sorted (the full
/// index is a HashMap - collect into a BTreeSet first so the output is byte-
/// stable across runs).
pub fn render_dump_reverse(rows: &[Row]) -> String {
    let idx = reverse_index(rows);
    let mut edges: BTreeSet<String> = BTreeSet::new();
    for (dep, dependents) in &idx {
        for d in dependents {
            edges.insert(format!("{d} <- {dep}"));
        }
    }
    edges.iter().map(|e| format!("{e}\n")).collect()
}

// --- entry point -----------------------------------------------------------

/// The tool's entry: seed (diff/files/symbol), close, select, render.
/// Ok(output) / Err(operational message, exit 1). Usage errors are caught in
/// main.rs before this is called.
pub fn run(
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
    _strict: bool, // task 1: no bridges yet - strict IS the default behavior
    json: bool,
    dump_reverse: bool,
) -> Result<String, String> {
    let rows = load_inventories(root);
    if rows.is_empty() {
        return Err("no inventory rows loaded (docs/llm/SRC_STRUCTURE.md + TEST_STRUCTURE.md missing or empty)".to_string());
    }
    if dump_reverse {
        return Ok(render_dump_reverse(&rows));
    }

    // Seed-mode precedence: --symbol > --files > --base > default HEAD. An
    // explicit mode always wins over the default.
    let (changed_items, data_files): (Vec<String>, Vec<String>) = if let Some(sym) = symbol {
        if !rows.iter().any(|r| r.identifier == *sym) {
            return Err(format!(
                "no inventory row for symbol `{sym}` (expected <file>.rs::<name>)"
            ));
        }
        (vec![sym.to_string()], vec![])
    } else if !files.is_empty() {
        let mut seeds: BTreeSet<String> = BTreeSet::new();
        let mut data = vec![];
        for f in files {
            if f.ends_with(".rs") {
                // Explicit file list: the whole file changed - every row of it.
                let fr: Vec<String> = rows
                    .iter()
                    .filter(|r| file_part(&r.identifier) == f)
                    .map(|r| r.identifier.clone())
                    .collect();
                if fr.is_empty() {
                    return Err(format!("no inventory rows for file `{f}`"));
                }
                seeds.extend(fr);
            } else {
                data.push(f.clone());
            }
        }
        (seeds.into_iter().collect(), data)
    } else {
        seeds_from_diff(root, base.unwrap_or("HEAD"), &rows)?
    };

    let closure = reverse_closure(&rows, &changed_items);
    let tests = select_tests(&closure);
    Ok(if json {
        render_json(&changed_items, &data_files, &closure, &tests)
    } else {
        render_text(&changed_items, &data_files, &rows, &closure, &tests)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(doc: &str, ident: &str, depends: &[&str]) -> Row {
        Row {
            doc: doc.to_string(),
            table: "Function".to_string(),
            identifier: ident.to_string(),
            depends: depends.iter().map(|s| s.to_string()).collect(),
            cells: vec![ident.to_string(), depends.join(",")],
            raw_header: String::new(),
            raw_sep: String::new(),
            raw_row: String::new(),
        }
    }

    #[test]
    fn reverse_index_maps_dependency_to_dependents() {
        let rows = vec![
            row("S", "src/a.rs::f", &[]),
            row("T", "tests/t_test.rs::t1", &["src/a.rs::f"]),
            row("T", "tests/common/h.rs::h", &["src/a.rs::f"]),
        ];
        let idx = reverse_index(&rows);
        assert_eq!(idx["src/a.rs::f"], {
            let mut s = BTreeSet::new();
            s.insert("tests/t_test.rs::t1".to_string());
            s.insert("tests/common/h.rs::h".to_string());
            s
        });
        assert!(!idx.contains_key("tests/t_test.rs::t1"));
    }

    #[test]
    fn closure_walks_helpers_but_selection_excludes_them() {
        // f <- h <- t1: seeding f must reach t1 THROUGH helper h, and select
        // only t1.
        let rows = vec![
            row("S", "src/a.rs::f", &[]),
            row("T", "tests/common/h.rs::h", &["src/a.rs::f"]),
            row("T", "tests/t_test.rs::t1", &["tests/common/h.rs::h"]),
        ];
        let closure = reverse_closure(&rows, &["src/a.rs::f".to_string()]);
        assert_eq!(closure.len(), 3);
        assert_eq!(select_tests(&closure), vec!["tests/t_test.rs::t1"]);
    }

    #[test]
    fn diamond_dependency_selects_once() {
        let rows = vec![
            row("S", "src/a.rs::f", &[]),
            row("T", "tests/t_test.rs::t1", &["src/a.rs::f"]),
            row("T", "tests/t_test.rs::t2", &["src/a.rs::f"]),
            row(
                "T",
                "tests/common/h.rs::h",
                &["tests/t_test.rs::t1", "tests/t_test.rs::t2"],
            ),
        ];
        let closure = reverse_closure(&rows, &["src/a.rs::f".to_string()]);
        assert_eq!(closure.len(), 4);
        let sel = select_tests(&closure);
        assert_eq!(sel, vec!["tests/t_test.rs::t1", "tests/t_test.rs::t2"]);
    }

    #[test]
    fn src_leaf_with_no_dependents_selects_nothing() {
        let rows = vec![row("S", "src/a.rs::lonely", &[])];
        let closure = reverse_closure(&rows, &["src/a.rs::lonely".to_string()]);
        assert_eq!(closure, {
            let mut s = BTreeSet::new();
            s.insert("src/a.rs::lonely".to_string());
            s
        });
        assert!(select_tests(&closure).is_empty());
    }

    #[test]
    fn runnable_filter_covers_the_three_shapes() {
        assert!(is_runnable_test("tests/foo_test.rs::bar"));
        assert!(!is_runnable_test("tests/common/prod_driver.rs::rustc"));
        assert!(!is_runnable_test("tests/fixtures/dev_docs/good_code.rs::x"));
        assert!(is_runnable_test("src/lang/parser.rs::tests::it_parses"));
        assert!(is_runnable_test(
            "crates/rfs-adapters/tests/adapters.rs::round_trip"
        ));
        assert!(!is_runnable_test(
            "fuzz/fuzz_targets/parser.rs::fuzz_target"
        ));
    }

    #[test]
    fn command_groups_map_every_shape() {
        assert_eq!(
            command_group("tests/foo_test.rs::bar"),
            "cargo test --test foo_test"
        );
        assert_eq!(
            command_group("src/lang/parser.rs::tests::it_parses"),
            "cargo test --lib"
        );
        assert_eq!(
            command_group("crates/rfs-adapters/tests/adapters.rs::round_trip"),
            "cargo test -p rfs-adapters --test adapters"
        );
        assert_eq!(
            command_group("crates/rfs-build/src/lib.rs::tests::it_works"),
            "cargo test -p rfs-build --lib"
        );
        assert_eq!(
            command_group("fuzz/fuzz_targets/parser.rs::fuzz_target"),
            "(fuzz targets - CI layer: toolchain_fuzz_test, not cargo-testable)"
        );
    }

    #[test]
    fn pipeline_root_reached_is_a_global_change() {
        let rows = vec![
            row("S", "src/lang/parser.rs::parse_source", &[]),
            row(
                "T",
                "tests/t_test.rs::t1",
                &["src/lang/parser.rs::parse_source"],
            ),
        ];
        let closure = reverse_closure(&rows, &["src/lang/parser.rs::parse_source".to_string()]);
        assert_eq!(
            reached_roots(&closure),
            vec!["src/lang/parser.rs::parse_source"]
        );
    }

    #[test]
    fn changed_lines_parses_hunk_headers() {
        let diff = "@@ -1,3 +1,2 @@\n x\n-y\n+z\n@@ -10 +9,0 @@\n-w\n@@ -5 +4 @@\n v\n";
        let lines = changed_lines(diff);
        // Hunk 1: new side 1..=2. Hunk 2: deletion-only (d=0) -> none.
        // Hunk 3: unit hunk (no counts) -> line 4.
        assert_eq!(lines, {
            let mut s = BTreeSet::new();
            s.insert(1);
            s.insert(2);
            s.insert(4);
            s
        });
    }

    #[test]
    fn item_line_ranges_extracts_fn_impl_and_test_module() {
        let text = "fn top() {}\npub struct S;\nimpl S { pub fn m(&self) {} }\nmod tests { fn inner() {} }\n";
        let ranges = item_line_ranges(text, "src/x.rs");
        let ids: BTreeSet<String> = ranges.iter().map(|(i, _, _)| i.clone()).collect();
        assert!(ids.contains("src/x.rs::top"));
        assert!(ids.contains("src/x.rs::S"));
        assert!(ids.contains("src/x.rs::S::m"));
        assert!(ids.contains("src/x.rs::tests::inner"));
    }

    #[test]
    fn render_text_empty_scope() {
        let rows = vec![row("S", "src/a.rs::f", &[])];
        let closure: BTreeSet<String> = BTreeSet::new();
        let out = render_text(&[], &[], &rows, &closure, &[]);
        assert!(out.contains(
            "scope: 0 changed items, 0 affected identifiers, 0 runnable tests, 0 suites"
        ));
        assert!(out.contains("run: (none - empty scope)"));
    }

    #[test]
    fn render_text_global_verdict_replaces_the_list() {
        let rows = vec![row("S", "src/lang/parser.rs::parse_source", &[])];
        let mut closure = BTreeSet::new();
        closure.insert("src/lang/parser.rs::parse_source".to_string());
        let out = render_text(
            &["src/lang/parser.rs::parse_source".to_string()],
            &[],
            &rows,
            &closure,
            &[],
        );
        assert!(out.contains("GLOBAL CHANGE - full matrix required (reached pipeline roots: src/lang/parser.rs::parse_source)"));
        assert!(!out.contains("run:"));
    }

    #[test]
    fn dump_reverse_is_sorted_and_byte_stable() {
        let rows = vec![
            row("S", "src/a.rs::f", &[]),
            row("T", "tests/t_test.rs::t1", &["src/a.rs::f"]),
            row("T", "tests/common/h.rs::h", &["src/a.rs::f"]),
        ];
        let out = render_dump_reverse(&rows);
        // Edge format: `<dependent> <- <dependency>` - sorted as whole lines.
        assert_eq!(
            out,
            "tests/common/h.rs::h <- src/a.rs::f\ntests/t_test.rs::t1 <- src/a.rs::f\n".to_string()
        );
    }

    #[test]
    fn json_escape_handles_the_boring_and_the_wicked() {
        assert_eq!(json_escape("plain"), "plain");
        assert_eq!(json_escape("a\"b"), "a\\\"b");
        assert_eq!(json_escape("a\\b"), "a\\\\b");
    }
}

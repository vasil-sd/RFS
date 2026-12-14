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
//! Task 2 adds the two finite bridge tables that close the gaps the pure
//! inventory graph cannot see: the DISPATCH MAP (registry/trait dispatch
//! boundaries - virtual edges "root depends on every symbol of these files")
//! and the DATA RULES (corpus-driven suites that walk data files, not code).
//! The bridged scope is the CONSERVATIVE DEFAULT; `--strict` selects the pure
//! inventory edges only and warns that dispatch boundaries are unbridged.
//! Both tables are committed TSVs under `<root>/dev_tools/data/` and are held
//! in sync with the real registries by the registry sync checks (the
//! info_format pattern applied to bridges - drift fails T0).
//! No --check/--debt verbs yet (task 3). Read-only: never writes anything.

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

/// Unbounded reverse BFS over an explicit index from `seeds`: the seeds plus
/// everything that transitively depends on them. Deterministic (BTreeSet).
/// Identifiers not in `known` are kept in the result (they are reported, just
/// not expanded) - this is what lets virtual-edge roots that a foreign tree's
/// inventory lacks stay inert instead of panicking.
pub fn reverse_closure_indexed(
    idx: &HashMap<String, BTreeSet<String>>,
    known: &BTreeSet<&str>,
    seeds: &[String],
) -> BTreeSet<String> {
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

/// Unbounded reverse BFS from `seeds` over the pure inventory graph (no
/// bridges) - task 1's semantics, kept as the `--strict` path.
pub fn reverse_closure(rows: &[Row], seeds: &[String]) -> BTreeSet<String> {
    let idx = reverse_index(rows);
    let known: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    reverse_closure_indexed(&idx, &known, seeds)
}

// --- bridge tables (task 2) -------------------------------------------------

/// The dispatch-map roots of the codegen registry: the three entry points that
/// dispatch to backend function pointers through the `Backend` struct - the
/// boundary no static extraction can see. Fixed API identifiers (a rename is a
/// breaking change, so the table may key on them safely).
pub const CODEGEN_DISPATCH_ROOTS: &[&str] = &[
    "src/codegen/mod.rs::CodegenCommandKind::run",
    "src/codegen/mod.rs::CodegenCommandKind::run_module",
    "src/codegen/mod.rs::get_backend",
];

/// The dispatch-map root of the diagram plugin registry: the diagram
/// subcommand's command fn. Tests reach the plugins through it (in-process or
/// via the built binary); no test row currently depends on it, so the bridge
/// is inert today and activates automatically if that ever changes.
pub const DIAGRAM_DISPATCH_ROOT: &str = "src/cli/commands/diagram/mod.rs::run_cli";

/// One row of dispatch_map.tsv: a registry root that DEPENDS ON every inventory
/// symbol of `file` (a virtual edge the static call graph cannot see).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchRow {
    pub root: String,
    pub file: String,
}

/// One row of data_rules.tsv: a repo-relative path pattern and the suite /
/// name-filter / literal command owed when a changed data file matches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRule {
    pub pattern: String,
    pub value: String,
}

/// Load a two-column TSV bridge table. Blank lines and `#` comments are
/// skipped; every other line must have exactly two non-empty tab-separated
/// fields; rows must be strictly sorted (first column, then second) so diffs
/// stay stable and duplicate rows are impossible by construction. A corrupt
/// table is an operational error (exit 1) - it must never silently
/// under-select.
pub fn load_bridge_table(path: &Path, what: &str) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{what}: cannot read {}: {e}", path.display()))?;
    let mut rows: Vec<(String, String)> = vec![];
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_end();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = t.split('\t').collect();
        if fields.len() != 2 || fields[0].is_empty() || fields[1].is_empty() {
            return Err(format!(
                "{what}: line {} is malformed (expected exactly two non-empty tab-separated fields): `{line}`",
                n + 1
            ));
        }
        let row = (fields[0].to_string(), fields[1].to_string());
        if let Some(prev) = rows.last() {
            if *prev >= row {
                return Err(format!(
                    "{what}: line {} is out of order or duplicated (rows must be strictly sorted): `{}`",
                    n + 1,
                    line
                ));
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Load dispatch_map.tsv (root<TAB>file per row).
pub fn load_dispatch_map(path: &Path) -> Result<Vec<DispatchRow>, String> {
    Ok(load_bridge_table(path, "dispatch_map")?
        .into_iter()
        .map(|(root, file)| DispatchRow { root, file })
        .collect())
}

/// Load data_rules.tsv (pattern<TAB>suite_or_filter per row).
pub fn load_data_rules(path: &Path) -> Result<Vec<DataRule>, String> {
    Ok(load_bridge_table(path, "data_rules")?
        .into_iter()
        .map(|(pattern, value)| DataRule { pattern, value })
        .collect())
}

/// Match one path segment of a data-rule pattern against one file segment.
/// `<name>` captures the segment; `*` globs within the segment (no `/`);
/// anything else must be equal. Returns false on a mismatch without touching
/// the capture map (the caller clones before speculative matches).
fn segment_matches(pat: &str, seg: &str, caps: &mut BTreeMap<String, String>) -> bool {
    if let Some(name) = pat.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
        caps.insert(name.to_string(), seg.to_string());
        return true;
    }
    if pat.contains('*') {
        let mut pos = 0usize;
        for part in pat.split('*').filter(|p| !p.is_empty()) {
            match seg[pos..].find(part) {
                Some(off) => pos += off + part.len(),
                None => return false,
            }
        }
        return true;
    }
    pat == seg
}

/// Match a repo-relative file path against a data-rule pattern. `*` matches
/// within one segment, `**` matches zero or more whole segments, `<name>`
/// captures one segment. Returns the capture map on a match.
pub fn match_pattern(pattern: &str, file: &str) -> Option<BTreeMap<String, String>> {
    let p: Vec<&str> = pattern.split('/').collect();
    let f: Vec<&str> = file.split('/').collect();
    fn go(p: &[&str], f: &[&str], caps: &mut BTreeMap<String, String>) -> bool {
        if p.is_empty() {
            return f.is_empty();
        }
        if p[0] == "**" {
            for skip in 0..=f.len() {
                let mut c = caps.clone();
                if go(&p[1..], &f[skip..], &mut c) {
                    *caps = c;
                    return true;
                }
            }
            return false;
        }
        if f.is_empty() {
            return false;
        }
        let mut c = caps.clone();
        segment_matches(p[0], f[0], &mut c)
            && go(&p[1..], &f[1..], &mut c).then(|| *caps = c).is_some()
    }
    let mut caps = BTreeMap::new();
    go(&p, &f, &mut caps).then_some(caps)
}

/// Apply the data rules to one changed data file: every matched rule's value
/// with `<capture>` placeholders substituted, sorted and deduplicated.
pub fn data_rule_matches(rules: &[DataRule], file: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for r in rules {
        if let Some(caps) = match_pattern(&r.pattern, file) {
            let mut v = r.value.clone();
            for (k, val) in &caps {
                v = v.replace(&format!("<{k}>"), val);
            }
            out.insert(v);
        }
    }
    out.into_iter().collect()
}

/// The cargo command a data-rule value denotes: a literal `cargo ...` passes
/// through unchanged, a bare suite name maps to the root test binary, and
/// `suite:<filter>` appends cargo's test name filter (the per-leg selection -
/// no test-code change is ever needed).
pub fn rule_command(value: &str) -> String {
    if value.starts_with("cargo ") {
        return value.to_string();
    }
    match value.split_once(':') {
        Some((suite, filter)) => format!("cargo test --test {suite} {filter}"),
        None => format!("cargo test --test {value}"),
    }
}

/// The aggregate generated-code crate's module-name fragment for one spec
/// file: the snake-cased file stem. `src/codegen/ident.rs::snake` is the
/// source of truth (lowercase, non-alphanumerics to `_`, a leading digit gains
/// a `_` prefix) - every module generated from the file contains this
/// fragment, so it doubles as a cargo-test name filter for the aggregate
/// crate (`cargo test --manifest-path target/rfs_codegen_tests <fragment>`).
pub fn gen_module_fragment(file: &str) -> String {
    let stem = file
        .rsplit('/')
        .next()
        .unwrap_or(file)
        .trim_end_matches(".rfs");
    let mut out = String::new();
    for c in stem.to_lowercase().chars() {
        out.push(if c.is_ascii_alphanumeric() || c == '_' {
            c
        } else {
            '_'
        });
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// Augment the reverse index with the dispatch map's virtual edges: for every
/// (root, file) row, each inventory symbol of `file` gains `root` as a
/// dependent. Returns the augmented index and the number of virtual edges
/// materialized (a root already listed by a symbol's own row adds no edge).
pub fn augment_reverse_index(
    rows: &[Row],
    map: &[DispatchRow],
) -> (HashMap<String, BTreeSet<String>>, usize) {
    let mut idx = reverse_index(rows);
    let mut n = 0;
    for dr in map {
        for row in rows.iter().filter(|r| file_part(&r.identifier) == dr.file) {
            if idx
                .entry(row.identifier.clone())
                .or_default()
                .insert(dr.root.clone())
            {
                n += 1;
            }
        }
    }
    (idx, n)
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

// --- registry sync checks (task 2 action 2.3) ------------------------------

/// Recurse through a registry static's expression and collect the FIRST path
/// segment of every entry (`&c::C_BACKEND` -> `c`). Handles the shapes both
/// real registries use: `&[&mod::STATIC, ...]`.
fn first_path_segments(expr: &syn::Expr, out: &mut Vec<String>) {
    match expr {
        syn::Expr::Reference(r) => first_path_segments(&r.expr, out),
        syn::Expr::Array(a) => {
            for e in &a.elems {
                first_path_segments(e, out);
            }
        }
        syn::Expr::Path(p) => {
            if let Some(seg) = p.path.segments.first() {
                out.push(seg.ident.to_string());
            }
        }
        _ => {}
    }
}

/// Extract the backend module names from a codegen `mod.rs`'s ALL_BACKENDS
/// static (`const ALL_BACKENDS: &[&Backend] = &[&c::C_BACKEND, &rust::RUST_BACKEND];`).
pub fn extract_codegen_backend_modules(text: &str) -> Result<Vec<String>, String> {
    let file = syn::parse_str::<syn::File>(text).map_err(|e| format!("parse: {e}"))?;
    for item in &file.items {
        if let syn::Item::Const(c) = item {
            if c.ident == "ALL_BACKENDS" {
                let mut mods = vec![];
                first_path_segments(&c.expr, &mut mods);
                if mods.is_empty() {
                    return Err("ALL_BACKENDS has no registry entries".to_string());
                }
                return Ok(mods);
            }
        }
    }
    Err("no ALL_BACKENDS const found".to_string())
}

/// Extract the command module names from a CLI `commands/mod.rs`'s ALL_COMMANDS
/// static: each `CommandPlugin { name: ..., run: <mod>::run_cli }` contributes
/// its `run` path's first segment.
pub fn extract_cli_command_modules(text: &str) -> Result<Vec<String>, String> {
    let file = syn::parse_str::<syn::File>(text).map_err(|e| format!("parse: {e}"))?;
    for item in &file.items {
        if let syn::Item::Static(s) = item {
            if s.ident == "ALL_COMMANDS" {
                let mut mods = vec![];
                if let syn::Expr::Reference(r) = s.expr.as_ref() {
                    if let syn::Expr::Array(a) = r.expr.as_ref() {
                        for e in &a.elems {
                            if let syn::Expr::Struct(st) = e {
                                for f in &st.fields {
                                    if matches!(&f.member, syn::Member::Named(i) if i == "run") {
                                        if let syn::Expr::Path(p) = &f.expr {
                                            if let Some(seg) = p.path.segments.first() {
                                                mods.push(seg.ident.to_string());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if mods.is_empty() {
                    return Err("ALL_COMMANDS has no command entries".to_string());
                }
                return Ok(mods);
            }
        }
    }
    Err("no ALL_COMMANDS static found".to_string())
}

/// Extract the diagram plugin module names from a diagram `mod.rs`'s
/// ALL_DIAGRAMS static: each entry's path is fully qualified
/// (`crate::cli::commands::diagram::<mod>::<PLUGIN>`); the module is the
/// segment FOLLOWING the `diagram` segment (the first segment is `crate`).
pub fn extract_diagram_plugin_modules(text: &str) -> Result<Vec<String>, String> {
    let file = syn::parse_str::<syn::File>(text).map_err(|e| format!("parse: {e}"))?;
    for item in &file.items {
        if let syn::Item::Const(c) = item {
            if c.ident == "ALL_DIAGRAMS" {
                let mut mods = vec![];
                collect_diagram_segments(&c.expr, &mut mods);
                if mods.is_empty() {
                    return Err("ALL_DIAGRAMS has no plugin entries".to_string());
                }
                return Ok(mods);
            }
        }
    }
    Err("no ALL_DIAGRAMS const found".to_string())
}

fn collect_diagram_segments(expr: &syn::Expr, out: &mut Vec<String>) {
    match expr {
        syn::Expr::Reference(r) => collect_diagram_segments(&r.expr, out),
        syn::Expr::Array(a) => {
            for e in &a.elems {
                collect_diagram_segments(e, out);
            }
        }
        syn::Expr::Path(p) => {
            let idents: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if let Some(i) = idents.iter().position(|s| s == "diagram") {
                if let Some(mod_name) = idents.get(i + 1) {
                    out.push(mod_name.clone());
                }
            }
        }
        _ => {}
    }
}

/// The sorted `.rs` file names directly inside `dir` (a missing or empty
/// directory is an error - a registry module with no source files is drift).
fn list_rs_files(dir: &Path) -> Result<Vec<String>, String> {
    let mut names = vec![];
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        if entry.path().is_file() {
            if let Some(n) = entry.file_name().to_str() {
                if n.ends_with(".rs") {
                    names.push(n.to_string());
                }
            }
        }
    }
    names.sort();
    if names.is_empty() {
        return Err(format!("no .rs files in {}", dir.display()));
    }
    Ok(names)
}

/// The dispatch-map sync check against one tree root (the info_format pattern
/// applied to bridges): derive the expected rows from the REAL registries +
/// disk and diff them against `<root>/dev_tools/data/dispatch_map.tsv` in BOTH
/// directions. Ok(()) = in sync; Err(messages) = drift (a missing or stale row).
pub fn dispatch_map_drift(root: &Path) -> Result<(), Vec<String>> {
    let table_path = root.join("dev_tools/data/dispatch_map.tsv");
    let map = load_dispatch_map(&table_path).map_err(|e| vec![e])?;
    let mut expected: BTreeSet<(String, String)> = BTreeSet::new();

    // Codegen registry: roots x every .rs file of every registered backend module.
    let cg_text = std::fs::read_to_string(root.join("src/codegen/mod.rs"))
        .map_err(|e| vec![format!("cannot read src/codegen/mod.rs: {e}")])?;
    let backend_mods = extract_codegen_backend_modules(&cg_text).map_err(|e| vec![e])?;
    for m in &backend_mods {
        let dir = root.join("src/codegen/backends").join(m);
        let files = list_rs_files(&dir).map_err(|e| vec![e])?;
        for f in files {
            let rel = format!("src/codegen/backends/{m}/{f}");
            for r in CODEGEN_DISPATCH_ROOTS {
                expected.insert((r.to_string(), rel.clone()));
            }
        }
    }

    // CLI registry: each command module's run_cli root -> its own file.
    let cli_text = std::fs::read_to_string(root.join("src/cli/commands/mod.rs"))
        .map_err(|e| vec![format!("cannot read src/cli/commands/mod.rs: {e}")])?;
    let cmd_mods = extract_cli_command_modules(&cli_text).map_err(|e| vec![e])?;
    for m in &cmd_mods {
        let as_file = root.join("src/cli/commands").join(format!("{m}.rs"));
        let as_dir_mod = root.join("src/cli/commands").join(m).join("mod.rs");
        let rel = if as_file.is_file() {
            format!("src/cli/commands/{m}.rs")
        } else if as_dir_mod.is_file() {
            format!("src/cli/commands/{m}/mod.rs")
        } else {
            return Err(vec![format!(
                "CLI registry names module `{m}` but neither src/cli/commands/{m}.rs nor {m}/mod.rs exists"
            )]);
        };
        expected.insert((format!("{rel}::run_cli"), rel));
    }

    // Diagram plugin registry: the diagram command fn root -> every plugin file.
    let dg_text = std::fs::read_to_string(root.join("src/cli/commands/diagram/mod.rs"))
        .map_err(|e| vec![format!("cannot read src/cli/commands/diagram/mod.rs: {e}")])?;
    let plugin_mods = extract_diagram_plugin_modules(&dg_text).map_err(|e| vec![e])?;
    for m in &plugin_mods {
        let rel = format!("src/cli/commands/diagram/{m}.rs");
        if !root.join(&rel).is_file() {
            return Err(vec![format!(
                "diagram registry names plugin `{m}` but {rel} does not exist"
            )]);
        }
        expected.insert((DIAGRAM_DISPATCH_ROOT.to_string(), rel));
    }

    let table_set: BTreeSet<(String, String)> = map
        .iter()
        .map(|r| (r.root.clone(), r.file.clone()))
        .collect();
    let mut drift = vec![];
    for (root_id, file) in &expected {
        if !table_set.contains(&(root_id.clone(), file.clone())) {
            drift.push(format!("missing row: {root_id} -> {file}"));
        }
    }
    for (root_id, file) in &table_set {
        if !expected.contains(&(root_id.clone(), file.clone())) {
            drift.push(format!("stale row: {root_id} -> {file}"));
        }
    }
    if drift.is_empty() {
        Ok(())
    } else {
        Err(drift)
    }
}

/// Discover the corpus walkers' directory constants: every string literal that
/// is the first argument of a `join("...")` or `collect_rfs_files("...")` call
/// in `tests/*_test.rs` or `src/training.rs` and whose first path segment is
/// one of the data top-levels (examples, crates, training, docs). Message
/// strings never reach this set (only call arguments do).
pub fn discover_walker_constants(root: &Path) -> Result<Vec<String>, String> {
    let mut files = vec![];
    if let Ok(entries) = std::fs::read_dir(root.join("tests")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    if n.ends_with("_test.rs") {
                        files.push(p);
                    }
                }
            }
        }
    }
    let training = root.join("src/training.rs");
    if training.is_file() {
        files.push(training);
    }
    files.sort();

    #[derive(Default)]
    struct Collector(BTreeSet<String>);
    impl syn::visit::Visit<'_> for Collector {
        fn visit_expr(&mut self, e: &syn::Expr) {
            match e {
                syn::Expr::MethodCall(mc) if mc.method == "join" && !mc.args.is_empty() => {
                    if let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(s),
                        ..
                    }) = mc.args.first().unwrap()
                    {
                        self.0.insert(s.value());
                    }
                }
                syn::Expr::Call(c) if matches!(&*c.func, syn::Expr::Path(p) if p.path.is_ident("collect_rfs_files")) => {
                    if let Some(syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(s),
                        ..
                    })) = c.args.first()
                    {
                        self.0.insert(s.value());
                    }
                }
                _ => {}
            }
            syn::visit::visit_expr(self, e);
        }
    }

    use syn::visit::Visit;
    let mut found = BTreeSet::new();
    for f in &files {
        let text =
            std::fs::read_to_string(f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        let Ok(parsed) = syn::parse_str::<syn::File>(&text) else {
            continue; // a non-parseable walker is someone else's problem
        };
        let mut col = Collector::default();
        col.visit_file(&parsed);
        for lit in col.0 {
            let first = lit.split('/').next().unwrap_or("");
            if matches!(first, "examples" | "crates" | "training" | "docs") && lit.contains('/')
                || lit == "training"
            {
                found.insert(lit);
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// Whether at least one data rule covers a walker constant: a file constant
/// must match some rule itself; a directory constant is covered when some rule
/// matches a probe file directly under it or under one of its immediate
/// subdirectories (a walker that reads `examples` walks `examples/valid` and
/// `examples/invalid` - both probes are generated from the real disk layout).
pub fn walker_covered(rules: &[DataRule], root: &Path, constant: &str) -> bool {
    let mut probes = vec![
        format!("{constant}/probe.rfs"),
        format!("{constant}/probe.md"),
    ];
    if !constant.contains('.') {
        if let Ok(entries) = std::fs::read_dir(root.join(constant)) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    if let Some(n) = entry.file_name().to_str() {
                        probes.push(format!("{constant}/{n}/probe.rfs"));
                        probes.push(format!("{constant}/{n}/probe.md"));
                    }
                }
            }
        }
    } else {
        // A file constant: it must match a rule on its own.
        probes = vec![constant.to_string()];
    }
    probes
        .iter()
        .any(|p| rules.iter().any(|r| match_pattern(&r.pattern, p).is_some()))
}

/// The data-rules sync check against one tree root: (1) no rule may name a
/// suite that does not exist as a test binary (`tests/<suite>.rs`); (2) every
/// corpus walker's directory constant must be covered by at least one rule.
/// Ok(()) = in sync; Err(messages) = drift.
pub fn data_rules_drift(root: &Path) -> Result<(), Vec<String>> {
    let rules =
        load_data_rules(&root.join("dev_tools/data/data_rules.tsv")).map_err(|e| vec![e])?;
    let mut drift = vec![];
    for r in &rules {
        if r.value.starts_with("cargo ") {
            continue; // literal command - no test binary to check
        }
        let suite = r.value.split(':').next().unwrap_or(&r.value);
        if !root.join("tests").join(format!("{suite}.rs")).is_file() {
            drift.push(format!(
                "rule `{}` names suite `{suite}` but tests/{suite}.rs does not exist",
                r.pattern
            ));
        }
    }
    let constants = discover_walker_constants(root).map_err(|e| vec![e])?;
    for c in &constants {
        if !c.contains('.') && !root.join(c).is_dir() {
            drift.push(format!("walker constant `{c}` is not a directory on disk"));
            continue;
        }
        if !walker_covered(&rules, root, c) {
            drift.push(format!(
                "walker constant `{c}` is not covered by any data rule"
            ));
        }
    }
    if drift.is_empty() {
        Ok(())
    } else {
        Err(drift)
    }
}

// --- rendering -------------------------------------------------------------

/// How the bridges were applied for this run (reported on the `bridges:` line
/// so an unbridged scope is never silent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMode {
    /// Default: dispatch map + data rules applied.
    On,
    /// `--strict`: pure inventory edges only (the user asked for it).
    StrictOff,
    /// No tables under `<root>/dev_tools/data/` (a foreign tree).
    TablesMissing,
}

/// The bridge usage report: the mode plus what was actually applied.
pub struct BridgeReport {
    pub mode: BridgeMode,
    /// Virtual edges materialized by the dispatch map (roots x symbols).
    pub virtual_edges: usize,
    /// Data-rule matches applied to the diff's data files.
    pub data_rules_applied: usize,
}

impl BridgeReport {
    /// The `bridges:` status line (always printed - an unbridged scope must be
    /// visible, not silent).
    pub fn line(&self) -> String {
        match self.mode {
            BridgeMode::On => format!(
                "bridges: {} virtual edges, {} data rules applied\n",
                self.virtual_edges, self.data_rules_applied
            ),
            BridgeMode::StrictOff => {
                "bridges: off (--strict - unbridged inventory scope)\n".to_string()
            }
            BridgeMode::TablesMissing => {
                "bridges: unavailable (no tables under dev_tools/data/ - unbridged)\n".to_string()
            }
        }
    }
}

/// Everything render_text needs beyond the changed items and data files
/// (bundled so the entry point stays under clippy's argument limit).
pub struct TextRender<'a> {
    pub rows: &'a [Row],
    pub closure: &'a BTreeSet<String>,
    pub tests: &'a [String],
    pub bridges: &'a BridgeReport,
    pub rules: &'a [DataRule],
    /// The MERGED command map (inventory selection + data-rule commands).
    pub groups: &'a BTreeMap<String, usize>,
}

/// The text-mode output: scope line, bridges line, rationale table, grouped
/// commands - or the GLOBAL CHANGE verdict when a pipeline root was reached.
pub fn render_text(changed_items: &[String], data_files: &[String], r: &TextRender) -> String {
    let roots = reached_roots(r.closure);
    let mut out = String::new();
    out.push_str(&format!(
        "scope: {} changed items, {} affected identifiers, {} runnable tests, {} suites\n",
        changed_items.len(),
        r.closure.len(),
        r.tests.len(),
        r.groups.len()
    ));
    out.push_str(&r.bridges.line());
    if !roots.is_empty() {
        out.push_str(&format!(
            "GLOBAL CHANGE - full matrix required (reached pipeline roots: {})\n",
            roots.join(", ")
        ));
        return out;
    }
    out.push_str("rationale:\n");
    for item in changed_items {
        let (count, item_roots) = item_scope(r.rows, item);
        let root_note = if item_roots.is_empty() {
            "no root".to_string()
        } else {
            format!("roots: {}", item_roots.join(", "))
        };
        out.push_str(&format!("  {item} -> {root_note} -> {count} test(s)\n"));
    }
    for f in data_files {
        let matches = data_rule_matches(r.rules, f);
        if matches.is_empty() {
            out.push_str(&format!("  {f} -> data file (no tests selected)\n"));
            continue;
        }
        for v in &matches {
            let note = if v == "cargo test-generated-code" && f.ends_with(".rfs") {
                format!(
                    " [generated-code module filter: {}]",
                    gen_module_fragment(f)
                )
            } else {
                String::new()
            };
            out.push_str(&format!("  {f} -> data rule: {}{note}\n", rule_command(v)));
        }
    }
    if r.groups.is_empty() {
        out.push_str("run: (none - empty scope)\n");
        return out;
    }
    out.push_str("run:\n");
    for (cmd, n) in r.groups.iter() {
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
/// `groups` is the MERGED command map (inventory selection + data-rule
/// commands) so a --json consumer never misses a bridge-selected suite.
pub fn render_json(
    changed_items: &[String],
    data_files: &[String],
    closure: &BTreeSet<String>,
    tests: &[String],
    groups: &BTreeMap<String, usize>,
) -> String {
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

/// The --dump-reverse edge list: one line per reverse edge (inventory AND
/// virtual bridge edges), sorted (the full index is a HashMap - collect into a
/// BTreeSet first so the output is byte-stable across runs).
pub fn render_dump_reverse(rows: &[Row], map: &[DispatchRow]) -> String {
    let (idx, _) = augment_reverse_index(rows, map);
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
/// Ok((output, stderr_warnings)) / Err(operational message, exit 1). Usage
/// errors are caught in main.rs before this is called. The bridges are the
/// conservative default: the dispatch map augments the reverse graph and the
/// data rules post-select suites for changed data files; `--strict` skips
/// both (pure inventory scope) and warns that dispatch boundaries are
/// unbridged.
pub fn run(
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
    strict: bool,
    json: bool,
    dump_reverse: bool,
) -> Result<(String, Vec<String>), String> {
    let rows = load_inventories(root);
    if rows.is_empty() {
        return Err("no inventory rows loaded (docs/llm/SRC_STRUCTURE.md + TEST_STRUCTURE.md missing or empty)".to_string());
    }

    // Bridge tables: committed under <root>/dev_tools/data/. A MISSING table is
    // a foreign tree - run unbridged with a visible note. A CORRUPT table is an
    // operational error (exit 1) - it must never silently under-select.
    let map_path = root.join("dev_tools/data/dispatch_map.tsv");
    let rules_path = root.join("dev_tools/data/data_rules.tsv");
    let (map, rules): (Vec<DispatchRow>, Vec<DataRule>) = if strict {
        (vec![], vec![])
    } else if map_path.is_file() && rules_path.is_file() {
        (load_dispatch_map(&map_path)?, load_data_rules(&rules_path)?)
    } else {
        (vec![], vec![])
    };
    let tables_missing = !strict && !(map_path.is_file() && rules_path.is_file());

    if dump_reverse {
        return Ok((render_dump_reverse(&rows, &map), vec![]));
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

    // Bridged scope: the reverse closure over the inventory graph AUGMENTED
    // with the dispatch map's virtual edges. --strict (or a foreign tree) uses
    // the pure inventory graph.
    let (idx, virtual_edges) = augment_reverse_index(&rows, &map);
    let known: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    let closure = reverse_closure_indexed(&idx, &known, &changed_items);
    let tests = select_tests(&closure);

    // Data-rule post-selection: for each changed data file, append the rule's
    // suites/filters/commands to the selection (they are not graph edges).
    let mut data_rules_applied = 0;
    let mut extra_commands: BTreeMap<String, usize> = BTreeMap::new();
    if !tables_missing {
        for f in &data_files {
            for v in data_rule_matches(&rules, f) {
                data_rules_applied += 1;
                *extra_commands.entry(rule_command(&v)).or_insert(0) += 1;
            }
        }
    }
    let mut groups = group_by_command(&tests);
    for (cmd, n) in extra_commands {
        *groups.entry(cmd).or_insert(0) += n;
    }

    let report = BridgeReport {
        mode: if strict {
            BridgeMode::StrictOff
        } else if tables_missing {
            BridgeMode::TablesMissing
        } else {
            BridgeMode::On
        },
        virtual_edges,
        data_rules_applied,
    };
    let mut warnings = vec![];
    if strict {
        warnings.push(
            "warning: --strict - dispatch/data bridges disabled; dynamic-dispatch boundaries are unbridged (possible under-selection)".to_string(),
        );
    }
    Ok(if json {
        (
            render_json(&changed_items, &data_files, &closure, &tests, &groups),
            warnings,
        )
    } else {
        (
            render_text(
                &changed_items,
                &data_files,
                &TextRender {
                    rows: &rows,
                    closure: &closure,
                    tests: &tests,
                    bridges: &report,
                    rules: &rules,
                    groups: &groups,
                },
            ),
            warnings,
        )
    })
}

// --- task 3: --verify-edges / --check / --debt -----------------------------

/// The bare last `::` segment of an inventory identifier (`a/b.rs::T::m` -> `m`).
pub fn last_seg(id: &str) -> &str {
    id.rsplit("::").next().unwrap_or(id)
}

/// Rust primitive type names: a BARE occurrence is always the type, never an
/// inventory dependency (the method rows that happen to share these names -
/// `Json::bool`, `FieldType::str` - are only reachable through a QUALIFIED path,
/// which the collector keeps). Filtering them kills the dominant false-edge noise.
const PRIMITIVE_NAMES: &[&str] = &[
    "bool", "str", "char", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64",
    "i128", "isize", "f32", "f64",
];

/// Whether a bare (single-segment) callee name is noise: a Rust primitive type
/// or a single lowercase ASCII letter (almost always a local/parameter, never a
/// dep). Single UPPERCASE letters are kept - they are usually type names (real
/// dependencies). Qualified multi-segment references are never filtered - a real
/// `Json::bool` call keeps its last segment.
fn is_noise_bare_name(name: &str) -> bool {
    PRIMITIVE_NAMES.contains(&name) || (name.len() == 1 && name.as_bytes()[0].is_ascii_lowercase())
}

/// Collects the bare last-segment names of every path referenced in the visited
/// AST, plus identifiers inside macro token streams (the default syn traversal
/// never descends into macro args). String literals and comments are structurally
/// masked - a syn parse never yields them as paths or idents (the inventory
/// audit's masking convention, reused rather than re-written). Bare primitive
/// type names and single-letter locals are dropped as noise; qualified
/// references are kept.
struct CalleeCollector(BTreeSet<String>);

impl<'ast> syn::visit::Visit<'ast> for CalleeCollector {
    fn visit_path(&mut self, p: &syn::Path) {
        if let Some(seg) = p.segments.last() {
            let name = seg.ident.to_string();
            // A single-segment path is a bare reference (type annotation, local,
            // or unqualified call) - filter the noise names. A multi-segment path
            // is a qualified reference (method / associated item) - always kept.
            if p.segments.len() >= 2 || !is_noise_bare_name(&name) {
                self.0.insert(name);
            }
        }
        syn::visit::visit_path(self, p);
    }
    fn visit_macro(&mut self, m: &syn::Macro) {
        collect_macro_ident_names(m.tokens.clone(), &mut self.0);
        syn::visit::visit_macro(self, m);
    }
}

fn collect_macro_ident_names(ts: proc_macro2::TokenStream, out: &mut BTreeSet<String>) {
    for t in ts {
        match t {
            proc_macro2::TokenTree::Ident(i) => {
                let name = i.to_string();
                // Macro-arg idents are bare references - apply the same noise filter.
                if !is_noise_bare_name(&name) {
                    out.insert(name);
                }
            }
            proc_macro2::TokenTree::Group(g) => collect_macro_ident_names(g.stream(), out),
            _ => {}
        }
    }
}

fn callee_set_of_item(item: &syn::Item) -> BTreeSet<String> {
    let mut c = CalleeCollector(Default::default());
    use syn::visit::Visit;
    c.visit_item(item);
    c.0
}
fn callee_set_of_impl_fn(m: &syn::ImplItemFn) -> BTreeSet<String> {
    let mut c = CalleeCollector(Default::default());
    use syn::visit::Visit;
    c.visit_impl_item_fn(m);
    c.0
}
fn callee_set_of_item_fn(f: &syn::ItemFn) -> BTreeSet<String> {
    let mut c = CalleeCollector(Default::default());
    use syn::visit::Visit;
    c.visit_item_fn(f);
    c.0
}

/// Per inventory-shaped item in a parsed file: its identifier and the set of
/// bare names it references (calls, type refs, macro-arg idents). Same item
/// conventions as item_line_ranges (top-level fn/type, impl methods, one level
/// of inline-module fns).
pub fn item_callees(text: &str, file: &str) -> Vec<(String, BTreeSet<String>)> {
    let Ok(parsed) = syn::parse_str::<syn::File>(text) else {
        return vec![];
    };
    let mut out = vec![];
    for item in &parsed.items {
        match item {
            syn::Item::Fn(f) => {
                out.push((format!("{file}::{}", f.sig.ident), callee_set_of_item_fn(f)))
            }
            syn::Item::Struct(s) => {
                out.push((format!("{file}::{}", s.ident), callee_set_of_item(item)))
            }
            syn::Item::Enum(e) => {
                out.push((format!("{file}::{}", e.ident), callee_set_of_item(item)))
            }
            syn::Item::Trait(t) => {
                out.push((format!("{file}::{}", t.ident), callee_set_of_item(item)))
            }
            syn::Item::Type(t) => {
                out.push((format!("{file}::{}", t.ident), callee_set_of_item(item)))
            }
            syn::Item::Impl(i) => {
                let syn::Type::Path(tp) = i.self_ty.as_ref() else {
                    continue;
                };
                let Some(type_name) = tp.path.get_ident() else {
                    continue;
                };
                for ii in &i.items {
                    if let syn::ImplItem::Fn(m) = ii {
                        out.push((
                            format!("{file}::{type_name}::{}", m.sig.ident),
                            callee_set_of_impl_fn(m),
                        ));
                    }
                }
            }
            syn::Item::Mod(m) => {
                let inner: &[syn::Item] = m
                    .content
                    .as_ref()
                    .map(|(_, i)| i.as_slice())
                    .unwrap_or_default();
                for inner_item in inner {
                    if let syn::Item::Fn(f) = inner_item {
                        out.push((
                            format!("{file}::{}::{}", m.ident, f.sig.ident),
                            callee_set_of_item_fn(f),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Resolve a bare callee name referenced by an item in `file` to a single
/// inventory identifier. A unique same-file row wins; else a globally-unique
/// row; else None (external or ambiguous - the caller reports ambiguity).
pub fn resolve_callee(name: &str, file: &str, rows: &[Row]) -> Option<String> {
    let same: Vec<&Row> = rows
        .iter()
        .filter(|r| file_part(&r.identifier) == file && last_seg(&r.identifier) == name)
        .collect();
    if same.len() == 1 {
        return Some(same[0].identifier.clone());
    }
    if same.is_empty() {
        let all: Vec<&Row> = rows
            .iter()
            .filter(|r| last_seg(&r.identifier) == name)
            .collect();
        if all.len() == 1 {
            return Some(all[0].identifier.clone());
        }
    }
    None
}

/// One row's edge cross-check result (the --verify-edges output unit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowEdges {
    pub identifier: String,
    /// Referenced in source but absent from Depends (under-selection risk).
    pub missing: Vec<String>,
    /// Present in Depends but never referenced in source (over-selection noise).
    pub stale: Vec<String>,
    /// Referenced names that resolve to multiple inventory rows (ambiguous -
    /// reported, never treated as a hard edge).
    pub ambiguous: Vec<String>,
}

/// The --verify-edges cross-check for one file: syn-extract each item's
/// referenced names, resolve them to inventory identifiers, and diff against
/// the row's Depends column. Only rows of `file` are checked; a self-reference
/// (an item naming its own identifier) is not an edge and is ignored.
pub fn verify_file_edges(text: &str, file: &str, rows: &[Row]) -> Vec<RowEdges> {
    let mut out = vec![];
    for (ident, names) in item_callees(text, file) {
        let Some(row) = rows.iter().find(|r| r.identifier == ident) else {
            continue;
        };
        let depends: BTreeSet<&str> = row.depends.iter().map(|s| s.as_str()).collect();
        let mut missing = vec![];
        let mut ambiguous = vec![];
        for name in &names {
            match resolve_callee(name, file, rows) {
                Some(target) => {
                    if target != ident && !depends.contains(target.as_str()) {
                        missing.push(target);
                    }
                }
                None => {
                    let n = rows
                        .iter()
                        .filter(|r| last_seg(&r.identifier) == name)
                        .count();
                    if n > 1 {
                        ambiguous.push(name.clone());
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        let mut stale = vec![];
        for d in &row.depends {
            if !names.contains(last_seg(d)) {
                stale.push(d.clone());
            }
        }
        stale.sort();
        stale.dedup();
        ambiguous.sort();
        ambiguous.dedup();
        out.push(RowEdges {
            identifier: ident,
            missing,
            stale,
            ambiguous,
        });
    }
    out
}

/// Render one file's edge cross-check: a per-row block for rows with any
/// mismatch, or a single "no edge mismatches" line when every row is clean.
pub fn render_verify_edges(file: &str, edges: &[RowEdges]) -> String {
    let dirty: Vec<&RowEdges> = edges
        .iter()
        .filter(|e| !e.missing.is_empty() || !e.stale.is_empty() || !e.ambiguous.is_empty())
        .collect();
    if dirty.is_empty() {
        return format!("verify-edges {file}: no edge mismatches\n");
    }
    let mut out = format!("verify-edges {file}:\n");
    for e in &dirty {
        for m in &e.missing {
            out.push_str(&format!(
                "  {} MISSING EDGE (called, not in Depends): {m}\n",
                e.identifier
            ));
        }
        for s in &e.stale {
            out.push_str(&format!(
                "  {} STALE EDGE (in Depends, not called): {s}\n",
                e.identifier
            ));
        }
        for a in &e.ambiguous {
            out.push_str(&format!(
                "  {} AMBIGUOUS (multiple rows): {a}\n",
                e.identifier
            ));
        }
    }
    out
}

/// Everything the scope verbs need beyond the changed items and data files:
/// the bridged reverse index + known set (for per-item closures) and the
/// bridge report. Owned so it can be returned from compute_scope and reused by
/// --check without re-loading. The caller keeps its own `rows` binding for edge
/// verification (Row is not Clone).
pub struct ScopeResult {
    pub changed_items: Vec<String>,
    pub data_files: Vec<String>,
    pub closure: BTreeSet<String>,
    pub tests: Vec<String>,
    pub groups: BTreeMap<String, usize>,
    pub bridges: BridgeReport,
    pub rules: Vec<DataRule>,
    /// The bridged reverse index (inventory + dispatch-map virtual edges).
    pub idx: HashMap<String, BTreeSet<String>>,
    /// Every inventory identifier (the closure's `known` set).
    pub known: BTreeSet<String>,
}

impl ScopeResult {
    /// The stderr warnings this scope owes (the --strict unbridged note).
    fn warnings(&self) -> Vec<String> {
        if self.bridges.mode == BridgeMode::StrictOff {
            vec!["warning: --strict - dispatch/data bridges disabled; dynamic-dispatch boundaries are unbridged (possible under-selection)".to_string()]
        } else {
            vec![]
        }
    }
}

/// Compute the bridged scope for a change WITHOUT rendering: seed (diff/files/
/// symbol), close over the bridged graph, select runnable tests, and merge the
/// data-rule commands. Identical logic to run()'s pre-render body - factored so
/// --check can reuse it. run() itself is left untouched (its output is pinned).
// Nine parameters: run()'s seven seed/render inputs plus the pre-loaded bridge
// tables (map, rules, tables_missing) so the caller controls table loading and
// error propagation. Bundling them would obscure the one-to-one mapping to
// run()'s signature, so the lint is allowed here deliberately.
#[allow(clippy::too_many_arguments)]
pub fn compute_scope(
    rows: &[Row],
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
    strict: bool,
    map: &[DispatchRow],
    rules: &[DataRule],
    tables_missing: bool,
) -> Result<ScopeResult, String> {
    // Seed-mode precedence: --symbol > --files > --base > default HEAD.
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
        seeds_from_diff(root, base.unwrap_or("HEAD"), rows)?
    };

    let (idx, virtual_edges) = augment_reverse_index(rows, map);
    let known_refs: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    let closure = reverse_closure_indexed(&idx, &known_refs, &changed_items);
    let tests = select_tests(&closure);

    let mut data_rules_applied = 0;
    let mut extra_commands: BTreeMap<String, usize> = BTreeMap::new();
    if !tables_missing {
        for f in &data_files {
            for v in data_rule_matches(rules, f) {
                data_rules_applied += 1;
                *extra_commands.entry(rule_command(&v)).or_insert(0) += 1;
            }
        }
    }
    let mut groups = group_by_command(&tests);
    for (cmd, n) in extra_commands {
        *groups.entry(cmd).or_insert(0) += n;
    }

    let bridges = BridgeReport {
        mode: if strict {
            BridgeMode::StrictOff
        } else if tables_missing {
            BridgeMode::TablesMissing
        } else {
            BridgeMode::On
        },
        virtual_edges,
        data_rules_applied,
    };
    Ok(ScopeResult {
        changed_items,
        data_files,
        closure,
        tests,
        groups,
        bridges,
        rules: rules.to_vec(),
        idx,
        known: rows.iter().map(|r| r.identifier.clone()).collect(),
    })
}

/// The changed FILE list for the active seed mode (every file, not just .rs):
/// --base -> git diff --name-only; --files -> the list; --symbol -> its file.
pub fn changed_file_list(
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
) -> Result<Vec<String>, String> {
    if let Some(sym) = symbol {
        return Ok(vec![file_part(sym).to_string()]);
    }
    if !files.is_empty() {
        return Ok(files.to_vec());
    }
    let name_only = git(root, &["diff", "--name-only", base.unwrap_or("HEAD")])?;
    Ok(name_only
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|s| s.to_string())
        .collect())
}

/// The --check gate: compute the bridged scope, decide covered / warning /
/// empty, and append the automatic edge verification of the changed .rs files.
/// Exit 0 in every non-operational case (warning, never failure - a hard gate
/// would produce ritual test edits).
pub fn run_check(
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
    strict: bool,
    json: bool,
) -> Result<(String, Vec<String>), String> {
    let rows = load_inventories(root);
    if rows.is_empty() {
        return Err("no inventory rows loaded (docs/llm/SRC_STRUCTURE.md + TEST_STRUCTURE.md missing or empty)".to_string());
    }
    let map_path = root.join("dev_tools/data/dispatch_map.tsv");
    let rules_path = root.join("dev_tools/data/data_rules.tsv");
    let (map, rules): (Vec<DispatchRow>, Vec<DataRule>) = if strict {
        (vec![], vec![])
    } else if map_path.is_file() && rules_path.is_file() {
        (load_dispatch_map(&map_path)?, load_data_rules(&rules_path)?)
    } else {
        (vec![], vec![])
    };
    let tables_missing = !strict && !(map_path.is_file() && rules_path.is_file());
    let sc = compute_scope(
        &rows,
        root,
        base,
        files,
        symbol,
        strict,
        &map,
        &rules,
        tables_missing,
    )?;
    let changed_files = changed_file_list(root, base, files, symbol)?;

    // In-scope test FILES: the source file of every selected runnable test, plus
    // the test binary each data-rule `cargo test --test <suite>` command builds.
    let mut in_scope: BTreeSet<String> =
        sc.tests.iter().map(|t| file_part(t).to_string()).collect();
    for cmd in sc.groups.keys() {
        if let Some(suite) = cmd
            .strip_prefix("cargo test --test ")
            .and_then(|s| s.split(' ').next())
        {
            in_scope.insert(format!("tests/{suite}.rs"));
        }
    }
    let touched: Vec<String> = changed_files
        .iter()
        .filter(|f| in_scope.contains(*f))
        .cloned()
        .collect();
    let empty = sc.groups.is_empty();

    // Per-suite sources for the warning block: which changed items reach each
    // command (bridged per-item closure) and which data files select it.
    let known_refs: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    let mut cmd_to_items: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in &sc.changed_items {
        let ci = reverse_closure_indexed(&sc.idx, &known_refs, std::slice::from_ref(item));
        let ti = select_tests(&ci);
        let ti_groups = group_by_command(&ti);
        for cmd in ti_groups.keys() {
            cmd_to_items
                .entry(cmd.clone())
                .or_default()
                .insert(item.clone());
        }
    }
    let mut cmd_to_data: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in &sc.data_files {
        for v in data_rule_matches(&sc.rules, f) {
            cmd_to_data
                .entry(rule_command(&v))
                .or_default()
                .insert(f.clone());
        }
    }

    // Edge verification of the changed .rs files (automatic in --check).
    let mut edge_blocks = String::new();
    for f in changed_files.iter().filter(|f| f.ends_with(".rs")) {
        let abs = root.join(f);
        if let Ok(text) = std::fs::read_to_string(&abs) {
            edge_blocks.push_str(&render_verify_edges(f, &verify_file_edges(&text, f, &rows)));
        }
    }

    let warnings = sc.warnings();
    if json {
        let touched_json = touched
            .iter()
            .map(|t| format!("\"{}\"", json_escape(t)))
            .collect::<Vec<_>>()
            .join(",");
        let suites_json: Vec<String> = sc
            .groups
            .keys()
            .map(|cmd| {
                let items = cmd_to_items
                    .get(cmd)
                    .map(|s| {
                        s.iter()
                            .map(|i| format!("\"{}\"", json_escape(i)))
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                let data = cmd_to_data
                    .get(cmd)
                    .map(|s| {
                        s.iter()
                            .map(|d| format!("\"{}\"", json_escape(d)))
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                format!(
                    "{{\"suite\":\"{}\",\"items\":[{items}],\"data\":[{data}]}}",
                    json_escape(cmd)
                )
            })
            .collect();
        let doc = format!(
            "{{\"empty\":{empty},\"covered\":{cov},\"touched_files\":[{touched_json}],\"warning_suites\":[{suites}]}}",
            cov = !empty && !touched.is_empty(),
            suites = suites_json.join(",")
        );
        return Ok((doc, warnings));
    }

    let mut out = String::new();
    if empty {
        out.push_str("no test scope (data-only or doc-only change)\n");
        if !sc.data_files.is_empty() && sc.bridges.data_rules_applied == 0 {
            out.push_str(&format!(
                "warning: {} changed data file(s) matched no data rule - a task-2 table gap?\n",
                sc.data_files.len()
            ));
            for f in &sc.data_files {
                out.push_str(&format!("  {f}\n"));
            }
        }
    } else if !touched.is_empty() {
        out.push_str(&format!(
            "scope covered: {} in-scope test file(s) touched\n",
            touched.len()
        ));
    } else {
        out.push_str("WARNING: these suites cover your change but were neither updated nor run - record the decision in the TASKS.md entry\n");
        for cmd in sc.groups.keys() {
            let items = cmd_to_items
                .get(cmd)
                .map(|s| s.iter().cloned().collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            let data = cmd_to_data
                .get(cmd)
                .map(|s| s.iter().cloned().collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            let mut srcs = vec![];
            if !items.is_empty() {
                srcs.push(format!("items: {items}"));
            }
            if !data.is_empty() {
                srcs.push(format!("data: {data}"));
            }
            out.push_str(&format!("  {cmd} <- {}\n", srcs.join(" | ")));
        }
    }
    out.push_str(&edge_blocks);
    Ok((out, warnings))
}

/// One src file's debt row: its bridged reachable-test count, the suites that
/// reach it, and whether it is a zero-coverage backend file (possible broken
/// bridge - the dispatch map lost an entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebtRow {
    pub file: String,
    pub tests: usize,
    pub suites: Vec<String>,
    pub broken_bridge: bool,
}

/// The --debt report: for EVERY src file in SRC_STRUCTURE.md, the count of
/// runnable tests in its BRIDGED reverse closure (all its rows seeded). Zero
/// coverage under a backend path is tagged as a possible broken bridge - the
/// report doubles as the bridge-completeness audit.
pub fn debt_report(rows: &[Row], map: &[DispatchRow]) -> Vec<DebtRow> {
    let (idx, _) = augment_reverse_index(rows, map);
    let known_refs: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
    let mut src_files: BTreeSet<String> = BTreeSet::new();
    for r in rows.iter().filter(|r| r.doc == "docs/llm/SRC_STRUCTURE.md") {
        src_files.insert(file_part(&r.identifier).to_string());
    }
    let mut out = vec![];
    for f in &src_files {
        let seeds: Vec<String> = rows
            .iter()
            .filter(|r| file_part(&r.identifier) == f)
            .map(|r| r.identifier.clone())
            .collect();
        let closure = reverse_closure_indexed(&idx, &known_refs, &seeds);
        let tests = select_tests(&closure);
        let groups = group_by_command(&tests);
        let suites: Vec<String> = groups.keys().cloned().collect();
        let broken_bridge = tests.is_empty() && f.starts_with("src/codegen/backends/");
        out.push(DebtRow {
            file: f.clone(),
            tests: tests.len(),
            suites,
            broken_bridge,
        });
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// Render the debt report as a text table (one line per src file).
pub fn render_debt(rows: &[DebtRow]) -> String {
    let debt_n = rows.iter().filter(|r| r.tests == 0).count();
    let mut out = format!(
        "debt: {} src file(s), {} with zero reachable tests\n",
        rows.len(),
        debt_n
    );
    for r in rows {
        let suites = if r.suites.is_empty() {
            "-".to_string()
        } else {
            r.suites.join(", ")
        };
        let tag = if r.broken_bridge {
            "   [possible broken bridge - check dispatch_map.tsv]"
        } else {
            ""
        };
        out.push_str(&format!("  {}\t{}\t{}{}\n", r.file, r.tests, suites, tag));
    }
    out
}

/// The --debt --json document.
pub fn render_debt_json(rows: &[DebtRow]) -> String {
    let entries: Vec<String> = rows
        .iter()
        .map(|r| {
            let suites = r
                .suites
                .iter()
                .map(|s| format!("\"{}\"", json_escape(s)))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"file\":\"{}\",\"tests\":{},\"suites\":[{suites}],\"broken_bridge\":{}}}",
                json_escape(&r.file),
                r.tests,
                r.broken_bridge
            )
        })
        .collect();
    format!(
        "{{\"src_files\":{},\"debt_files\":{},\"rows\":[{}]}}",
        rows.len(),
        rows.iter().filter(|r| r.tests == 0).count(),
        entries.join(",")
    )
}

/// The --debt entry point: load inventories + dispatch map, report over all src files.
pub fn run_debt(root: &Path, json: bool) -> Result<(String, Vec<String>), String> {
    let rows = load_inventories(root);
    if rows.is_empty() {
        return Err("no inventory rows loaded (docs/llm/SRC_STRUCTURE.md + TEST_STRUCTURE.md missing or empty)".to_string());
    }
    let map_path = root.join("dev_tools/data/dispatch_map.tsv");
    let map = if map_path.is_file() {
        load_dispatch_map(&map_path)?
    } else {
        vec![]
    };
    let report = debt_report(&rows, &map);
    Ok((
        if json {
            render_debt_json(&report)
        } else {
            render_debt(&report)
        },
        vec![],
    ))
}

/// The standalone --verify-edges entry point: verify the edges of the changed
/// .rs files (per the active seed mode) and print the cross-check report.
pub fn run_verify(
    root: &Path,
    base: Option<&str>,
    files: &[String],
    symbol: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let rows = load_inventories(root);
    if rows.is_empty() {
        return Err("no inventory rows loaded (docs/llm/SRC_STRUCTURE.md + TEST_STRUCTURE.md missing or empty)".to_string());
    }
    let changed_files = changed_file_list(root, base, files, symbol)?;
    let rs: Vec<String> = changed_files
        .iter()
        .filter(|f| f.ends_with(".rs"))
        .cloned()
        .collect();
    if rs.is_empty() {
        return Ok((
            "verify-edges: no changed .rs files to check\n".to_string(),
            vec![],
        ));
    }
    let mut out = String::new();
    for f in &rs {
        let abs = root.join(f);
        let text = std::fs::read_to_string(&abs).map_err(|e| format!("cannot read {f}: {e}"))?;
        out.push_str(&render_verify_edges(f, &verify_file_edges(&text, f, &rows)));
    }
    Ok((out, vec![]))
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

    const NO_BRIDGES: BridgeReport = BridgeReport {
        mode: BridgeMode::On,
        virtual_edges: 0,
        data_rules_applied: 0,
    };

    fn text_render<'a>(
        rows: &'a [Row],
        closure: &'a BTreeSet<String>,
        tests: &'a [String],
        groups: &'a BTreeMap<String, usize>,
    ) -> TextRender<'a> {
        TextRender {
            rows,
            closure,
            tests,
            bridges: &NO_BRIDGES,
            rules: &[],
            groups,
        }
    }

    #[test]
    fn render_text_empty_scope() {
        let rows = vec![row("S", "src/a.rs::f", &[])];
        let closure: BTreeSet<String> = BTreeSet::new();
        let tests: Vec<String> = vec![];
        let groups: BTreeMap<String, usize> = BTreeMap::new();
        let out = render_text(&[], &[], &text_render(&rows, &closure, &tests, &groups));
        assert!(out.contains(
            "scope: 0 changed items, 0 affected identifiers, 0 runnable tests, 0 suites"
        ));
        assert!(out.contains("bridges: 0 virtual edges, 0 data rules applied"));
        assert!(out.contains("run: (none - empty scope)"));
    }

    #[test]
    fn render_text_global_verdict_replaces_the_list() {
        let rows = vec![row("S", "src/lang/parser.rs::parse_source", &[])];
        let mut closure = BTreeSet::new();
        closure.insert("src/lang/parser.rs::parse_source".to_string());
        let tests: Vec<String> = vec![];
        let groups: BTreeMap<String, usize> = BTreeMap::new();
        let out = render_text(
            &["src/lang/parser.rs::parse_source".to_string()],
            &[],
            &text_render(&rows, &closure, &tests, &groups),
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
        let out = render_dump_reverse(&rows, &[]);
        // Edge format: `<dependent> <- <dependency>` - sorted as whole lines.
        assert_eq!(
            out,
            "tests/common/h.rs::h <- src/a.rs::f\ntests/t_test.rs::t1 <- src/a.rs::f\n".to_string()
        );
    }

    #[test]
    fn dump_reverse_includes_virtual_bridge_edges() {
        let rows = vec![
            row("S", "src/codegen/backends/c/fsm.rs::emit", &[]),
            row(
                "T",
                "tests/t_test.rs::t1",
                &["src/codegen/mod.rs::CodegenCommandKind::run"],
            ),
        ];
        let map = vec![DispatchRow {
            root: "src/codegen/mod.rs::CodegenCommandKind::run".to_string(),
            file: "src/codegen/backends/c/fsm.rs".to_string(),
        }];
        let out = render_dump_reverse(&rows, &map);
        assert!(
            out.contains("src/codegen/mod.rs::CodegenCommandKind::run <- src/codegen/backends/c/fsm.rs::emit"),
            "virtual edge missing:\n{out}"
        );
    }

    #[test]
    fn bridge_table_loader_rejects_malformed_unsorted_and_duplicate_rows() {
        let dir = std::env::temp_dir().join(format!("rfs-dev-bridge-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.tsv");
        std::fs::write(&p, "a\tb\n# comment\n\nc\td\n").unwrap();
        assert_eq!(
            load_bridge_table(&p, "x").unwrap(),
            vec![("a".into(), "b".into()), ("c".into(), "d".into())]
        );
        std::fs::write(&p, "a\tb\tc\nd\te\n").unwrap();
        assert!(load_bridge_table(&p, "x")
            .unwrap_err()
            .contains("line 1 is malformed"));
        std::fs::write(&p, "b\tc\na\tb\n").unwrap();
        assert!(load_bridge_table(&p, "x")
            .unwrap_err()
            .contains("out of order"));
        std::fs::write(&p, "a\tb\na\tb\n").unwrap();
        assert!(load_bridge_table(&p, "x")
            .unwrap_err()
            .contains("out of order or duplicated"));
        std::fs::write(&p, "a\t\n").unwrap();
        assert!(load_bridge_table(&p, "x")
            .unwrap_err()
            .contains("malformed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pattern_matching_covers_glob_starstar_and_captures() {
        assert!(match_pattern("examples/valid/*.rfs", "examples/valid/01_x.rfs").is_some());
        assert!(match_pattern("examples/valid/*.rfs", "examples/valid/sub/01_x.rfs").is_none());
        assert!(match_pattern("docs/**/*.md", "docs/DESIGN.md").is_some());
        assert!(match_pattern("docs/**/*.md", "docs/a/b/c.md").is_some());
        assert!(match_pattern("docs/**/*.md", "docs/a/b/c.rfs").is_none());
        assert!(match_pattern("training/**", "training/x/snippets/valid/s.rfs").is_some());
        let caps = match_pattern(
            "crates/examples/<proj>/**",
            "crates/examples/mc_walkthrough/spec.rfs",
        )
        .expect("capture must match");
        assert_eq!(caps["proj"], "mc_walkthrough");
        assert!(match_pattern("DESIGN.md", "DESIGN.md").is_some());
        assert!(match_pattern("DESIGN.md", "docs/DESIGN.md").is_none());
    }

    #[test]
    fn data_rule_matches_substitutes_captures_and_dedups() {
        let rules = vec![
            DataRule {
                pattern: "crates/examples/<proj>/**".into(),
                value: "example_projects_test:<proj>".into(),
            },
            DataRule {
                pattern: "examples/valid/*.rfs".into(),
                value: "example_corpus_test".into(),
            },
        ];
        assert_eq!(
            data_rule_matches(&rules, "crates/examples/mc_walkthrough/spec.rfs"),
            vec!["example_projects_test:mc_walkthrough"]
        );
        assert_eq!(
            data_rule_matches(&rules, "examples/valid/01_x.rfs"),
            vec!["example_corpus_test"]
        );
        assert!(data_rule_matches(&rules, "src/a.rs").is_empty());
    }

    #[test]
    fn rule_command_maps_all_three_value_forms() {
        assert_eq!(
            rule_command("example_corpus_test"),
            "cargo test --test example_corpus_test"
        );
        assert_eq!(
            rule_command("example_projects_test:mc_walkthrough"),
            "cargo test --test example_projects_test mc_walkthrough"
        );
        assert_eq!(
            rule_command("cargo test-generated-code"),
            "cargo test-generated-code"
        );
    }

    #[test]
    fn gen_module_fragment_mirrors_ident_snake() {
        // src/codegen/ident.rs::snake is the source of truth: lowercase,
        // non-alphanumerics to '_', a leading digit gains a '_' prefix.
        assert_eq!(
            gen_module_fragment("examples/valid/01_trivial_two_state.rfs"),
            "_01_trivial_two_state"
        );
        assert_eq!(
            gen_module_fragment("43_sliding_window.rfs"),
            "_43_sliding_window"
        );
        assert_eq!(gen_module_fragment("abc_def.rfs"), "abc_def");
    }

    #[test]
    fn augment_reverse_index_adds_virtual_edges_in_the_right_direction() {
        // Virtual edge: the root DEPENDS ON the file's symbols - so a closure
        // from a symbol reaches the root, and the root's dependents (tests).
        let rows = vec![
            row("S", "src/codegen/backends/c/fsm.rs::emit", &[]),
            row(
                "T",
                "tests/t_test.rs::t1",
                &["src/codegen/mod.rs::CodegenCommandKind::run"],
            ),
        ];
        let map = vec![DispatchRow {
            root: "src/codegen/mod.rs::CodegenCommandKind::run".to_string(),
            file: "src/codegen/backends/c/fsm.rs".to_string(),
        }];
        let (idx, n) = augment_reverse_index(&rows, &map);
        assert_eq!(n, 1);
        let known: BTreeSet<&str> = rows.iter().map(|r| r.identifier.as_str()).collect();
        let closure = reverse_closure_indexed(
            &idx,
            &known,
            &["src/codegen/backends/c/fsm.rs::emit".to_string()],
        );
        assert!(
            closure.contains("tests/t_test.rs::t1"),
            "bridge must reach the test: {closure:?}"
        );
        // Without the map the same seed selects nothing.
        let plain = reverse_closure(&rows, &["src/codegen/backends/c/fsm.rs::emit".to_string()]);
        assert!(!plain.contains("tests/t_test.rs::t1"));
    }

    #[test]
    fn extract_registry_statics_from_real_shapes() {
        let cg = "const ALL_BACKENDS: &[&Backend] = &[&c::C_BACKEND, &rust::RUST_BACKEND];\n";
        assert_eq!(
            extract_codegen_backend_modules(cg).unwrap(),
            vec!["c", "rust"]
        );
        let cli = "pub static ALL_COMMANDS: &[CommandPlugin] = &[\n\
                   CommandPlugin { name: \"parse\", summary: \"s\", run: parse::run_cli },\n\
                   CommandPlugin { name: \"diagram\", summary: \"s\", run: diagram::run_cli },\n\
                   ];\n";
        assert_eq!(
            extract_cli_command_modules(cli).unwrap(),
            vec!["parse", "diagram"]
        );
        let dg = "const ALL_DIAGRAMS: &[&DiagramPlugin] = &[\n\
                  &crate::cli::commands::diagram::dot::DOT_PLUGIN,\n\
                  &crate::cli::commands::diagram::tables::TABLE_PLUGIN,\n\
                  &crate::cli::commands::diagram::tables::MD_PLUGIN,\n\
                  ];\n";
        assert_eq!(
            extract_diagram_plugin_modules(dg).unwrap(),
            vec!["dot", "tables", "tables"]
        );
        assert!(extract_codegen_backend_modules("fn main() {}").is_err());
    }

    #[test]
    fn json_escape_handles_the_boring_and_the_wicked() {
        assert_eq!(json_escape("plain"), "plain");
        assert_eq!(json_escape("a\"b"), "a\\\"b");
        assert_eq!(json_escape("a\\b"), "a\\\\b");
    }

    // --- task 3: --verify-edges / --check / --debt unit tests --------------

    #[test]
    fn item_callees_extracts_calls_type_refs_and_macro_idents() {
        // Multi-char callee names (single letters are filtered as local noise).
        let text =
            "struct P { x: u32 }\nfn f(p: &P) -> u32 { let _ = gfn(); assert_eq!(hfn(), 1); p.x }";
        let cal = item_callees(text, "src/x.rs");
        let f_entry = cal.iter().find(|(id, _)| id == "src/x.rs::f").unwrap();
        assert!(
            f_entry.1.contains("gfn"),
            "call gfn must be captured: {:?}",
            f_entry.1
        );
        assert!(
            f_entry.1.contains("hfn"),
            "macro-arg call hfn must be captured: {:?}",
            f_entry.1
        );
        assert!(
            f_entry.1.contains("P"),
            "type ref P must be captured: {:?}",
            f_entry.1
        );
    }

    #[test]
    fn item_callees_filters_primitive_and_single_letter_noise() {
        // Bare primitive types and single-letter locals are NOT callees.
        let text = "fn f(b: bool, n: u32) -> bool { b }";
        let cal = item_callees(text, "src/x.rs");
        let f_entry = cal.iter().find(|(id, _)| id == "src/x.rs::f").unwrap();
        assert!(
            !f_entry.1.contains("bool"),
            "bare primitive bool must be filtered: {:?}",
            f_entry.1
        );
        assert!(
            !f_entry.1.contains("n"),
            "single-letter local must be filtered: {:?}",
            f_entry.1
        );
        // A qualified reference keeps its last segment even when it names a
        // primitive (a real Json::bool method call is a genuine dependency).
        let text2 = "fn g() { Json::bool(true); }";
        let cal2 = item_callees(text2, "src/x.rs");
        let g_entry = cal2.iter().find(|(id, _)| id == "src/x.rs::g").unwrap();
        assert!(
            g_entry.1.contains("bool"),
            "qualified Json::bool must keep its last segment: {:?}",
            g_entry.1
        );
    }

    #[test]
    fn resolve_callee_prefers_same_file_then_unique() {
        let rows = vec![
            row("S", "src/a.rs::f", &[]),
            row("S", "src/b.rs::f", &[]), // same name, different file
            row("S", "src/c.rs::g", &[]), // unique name
        ];
        assert_eq!(
            resolve_callee("f", "src/a.rs", &rows),
            Some("src/a.rs::f".to_string())
        );
        assert_eq!(
            resolve_callee("f", "src/b.rs", &rows),
            Some("src/b.rs::f".to_string())
        );
        // From a third file, `f` is ambiguous (two rows) -> None.
        assert_eq!(resolve_callee("f", "src/z.rs", &rows), None);
        // `g` is globally unique -> resolves from anywhere.
        assert_eq!(
            resolve_callee("g", "src/z.rs", &rows),
            Some("src/c.rs::g".to_string())
        );
        // External name (no row) -> None.
        assert_eq!(resolve_callee("println", "src/a.rs", &rows), None);
    }

    #[test]
    fn verify_file_edges_detects_missing_stale_and_clean() {
        let rows = vec![
            row("S", "src/we.rs::real_dep", &[]),
            row("S", "src/we.rs::ghost_dep", &[]),
            row(
                "T",
                "tests/we_test.rs::wtest_missing",
                &["src/we.rs::ghost_dep"],
            ),
            row(
                "T",
                "tests/we_test.rs::wtest_clean",
                &["src/we.rs::real_dep"],
            ),
        ];
        let text = "mod we { pub fn real_dep() -> u32 { 1 } }\n\
                    #[test] fn wtest_missing() { let _ = we::real_dep(); }\n\
                    #[test] fn wtest_clean() { let _ = we::real_dep(); }\n";
        let edges = verify_file_edges(text, "tests/we_test.rs", &rows);
        let missing_row = edges
            .iter()
            .find(|e| e.identifier == "tests/we_test.rs::wtest_missing")
            .unwrap();
        assert_eq!(
            missing_row.missing,
            vec!["src/we.rs::real_dep".to_string()],
            "missing edge expected: {missing_row:?}"
        );
        assert_eq!(
            missing_row.stale,
            vec!["src/we.rs::ghost_dep".to_string()],
            "stale edge expected: {missing_row:?}"
        );
        let clean_row = edges
            .iter()
            .find(|e| e.identifier == "tests/we_test.rs::wtest_clean")
            .unwrap();
        assert!(
            clean_row.missing.is_empty() && clean_row.stale.is_empty(),
            "clean row must have no mismatches: {clean_row:?}"
        );
    }

    #[test]
    fn verify_file_edges_reports_ambiguous_not_hard() {
        let rows = vec![
            row("S", "src/a.rs::dup", &[]),
            row("S", "src/b.rs::dup", &[]),
            row("T", "tests/t_test.rs::t1", &[]),
        ];
        let text = "#[test] fn t1() { let _ = dup(); }\n";
        let edges = verify_file_edges(text, "tests/t_test.rs", &rows);
        let e = edges
            .iter()
            .find(|e| e.identifier == "tests/t_test.rs::t1")
            .unwrap();
        assert!(
            e.missing.is_empty(),
            "ambiguous must not be a hard missing edge: {e:?}"
        );
        assert_eq!(
            e.ambiguous,
            vec!["dup".to_string()],
            "ambiguity must be reported: {e:?}"
        );
    }

    #[test]
    fn debt_report_tags_unbridged_backend_file() {
        // debt_report filters on the FULL doc path (as load_inventories tags
        // rows), so these rows carry the real identifiers, not the S/T shorthand.
        let src = "docs/llm/SRC_STRUCTURE.md";
        let test = "docs/llm/TEST_STRUCTURE.md";
        let rows = vec![
            row(src, "src/codegen/mod.rs::CodegenCommandKind::run", &[]),
            row(src, "src/codegen/backends/fake/fsm.rs::emit_fake_fsm", &[]),
            row(
                src,
                "src/codegen/backends/ghost/fsm.rs::emit_ghost_fsm",
                &[],
            ),
            row(
                test,
                "tests/t_test.rs::t_bridge",
                &["src/codegen/mod.rs::CodegenCommandKind::run"],
            ),
        ];
        let map = vec![DispatchRow {
            root: "src/codegen/mod.rs::CodegenCommandKind::run".to_string(),
            file: "src/codegen/backends/fake/fsm.rs".to_string(),
        }];
        let report = debt_report(&rows, &map);
        let fake = report
            .iter()
            .find(|r| r.file == "src/codegen/backends/fake/fsm.rs")
            .unwrap();
        assert!(
            fake.tests > 0,
            "bridged backend must reach t_bridge: {fake:?}"
        );
        assert!(!fake.broken_bridge);
        let ghost = report
            .iter()
            .find(|r| r.file == "src/codegen/backends/ghost/fsm.rs")
            .unwrap();
        assert_eq!(
            ghost.tests, 0,
            "unbridged backend must show zero tests: {ghost:?}"
        );
        assert!(
            ghost.broken_bridge,
            "unbridged backend must be tagged: {ghost:?}"
        );
    }

    #[test]
    fn render_debt_formats_rows_and_the_broken_bridge_tag() {
        let rows = vec![
            DebtRow {
                file: "src/codegen/backends/ghost/fsm.rs".into(),
                tests: 0,
                suites: vec![],
                broken_bridge: true,
            },
            DebtRow {
                file: "src/a.rs".into(),
                tests: 3,
                suites: vec!["cargo test --test t_test".into()],
                broken_bridge: false,
            },
        ];
        let out = render_debt(&rows);
        assert!(
            out.contains("debt: 2 src file(s), 1 with zero reachable tests"),
            "got:\n{out}"
        );
        assert!(
            out.contains("possible broken bridge - check dispatch_map.tsv"),
            "got:\n{out}"
        );
        assert!(
            out.contains("src/a.rs\t3\tcargo test --test t_test"),
            "got:\n{out}"
        );
    }

    #[test]
    fn render_verify_edges_clean_file_is_a_single_line() {
        let edges = vec![RowEdges {
            identifier: "src/a.rs::f".into(),
            missing: vec![],
            stale: vec![],
            ambiguous: vec![],
        }];
        assert_eq!(
            render_verify_edges("src/a.rs", &edges),
            "verify-edges src/a.rs: no edge mismatches\n"
        );
    }
}

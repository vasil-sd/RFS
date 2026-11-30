//! Build script: generate the Phase 18 C7 UART/I2C line spec at build time via
//! rfs-build (Phase 18 task 7.3) with `.no_std(true)`: the artifact is a
//! core+alloc library with the identical public API to the std build. The spec
//! is the crate's own checked-in `pass.rfs` (the plain-dir example project from
//! Phase 18 task 5).
//! Docs: dev:workspace-crates-overview, dev:workspace-crates-examples, llm:workspace-crates
use std::path::Path;

fn main() {
    // Toolchain resolution is rfs-build's (RFS_BIN -> PATH). For in-workspace
    // convenience, when RFS_BIN is not pinned, prefer the workspace-built
    // toolchain over a bare PATH lookup. A cold checkout must therefore run
    // `cargo build` (which produces target/debug/rfs) first - or set RFS_BIN.
    let rfs_bin_pinned = std::env::var("RFS_BIN")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if !rfs_bin_pinned {
        let ws_rfs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/rfs");
        if ws_rfs.is_file() {
            std::env::set_var("RFS_BIN", &ws_rfs);
        }
    }
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("pass.rfs");
    let artifact = rfs_build::RfsBuild::new(spec)
        .backend("rust")
        .no_std(true)
        .compile()
        .expect("rfs codegen of the UART/I2C line spec failed (is the rfs toolchain built? run `cargo build` or set RFS_BIN)");
    // lib.rs pulls the artifact in via `include!`, which rejects inner
    // attributes (`#![no_std]`, `#![allow(...)]`) - so strip them here and let
    // the crate root's own `#![no_std]` + the module-level `#[allow]` carry the
    // same suppression list. Everything else stays byte-identical (including
    // the artifact's `extern crate alloc;`, which is a plain item, not an
    // inner attribute); the body file lives in OUT_DIR, outside the source
    // tree, so `cargo fmt` never sees generated code.
    let src = std::fs::read_to_string(&artifact).expect("read generated artifact");
    let body: String = src
        .lines()
        .filter(|l| !l.starts_with("#!"))
        .map(|l| format!("{l}\n"))
        .collect();
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR set by cargo");
    std::fs::write(Path::new(&out_dir).join("uart_i2c_line_body.rs"), body)
        .expect("write module body to OUT_DIR");
}

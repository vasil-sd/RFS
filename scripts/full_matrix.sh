#!/usr/bin/env bash
# scripts/full_matrix.sh - the scheduled full run (Phase 19 task 7).
#
# The T3 matrix end-to-end, independent of any change: invoked at phase close-outs
# and on a manual schedule. A CONVENTION + SCRIPT, not CI infrastructure (no cron,
# no pipeline config). Scoped runs never execute the real-tool suites, so only this
# run sees environment regressions - the recurring mmdc/puppeteer cache loss is the
# standing example (six recorded occurrences; TOOLCHAIN.md section 6.4).
#
# Per-suite timing + full output: target/full_matrix.log (gitignored).
# Exit code: nonzero on the first failing suite.

set -u -o pipefail

# --- activation preamble (BUILD.md section 2) ---------------------------------
[ -c /dev/null ] || { rm -f /dev/null; mknod /dev/null c 1 3; }   # TOOLCHAIN.md section 4
export RUSTC_WRAPPER=/workspace/host/RFS/scripts/rustc-wrap.sh    # task 3K: keep on every run, especially long ones (TOOLCHAIN.md section 4)
export RUSTUP_HOME=/workspace/host/rustup
export CARGO_HOME=/workspace/host/.cargo
export PATH="$CARGO_HOME/bin:$PATH"
cd /workspace/host/RFS

# --- the puppeteer symlink precondition (TOOLCHAIN.md section 6.4) ------------
# The sandbox's ~/.cache is ephemeral per session, so the default puppeteer
# location loses the download every session; the persistent copy lives under
# /workspace/host/.cache/puppeteer. Without this link the mmdc real-tool suites
# go blind and the diagram parity external half skips.
ln -sfn /workspace/host/.cache/puppeteer ~/.cache/puppeteer

LOG=target/full_matrix.log
mkdir -p target
: > "$LOG"

run_suite() {
    local name="$1"; shift
    echo "=== $name ===" | tee -a "$LOG"
    local start end
    start=$(date +%s)
    if "$@" 2>&1 | tee -a "$LOG"; then
        end=$(date +%s)
        echo "--- $name: OK ($((end - start)) s)" | tee -a "$LOG"
    else
        end=$(date +%s)
        echo "--- $name: FAILED after $((end - start)) s - stopping the matrix" | tee -a "$LOG"
        exit 1
    fi
}

# --- T0 (the universal floor) --------------------------------------------------
run_suite "T0 build"           cargo build
run_suite "T0 fmt --check"     cargo fmt --check
run_suite "T0 clippy"          cargo clippy --all-targets
run_suite "T0 lib tests"       cargo test --lib

# --- T2 (the full root + workspace matrix) --------------------------------------
run_suite "T2 root cargo test" cargo test
run_suite "T2 workspace"       cargo test --workspace

# --- T3 additions: smt - the dual-workspace run bar, z3 env per TOOLCHAIN.md 5.2
export PATH="/workspace/host/z3/bin:$PATH"
export Z3_LIBRARY_PATH_OVERRIDE=/workspace/host/z3/bin
# Phase 19 task 9: un-gate ref_mc_smt_test::task8d_trigger_pass_full (the ~990 s
# pass-complete soundness leg - it skips with a note in every lower tier).
export RFS_RUN_FULL_SMT=1
run_suite "T3 smt (root)"      cargo test --features smt
run_suite "T3 smt (workspace)" cargo test --workspace --features smt

# --- T3 additions: generated-code aggregate --------------------------------------
run_suite "T3 generated-code"  cargo test-generated-code

# --- T3 additions: bounded toolchain-fuzz smoke (BUILD.md section 6) -------------
# Availability-gated, never a hard failure when the tools are absent (same pattern
# as the e2e fuzz tests): nightly for the Rust side, clang for C.
if cargo +nightly --version >/dev/null 2>&1 && command -v clang >/dev/null; then
    run_suite "T3 fuzz smoke" bash -c 'cd fuzz && cargo +nightly fuzz run codegen -- -max_total_time=10'
else
    echo "--- T3 fuzz smoke: SKIPPED (nightly or clang absent - availability-gated)" | tee -a "$LOG"
fi

echo "=== full matrix: ALL SUITES GREEN ===" | tee -a "$LOG"

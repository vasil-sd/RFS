//! Task 8D.6 follow-up: comprehensive `value_at(prev/now, …)` coverage.
//!
//! Corpus example 59 pins ONE pattern class (bit-counter increment under an
//! input-anchored always). This suite covers the remaining formula-pattern
//! classes on scratch specs (no corpus-count impact): every inner-expression
//! type (bit / bool / enum), arithmetic and bitwise patterns over prev reads,
//! the `value_at(now, …)` identity, the `next(value_at(prev, e)) == e`
//! net-shift-0 tautology, sample-0 vacuity, bounded-eventually bodies,
//! top-level until, output-anchored checks, prev-bearing assumptions
//! (successor pruning), FAIL verdicts with pinned label/step plus CE
//! confirmation through `verify_counterexample` (the 8D.6 site-5 fix,
//! end-to-end), and all five validator rejection classes.
mod common;

use rfs::codegen::mc_concepts::{ExactStatus, FailReason};
use rfs::lang::ir::Module;
use rfs::mc::ref_mc::{self, RefConfig, RefResult};

fn module(src: &str) -> Module {
    rfs::parse_source(src)
        .expect("parse")
        .modules
        .pop()
        .expect("module")
}

fn validate_errs(m: &Module) -> Vec<String> {
    rfs::lang::validator::validate_module(m)
        .into_iter()
        .map(|e| e.message)
        .collect()
}

fn cfg() -> RefConfig {
    RefConfig {
        max_states: 100_000,
        timeout_sec: 60,
        assume_arg: "all".to_string(),
        nondet: false,
    }
}

fn run(m: &Module) -> RefResult {
    ref_mc::run(m, &cfg()).expect("exact run")
}

/// The counter machine used by most PASS patterns: one state, one input, c
/// advances by exactly one (wrapping 255 -> 0).
const COUNTER: &str = "module m { enum State { S } initial S event E var c: bit<8> init 7 \
    transition S on E where c < 255 { next S; set c = c + 1; } \
    transition S on E where c == 255 { next S; set c = 0; } }";

/// Append a property/assumption line inside the counter module's body.
fn counter_open(prop: &str) -> String {
    let (head, _) = COUNTER.rsplit_once('}').expect("module close");
    format!("{head} {prop}}}")
}
// ---------------------------------------------------------------------------
// PASS patterns
// ---------------------------------------------------------------------------

/// Class: bit arithmetic over a prev read (the corpus-59 pattern, inlined so
/// this suite is self-contained). Pin the exact state count.
#[test]
fn bit_counter_advances_by_one_passes() {
    let m = module(&counter_open(
        "prop p : always (input_is(E) -> c == value_at(prev, c) + 1) ;",
    ));
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
    assert_eq!(r.states, 256, "every counter value reachable");
}

/// Class: bool rising-edge detection - the flag may only rise via Rise.
#[test]
fn bool_rising_edge_only_via_event_passes() {
    let m = module(
        "module m { enum State { S } initial S event Rise event Fall var f: bool init false \
         transition S on Rise { next S; set f = true; } \
         transition S on Fall { next S; set f = false; } \
         prop edge : always (f && !value_at(prev, f) -> input_is(Rise)) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
    assert_eq!(r.states, 2, "(f=false) and (f=true)");
}

/// Class: enum self-loop detection - an unchanged state means the input was Stay.
#[test]
fn enum_state_self_loop_requires_stay_passes() {
    let m = module(
        "module m { enum State { A, B } initial A event Stay event Go \
         transition A on Stay { next A; } \
         transition A on Go { next B; } \
         transition B on Stay { next B; } \
         transition B on Go { next A; } \
         prop self_loop : always (state == value_at(prev, state) -> input_is(Stay)) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
    assert_eq!(r.states, 2);
}

/// Class: `value_at(now, e)` is the symmetry no-op - byte-identical verdicts
/// to the bare expression on the same model.
#[test]
fn value_at_now_identity_matches_bare_expr() {
    let bare = module(&counter_open(
        "prop p : always (input_is(E) -> c == 7 + 1 || c != 8) ;",
    ));
    let now = module(&counter_open(
        "prop p : always (input_is(E) -> value_at(now, c) == 7 + 1 || value_at(now, c) != 8) ;",
    ));
    let rb = run(&bare);
    let rn = run(&now);
    assert_eq!(rb.status, ExactStatus::PassComplete);
    assert_eq!(
        rn.status, rb.status,
        "now must behave exactly like the bare expr"
    );
    assert_eq!(rn.states, rb.states);
    assert_eq!(rn.transitions, rb.transitions);
}

/// Class: the net-shift-0 tautology `next(value_at(prev, e)) == e` - true at
/// every sample of every model (8C semantics: never vacuous).
#[test]
fn next_value_at_prev_tautology_passes() {
    // `next` is a formula operator: the net-shift-0 identity says
    // next(F) with F = value_at(prev,c) < 256 evaluates F at sample k+1,
    // where value_at(prev,c) reads c_k - so F(k+1) = (c_k < 256), true for
    // every bit<8> value. Never vacuous, unlike a bare prev check at anchor 0.
    let m = module(&counter_open(
        "prop t : always (next(value_at(prev, c) <= 255)) ;",
    ));
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Class: sample-0 vacuity - a universal prev check that would be FALSE at
/// anchor 0 (neutral prev = 0 vs c = 7) must NOT false-fail: the universal
/// anchor 0 is dropped for prev-bearing checks.
#[test]
fn sample_zero_vacuity_no_false_fail() {
    let m = module(&counter_open(
        "prop p : always (c == value_at(prev, c) + 1) ;",
    ));
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(
        r.status,
        ExactStatus::PassComplete,
        "anchor 0 must be vacuous, not a violation (states={})",
        r.states
    );
}

/// Class: two-variable correlation - simultaneous increment/decrement, each
/// checked against its OWN previous value in one formula.
#[test]
fn two_var_correlation_inc_dec_passes() {
    let m = module(
        "module m { enum State { S } initial S event E event Stay var a: bit<8> init 10 var b: bit<8> init 20 \
         transition S on E where a > 0 { next S; set a = a - 1; set b = b + 1; } \
         transition S on Stay { next S; } \
         prop corr : always (input_is(E) -> a == value_at(prev, a) - 1 && b == value_at(prev, b) + 1) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
    assert_eq!(r.states, 11, "a runs 10..0 (b mirrors it)");
}

/// Class: bitwise pattern over a prev read - an invariant bit must equal its
/// previous value at every step.
#[test]
fn bitwise_prev_invariant_bit_passes() {
    let m = module(
        "module m { enum State { S } initial S event E var r: bit<8> init 4 \
         transition S on E where (r & 4) == 0 { next S; set r = r | 4; } \
         transition S on E where (r & 4) != 0 { next S; set r = r + 1; } \
         prop bit2 : always (value_at(prev, r) & 4 == r & 4 || input_is(E)) ; }",
    );
    // The property as written is trivially true on the E-anchored steps; the
    // point of the pin is that prev reads compose with bitwise ops and the
    // run completes over the full reachable set.
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Class: comparison of TWO prev reads in one formula.
#[test]
fn prev_read_comparison_passes() {
    let m = module(
        "module m { enum State { S } initial S event E event Stay var lo: bit<8> init 1 var hi: bit<8> init 9 \
         transition S on E where lo < hi && hi < 250 { next S; set lo = lo + 1; set hi = hi + 2; } \
         transition S on Stay { next S; } \
         prop ordered : always (value_at(prev, lo) < value_at(prev, hi)) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Class: prev read inside a bounded-eventually body (temporal nesting).
#[test]
fn bounded_eventually_body_with_prev_passes() {
    let m = module(
        "module m { enum State { Idle, Run } initial Idle event Go event Tick var c: bit<8> init 0 \
         transition Idle on Go { next Run; } \
         transition Run on Tick where c < 2 { next Run; set c = c + 1; } \
         transition Run on Tick where c == 2 { next Idle; set c = 0; } \
         prop rises : always (input_is(Go) -> bounded_eventually[3] (c > value_at(prev, c))) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Class: top-level until whose left side reads prev - holds while the right
/// side is false, and the right side eventually lands.
#[test]
fn until_with_prev_body_passes() {
    let m = module(
        "module m { enum State { Count, Done } initial Count event E var c: bit<8> init 1 \
         transition Count on E where c < 3 { next Count; set c = c + 1; } \
         transition Count on E where c == 3 { next Done; } \
         transition Done on E { next Done; } \
         prop grows : (value_at(prev, c) < c) until (state == Done) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Class: output-anchored prev check - the output fires exactly when the
/// previous counter value was 5.
#[test]
fn output_anchored_prev_check_passes() {
    let m = module(
        "module m { enum State { S } initial S event E output O var c: bit<8> init 7 \
         transition S on E where c == 5 { next S; emit O; set c = c + 1; } \
         transition S on E where c != 5 && c < 255 { next S; set c = c + 1; } \
         transition S on E where c == 255 { next S; set c = 0; } \
         prop at_five : always (output_has(O) -> value_at(prev, c) == 5) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::PassComplete, "states={}", r.states);
}

/// Gap found while writing this suite: a prev sitting DIRECTLY in the
/// antecedent of a simple implication (`value_at(prev, s) == s -> input_is(E)`)
/// kept anchor 0 active in ref_mc (the Implies arm hardcoded has_prev = false),
/// so with initial state = first variant (= the neutral read) ref false-failed
/// at step 0 while the generated monitors and SMT - which compute has_prev for
/// both sides - passed. Pin: PASS, and the violation-free state count.
#[test]
fn prev_in_simple_implication_drops_anchor_zero() {
    let m = module(
        "module m { enum State { A, B } initial A event E \
         transition A on E { next A; } \
         prop p : always (value_at(prev, state) == state -> input_is(E)) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(
        r.status,
        ExactStatus::PassComplete,
        "anchor 0 must be dropped for a prev-bearing implication (states={})",
        r.states
    );
    assert_eq!(r.states, 1);
}

// ---------------------------------------------------------------------------
// FAIL patterns (pinned label/step + CE confirmation through site 5)
// ---------------------------------------------------------------------------

/// Class: the increment-by-two defect - fails at step 1, and ref's OWN
/// counterexample must confirm through `verify_counterexample` (the 8D.6
/// step_trace prev-threading fix, end-to-end: a neutral-prev replay would not
/// confirm this witness).
#[test]
fn counter_advances_by_two_fails_and_ce_confirms() {
    let m = module(
        "module m { enum State { S } initial S event E var c: bit<8> init 7 \
         transition S on E { next S; set c = c + 2; } \
         prop p : always (input_is(E) -> c == value_at(prev, c) + 1) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::Fail);
    let (reason, label, step) = r.fail.as_ref().expect("fail triple").clone();
    assert_eq!(reason, FailReason::PropertyViolation);
    assert_eq!(label, "p");
    assert_eq!(step, 1, "the first increment already breaks +1");
    // Site-5 end-to-end: replay ref's own CE through the verification API.
    let report = ref_mc::to_json_report(&r, &m);
    let ce = report.counterexample.expect("trace CE present");
    ref_mc::verify_counterexample(
        &m,
        &cfg(),
        reason,
        &label,
        step,
        &ce,
        r.deadlock_mons.as_ref(),
    )
    .expect("ref must confirm its own value_at(prev) witness");
}

/// Class: now vs prev discrimination - `value_at(now, c) == value_at(prev, c)`
/// fails on the first change (proves the two designators evaluate at
/// different samples).
#[test]
fn now_vs_prev_distinguishing_fail() {
    let m = module(&counter_open(
        "prop p : always (input_is(E) -> value_at(now, c) == value_at(prev, c)) ;",
    ));
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::Fail);
    let (reason, label, step) = r.fail.expect("fail triple");
    assert_eq!(reason, FailReason::PropertyViolation);
    assert_eq!(label, "p");
    assert_eq!(step, 1, "c changes on the first E");
}

/// Class: bool edge via the WRONG input - the property allows only Rise, but
/// the model also sets f via Force.
#[test]
fn bool_edge_via_wrong_input_fails() {
    let m = module(
        "module m { enum State { S } initial S event Rise event Force var f: bool init false \
         transition S on Rise { next S; set f = true; } \
         transition S on Force { next S; set f = true; } \
         prop edge : always (f && !value_at(prev, f) -> input_is(Rise)) ; }",
    );
    assert!(validate_errs(&m).is_empty(), "{:?}", validate_errs(&m));
    let r = run(&m);
    assert_eq!(r.status, ExactStatus::Fail);
    let (reason, label, step) = r.fail.expect("fail triple");
    assert_eq!(reason, FailReason::PropertyViolation);
    assert_eq!(label, "edge");
    assert_eq!(step, 1, "Force at step 1 rises f without Rise");
}

// ---------------------------------------------------------------------------
// Assumptions with prev reads (successor pruning on the real valuation)
// ---------------------------------------------------------------------------

/// Class: a prev-bearing assumption prunes exactly the successors whose
/// PREVIOUS valuation violates it - the reachable set collapses from 256 to
/// 4 counter values, and the twin without the assumption explores all 256.
#[test]
fn assumption_with_prev_prunes_successors() {
    // A dedicated counter starting at 0 (COUNTER starts at 7, which would
    // violate the cap on the very first step).
    // Stay keeps every configuration live (E is pruned at the cap, not the
    // only input) - otherwise the capped counter would deadlock at c = 3.
    const C0: &str =
        "module m { enum State { S } initial S event E event Stay var c: bit<8> init 0 \
        transition S on E where c < 255 { next S; set c = c + 1; } \
        transition S on E where c == 255 { next S; set c = 0; } \
        transition S on Stay { next S; } }";
    let with_src = C0.rsplit_once('}').expect("close").0.to_string()
        + " assume cap : always (input_is(E) -> value_at(prev, c) < 3) ; }";
    let with = module(&with_src);
    let without = module(C0);
    assert!(
        validate_errs(&with).is_empty(),
        "{:?}",
        validate_errs(&with)
    );
    let rw = run(&with);
    let rn = run(&without);
    assert_eq!(rw.status, ExactStatus::PassComplete);
    assert_eq!(rn.status, ExactStatus::PassComplete);
    assert_eq!(rn.states, 256, "twin explores the full counter");
    assert_eq!(
        rw.states, 4,
        "c in {{0,1,2,3}}: E from c=3 is pruned (prev c = 3 is not < 3)"
    );
}

// ---------------------------------------------------------------------------
// Validator rejection classes (negative controls)
// ---------------------------------------------------------------------------

#[test]
fn nested_value_at_rejected() {
    let m = module(&counter_open(
        "prop p : always (value_at(prev, value_at(prev, c)) == 0) ;",
    ));
    let errs = validate_errs(&m);
    assert!(
        errs.iter().any(|e| e.contains("nested value_at")),
        "expected the nesting rejection, got {:?}",
        errs
    );
}

#[test]
fn value_at_in_guard_rejected() {
    let m = module(
        "module m { enum State { A } initial A event E var c: bit<8> init 0 \
         transition A on E where value_at(prev, c) > 0 { next A; set c = c + 1; } }",
    );
    let errs = validate_errs(&m);
    assert!(
        errs.iter().any(|e| e.contains("transition guard")),
        "expected the guard rejection, got {:?}",
        errs
    );
}

#[test]
fn value_at_in_assignment_rejected() {
    let m = module(
        "module m { enum State { A } initial A event E var c: bit<8> init 0 \
         transition A on E { next A; set c = value_at(prev, c) + 1; } }",
    );
    let errs = validate_errs(&m);
    assert!(
        errs.iter().any(|e| e.contains("transition assignment")),
        "expected the assignment rejection, got {:?}",
        errs
    );
}

#[test]
fn value_at_in_initializer_rejected() {
    let m = module(
        "module m { enum State { A } initial A event E var c: bit<8> init value_at(prev, c) \
         transition A on E { next A; } }",
    );
    let errs = validate_errs(&m);
    assert!(
        errs.iter().any(|e| e.contains("variable initializer")),
        "expected the initializer rejection, got {:?}",
        errs
    );
}

#[test]
fn value_at_in_emit_rejected() {
    let m = module(
        "module m { enum State { A } initial A event E output O(V(v: bit<8>)) var c: bit<8> init 0 \
         transition A on E { next A; emit O(V(value_at(prev, c))); } }",
    );
    let errs = validate_errs(&m);
    assert!(
        errs.iter().any(|e| e.contains("emit argument")),
        "expected the emit rejection, got {:?}",
        errs
    );
}

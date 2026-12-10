//! In-process SMT-bounded executor for `rfs mc-ref --mode smt-bounded`
//! (Phase 16 task 4, D-P16-3): the THIRD consumer of the shared `SmtSpec`
//! encoding model - C emission (`smt_emit`), Rust emission (`smt_emit`), and
//! this in-process z3 execution. It shares the MODEL (`mc::plan` +
//! `mc::smt_plan`, the documented D-P16-3 exception), not the emission: own
//! Se->z3 conversion, own unrolling engine, own query construction - mirroring
//! the pinned conventions of SMT_ENGINE_RUST / SMT_ENGINE_C step for step
//! (fixed step-variable names/order, fixed constraint order, fixed query
//! order, identical model reading). An emitter bug and an executor bug stay
//! distinguishable; a model bug is caught by all three agreeing.
//!
//! Parity-critical conventions (mirrored from the generated engines):
//! - step variables: `s_{i}` (state, state_bits), `v_{i}_{j}` (per var,
//!   var width), `ev_{i}` (event class, only when N_CLASSES > 1),
//!   `fld_{i}_{g}` (class fields, global order);
//! - base constraints in fixed order: initial config at step 0 (state eq then
//!   per-var eq), then per step i < k-1: enabled_t = state_eq AND class_eq AND
//!   guard (firing order), fires_t = enabled_t AND NOT(any earlier enabled),
//!   any_fire, next-state ITE chain (last transition first), per-var ITE
//!   chains (unchanged when unassigned); alive_i = alive_{i-1} AND any_fire_i;
//! - queries in fixed order: safety properties in declaration order (viol =
//!   OR over i<k of alive_i AND NOT phi_i; sat -> FAIL at the first i where
//!   alive and not phi, read from the model), then liveness properties in
//!   declaration order (never = AND over i of NOT(alive_i AND phi_i); cyc =
//!   OR over a<b of config_a == config_b on state+vars; sat -> FAIL at pair.0
//!   with cycle length b-a, pair = first matching a<b from the model);
//! - exit codes: 1 fail, 2 unknown, 0 pass-within-bound.
//!
//! Docs: dev:mc-engine-overview, dev:mc-engine-smt, llm:mc-engine

use z3::{ast::Bool, ast::BV, with_z3_config, Config, Model, SatResult, Solver};

use crate::codegen::mc_concepts::{
    parse_assume_selection, smt_summary_line, FailReason, SmtStatus,
};
use crate::lang::ir::Module;
use crate::mc::plan::McPlan;
use crate::mc::smt_plan::{
    build_smt_spec, ceil_log2_pub, se_type, Sb, Se, SeType, Sf, SmtOnError, SmtOutConstraint,
    SmtPropKind, SmtSpec,
};

/// The outcome of one in-process SMT-bounded run: the exit code mirroring the
/// generated SMT binaries (0 pass-within-bound / 1 fail / 2 unknown) and the
/// full stdout (human lines + witness trace on fail + the summary line), each
/// line newline-terminated exactly as the generated engines print it.
#[derive(Debug)]
pub struct SmtOutcome {
    pub exit_code: i32,
    pub output: String,
    /// Stderr diagnostics (the per-property omission warnings when FULL
    /// properties are skipped without --full-properties).
    pub warnings: Vec<String>,
}

/// The z3 version this in-process executor is linked against (re-exported so
/// the parity suite can name both solver sides in its assertions - the z3
/// crate is an optional dependency, not reachable from integration tests).
pub fn z3_version() -> String {
    z3::full_version().to_string()
}

/// One step's z3 variables (the conversion context): the state BV, the per-var
/// BVs, and the per-global-field BVs at that step.
struct StepVars<'a> {
    s: &'a BV,
    v: &'a [BV],
    fld: &'a [BV],
}

/// Evaluation context for property formulas: the step variables PLUS the
/// per-step atom storage (k x N_ATOMS rows of precomputed input_is/output_has
/// expressions; the final row is all-false - no input/output is consumed at
/// the last unrolled step). Explicit storage, not name-shared constants:
/// z3_mk_fresh_const does not guarantee name-sharing across solver versions.
/// Task 8B.5: the alias-evaluation context for trigger-step references
/// ([`Se::FieldAt`] / [`Se::FirstMatch`]): all steps' field storage, the
/// per-step capture storage, the formula anchor (what "i" resolves to) and
/// the loop-variable environment (conversion-assigned names -> concrete
/// steps). Transition guards and atom-row builders pass `None` - aliases are
/// property/assumption-only.
struct AliasCtx<'a> {
    fld_all: &'a [Vec<BV>],
    cap_steps: &'a [Vec<BV>],
    anchor: usize,
    env: &'a std::collections::HashMap<String, usize>,
    /// Task 8C: all steps' state + var arrays and the CURRENT rendering step -
    /// `value_at(prev, ...)` renders its inner against step-1's arrays (a plain
    /// index into the unrolling; no carried state).
    s_all: &'a [BV],
    v_all: &'a [Vec<BV>],
    step: usize,
}

/// Task 8B.5: evaluate a canonical step expression ("i", "i + 3", "i + j0",
/// "jv", ...) against the anchor and loop-variable environment. The renderer
/// and this engine must agree on the value - both derive it from the same
/// conversion-assigned names.
fn eval_step_expr(
    expr: &str,
    anchor: usize,
    env: &std::collections::HashMap<String, usize>,
) -> usize {
    let mut sum: isize = 0;
    for part in expr.split('+') {
        let t = part.trim();
        if t == "i" {
            sum += anchor as isize;
        } else if let Ok(n) = t.parse::<isize>() {
            sum += n;
        } else if let Some(v) = env.get(t) {
            sum += *v as isize;
        } else {
            panic!("unbound loop variable '{t}' in step expression '{expr}'");
        }
    }
    sum.max(0) as usize
}

struct SfCtx<'a> {
    s_vars: &'a [BV],
    v_vars: &'a [Vec<BV>],
    fld_vars: &'a [Vec<BV>],
    ii_steps: &'a [Vec<Bool>],
    oh_steps: &'a [Vec<Bool>],
    /// Task 8B.5: per-transition-step fire predicates (fires_steps[i] = the
    /// fires vector of unrolling iteration i; length k-1). Inline output_has
    /// evaluation (cross-step constraints) reads the producing step's row.
    fires_steps: &'a [Vec<Bool>],
    /// Task 8B.5: per-sample capture storage - cap_steps[s][d] is the z3 value
    /// of capture definition d at sample s (row 0 all-zero: no output at the
    /// initial sample). Built as an ite chain over the producing step's
    /// transitions/emits in REVERSE firing+emission order so the FIRST match
    /// wins (the recorded determinism rule).
    cap_steps: &'a [Vec<BV>],
    /// Task 8B.5: per-step on_error fire predicate (false without a fallback).
    oe_steps: &'a [Bool],
    /// Per-step path liveness (alive[i] = a transition fired at every step
    /// 0..i). Threaded so `Sf::Next` can be gated WEAK at trace death (D1 fix,
    /// SEMANTICS 8.3): a next-obligation whose successor config is frozen by an
    /// unhandled input is vacuously satisfied.
    alive: &'a [Bool],
    k: usize,
}

/// A converted expression node: a z3 Bool or a z3 bitvector (the emitter's
/// `bool_as_bv` context decides which at bool-typed leaves).
enum SeAst {
    B(Bool),
    V(BV),
}

fn b_and(a: &Bool, b: &Bool) -> Bool {
    Bool::and(&[a, b])
}

fn b_or(a: &Bool, b: &Bool) -> Bool {
    Bool::or(&[a, b])
}

fn read_bv(m: &Model, e: &BV) -> u64 {
    m.eval(e, true)
        .expect("model evaluation")
        .as_u64()
        .expect("numeral value")
}

fn read_bool(m: &Model, e: &Bool) -> bool {
    m.eval(e, true)
        .expect("model evaluation")
        .as_bool()
        .expect("bool value")
}

/// Global field index of a class-relative field (mirrors smt_emit's
/// `global_field_index` - the executor keeps its own copy per D-P16-3).
fn global_field_index(spec: &SmtSpec, class: usize, local: usize) -> usize {
    let mut g = 0;
    for (c, cls) in spec.classes.iter().enumerate() {
        if c == class {
            return g + local;
        }
        g += cls.fields.len();
    }
    unreachable!("class index out of range")
}

/// Comparison operand widths (mirrors smt_emit's `cmp_widths_full` - the
/// validator lifting + exact-MC full-value semantics): integer literals lift
/// to the sibling's width; if a literal does not fit, BOTH sides widen to
/// hold it and the non-literal side is zero-extended. Returns per-side (render
/// width, extra zero bits); both sides end at the same final width.
fn cmp_widths_full(l: &Se, r: &Se, spec: &SmtSpec) -> (u32, u32, u32, u32) {
    let lt = se_type(l, spec);
    let rt = se_type(r, spec);
    let nw_l = if matches!(lt, SeType::IntLit) {
        8
    } else {
        lt.width()
    };
    let nw_r = if matches!(rt, SeType::IntLit) {
        8
    } else {
        rt.width()
    };
    let mut w = nw_l.max(nw_r);
    for side in [l, r] {
        if let Se::Lit {
            value,
            is_bool: false,
        } = side
        {
            // Task 3L: literal values are u128 (full-precision folded constants).
            let bits = if *value == 0 {
                1
            } else {
                128 - value.leading_zeros()
            };
            w = w.max(bits as u32);
        }
    }
    let (wl, el) = if matches!(lt, SeType::IntLit) {
        (w, 0)
    } else {
        (nw_l, w - nw_l)
    };
    let (wr, er) = if matches!(rt, SeType::IntLit) {
        (w, 0)
    } else {
        (nw_r, w - nw_r)
    };
    (wl, wr, el, er)
}

/// Shift-amount width (mirrors smt_emit's `shift_amt_width`): a bitvector
/// amount keeps its width; an integer literal lifts to at least the left
/// operand's width.
fn shift_amt_width(r: &Se, spec: &SmtSpec, wl: u32) -> u32 {
    match se_type(r, spec) {
        SeType::Bit(wr) => wr,
        SeType::IntLit => {
            let v = match r {
                Se::Lit { value, .. } => *value,
                _ => 0,
            };
            // Task 3L: literal values are u128 (full-precision folded constants).
            let bits = if v == 0 { 1 } else { 128 - v.leading_zeros() };
            wl.max(bits as u32)
        }
        _ => 8,
    }
}

/// Zero-extend a bitvector by `ext` high zero bits (the emitter's widen).
fn widen(v: &BV, ext: u32) -> BV {
    if ext == 0 {
        v.clone()
    } else {
        BV::from_u64(0u64, ext).concat(v)
    }
}

/// Convert one shared expression to a z3 AST at step `i` (mirrors smt_emit's
/// `render_se_rust` rule for rule): `expected` is the parent context's bit
/// width (literal rendering), `class` resolves field indices, `bool_as_bv`
/// selects BV(1) over z3 Bool at bool-typed leaves.
fn se_to_z3(
    se: &Se,
    spec: &SmtSpec,
    sv: &StepVars<'_>,
    class: Option<usize>,
    expected: Option<u32>,
    bool_as_bv: bool,
    alias: Option<&AliasCtx<'_>>,
) -> SeAst {
    match se {
        Se::Lit { value, is_bool } => {
            if *is_bool && !bool_as_bv {
                SeAst::B(Bool::from_bool(*value != 0))
            } else {
                // Task 3L: mask the (possibly full-precision folded) literal to
                // the context width before rendering.
                let w = expected.unwrap_or(8);
                let m = if w >= 128 {
                    u128::MAX
                } else {
                    (1u128 << w) - 1
                };
                SeAst::V(BV::from_u64((*value & m) as u64, w))
            }
        }
        // Explicit conversion cast (task 3L): zero-extension / truncation of the
        // operand to `width` bits. The inner renders at its NATURAL width for
        // vars/binaries (the expected override only affects constants), so the
        // conversion is a no-op, an extract, or a zero-ext depending on the
        // rendered size (task 6A: the old bvand-mask assumed the inner was
        // already at `width` bits and panicked on any wider/narrower operand).
        Se::Cast { width, inner } => {
            let c = se_to_z3(inner, spec, sv, class, Some(*width), bool_as_bv, alias);
            match c {
                SeAst::V(v) => {
                    let w1 = v.get_size();
                    if *width == w1 {
                        SeAst::V(v)
                    } else if *width < w1 {
                        SeAst::V(v.extract(*width - 1, 0))
                    } else {
                        SeAst::V(v.zero_ext(*width - w1))
                    }
                }
                SeAst::B(_) => unreachable!("cast of a bool-typed expression"),
            }
        }
        Se::State => SeAst::V(sv.s.clone()),
        Se::Var(j) => {
            let leaf = sv.v[*j].clone();
            if spec.vars[*j].is_bool && !bool_as_bv {
                SeAst::B(leaf.eq(&BV::from_u64(1u64, 1)))
            } else {
                SeAst::V(leaf)
            }
        }
        // Task 8B.5: a payload field at an EXPLICIT sample step - the trigger-
        // time capture of a formula bind. The engine reads the field at the
        // PRODUCING step (step_expr - 1, saturating - sample 0 has no input, so
        // a reference there is inert under the false trigger atom).
        Se::FieldAt {
            idx,
            is_bool,
            step_expr,
            ..
        } => {
            let ac = alias.expect("FieldAt outside a formula context");
            let s = eval_step_expr(step_expr, ac.anchor, ac.env);
            let leaf = ac.fld_all[s.saturating_sub(1)][*idx].clone();
            if *is_bool && !bool_as_bv {
                SeAst::B(leaf.eq(&BV::from_u64(1u64, 1)))
            } else {
                SeAst::V(leaf)
            }
        }
        // Task 8B.5: the value captured by an output_has pattern's named field
        // - the per-step capture storage at the recorded sample step.
        Se::FirstMatch {
            id,
            is_bool,
            step_expr,
            ..
        } => {
            let ac = alias.expect("FirstMatch outside a formula context");
            let s = eval_step_expr(step_expr, ac.anchor, ac.env);
            let leaf = ac.cap_steps[s][*id].clone();
            if *is_bool && !bool_as_bv {
                SeAst::B(leaf.eq(&BV::from_u64(1u64, 1)))
            } else {
                SeAst::V(leaf)
            }
        }
        // Task 8C: value_at(prev, e) - render the inner against the PREVIOUS
        // step's state + var arrays (a plain index into the unrolling). At
        // absolute sample 0 there is no previous sample: emit a neutral value of
        // the inner's type (the enclosing construct makes the check/disjunct
        // false or dropped - universal anchors drop 0, BE disjuncts at 0 are
        // omitted), so only the type must be right.
        Se::ValueAtPrev(inner) => {
            let ac = alias.expect("ValueAtPrev outside a formula context");
            if ac.step == 0 {
                let t = se_type(inner, spec);
                return match t {
                    SeType::Bool => {
                        if bool_as_bv {
                            SeAst::V(BV::from_u64(0, 1))
                        } else {
                            SeAst::B(Bool::from_bool(false))
                        }
                    }
                    _ => {
                        let w = expected.unwrap_or(t.width());
                        SeAst::V(BV::from_u64(0, w))
                    }
                };
            }
            let prev_sv = StepVars {
                s: &ac.s_all[ac.step - 1],
                v: &ac.v_all[ac.step - 1],
                // The inner is a formula expression (vars/state/constants/
                // binds) - no raw transition Fields, so sv.fld is unused; the
                // current step's row is a safe default.
                fld: &ac.fld_all[ac.step],
            };
            se_to_z3(inner, spec, &prev_sv, class, expected, bool_as_bv, alias)
        }
        // Task 8D: value_at(trigger, e) - render the inner against the ANCHOR
        // step's state + var arrays. In every legal position the trigger sample
        // IS the property function's anchor (the antecedent's sample for an
        // implication consequent, sample 0 for a one-shot BE), so this is a
        // plain index into the unrolling - no new quantifiers, no carried state.
        Se::ValueAtTrigger(inner) => {
            let ac = alias.expect("ValueAtTrigger outside a formula context");
            let trig_sv = StepVars {
                s: &ac.s_all[ac.anchor],
                v: &ac.v_all[ac.anchor],
                fld: &ac.fld_all[ac.anchor],
            };
            se_to_z3(inner, spec, &trig_sv, class, expected, bool_as_bv, alias)
        }
        // Task 8D: value_at(trigger_prev, e) - render the inner against the
        // sample BEFORE the anchor. At anchor 0 there is no pre-trigger sample:
        // the enclosing anchored-BE / persistent-always node renders the whole
        // instance satisfied there (the vacuity rule), so only the type must be
        // right - emit a neutral value of the inner's type.
        Se::ValueAtTriggerPrev(inner) => {
            let ac = alias.expect("ValueAtTriggerPrev outside a formula context");
            if ac.anchor == 0 {
                let t = se_type(inner, spec);
                return match t {
                    SeType::Bool => {
                        if bool_as_bv {
                            SeAst::V(BV::from_u64(0, 1))
                        } else {
                            SeAst::B(Bool::from_bool(false))
                        }
                    }
                    _ => {
                        let w = expected.unwrap_or(t.width());
                        SeAst::V(BV::from_u64(0, w))
                    }
                };
            }
            let trigprev_sv = StepVars {
                s: &ac.s_all[ac.anchor - 1],
                v: &ac.v_all[ac.anchor - 1],
                // The inner is a formula expression (vars/state/constants/
                // binds) - no raw transition Fields, so sv.fld is unused; the
                // anchor step's row is a safe default (the 8C ValueAtPrev
                // convention).
                fld: &ac.fld_all[ac.anchor],
            };
            se_to_z3(
                inner,
                spec,
                &trigprev_sv,
                class,
                expected,
                bool_as_bv,
                alias,
            )
        }
        Se::Field { idx, .. } => {
            let g = global_field_index(spec, class.expect("field outside transition"), *idx);
            let leaf = sv.fld[g].clone();
            // Field bool-ness is captured at conversion time (class-relative).
            let is_bool = spec
                .classes
                .iter()
                .flat_map(|c| c.fields.iter())
                .nth(g)
                .map(|f| f.2)
                .unwrap_or(false);
            if is_bool && !bool_as_bv {
                SeAst::B(leaf.eq(&BV::from_u64(1u64, 1)))
            } else {
                SeAst::V(leaf)
            }
        }
        Se::Not(inner) => {
            let c = se_to_z3(inner, spec, sv, class, Some(1), false, alias);
            let b = match c {
                SeAst::B(b) => b,
                SeAst::V(_) => unreachable!("Not of a non-bool expression"),
            };
            finish_bool(b, bool_as_bv)
        }
        Se::BitNot(inner) | Se::Neg(inner) => {
            let w = se_type(inner, spec).width();
            let c = se_to_z3(inner, spec, sv, class, Some(w), false, alias);
            let v = match c {
                SeAst::V(v) => v,
                SeAst::B(_) => unreachable!("bit_not/neg of a bool expression"),
            };
            if matches!(se, Se::BitNot(_)) {
                SeAst::V(v.bvnot())
            } else {
                SeAst::V(v.bvneg())
            }
        }
        Se::Bin(op, l, r) => {
            let lt = se_type(l, spec);
            let rt = se_type(r, spec);
            match op {
                Sb::LogicAnd | Sb::LogicOr => {
                    let a = bool_of(se_to_z3(l, spec, sv, class, Some(1), false, alias));
                    let b = bool_of(se_to_z3(r, spec, sv, class, Some(1), false, alias));
                    SeAst::B(if *op == Sb::LogicAnd {
                        b_and(&a, &b)
                    } else {
                        b_or(&a, &b)
                    })
                }
                Sb::Eq | Sb::NotEq | Sb::Lt | Sb::Le | Sb::Gt | Sb::Ge => {
                    let (wl, wr, ext_l, ext_r) = cmp_widths_full(l, r, spec);
                    let a0 = se_to_z3(l, spec, sv, class, Some(wl), false, alias);
                    let b0 = se_to_z3(r, spec, sv, class, Some(wr), false, alias);
                    if lt == SeType::Bool && rt == SeType::Bool {
                        // Bool ordering encodings (RFS allows comparisons on bools).
                        let a = bool_of(a0);
                        let b = bool_of(b0);
                        let out = match op {
                            Sb::Eq => a.eq(&b),
                            Sb::NotEq => a.eq(&b).not(),
                            Sb::Lt => b_and(&a.not(), &b),
                            Sb::Le => b_and(&a, &b.not()).not(),
                            Sb::Gt => b_and(&b.not(), &a),
                            Sb::Ge => b_and(&b, &a.not()).not(),
                            _ => unreachable!("non-comparison op in comparison arm"),
                        };
                        SeAst::B(out)
                    } else {
                        let a = widen(&bv_of(a0), ext_l);
                        let b = widen(&bv_of(b0), ext_r);
                        let out = match op {
                            Sb::Eq => a.eq(&b),
                            Sb::NotEq => a.ne(&b),
                            Sb::Lt => a.bvult(&b),
                            Sb::Le => a.bvule(&b),
                            Sb::Gt => a.bvugt(&b),
                            Sb::Ge => a.bvuge(&b),
                            _ => unreachable!("non-comparison op in comparison arm"),
                        };
                        SeAst::B(out)
                    }
                }
                Sb::Plus | Sb::Minus | Sb::Star | Sb::BitAnd | Sb::BitOr | Sb::BitXor => {
                    let w = match (lt, rt) {
                        (SeType::Bit(a), SeType::Bit(b)) => {
                            debug_assert_eq!(a, b);
                            a
                        }
                        (SeType::IntLit, t) | (t, SeType::IntLit) => t.width(),
                        _ => 8,
                    };
                    let a = bv_of(se_to_z3(l, spec, sv, class, Some(w), false, alias));
                    let b = bv_of(se_to_z3(r, spec, sv, class, Some(w), false, alias));
                    let out = match op {
                        Sb::Plus => a.bvadd(&b),
                        Sb::Minus => a.bvsub(&b),
                        Sb::Star => a.bvmul(&b),
                        Sb::BitAnd => a.bvand(&b),
                        Sb::BitOr => a.bvor(&b),
                        _ => a.bvxor(&b),
                    };
                    SeAst::V(out)
                }
                Sb::ShiftLeft | Sb::ShiftRight => {
                    // Task 3L: the result width is the EXPRESSION's type - the
                    // shifted value's width, or the shift amount's width when
                    // the value is a constant (the refinement). Using the left
                    // operand's width here would render a constant-value shift
                    // at 8 bits and mismatch the context in the parent ite.
                    let wl = match (lt, rt) {
                        (SeType::IntLit, SeType::Bit(b)) => b,
                        (SeType::Bit(a), _) => a,
                        _ => 8,
                    };
                    let w_r = shift_amt_width(r, spec, wl);
                    let w_c = w_r.max(wl);
                    let a = bv_of(se_to_z3(l, spec, sv, class, Some(wl), false, alias));
                    let b = bv_of(se_to_z3(r, spec, sv, class, Some(w_r), false, alias));
                    let b_c = widen(&b, if w_c == w_r { 0 } else { w_c - w_r });
                    let glit = BV::from_u64(wl as u64, w_c);
                    let cond = b_c.bvult(&glit);
                    let amt = if w_c == wl {
                        b_c
                    } else {
                        b_c.extract(wl - 1, 0)
                    };
                    let shifted = if *op == Sb::ShiftLeft {
                        a.bvshl(&amt)
                    } else {
                        a.bvlshr(&amt)
                    };
                    SeAst::V(cond.ite(&shifted, &BV::from_u64(0u64, wl)))
                }
            }
        }
    }
}

fn bool_of(a: SeAst) -> Bool {
    match a {
        SeAst::B(b) => b,
        SeAst::V(_) => unreachable!("expected a bool-typed expression"),
    }
}

fn bv_of(a: SeAst) -> BV {
    match a {
        SeAst::V(v) => v,
        SeAst::B(_) => unreachable!("expected a bitvector-typed expression"),
    }
}

/// The emitter's `finish_bool`: render a z3 Bool as BV(1) when the parent
/// context is bitvector-typed.
fn finish_bool(b: Bool, bool_as_bv: bool) -> SeAst {
    if !bool_as_bv {
        SeAst::B(b)
    } else {
        SeAst::V(b.ite(&BV::from_u64(1u64, 1), &BV::from_u64(0u64, 1)))
    }
}

/// Convert one property formula to a z3 Bool at step `i` (mirrors smt_emit's
/// `render_sf_rust`: a bare Se renders as a bool at width 1, no fields).
/// Evaluate a property formula at step `step` of the k-step unrolling.
/// `next` shifts to step+1; input_is/output_has atoms reference the engine's
/// pre-defined named constants (false at the final step); the FULL-class
/// temporal nodes expand quantifier-free over the horizon (clipped at k -
/// sound: clipping can only drop anchors, never create a false FAIL).
fn sf_to_z3(
    sf: &Sf,
    spec: &SmtSpec,
    ctx: &SfCtx,
    step: usize,
    anchor: usize,
    env: &mut std::collections::HashMap<String, usize>,
) -> Bool {
    let sv = StepVars {
        s: &ctx.s_vars[step],
        v: &ctx.v_vars[step],
        fld: &ctx.fld_vars[step],
    };
    // Task 8B.5: trigger-step alias context for this evaluation position.
    let ac = AliasCtx {
        fld_all: ctx.fld_vars,
        cap_steps: ctx.cap_steps,
        anchor,
        env,
        s_all: ctx.s_vars,
        v_all: ctx.v_vars,
        step,
    };
    match sf {
        Sf::Se(inner) => bool_of(se_to_z3(inner, spec, &sv, None, Some(1), false, Some(&ac))),
        Sf::Not(inner) => sf_to_z3(inner, spec, ctx, step, anchor, env).not(),
        Sf::And(l, r) => b_and(
            &sf_to_z3(l, spec, ctx, step, anchor, env),
            &sf_to_z3(r, spec, ctx, step, anchor, env),
        ),
        Sf::Or(l, r) => b_or(
            &sf_to_z3(l, spec, ctx, step, anchor, env),
            &sf_to_z3(r, spec, ctx, step, anchor, env),
        ),
        Sf::Implies(l, r) => sf_to_z3(l, spec, ctx, step, anchor, env)
            .implies(&sf_to_z3(r, spec, ctx, step, anchor, env)),
        // Atoms: explicit per-step storage (false at the final unrolled step
        // - no input/output consumed there). NOT name-shared constants:
        // z3_mk_fresh_const does not guarantee name-sharing across versions.
        // Task 8B.5: cross-step bound-name constraints are conjuncted here -
        // the atom's own field at its sample (producing step step-1) must equal
        // the trigger-time capture; same-step aliases were skipped at
        // conversion (tautologies).
        Sf::InputIs {
            id,
            bind_constraints,
            ..
        } => {
            let mut e = ctx.ii_steps[step][*id].clone();
            for (g, alias_se) in bind_constraints {
                let w = spec
                    .classes
                    .iter()
                    .flat_map(|c| c.fields.iter())
                    .nth(*g)
                    .map(|f| f.1)
                    .unwrap_or(1);
                let lhs = ctx.fld_vars[step.saturating_sub(1)][*g].clone();
                let rhs = bv_of(se_to_z3(
                    alias_se,
                    spec,
                    &sv,
                    None,
                    Some(w),
                    true,
                    Some(&ac),
                ));
                e = b_and(&e, &lhs.eq(&rhs));
            }
            e
        }
        Sf::OutputHas { id, cross, .. } => {
            if cross.is_empty() {
                ctx.oh_steps[step][*id].clone()
            } else if step == 0 {
                // No output at the initial sample - the atom is false there.
                Bool::from_bool(false)
            } else {
                // Task 8B.5: cross-step constraints force INLINE evaluation -
                // the precomputed row carries only the literal / same-step
                // bind constraints; the anchor-dependent equalities are added
                // per emit here (and against the on_error fallback's emits).
                let i = step - 1;
                let mut e = output_atom_expr(
                    spec,
                    &spec.output_atoms[*id],
                    &ctx.fires_steps[i],
                    i,
                    &ctx.s_vars,
                    &ctx.v_vars,
                    &ctx.fld_vars,
                    ctx.cap_steps,
                    anchor,
                    env,
                    cross,
                );
                if let Some(oe) = &spec.on_error {
                    e = b_or(
                        &e,
                        &b_and(
                            &ctx.oe_steps[i],
                            &on_error_emit_match(
                                spec,
                                oe,
                                &spec.output_atoms[*id],
                                i,
                                &ctx.s_vars,
                                &ctx.v_vars,
                                &ctx.fld_vars,
                                ctx.cap_steps,
                                anchor,
                                env,
                                cross,
                            ),
                        ),
                    );
                }
                e
            }
        }
        // next: the body holds one step later - WEAK at trace death (D1 fix):
        // if the path died at step+1 (an unhandled input froze the config into a
        // self-loop), the obligation is vacuously satisfied, matching exact mode
        // SEMANTICS 8.3 (a terminated path has no successor to check). Without
        // this gate the body was evaluated against the frozen artifact -> false FAILs.
        // next: the body holds one step later - WEAK at trace death (D1 fix):
        // if the path died at step+1 (an unhandled input froze the config into a
        // self-loop), the obligation is vacuously satisfied, matching exact mode
        // SEMANTICS 8.3. Task 8B.5: the anchor is PRESERVED - a trigger-step
        // alias inside the body still resolves to the original trigger sample,
        // not the shifted one.
        Sf::Next(inner) => b_or(
            &ctx.alive[step + 1].not(),
            &sf_to_z3(inner, spec, ctx, step + 1, anchor, env),
        ),
        // FULL class: bounded_eventually[N] - f within N steps of the anchor.
        // Task 8B.5: the body's aliases reference "i + <loop_var>"; bind the
        // conversion-assigned loop variable to j so they resolve to step+j.
        // Task 8B.6 (anchored obligations): bound 0 checks the body at the
        // trigger sample itself (same-sample, no deadline); a window that
        // exceeds the horizon is PENDING - no violation claim (render
        // satisfied); otherwise the obligation is WEAK AT TRACE DEATH (task 3A
        // D2, extended from top-level BE to anchored obligations): if the path
        // dies before the deadline sample the obligation is unconfirmable.
        // alive is monotone-decreasing, so the single deadline gate suffices -
        // no per-disjunct gates. The synthetic top-level wrapper (anchored =
        // false) keeps the plain OR: its check site applies the same gate and
        // pending guard itself.
        Sf::BoundedEventually {
            bound,
            inner,
            loop_var,
            anchored,
            has_trigger_prev,
        } => {
            if !anchored {
                let mut d = Bool::from_bool(false);
                for j in 0..(*bound).min(ctx.k.saturating_sub(step)) {
                    env.insert(loop_var.clone(), j);
                    d = b_or(&d, &sf_to_z3(inner, spec, ctx, step + j, anchor, env));
                }
                return d;
            }
            // Task 8D: an anchored obligation instance triggered at sample 0
            // whose body references trigger_prev is VACUOUSLY SATISFIED (no
            // pre-trigger sample exists) - the whole instance renders true.
            if step == 0 && *has_trigger_prev {
                return Bool::from_bool(true);
            }
            if *bound == 0 {
                env.insert(loop_var.clone(), 0);
                return sf_to_z3(inner, spec, ctx, step, anchor, env);
            }
            let deadline = step + bound - 1;
            if deadline >= ctx.k {
                return Bool::from_bool(true); // pending within the bound
            }
            let mut d = Bool::from_bool(false);
            for j in 0..*bound {
                env.insert(loop_var.clone(), j);
                d = b_or(&d, &sf_to_z3(inner, spec, ctx, step + j, anchor, env));
            }
            b_or(&d, &ctx.alive[deadline].not())
        }
        // FULL class: weak until - (some j: right(j) with left before it) OR
        // (left forever - horizon-truncated, sound). Task 8B.5: each operand is
        // a separately-converted tree with its OWN absolute loop variable; the
        // left operand is rendered twice (prefix + forever), so its two trees
        // carry distinct variables and distinct bind tables.
        Sf::Until {
            left,
            right,
            left_forever,
            right_var,
            left_prefix_var,
            left_forever_var,
        } => {
            let mut right_holds = Bool::from_bool(false);
            for j in step..ctx.k {
                env.insert(right_var.clone(), j);
                // Weak until: p is required only STRICTLY before the first q
                // (SEMANTICS 6.1 - a sample where both hold satisfies it).
                let mut prefix = Bool::from_bool(true);
                for i in step..j {
                    env.insert(left_prefix_var.clone(), i);
                    prefix = b_and(&prefix, &sf_to_z3(left, spec, ctx, i, anchor, env));
                }
                right_holds = b_or(
                    &right_holds,
                    &b_and(&sf_to_z3(right, spec, ctx, j, anchor, env), &prefix),
                );
            }
            let mut left_forever_b = Bool::from_bool(true);
            for i in step..ctx.k {
                env.insert(left_forever_var.clone(), i);
                left_forever_b = b_and(
                    &left_forever_b,
                    &sf_to_z3(left_forever, spec, ctx, i, anchor, env),
                );
            }
            b_or(&right_holds, &left_forever_b)
        }
        // FULL class: nested always[N] (unbounded nesting uses bound = MAX).
        Sf::BoundedAlways {
            bound,
            inner,
            loop_var,
            has_trigger_prev,
        } => {
            // Task 8D: a persistent-always-consequent instance activated at
            // sample 0 whose body references trigger_prev is VACUOUSLY
            // SATISFIED (no pre-trigger sample exists) - render the whole
            // consequent true. The anchor-0 gate mirrors the anchored-BE rule.
            if step == 0 && *has_trigger_prev {
                return Bool::from_bool(true);
            }
            let mut c = Bool::from_bool(true);
            for j in 0..(*bound).min(ctx.k.saturating_sub(step)) {
                env.insert(loop_var.clone(), j);
                c = b_and(&c, &sf_to_z3(inner, spec, ctx, step + j, anchor, env));
            }
            c
        }
        // FULL class: nested eventually - f at some later step. Task 8B.5: the
        // body's aliases reference the absolute loop variable; bind it to j.
        Sf::Eventually { inner, loop_var } => {
            let mut d = Bool::from_bool(false);
            for j in step..ctx.k {
                env.insert(loop_var.clone(), j);
                d = b_or(&d, &sf_to_z3(inner, spec, ctx, j, anchor, env));
            }
            d
        }
    }
}

/// The input_is atom's defining expression at step i over the step's fire
/// predicates: OR over matching arms of (some transition of that class fired)
/// AND (the ACTUAL input was that class) AND (the literal field constraints
/// hold). The class conjunct is entailed by `fires[t]` for single-class
/// transitions (their enabled predicate pins `ev_i == class`), but a
/// multi-variant wildcard (task 3D) fires on ANY of its classes - without it,
/// every covered arm would be true at once and `input_is(Msg(Good))` could
/// hold while the consumed input was `Msg(Bad)` (masking violations exact
/// mode reports). With the conjunct the fire-based form coincides with the
/// ev-based one at every live sample, multi-class included.
fn input_atom_expr(
    spec: &SmtSpec,
    arms: &[(usize, Vec<(usize, u64, bool)>)],
    fires: &[Bool],
    i: usize,
    ev_vars: Option<&[BV]>,
    fld_vars: &[Vec<BV>],
) -> Bool {
    let n_classes = spec.classes.len();
    let cls_bits = ceil_log2_pub(n_classes);
    let mut val = Bool::from_bool(false);
    for (ci, constraints) in arms {
        let mut cls_fire = Bool::from_bool(false);
        for (t, tr) in spec.transitions.iter().enumerate() {
            // A multi-variant wildcard transition (task 3D) fires on ANY of
            // its classes - it contributes to every arm class it covers.
            if tr.classes.contains(ci) {
                cls_fire = b_or(&cls_fire, &fires[t]);
            }
        }
        let mut arm = cls_fire;
        if n_classes > 1 {
            arm = b_and(
                &arm,
                &ev_vars.expect("event vars")[i].eq(BV::from_u64(*ci as u64, cls_bits)),
            );
        }
        for (g, v, _isb) in constraints {
            let w = spec
                .classes
                .iter()
                .flat_map(|c| c.fields.iter())
                .nth(*g)
                .map(|f| f.1)
                .unwrap_or(1);
            arm = b_and(&arm, &fld_vars[i][*g].eq(&BV::from_u64(*v, w)));
        }
        val = b_or(&val, &arm);
    }
    val
}

/// The output_has atom's defining expression at step i: OR over transitions of
/// (it fired) AND (some emitted output matches the pattern - group/variant
/// statically, literal argument constraints evaluated at step i).
fn output_atom_expr(
    spec: &SmtSpec,
    def: &(String, Option<String>, Vec<SmtOutConstraint>),
    fires: &[Bool],
    i: usize,
    s_vars: &[BV],
    v_vars: &[Vec<BV>],
    fld_vars: &[Vec<BV>],
    cap_steps: &[Vec<BV>],
    anchor: usize,
    env: &mut std::collections::HashMap<String, usize>,
    cross: &[(usize, Se)],
) -> Bool {
    let (group, variant, constraints) = def;
    let sv = StepVars {
        s: &s_vars[i],
        v: &v_vars[i],
        fld: &fld_vars[i],
    };
    let mut val = Bool::from_bool(false);
    for (t, tr) in spec.transitions.iter().enumerate() {
        let mut emit_match = Bool::from_bool(false);
        for o in &tr.emits {
            // A group-level pattern (variant None) matches ANY variant of the
            // group - exact mode's output_matches does the same (the old
            // exact-variant comparison was a parity gap: group-level patterns
            // never matched variant emits under smt-bounded).
            if o.group != *group || variant.is_some() && o.variant.as_deref() != variant.as_deref()
            {
                continue;
            }
            let mut m = Bool::from_bool(true);
            for c in constraints {
                match c {
                    SmtOutConstraint::Lit { pos, v, .. } => match o.args.get(*pos) {
                        Some(arg) => {
                            let w = se_type(arg, spec).width();
                            // classes[0] is a valid field-resolution context: a
                            // multi-class transition carries no Se::Field nodes
                            // (bare group patterns have no payload bindings).
                            let e = bv_of(se_to_z3(
                                arg,
                                spec,
                                &sv,
                                Some(tr.classes[0]),
                                Some(w),
                                true,
                                None,
                            ));
                            m = b_and(&m, &e.eq(&BV::from_u64(*v, w)));
                        }
                        None => {
                            m = Bool::from_bool(false);
                            break;
                        }
                    },
                    // Task 5B: the emitted argument must equal the establishing
                    // input_is's same-step field var (a bound-name constraint).
                    SmtOutConstraint::InputFieldEq { pos, g_est } => match o.args.get(*pos) {
                        Some(arg) => {
                            let w = se_type(arg, spec).width();
                            let e = bv_of(se_to_z3(
                                arg,
                                spec,
                                &sv,
                                Some(tr.classes[0]),
                                Some(w),
                                true,
                                None,
                            ));
                            m = b_and(&m, &e.eq(&fld_vars[i][*g_est]));
                        }
                        None => {
                            m = Bool::from_bool(false);
                            break;
                        }
                    },
                }
            }
            // Task 8B.5: cross-step bound-name constraints - the emitted
            // argument must equal the trigger-time capture (an alias Se whose
            // step expression resolves against the anchor + loop environment).
            for (pos_c, alias_se) in cross {
                match o.args.get(*pos_c) {
                    Some(arg) => {
                        let w = se_type(arg, spec).width();
                        let e = bv_of(se_to_z3(
                            arg,
                            spec,
                            &sv,
                            Some(tr.classes[0]),
                            Some(w),
                            true,
                            None,
                        ));
                        let ac = AliasCtx {
                            fld_all: fld_vars,
                            cap_steps,
                            anchor,
                            env,
                            // Cross-step capture aliases are FieldAt/FirstMatch
                            // only - never ValueAtPrev, so the step arrays are
                            // unused (empty) and the step is the current row.
                            s_all: &[],
                            v_all: &[],
                            step: i,
                        };
                        let a = bv_of(se_to_z3(
                            alias_se,
                            spec,
                            &sv,
                            None,
                            Some(w),
                            true,
                            Some(&ac),
                        ));
                        m = b_and(&m, &e.eq(&a));
                    }
                    None => {
                        m = Bool::from_bool(false);
                        break;
                    }
                }
            }
            emit_match = b_or(&emit_match, &m);
        }
        val = b_or(&val, &b_and(&fires[t], &emit_match));
    }
    val
}

/// The input_is atom's defining expression at step i evaluated against the
/// ACTUAL input (the class variable ev_i + its payload fields) rather than
/// the fire predicates - used ONLY when the module has an on_error fallback,
/// where an unmatched input is still CONSUMED (exact mode records it in the
/// on_error sample, SEMANTICS 3.6), so input_is must reflect the input's
/// class even when no real transition fired. Without on_error the fire-based
/// form coincides with this one at every live sample (a live sample means a
/// transition of the input's class fired - and its per-arm `ev_i == ci`
/// conjunct, task 3D, selects the variant that actually came in).
fn input_atom_expr_ev(
    spec: &SmtSpec,
    arms: &[(usize, Vec<(usize, u64, bool)>)],
    i: usize,
    ev_vars: Option<&[BV]>,
    fld_vars: &[Vec<BV>],
) -> Bool {
    let n_classes = spec.classes.len();
    let cls_bits = ceil_log2_pub(n_classes);
    let mut val = Bool::from_bool(false);
    for (ci, constraints) in arms {
        let mut arm = if n_classes > 1 {
            ev_vars.expect("event vars")[i].eq(&BV::from_u64(*ci as u64, cls_bits))
        } else {
            Bool::from_bool(true)
        };
        for (g, v, _isb) in constraints {
            let w = spec
                .classes
                .iter()
                .flat_map(|c| c.fields.iter())
                .nth(*g)
                .map(|f| f.1)
                .unwrap_or(1);
            arm = b_and(&arm, &fld_vars[i][*g].eq(&BV::from_u64(*v, w)));
        }
        val = b_or(&val, &arm);
    }
    val
}

/// Whether the on_error fallback's emits match an output_has atom definition
/// at step i (group/variant statically, literal argument constraints
/// evaluated in the step's configuration - the fallback carries no pattern
/// bindings, so no class context).
fn on_error_emit_match(
    spec: &SmtSpec,
    oe: &SmtOnError,
    def: &(String, Option<String>, Vec<SmtOutConstraint>),
    i: usize,
    s_vars: &[BV],
    v_vars: &[Vec<BV>],
    fld_vars: &[Vec<BV>],
    cap_steps: &[Vec<BV>],
    anchor: usize,
    env: &mut std::collections::HashMap<String, usize>,
    cross: &[(usize, Se)],
) -> Bool {
    let (group, variant, constraints) = def;
    let sv = StepVars {
        s: &s_vars[i],
        v: &v_vars[i],
        fld: &fld_vars[i],
    };
    let mut val = Bool::from_bool(false);
    for o in &oe.emits {
        // Group-level pattern match (same rule as output_atom_expr).
        if o.group != *group || variant.is_some() && o.variant.as_deref() != variant.as_deref() {
            continue;
        }
        let mut m = Bool::from_bool(true);
        for c in constraints {
            match c {
                SmtOutConstraint::Lit { pos, v, .. } => match o.args.get(*pos) {
                    Some(arg) => {
                        let w = se_type(arg, spec).width();
                        let e = bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                        m = b_and(&m, &e.eq(&BV::from_u64(*v, w)));
                    }
                    None => {
                        m = Bool::from_bool(false);
                        break;
                    }
                },
                // Task 5B: bound-name constraint against the same-step input field var.
                SmtOutConstraint::InputFieldEq { pos, g_est } => match o.args.get(*pos) {
                    Some(arg) => {
                        let w = se_type(arg, spec).width();
                        let e = bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                        m = b_and(&m, &e.eq(&fld_vars[i][*g_est]));
                    }
                    None => {
                        m = Bool::from_bool(false);
                        break;
                    }
                },
            }
            // Task 8B.5: cross-step bound-name constraints (see output_atom_expr).
            for (pos_c, alias_se) in cross {
                match o.args.get(*pos_c) {
                    Some(arg) => {
                        let w = se_type(arg, spec).width();
                        let e = bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                        let ac = AliasCtx {
                            fld_all: fld_vars,
                            cap_steps,
                            anchor,
                            env,
                            // Cross-step capture aliases are FieldAt/FirstMatch
                            // only - never ValueAtPrev, so the step arrays are
                            // unused (empty) and the step is the current row.
                            s_all: &[],
                            v_all: &[],
                            step: i,
                        };
                        let a = bv_of(se_to_z3(
                            alias_se,
                            spec,
                            &sv,
                            None,
                            Some(w),
                            true,
                            Some(&ac),
                        ));
                        m = b_and(&m, &e.eq(&a));
                    }
                    None => {
                        m = Bool::from_bool(false);
                        break;
                    }
                }
            }
        }
        val = b_or(&val, &m);
    }
    val
}

/// Witness trace (pinned format - identical in both generated backends).
fn print_trace(
    out: &mut String,
    k: usize,
    m: &Model,
    spec: &SmtSpec,
    s_vars: &[BV],
    v_vars: &[Vec<BV>],
    ev_vars: Option<&[BV]>,
    fld_vars: &[Vec<BV>],
    oe_fires: &[Bool],
) {
    out.push_str(&format!("witness trace (solver model; bound k={k}):\n"));
    for i in 0..k {
        let si = read_bv(m, &s_vars[i]) as usize;
        let mut vs = String::new();
        for j in 0..spec.vars.len() {
            if j > 0 {
                vs.push_str(", ");
            }
            let val = read_bv(m, &v_vars[i][j]);
            if spec.vars[j].is_enum {
                // Enum var (task 3D): the value is a variant index - print
                // the variant NAME, not the raw index.
                vs.push_str(&format!(
                    "{}={}",
                    spec.vars[j].name, spec.vars[j].enum_variants[val as usize]
                ));
            } else if spec.vars[j].is_bool {
                vs.push_str(&format!(
                    "{}={}",
                    spec.vars[j].name,
                    if val != 0 { "true" } else { "false" }
                ));
            } else {
                vs.push_str(&format!("{}={}", spec.vars[j].name, val));
            }
        }
        let ev = if spec.classes.len() > 1 {
            let ci = read_bv(m, &ev_vars.expect("event vars")[i]) as usize;
            let mut fs = String::new();
            // Global field order; keep only this step's class fields.
            let mut g = 0;
            for (c, cls) in spec.classes.iter().enumerate() {
                for f in &cls.fields {
                    if c == ci {
                        if !fs.is_empty() {
                            fs.push_str(", ");
                        }
                        let val = read_bv(m, &fld_vars[i][g]);
                        if !f.3.is_empty() {
                            // Enum field (task 3D): print the variant name.
                            fs.push_str(&format!("{}={}", f.0, f.3[val as usize]));
                        } else if f.2 {
                            fs.push_str(&format!(
                                "{}={}",
                                f.0,
                                if val != 0 { "true" } else { "false" }
                            ));
                        } else {
                            fs.push_str(&format!("{}={}", f.0, val));
                        }
                    }
                    g += 1;
                }
            }
            format!("event={}({fs})", spec.classes[ci].name)
        } else {
            "event=-".to_string()
        };
        // The on_error marker: this step's input matched no real transition
        // and the fallback was taken (task 3C, D4). Only present for specs
        // with an on_error block; the final unrolled step consumes no input.
        let ev = if i < oe_fires.len() && read_bool(m, &oe_fires[i]) {
            format!("{ev} [on_error]")
        } else {
            ev
        };
        // The generated format is `vars={{{vs}}}` - no space before the
        // closing brace (byte-parity surface).
        out.push_str(&format!(
            "  step {i}: state={} vars={{{}}} {}\n",
            spec.states[si], vs, ev
        ));
    }
}

/// Run the in-process SMT-bounded check over the shared encoding model.
/// `bound` is the unrolling depth k (the generated binaries' `--bound`);
/// `full_properties` enables the FULL property class (top-level
/// bounded_eventually/until, nested temporals) - without it those properties
/// are omitted with a per-property warning (mirrors the generated binaries'
/// --full-properties); `full_assumptions` is the DISTINCT gate for the FULL
/// assumption class (task 3C - expensive/cheap is chosen independently for
/// properties vs assumptions); `assumes_arg` is the `--assumes` wire string
/// (`all` / `none` / comma-separated labels, unknown labels silently dropped
/// per SEMANTICS 7.4).
pub fn run(
    module: &Module,
    bound: usize,
    full_properties: bool,
    full_assumptions: bool,
    assumes_arg: &str,
) -> Result<SmtOutcome, String> {
    // The model chain (D-P16-3): the same two calls both backends make.
    // build_smt_spec encodes ALL assumptions; selection happens here at
    // runtime - the same pattern exact mode uses in generated binaries.
    let plan = McPlan::compute(module, &crate::codegen::AssumptionSelection::All);
    let spec = build_smt_spec(module, &plan)?;
    let k = bound.max(1);
    let known: Vec<&str> = spec.assumptions.iter().map(|a| a.name.as_str()).collect();
    let selected = parse_assume_selection(assumes_arg, &known);
    // Task 3M: a SELECTED assumption already violated at the initial
    // configuration rejects the run BEFORE any solver work - byte-identical to
    // exact mode's clean error (the generated SMT binaries perform the same
    // check from their embedded table). Without it, the sample-0 base
    // constraint is UNSAT and z3 returns a vacuous pass.
    for (i, a) in spec.assumptions.iter().enumerate() {
        if selected.iter().any(|x| x == &a.name) && spec.assumption_sample0_violated[i] {
            return Err(format!(
                "assumption '{}' violated at initial configuration (sample 0)",
                a.name
            ));
        }
    }
    let cfg = Config::new();
    with_z3_config(&cfg, || {
        run_unrolled(&spec, k, full_properties, full_assumptions, &selected)
    })
}

fn run_unrolled(
    spec: &SmtSpec,
    k: usize,
    full_properties: bool,
    full_assumptions: bool,
    selected: &[String],
) -> Result<SmtOutcome, String> {
    let n_classes = spec.classes.len();
    let cls_bits = ceil_log2_pub(n_classes);
    // ---- Step variables (fixed names/order - parity-critical) ----
    let s_vars: Vec<BV> = (0..k)
        .map(|i| BV::new_const(format!("s_{i}").as_str(), spec.state_bits))
        .collect();
    let v_vars: Vec<Vec<BV>> = (0..k)
        .map(|i| {
            spec.vars
                .iter()
                .enumerate()
                .map(|(j, v)| BV::new_const(format!("v_{i}_{j}").as_str(), v.width))
                .collect()
        })
        .collect();
    let ev_vars: Option<Vec<BV>> = if n_classes > 1 {
        Some(
            (0..k)
                .map(|i| BV::new_const(format!("ev_{i}").as_str(), cls_bits))
                .collect(),
        )
    } else {
        None
    };
    let field_widths: Vec<u32> = spec
        .classes
        .iter()
        .flat_map(|c| c.fields.iter().map(|f| f.1))
        .collect();
    let fld_vars: Vec<Vec<BV>> = (0..k)
        .map(|i| {
            field_widths
                .iter()
                .enumerate()
                .map(|(g, &w)| BV::new_const(format!("fld_{i}_{g}").as_str(), w))
                .collect()
        })
        .collect();
    let step_vars = |i: usize| StepVars {
        s: &s_vars[i],
        v: &v_vars[i],
        fld: &fld_vars[i],
    };

    // ---- Base constraints: initial configuration + k-step unrolling ----
    let mut base: Vec<Bool> =
        vec![s_vars[0].eq(&BV::from_u64(spec.initial_state as u64, spec.state_bits))];
    for j in 0..spec.vars.len() {
        base.push(v_vars[0][j].eq(&BV::from_u64(spec.vars[j].init, spec.vars[j].width)));
    }
    // Task 8B.6: enum payload fields are encoded in bit<ceil_log2(N)> - when
    // N is not a power of two, values in that width name NO variant (N=3 ->
    // value 3). Without a domain constraint the solver can take such a PHANTOM
    // value for an unconstrained field, dodging cross-sample capture equalities
    // (false FAILs) and panicking the witness display. Constrain every enum
    // field to its variant domain at every step - exact mode enumerates only
    // real variants, so this is the faithful encoding. The constraint is
    // emitted ONLY when phantom values exist (N < 2^w): when N is exactly a
    // power of two every width value names a variant and the literal N would
    // not fit in w bits (it truncates to 0, making `fld < 0` UNSAT and
    // vacuously passing every property).
    for i in 0..k {
        let mut g = 0usize;
        for cls in &spec.classes {
            for (_name, w, _is_bool, variants) in &cls.fields {
                if !variants.is_empty() && (variants.len() as u64) < (1u64 << *w) {
                    base.push(fld_vars[i][g].bvult(&BV::from_u64(variants.len() as u64, *w)));
                }
                g += 1;
            }
        }
    }
    let mut alive: Vec<Bool> = vec![Bool::from_bool(true)];
    // Per-step atom storage (see SfCtx): sample s's atoms describe the
    // transition that PRODUCED config_s (SEMANTICS 5.1 - "the transition just
    // taken"), so row 0 is all-false (no input/output at the initial sample)
    // and row i+1 is built from step i's fires in the loop below.
    let mut ii_steps: Vec<Vec<Bool>> = vec![vec![Bool::from_bool(false); spec.input_atoms.len()]];
    let mut oh_steps: Vec<Vec<Bool>> = vec![vec![Bool::from_bool(false); spec.output_atoms.len()]];
    // Task 8B.5: per-transition-step fire predicates + per-sample capture
    // storage (row 0 all-zero: no input/output at the initial sample).
    let mut fires_steps: Vec<Vec<Bool>> = Vec::new();
    let mut cap_steps: Vec<Vec<BV>> = vec![spec
        .capture_atoms
        .iter()
        .map(|d| BV::from_u64(0, d.width))
        .collect()];
    // on_error_fire per step (witness-trace display only - the [on_error]
    // marker on the steps that took the fallback).
    let mut oe_fires: Vec<Bool> = Vec::new();
    // Task 8B.5: per-step on_error fire predicate for inline output_has
    // evaluation (false at every step without a fallback).
    let mut oe_steps: Vec<Bool> = Vec::new();
    for i in 0..k - 1 {
        // enabled_t = state match AND class match AND guard (firing order).
        let mut enableds: Vec<Bool> = Vec::new();
        for t in 0..spec.transitions.len() {
            let tr = &spec.transitions[t];
            let mut en = s_vars[i].eq(&BV::from_u64(tr.state as u64, spec.state_bits));
            if n_classes > 1 {
                // Multi-variant wildcard (task 3D): the transition fires on
                // ANY of its classes - OR over them. A one-class transition
                // renders exactly as before (a single equality).
                let ev = ev_vars.as_ref().unwrap()[i].clone();
                let mut cls_match = Bool::from_bool(false);
                for &c in &tr.classes {
                    cls_match = b_or(&cls_match, &ev.eq(&BV::from_u64(c as u64, cls_bits)));
                }
                en = b_and(&en, &cls_match);
            }
            if let Some(guard) = &tr.guard {
                en = b_and(
                    &en,
                    &bool_of(se_to_z3(
                        guard,
                        spec,
                        &step_vars(i),
                        Some(tr.classes[0]),
                        Some(1),
                        false,
                        None,
                    )),
                );
            }
            enableds.push(en);
        }
        // fire_t = enabled_t AND no earlier transition enabled (first match).
        let mut fires: Vec<Bool> = Vec::new();
        let mut prefix_or: Option<Bool> = None;
        for t in 0..spec.transitions.len() {
            let fire = match &prefix_or {
                Some(p) => b_and(&p.not(), &enableds[t]),
                None => b_and(&enableds[t], &Bool::from_bool(true)),
            };
            // The and-true keeps the node fresh (no move out of the vec);
            // z3 rewrites it to `en` - the C backend does the same op.
            let new_prefix = match prefix_or {
                Some(p) => b_or(&p, &enableds[t]),
                None => b_and(&enableds[t], &Bool::from_bool(true)),
            };
            fires.push(fire);
            prefix_or = Some(new_prefix);
        }
        // Task 8B.5: record this step's fire predicates for inline atom
        // evaluation (cross-step output_has constraints).
        fires_steps.push(fires.to_vec());
        let any_fire = if fires.is_empty() {
            Bool::from_bool(false)
        } else {
            let mut acc: Option<Bool> = None;
            for f in &fires {
                acc = Some(match acc {
                    Some(a) => b_or(&a, f),
                    None => b_and(f, &Bool::from_bool(true)),
                });
            }
            acc.expect("non-empty fires")
        };
        // on_error fallback (task 3C, D4): a catch-all lowest-priority
        // transition from ANY state - an unmatched input takes the fallback
        // instead of killing the path (SEMANTICS 3.6). alive[i+1] = alive[i]
        // AND (any_fire OR on_error_fire) = alive[i] (the disjunction is now
        // always true on a live path).
        let has_on_error = spec.on_error.is_some();
        let on_error_fire = if has_on_error {
            any_fire.not()
        } else {
            Bool::from_bool(false)
        };
        // Task 8B.5: per-step on_error fire predicate for inline output_has
        // evaluation (false at every step without a fallback).
        oe_steps.push(on_error_fire.clone());
        alive.push(if has_on_error {
            alive[i].clone()
        } else {
            b_and(&alive[i], &any_fire)
        });
        if has_on_error {
            oe_fires.push(on_error_fire.clone());
        }
        // input_is/output_has atoms for sample i+1: the transition fired at
        // step i IS the consumed input; its emits are that sample's outputs.
        // With an on_error fallback the unmatched input is STILL consumed
        // (exact mode records it in the on_error sample - SEMANTICS 3.6), so
        // input_is is evaluated against the actual input class ev_i rather
        // than the fire predicates; without one the two coincide at every
        // live sample.
        let ii_row: Vec<Bool> = spec
            .input_atoms
            .iter()
            .enumerate()
            .map(|(_a, arms)| {
                if has_on_error {
                    input_atom_expr_ev(spec, arms, i, ev_vars.as_deref(), &fld_vars)
                } else {
                    input_atom_expr(spec, arms, &fires, i, ev_vars.as_deref(), &fld_vars)
                }
            })
            .collect();
        ii_steps.push(ii_row);
        let oh_row: Vec<Bool> = spec
            .output_atoms
            .iter()
            .enumerate()
            .map(|(_a, def)| {
                // Precomputed rows carry only literal / same-step bind
                // constraints (cross-step ones force inline evaluation in
                // sf_to_z3), so cross is empty and the anchor/env are unused.
                let mut val = output_atom_expr(
                    spec,
                    def,
                    &fires,
                    i,
                    &s_vars,
                    &v_vars,
                    &fld_vars,
                    &cap_steps,
                    i + 1,
                    &mut std::collections::HashMap::new(),
                    &[],
                );
                if has_on_error {
                    // The fallback's emits feed the step's output_has atoms
                    // exactly like a real transition's emits.
                    let oe = spec.on_error.as_ref().expect("on_error present");
                    val = b_or(
                        &val,
                        &b_and(
                            &on_error_fire,
                            &on_error_emit_match(
                                spec,
                                oe,
                                def,
                                i,
                                &s_vars,
                                &v_vars,
                                &fld_vars,
                                &cap_steps,
                                i + 1,
                                &mut std::collections::HashMap::new(),
                                &[],
                            ),
                        ),
                    );
                }
                val
            })
            .collect();
        oh_steps.push(oh_row);
        // Task 8B.5: capture storage for sample i+1 - one BV per capture
        // definition: the captured field's value in the FIRST matching output
        // in firing+emission order (the recorded determinism rule). Built as an
        // ite chain in REVERSE order so the earliest match wins; a no-match
        // default of 0 is inert under the false trigger atom.
        let mut cap_row: Vec<BV> = Vec::new();
        for d in &spec.capture_atoms {
            let sv = step_vars(i);
            let mut val = BV::from_u64(0, d.width);
            for t in (0..spec.transitions.len()).rev() {
                let tr = &spec.transitions[t];
                for o in tr.emits.iter().rev() {
                    if o.group != d.group
                        || d.variant.is_some() && o.variant.as_deref() != d.variant.as_deref()
                    {
                        continue;
                    }
                    let mut m = fires[t].clone();
                    let mut ok = true;
                    for (pos_c, v, _isb) in &d.lit_constraints {
                        match o.args.get(*pos_c) {
                            Some(arg) => {
                                let w = se_type(arg, spec).width();
                                let e = bv_of(se_to_z3(
                                    arg,
                                    spec,
                                    &sv,
                                    Some(tr.classes[0]),
                                    Some(w),
                                    true,
                                    None,
                                ));
                                m = b_and(&m, &e.eq(&BV::from_u64(*v, w)));
                            }
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if ok {
                        for (pos_c, g_est) in &d.bind_constraints {
                            match o.args.get(*pos_c) {
                                Some(arg) => {
                                    let w = se_type(arg, spec).width();
                                    let e = bv_of(se_to_z3(
                                        arg,
                                        spec,
                                        &sv,
                                        Some(tr.classes[0]),
                                        Some(w),
                                        true,
                                        None,
                                    ));
                                    m = b_and(&m, &e.eq(&fld_vars[i][*g_est]));
                                }
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }
                    if ok {
                        if let Some(arg) = o.args.get(d.pos) {
                            let w = se_type(arg, spec).width();
                            let e = bv_of(se_to_z3(
                                arg,
                                spec,
                                &sv,
                                Some(tr.classes[0]),
                                Some(w),
                                true,
                                None,
                            ));
                            val = m.ite(&e, &val);
                        }
                    }
                }
            }
            // The on_error fallback's emits provide captures exactly like a
            // real transition's (mutually exclusive with any fire).
            if let Some(oe) = &spec.on_error {
                for o in oe.emits.iter().rev() {
                    if o.group != d.group
                        || d.variant.is_some() && o.variant.as_deref() != d.variant.as_deref()
                    {
                        continue;
                    }
                    let mut m = on_error_fire.clone();
                    let mut ok = true;
                    for (pos_c, v, _isb) in &d.lit_constraints {
                        match o.args.get(*pos_c) {
                            Some(arg) => {
                                let w = se_type(arg, spec).width();
                                let e = bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                                m = b_and(&m, &e.eq(&BV::from_u64(*v, w)));
                            }
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if ok {
                        for (pos_c, g_est) in &d.bind_constraints {
                            match o.args.get(*pos_c) {
                                Some(arg) => {
                                    let w = se_type(arg, spec).width();
                                    let e =
                                        bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                                    m = b_and(&m, &e.eq(&fld_vars[i][*g_est]));
                                }
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }
                    if ok {
                        if let Some(arg) = o.args.get(d.pos) {
                            let w = se_type(arg, spec).width();
                            let e = bv_of(se_to_z3(arg, spec, &sv, None, Some(w), true, None));
                            val = m.ite(&e, &val);
                        }
                    }
                }
            }
            cap_row.push(val);
        }
        cap_steps.push(cap_row);
        if spec.transitions.is_empty() {
            // No transitions: on_error (if any) is the ONLY successor; else
            // deadlocked from step 0 with state/vars frozen.
            if has_on_error {
                let oe = spec.on_error.as_ref().expect("on_error present");
                base.push(BV::from_u64(oe.next_state as u64, spec.state_bits).eq(&s_vars[i + 1]));
            } else {
                base.push(s_vars[i].eq(&s_vars[i + 1]));
            }
            for j in 0..spec.vars.len() {
                base.push(v_vars[i][j].eq(&v_vars[i + 1][j]));
            }
        } else {
            // Next state: ITE chain over firing transitions (last first); the
            // on_error fallback replaces the frozen self-loop when present
            // (NOT any_fire implies on_error_fire - the disjunction is total).
            let mut chain: BV = BV::from_u64(
                spec.transitions[spec.transitions.len() - 1].next_state as u64,
                spec.state_bits,
            );
            for t in (0..spec.transitions.len() - 1).rev() {
                chain = fires[t].ite(
                    &BV::from_u64(spec.transitions[t].next_state as u64, spec.state_bits),
                    &chain,
                );
            }
            let next_state = if has_on_error {
                let oe = spec.on_error.as_ref().expect("on_error present");
                any_fire.ite(&chain, &BV::from_u64(oe.next_state as u64, spec.state_bits))
            } else {
                any_fire.ite(&chain, &s_vars[i])
            };
            base.push(next_state.eq(&s_vars[i + 1]));
            // Next vars: per-var ITE chains (unchanged when unassigned).
            for j in 0..spec.vars.len() {
                let mut acc: Option<BV> = None;
                for t in (0..spec.transitions.len()).rev() {
                    if let Some((_, expr)) = spec.transitions[t]
                        .assignments
                        .iter()
                        .find(|(vi, _)| *vi == j)
                    {
                        let e = bv_of(se_to_z3(
                            expr,
                            spec,
                            &step_vars(i),
                            Some(spec.transitions[t].classes[0]),
                            Some(spec.vars[j].width),
                            true,
                            None,
                        ));
                        acc = Some(match acc {
                            Some(a) => fires[t].ite(&e, &a),
                            None => fires[t].ite(&e, &v_vars[i][j]),
                        });
                    } else if let Some(a) = acc {
                        acc = Some(fires[t].ite(&v_vars[i][j], &a));
                    }
                }
                let next_v = match acc {
                    Some(a) => any_fire.ite(&a, &v_vars[i][j]),
                    None => any_fire.ite(&v_vars[i][j], &v_vars[i][j]),
                };
                base.push(next_v.eq(&v_vars[i + 1][j]));
            }
        }
    }

    let ctx = SfCtx {
        s_vars: &s_vars,
        v_vars: &v_vars,
        fld_vars: &fld_vars,
        ii_steps: &ii_steps,
        oh_steps: &oh_steps,
        fires_steps: &fires_steps,
        cap_steps: &cap_steps,
        oe_steps: &oe_steps,
        alive: &alive,
        k,
    };
    // Task 8B.5: loop-variable environment for trigger-step alias evaluation.
    // One map for the whole run: every temporal arm rebinds its own
    // conversion-assigned variable before use, so stale entries are harmless.
    let mut env: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    let mut warnings: Vec<String> = Vec::new();
    // ---- Assumptions (task 3C, D3): per-sample base constraints ----
    // Each SELECTED assumption's formula is asserted at every sample it
    // covers (always[N] clips at N), alive-gated: a dead sample does not
    // exist in exact mode (the path terminated on the unmatched input), so
    // the obligation is weak there - exactly as D1 made next-obligations
    // weak at trace death. This prunes the input space: only inputs
    // satisfying every active assumption are allowed (exact-mode successor
    // pruning, SEMANTICS 7.5). Expensive forms (top-level
    // eventually/bounded_eventually/until, nested temporals) are asserted
    // only with --full-assumptions; without it they are omitted with a
    // per-assumption warning and counted for assumptions_omitted=M.
    let aomitted: usize = spec
        .assumptions
        .iter()
        .filter(|a| selected.contains(&a.name) && a.full && !full_assumptions)
        .count();
    for a in &spec.assumptions {
        if !selected.contains(&a.name) {
            continue;
        }
        if a.full && !full_assumptions {
            warnings.push(format!(
                "warning: smt-bounded mode omits assumption '{}' by default - it uses eventually/bounded_eventually/until or nested temporal operators, which greatly affect solver time/memory at large bounds (O(k*N) formula growth). Pass --full-assumptions to include it.",
                a.name
            ));
            continue;
        }
        // Anchor range: always[N] clips at N, next_depth at the shifted
        // horizon (sound - trailing anchors dropped, no false FAILs; the same
        // clipping properties use - without it a `next`-bearing assumption
        // would read alive[k] out of bounds at the last sample).
        let hi = k
            .min(a.bound.unwrap_or(k))
            .min(k.saturating_sub(a.next_depth));
        // Task 8C: a prev-bearing assumption body is vacuous at sample 0 - the
        // per-sample assertion starts at 1 (sound, like next_depth clipping).
        let lo = if a.has_prev { 1 } else { 0 };
        if hi <= lo {
            continue; // no evaluable anchor within the bound
        }
        for i in lo..hi {
            base.push(b_or(
                &alive[i].not(),
                &sf_to_z3(&a.formula, spec, &ctx, i, i, &mut env),
            ));
        }
    }

    let mut out = String::new();

    // ---- Omissions: FULL properties without --full-properties ----
    let omitted: usize = spec
        .properties
        .iter()
        .filter(|p| p.full && !full_properties)
        .count();
    for prop in &spec.properties {
        if prop.full && !full_properties {
            warnings.push(format!(
                "warning: smt-bounded mode omits property '{}' by default - it uses bounded_eventually/until/nested temporal operators, which greatly affect solver time/memory at large bounds (O(k*N) formula growth). Pass --full-properties to include it.",
                prop.name
            ));
        }
    }

    // ---- Queries (fixed order: safety, then liveness; declaration order) ----
    for p in 0..spec.properties.len() {
        let prop = &spec.properties[p];
        if prop.full && !full_properties {
            continue; // omitted with a warning above
        }
        match prop.kind {
            SmtPropKind::Always => {
                // Anchor range: always[N] clips at N, next_depth at the shifted
                // horizon (sound - trailing anchors dropped, no false FAILs).
                let hi = k
                    .min(prop.bound.unwrap_or(k))
                    .min(k.saturating_sub(prop.next_depth));
                // Task 8B.6: a top-level implication with a temporal
                // consequent is ONE-SHOT (exact mode anchors the trigger at
                // sample 0 only - SEMANTICS 5.5) - clamp the anchor range.
                let hi = if prop.one_shot { hi.min(1) } else { hi };
                // Task 8C: a prev-bearing universal check is vacuous at sample
                // 0 (no previous sample) - drop anchor 0 (sound, like next_depth
                // clipping). The loop starts at 1 instead.
                let lo = if prop.has_prev { 1 } else { 0 };
                if hi <= lo {
                    continue; // no evaluable anchor within the bound
                }
                // viol_p = OR over lo<=i<hi: alive_i AND NOT phi_p(i).
                let mut viol: Option<Bool> = None;
                for i in lo..hi {
                    let phi = sf_to_z3(&prop.formula, spec, &ctx, i, i, &mut env);
                    let bad = b_and(&alive[i], &phi.not());
                    viol = Some(match viol {
                        Some(v) => b_or(&v, &bad),
                        None => bad,
                    });
                }
                let solver = Solver::new();
                for b in &base {
                    solver.assert(b);
                }
                solver.assert(viol.expect("property formula"));
                match solver.check() {
                    SatResult::Sat => {
                        let m = solver.get_model().expect("model");
                        let mut vstep = lo;
                        for i in lo..hi {
                            if read_bool(&m, &alive[i])
                                && !read_bool(
                                    &m,
                                    &sf_to_z3(&prop.formula, spec, &ctx, i, i, &mut env),
                                )
                            {
                                vstep = i;
                                break;
                            }
                        }
                        out.push_str("FAIL\n");
                        let mut summary = smt_summary_line(
                            SmtStatus::Fail,
                            k,
                            Some(FailReason::PropertyViolation),
                            Some(prop.name.as_str()),
                            Some(vstep),
                        );
                        if omitted > 0 {
                            summary.push_str(&format!(" properties_omitted={omitted}"));
                        }
                        if aomitted > 0 {
                            summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                        }
                        out.push_str(&format!("{summary}\n"));
                        out.push_str(&format!("property violation: {}\n", prop.name));
                        out.push_str(&format!("  violation step: {vstep}\n"));
                        print_trace(
                            &mut out,
                            k,
                            &m,
                            spec,
                            &s_vars,
                            &v_vars,
                            ev_vars.as_deref(),
                            &fld_vars,
                            &oe_fires,
                        );
                        return Ok(SmtOutcome {
                            exit_code: 1,
                            output: out,
                            warnings,
                        });
                    }
                    SatResult::Unsat => {}
                    SatResult::Unknown => {
                        out.push_str(&format!("UNKNOWN (solver inconclusive within bound {k})\n"));
                        let mut summary = smt_summary_line(SmtStatus::Unknown, k, None, None, None);
                        if omitted > 0 {
                            summary.push_str(&format!(" properties_omitted={omitted}"));
                        }
                        if aomitted > 0 {
                            summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                        }
                        out.push_str(&format!("{summary}\n"));
                        return Ok(SmtOutcome {
                            exit_code: 2,
                            output: out,
                            warnings,
                        });
                    }
                }
            }
            SmtPropKind::Eventually => {
                // never_p = phi_p holds at no alive step within the (next-
                // clipped) horizon.
                let hi = k.saturating_sub(prop.next_depth);
                let mut never: Option<Bool> = None;
                for i in 0..hi {
                    let phi = sf_to_z3(&prop.formula, spec, &ctx, i, i, &mut env);
                    let n = b_and(&alive[i], &phi).not();
                    never = Some(match never {
                        Some(v) => b_and(&v, &n),
                        None => n,
                    });
                }
                // cycle = OR over a<b: identical (state, vars) - an infinite path.
                let mut cyc: Option<Bool> = None;
                for a in 0..k {
                    for b in (a + 1)..k {
                        let mut eq = s_vars[a].eq(&s_vars[b]);
                        for j in 0..spec.vars.len() {
                            eq = b_and(&eq, &v_vars[a][j].eq(&v_vars[b][j]));
                        }
                        cyc = Some(match cyc {
                            Some(c) => b_or(&c, &eq),
                            None => eq,
                        });
                    }
                }
                if let Some(c) = cyc {
                    let solver = Solver::new();
                    for b in &base {
                        solver.assert(b);
                    }
                    solver.assert(never.expect("liveness formula"));
                    solver.assert(&c);
                    match solver.check() {
                        SatResult::Sat => {
                            let m = solver.get_model().expect("model");
                            // Find the cycle pair from the model (first in order).
                            let cfgs: Vec<(u64, Vec<u64>)> = (0..k)
                                .map(|i| {
                                    let s = read_bv(&m, &s_vars[i]);
                                    let vs: Vec<u64> = (0..spec.vars.len())
                                        .map(|j| read_bv(&m, &v_vars[i][j]))
                                        .collect();
                                    (s, vs)
                                })
                                .collect();
                            let mut pair = (0usize, 1usize);
                            'outer: for a in 0..k {
                                for b in (a + 1)..k {
                                    if cfgs[a] == cfgs[b] {
                                        pair = (a, b);
                                        break 'outer;
                                    }
                                }
                            }
                            out.push_str("FAIL\n");
                            let mut summary = smt_summary_line(
                                SmtStatus::Fail,
                                k,
                                Some(FailReason::LivenessViolation),
                                Some(prop.name.as_str()),
                                Some(pair.0),
                            );
                            if omitted > 0 {
                                summary.push_str(&format!(" properties_omitted={omitted}"));
                            }
                            if aomitted > 0 {
                                summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                            }
                            out.push_str(&format!("{summary}\n"));
                            out.push_str(&format!("liveness violation: {}\n", prop.name));
                            out.push_str(&format!("  violation step: {}\n", pair.0));
                            out.push_str(&format!("  cycle length: {}\n", pair.1 - pair.0));
                            print_trace(
                                &mut out,
                                k,
                                &m,
                                spec,
                                &s_vars,
                                &v_vars,
                                ev_vars.as_deref(),
                                &fld_vars,
                                &oe_fires,
                            );
                            return Ok(SmtOutcome {
                                exit_code: 1,
                                output: out,
                                warnings,
                            });
                        }
                        SatResult::Unsat => {}
                        SatResult::Unknown => {
                            out.push_str(&format!(
                                "UNKNOWN (solver inconclusive within bound {k})\n"
                            ));
                            let mut summary =
                                smt_summary_line(SmtStatus::Unknown, k, None, None, None);
                            if omitted > 0 {
                                summary.push_str(&format!(" properties_omitted={omitted}"));
                            }
                            if aomitted > 0 {
                                summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                            }
                            out.push_str(&format!("{summary}\n"));
                            return Ok(SmtOutcome {
                                exit_code: 2,
                                output: out,
                                warnings,
                            });
                        }
                    }
                }
            }
            SmtPropKind::BoundedEventually(n) => {
                // Task 8D: a one-shot BE whose body references trigger_prev is
                // triggered at sample 0, which has no pre-trigger sample - the
                // single instance is VACUOUSLY SATISFIED, so no violation is
                // possible and the check is skipped entirely.
                if prop.has_trigger_prev {
                    continue;
                }
                // One-shot from sample 0: f within [0, n-1]. A window that
                // exceeds the horizon (or is next-clipped short of it) is still
                // pending - no violation claim. `prop.formula` IS the body f
                // (the top-level temporal operator lives in `kind`). D2 fix: a
                // violation requires the path to SURVIVE to the deadline
                // (alive[hi-1]) - if it died earlier the deadline sample does not
                // exist and the obligation is unconfirmable (SEMANTICS 5.5). alive
                // is monotone-decreasing, so alive[hi-1] implies every earlier
                // alive[j]; the disjunction needs no per-disjunct gate. This also
                // makes the in-process encoding IDENTICAL to the generated one
                // (which previously gated no disjunct at all - a parity gap).
                let hi = n.min(k.saturating_sub(prop.next_depth));
                if hi < n {
                    continue; // pending within the bound
                }
                let mut sat = Bool::from_bool(false);
                for j in 0..hi {
                    // Task 8B.5: the body's aliases reference "i + <loop_var>"
                    // with the top-level anchor 0 - bind the conversion-assigned
                    // loop variable to the candidate step.
                    env.insert(
                        prop.top_loop_var
                            .clone()
                            .expect("top-level BE carries its loop var"),
                        j,
                    );
                    sat = b_or(&sat, &sf_to_z3(&prop.formula, spec, &ctx, j, 0, &mut env));
                }
                let solver = Solver::new();
                for b in &base {
                    solver.assert(b);
                }
                // hi == 0 (bounded_eventually[0], an empty window) keeps the
                // pre-existing NOT-sat assertion; hi >= 1 adds the deadline gate.
                let mut viol = sat.not();
                if hi >= 1 {
                    viol = b_and(&alive[hi - 1], &viol);
                }
                solver.assert(viol);
                match solver.check() {
                    SatResult::Sat => {
                        let m = solver.get_model().expect("model");
                        // Confirmed at the obligation's deadline (n-1), as in
                        // exact mode.
                        let vstep = n - 1;
                        out.push_str("FAIL\n");
                        let mut summary = smt_summary_line(
                            SmtStatus::Fail,
                            k,
                            Some(FailReason::PropertyViolation),
                            Some(prop.name.as_str()),
                            Some(vstep),
                        );
                        if omitted > 0 {
                            summary.push_str(&format!(" properties_omitted={omitted}"));
                        }
                        if aomitted > 0 {
                            summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                        }
                        out.push_str(&format!("{summary}\n"));
                        out.push_str(&format!("property violation: {}\n", prop.name));
                        out.push_str(&format!("  violation step: {vstep}\n"));
                        print_trace(
                            &mut out,
                            k,
                            &m,
                            spec,
                            &s_vars,
                            &v_vars,
                            ev_vars.as_deref(),
                            &fld_vars,
                            &oe_fires,
                        );
                        return Ok(SmtOutcome {
                            exit_code: 1,
                            output: out,
                            warnings,
                        });
                    }
                    SatResult::Unsat => {}
                    SatResult::Unknown => {
                        out.push_str(&format!("UNKNOWN (solver inconclusive within bound {k})\n"));
                        let mut summary = smt_summary_line(SmtStatus::Unknown, k, None, None, None);
                        if omitted > 0 {
                            summary.push_str(&format!(" properties_omitted={omitted}"));
                        }
                        if aomitted > 0 {
                            summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                        }
                        out.push_str(&format!("{summary}\n"));
                        return Ok(SmtOutcome {
                            exit_code: 2,
                            output: out,
                            warnings,
                        });
                    }
                }
            }
            SmtPropKind::Until => {
                // Weak until over the horizon; a violation needs an infinite
                // path (cycle) on which the until formula is false - the same
                // liveness treatment as eventually.
                let phi = sf_to_z3(&prop.formula, spec, &ctx, 0, 0, &mut env);
                let mut cyc: Option<Bool> = None;
                for a in 0..k {
                    for b in (a + 1)..k {
                        let mut eq = s_vars[a].eq(&s_vars[b]);
                        for j in 0..spec.vars.len() {
                            eq = b_and(&eq, &v_vars[a][j].eq(&v_vars[b][j]));
                        }
                        cyc = Some(match cyc {
                            Some(c) => b_or(&c, &eq),
                            None => eq,
                        });
                    }
                }
                if let Some(c) = cyc {
                    let solver = Solver::new();
                    for b in &base {
                        solver.assert(b);
                    }
                    solver.assert(phi.not());
                    solver.assert(&c);
                    match solver.check() {
                        SatResult::Sat => {
                            let m = solver.get_model().expect("model");
                            let cfgs: Vec<(u64, Vec<u64>)> = (0..k)
                                .map(|i| {
                                    let s = read_bv(&m, &s_vars[i]);
                                    let vs: Vec<u64> = (0..spec.vars.len())
                                        .map(|j| read_bv(&m, &v_vars[i][j]))
                                        .collect();
                                    (s, vs)
                                })
                                .collect();
                            let mut pair = (0usize, 1usize);
                            'outer: for a in 0..k {
                                for b in (a + 1)..k {
                                    if cfgs[a] == cfgs[b] {
                                        pair = (a, b);
                                        break 'outer;
                                    }
                                }
                            }
                            out.push_str("FAIL\n");
                            let mut summary = smt_summary_line(
                                SmtStatus::Fail,
                                k,
                                Some(FailReason::LivenessViolation),
                                Some(prop.name.as_str()),
                                Some(pair.0),
                            );
                            if omitted > 0 {
                                summary.push_str(&format!(" properties_omitted={omitted}"));
                            }
                            if aomitted > 0 {
                                summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                            }
                            out.push_str(&format!("{summary}\n"));
                            out.push_str(&format!("liveness violation: {}\n", prop.name));
                            out.push_str(&format!("  violation step: {}\n", pair.0));
                            out.push_str(&format!("  cycle length: {}\n", pair.1 - pair.0));
                            print_trace(
                                &mut out,
                                k,
                                &m,
                                spec,
                                &s_vars,
                                &v_vars,
                                ev_vars.as_deref(),
                                &fld_vars,
                                &oe_fires,
                            );
                            return Ok(SmtOutcome {
                                exit_code: 1,
                                output: out,
                                warnings,
                            });
                        }
                        SatResult::Unsat => {}
                        SatResult::Unknown => {
                            out.push_str(&format!(
                                "UNKNOWN (solver inconclusive within bound {k})\n"
                            ));
                            let mut summary =
                                smt_summary_line(SmtStatus::Unknown, k, None, None, None);
                            if omitted > 0 {
                                summary.push_str(&format!(" properties_omitted={omitted}"));
                            }
                            if aomitted > 0 {
                                summary.push_str(&format!(" assumptions_omitted={aomitted}"));
                            }
                            out.push_str(&format!("{summary}\n"));
                            return Ok(SmtOutcome {
                                exit_code: 2,
                                output: out,
                                warnings,
                            });
                        }
                    }
                }
            }
        }
    }
    // No violation found within the bound (incomplete - no claim).
    out.push_str(&format!(
        "PASS WITHIN BOUND {k} (incomplete - no completeness claim)\n"
    ));
    let mut summary = smt_summary_line(SmtStatus::PassWithinBound, k, None, None, None);
    if omitted > 0 {
        summary.push_str(&format!(" properties_omitted={omitted}"));
    }
    if aomitted > 0 {
        summary.push_str(&format!(" assumptions_omitted={aomitted}"));
    }
    out.push_str(&format!("{summary}\n"));
    Ok(SmtOutcome {
        exit_code: 0,
        output: out,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parser::parse_source;

    fn module(src: &str) -> Module {
        let ir = parse_source(src).expect("test spec parses");
        assert_eq!(ir.modules.len(), 1);
        ir.modules.into_iter().next().unwrap()
    }

    /// FAIL shape: the property is violated in the INITIAL configuration, so
    /// every bound >= 1 reports a property-violation at step 0.
    const FAIL_SRC: &str = r#"
module smt_ref_fail {
  enum State { A, B }
  initial A
  event E
  var x: bit<8> init 0
  transition A on E { next B; set x = 1; }
  prop p : always (x > 0) ;
}
"#;

    /// LIVENESS shape: the machine is stuck in A, so `eventually (state == B)`
    /// is violated - k-liveness must report a cycle.
    const LIV_SRC: &str = r#"
module smt_ref_liv {
  enum State { A, B }
  initial A
  event E
  transition A on E { next A; }
  prop reach_b : eventually (state == B) ;
}
"#;

    /// PASS shape: the property holds within any bound.
    const PASS_SRC: &str = r#"
module smt_ref_pass {
  enum State { A, B }
  initial A
  event E
  var x: bit<8> init 0
  transition A on E { next B; set x = 1; }
  transition B on E { next B; }
  prop p : always (x < 256) ;
}
"#;

    #[test]
    fn fail_at_initial_config() {
        let m = module(FAIL_SRC);
        for k in [1usize, 3, 5] {
            let out = run(&m, k, false, false, "all").expect("smt run");
            assert_eq!(out.exit_code, 1, "bound {k}");
            assert!(
                out.output.starts_with(&format!(
                    "FAIL\nmodel-check summary: status=fail mode=smt-bounded bound={k} reason=property-violation label=p step=0\n"
                )),
                "bound {k}: {}",
                out.output
            );
            assert!(out.output.contains("  violation step: 0\n"), "bound {k}");
            assert!(
                out.output
                    .contains(&format!("witness trace (solver model; bound k={k}):\n")),
                "bound {k}: witness trace missing"
            );
        }
    }

    #[test]
    fn liveness_cycle_report() {
        let m = module(LIV_SRC);
        // Bound 1 has no a<b pair: the cycle query is vacuous -> pass.
        let out1 = run(&m, 1, false, false, "all").expect("smt run");
        assert_eq!(out1.exit_code, 0, "bound 1: {}", out1.output);
        for k in [2usize, 4] {
            let out = run(&m, k, false, false, "all").expect("smt run");
            assert_eq!(out.exit_code, 1, "bound {k}: {}", out.output);
            assert!(
                out.output.contains(&format!(
                    "model-check summary: status=fail mode=smt-bounded bound={k} reason=liveness-violation label=reach_b step=0\n"
                )),
                "bound {k}: {}",
                out.output
            );
            assert!(
                out.output.contains("liveness violation: reach_b\n"),
                "bound {k}"
            );
            assert!(out.output.contains("  cycle length: "), "bound {k}");
        }
    }

    #[test]
    fn pass_within_bound() {
        let m = module(PASS_SRC);
        for k in [1usize, 3, 10] {
            let out = run(&m, k, false, false, "all").expect("smt run");
            assert_eq!(out.exit_code, 0, "bound {k}: {}", out.output);
            assert!(
                out.output == format!(
                    "PASS WITHIN BOUND {k} (incomplete - no completeness claim)\nmodel-check summary: status=pass-within-bound mode=smt-bounded bound={k}\n"
                ),
                "bound {k}: {}",
                out.output
            );
        }
    }

    #[test]
    fn assumption_and_on_error_specs_accepted() {
        // Task 3C: assumptions (D3) and on_error blocks (D4) are now encoded,
        // not rejected. The assumption prunes the E input; the on_error
        // fallback keeps the path alive on any unmatched input with x frozen.
        let m = module(
            r#"
module smt_ref_accept {
  enum State { A }
  initial A
  event E
  var x: bit<8> init 0
  transition A on E { next A; set x = 1; }
  prop p : always (x == 0) ;
  assume no_e : always (!input_is(E)) ;
  on_error { next A; }
}
"#,
        );
        // With the assumption active: E is pruned, only unmatched inputs
        // survive - they take the on_error fallback and x stays 0 -> PASS.
        let out = run(&m, 3, false, false, "all").expect("smt run");
        assert_eq!(out.exit_code, 0, "{}", out.output);
        // With --assumes none: E fires, x becomes 1 -> FAIL at sample 1.
        let out = run(&m, 3, false, false, "none").expect("smt run");
        assert_eq!(out.exit_code, 1, "{}", out.output);
    }
}

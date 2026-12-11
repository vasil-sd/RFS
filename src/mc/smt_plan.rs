//! Shared SMT bounded-mode spec (task 11): a backend-neutral encoding of a
//! module for k-step unrolling over z3 bitvectors. Both backends render this
//! SAME structure, so the constraint construction is identical in Rust and C
//! generated binaries (parity by construction, D-P4-12).
//!
//! v1 scope (documented limitations, rejected at codegen with shared errors):
//! - assumptions and on_error blocks ARE supported (task 3C): every assumption
//!   is encoded as a per-sample base constraint (exact-mode-faithful successor
//!   pruning, SEMANTICS 7.x) and the on_error block as a catch-all lowest-
//!   priority transition from any state (SEMANTICS 3.6); expensive assumption
//!   forms (top-level eventually/bounded_eventually/until, nested temporals)
//!   are carried but asserted only with `--full-assumptions` (omitted with a
//!   per-assumption warning otherwise);
//! - properties: top-level `always` / `always[N]` / `eventually` bodies may use
//!   expr/not/and/or/implies plus `input_is`, `output_has` and `next` (the
//!   DEFAULT class - checked without any flag); top-level `bounded_eventually[N]`
//!   / `until` and any temporal operator nested under another temporal operator
//!   form the FULL class - converted and carried in the spec, but checked only
//!   when the engine runs with `--full-properties` (omitted with a per-property
//!   warning otherwise);
//! - variables: bit<N>, bool and enum-typed (task 3D) - an enum value is its
//!   variant's DECLARATION-ORDER INDEX in a `bit<ceil_log2(N)>` word, exactly
//!   as exact mode encodes it (`ref_mc_exact.rs`); witness display prints the
//!   variant NAME, not the index;
//! - concrete payload fields: bit<N>/bool with N <= 64, and enum-typed (task
//!   3D) with the same index encoding; abstracted enum fields fold to their
//!   representative's index (the first declared variant);
//! - transitions: a bare group pattern fires on ANY of the group's variants
//!   (`SmtTrans.classes` carries them all, task 3D); such a transition has no
//!   payload bindings (validator rule), so its guard/assignments/emits convert
//!   identically for every class.
//!
//! Docs: dev:mc-engine-overview, dev:mc-engine-smt, dev:algorithms-mc-engine, llm:mc-engine

use crate::lang::fold::{fold_const, is_const_expr};
use crate::lang::ir::{Expr, Formula, Module, ValueAtTime};
use crate::mc::plan::{McPlan, ValueDomain};

/// Expression node over (state, vars, payload fields) with references already
/// resolved to indices. Mirrors the IR expression language.
#[derive(Debug, Clone)]
pub enum Se {
    /// Literal. `is_bool` distinguishes a bool literal (z3 Bool in boolean
    /// contexts) from an integer literal (IntLit, lifted by parent context).
    /// The value is `u128` so folded full-precision constants (task 3L) up to
    /// bit<128> survive; the emitter masks to the context width.
    Lit {
        value: u128,
        is_bool: bool,
    },
    /// Current state (BV of `state_bits`).
    State,
    /// Variable index into [`SmtSpec::vars`].
    Var(usize),
    /// Concrete payload field: index into the CURRENT input class's concrete
    /// fields (see [`SmtTrans::class`]), with the field's bit width (1 for
    /// bool) and bool-ness captured at conversion time - both are
    /// class-relative, so they cannot be recovered from the spec alone.
    Field {
        idx: usize,
        width: u32,
        is_bool: bool,
    },
    /// Task 8B: a payload field at an EXPLICIT sample step - the trigger-time
    /// capture of a formula bind (task 5B's same-step alias generalized across
    /// temporal operators). `idx` is the GLOBAL field index (no class context
    /// - property/assumption formulas only); `step_expr` is the canonical
    /// sample-step expression (over the anchor `i` and conversion-assigned
    /// loop variables) at which the establishing atom was evaluated. The
    /// engines read the field at the PRODUCING step (`step_expr - 1`,
    /// saturating - sample 0 has no input, so a reference there is inert under
    /// the false trigger atom).
    FieldAt {
        idx: usize,
        width: u32,
        is_bool: bool,
        step_expr: String,
    },
    /// Task 8B: the value captured by an `output_has` pattern's named field -
    /// the FIRST matching output in emission order at sample `step_expr` (the
    /// determinism rule recorded in the task file). `id` indexes
    /// [`SmtSpec::capture_atoms`] (assigned in formula walk order, deduplicated
    /// by definition identity).
    FirstMatch {
        id: usize,
        width: u32,
        is_bool: bool,
        step_expr: String,
    },
    Not(Box<Se>),
    BitNot(Box<Se>),
    Neg(Box<Se>),
    /// Explicit conversion cast (task 3L): zero-extension or high-bit
    /// truncation of `inner` to `width` bits.
    Cast {
        width: u32,
        inner: Box<Se>,
    },
    /// Task 8C: `value_at(prev, e)` - the inner expression evaluated at the
    /// PREVIOUS sample's post-step valuation (the current sample's pre-step
    /// valuation). The engines render `inner` against step-1's var/state arrays
    /// (a plain index into the unrolling - no new quantifiers, no carried
    /// state). At absolute sample 0 there is no previous sample: the enclosing
    /// construct handles the vacuity (universal anchors drop 0; BE disjuncts at
    /// 0 render false), so the renderer emits a neutral value there.
    ValueAtPrev(Box<Se>),
    /// Task 8D: `value_at(trigger, e)` - the inner expression evaluated at the
    /// enclosing obligation's TRIGGER SAMPLE. In every legal position (a BE /
    /// always implication consequent or a top-level one-shot BE) the trigger
    /// sample IS the property function's anchor `i`, so the engines render
    /// `inner` against the anchor step's var/state arrays - exactly parallel to
    /// task 8B's FieldAt aliasing (a plain index, no new quantifiers, no carried
    /// state).
    ValueAtTrigger(Box<Se>),
    /// Task 8D: `value_at(trigger_prev, e)` - the inner expression evaluated at
    /// the sample BEFORE the trigger sample (anchor - 1). An obligation instance
    /// triggered at sample 0 has no pre-trigger sample: the enclosing anchored-BE
    /// / persistent-always node carries `has_trigger_prev` and renders the whole
    /// instance satisfied there (the vacuity rule), so the renderer emits a
    /// neutral value at anchor 0 to keep the term well-typed.
    ValueAtTriggerPrev(Box<Se>),
    Bin(Sb, Box<Se>, Box<Se>),
}

/// Binary operators (subset of the IR `BinOp`, same names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sb {
    Plus,
    Minus,
    Star,
    ShiftLeft,
    ShiftRight,
    Eq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    BitOr,
    BitXor,
    BitAnd,
    LogicOr,
    LogicAnd,
}

/// One output_has field constraint (task 5B extended the literal-only form).
/// `pos` is the position in the matched output declaration's fields.
#[derive(Debug, Clone)]
pub enum SmtOutConstraint {
    /// The emitted argument at `pos` equals the literal `v` (`is_bool` for
    /// witness display only: true/false vs 0/1).
    Lit { pos: usize, v: u64, is_bool: bool },
    /// The emitted argument at `pos` equals the establishing input_is's
    /// same-step field var (global index `g_est`) - a bound-name constraint
    /// (task 5B). Same-step only: the use and its establishing atom are at the
    /// same unrolled step, so the constraint bakes into the precomputed atom
    /// row. CROSS-step constraints live in [`Sf::OutputHas.cross`] instead
    /// (task 8B) - they depend on the anchor and cannot be precomputed per row.
    InputFieldEq { pos: usize, g_est: usize },
}

/// Task 8B: one output-capture definition - the first matching output in
/// emission order at a sample provides the captured field value. `pos` is the
/// captured field's position; `lit_constraints` are literal constraints on the
/// OTHER fields (a capturing pattern's named fields that are already bound are
/// same-step bind constraints, carried in `bind_constraints`); the capture
/// field itself constrains nothing (it is a wildcard for matching - naming it
/// never changes the atom's truth, the recorded determinism rule).
#[derive(Debug, Clone, PartialEq)]
pub struct SmtCaptureAtom {
    pub group: String,
    pub variant: Option<String>,
    pub pos: usize,
    /// The captured field's bit width (1 for bool) and bool-ness - the sort
    /// of the per-step capture storage the engines build for this definition.
    pub width: u32,
    pub is_bool: bool,
    pub lit_constraints: Vec<(usize, u64, bool)>,
    /// Same-step bind constraints: (field position, establishing input_is's
    /// global field index) - the candidate output's field must equal the
    /// trigger sample's field var. Cross-step constraints force the atom to be
    /// evaluated inline (they never reach a capture definition).
    pub bind_constraints: Vec<(usize, usize)>,
}

/// Property formula (boolean layer) over configuration expressions.
#[derive(Debug, Clone)]
pub enum Sf {
    Se(Se),
    Not(Box<Sf>),
    And(Box<Sf>, Box<Sf>),
    Or(Box<Sf>, Box<Sf>),
    Implies(Box<Sf>, Box<Sf>),
    /// input_is(Pattern): the input consumed at this step matches the pattern.
    /// Pre-resolved into arms, one per matching input class: (class index,
    /// literal field constraints as (GLOBAL field index, value, is_bool)). An
    /// empty arm list means no class can match - the atom is always false. The
    /// engine evaluates it over the step's fire predicates (the fired
    /// transition's class IS the consumed input), so it is automatically false
    /// at the final unrolled step (no input there). `id` indexes
    /// [`SmtSpec::input_atoms`] (assigned in formula walk order).
    InputIs {
        id: usize,
        arms: Vec<(usize, Vec<(usize, u64, bool)>)>,
        /// Task 8B: cross-step bound-name constraints - (the atom's own GLOBAL
        /// field index at its sample, the alias Se denoting the trigger-time
        /// capture). Empty for same-step atoms (an in-scope bind there is a
        /// tautology or the degenerate one-input-per-sample case). Rendered as
        /// field equalities conjuncted with the precomputed row - no fire
        /// predicates needed (the relaxed row pins the class, so field
        /// positions are unambiguous).
        bind_constraints: Vec<(usize, Se)>,
    },
    /// output_has(Pattern): at least one output emitted by the transition
    /// firing at this step matches. `constraints` are positionally aligned with
    /// the matched output declaration's fields; a wildcard field constrains
    /// nothing, and a NAMED field either constrains to a literal or (task 5B)
    /// to the establishing input_is's same-step field var (a bound-name
    /// constraint). Evaluated over the step's fire predicates (false at the
    /// final unrolled step). `id` indexes [`SmtSpec::output_atoms`].
    OutputHas {
        id: usize,
        group: String,
        variant: Option<String>,
        constraints: Vec<SmtOutConstraint>,
        /// Task 8B: cross-step bound-name constraints - (field position, the
        /// alias Se denoting the trigger-time capture). Non-empty => the atom
        /// is evaluated INLINE in the property function (emit-pair iteration
        /// with fire predicates) because its constraint targets depend on the
        /// anchor; `id`'s precomputed row then carries only the literal
        /// constraints and is not read for this atom.
        cross: Vec<(usize, Se)>,
    },
    /// next(f): f holds one step later. The engine evaluates the body at step
    /// i+1; properties containing `next` are checked only at steps where the
    /// shifted horizon exists (trailing anchors dropped - sound, no false
    /// FAILs).
    Next(Box<Sf>),
    /// bounded_eventually[N](f) - FULL class (checked only with
    /// --full-properties): f must hold within N steps of the anchor.
    BoundedEventually {
        bound: usize,
        inner: Box<Sf>,
        /// Task 8B: conversion-assigned loop variable name for the body's step
        /// offset (the emitters and the in-process engine must agree on it -
        /// trigger-step alias expressions reference it).
        loop_var: String,
        /// Task 8B.6: true for a BE node converted UNDER an anchor (always /
        /// until / ... bodies) - the obligation is weak at trace death (the
        /// deadline-alive disjunct applies) and PENDING when its window
        /// exceeds the horizon. False for the emitter's synthetic top-level
        /// wrapper, whose check site already applies the deadline gate and the
        /// pending guard (task 3A D2) - rendering it through the anchored
        /// logic would be logically redundant and would change existing
        /// generated code.
        anchored: bool,
        /// Task 8D: true when the body references `value_at(trigger_prev, ...)`;
        /// an instance triggered at sample 0 (anchor == 0) has no pre-trigger
        /// sample, so the whole instance renders satisfied there (the vacuity
        /// rule). The engines gate on `step == 0 && has_trigger_prev`.
        has_trigger_prev: bool,
    },
    /// p until q - FULL class (checked only with --full-properties): weak
    /// until.
    Until {
        /// The left operand's PREFIX rendering (rendered in the inner
        /// `for iv in step..jv` loop).
        left: Box<Sf>,
        right: Box<Sf>,
        /// Task 8B: the left operand's FOREVER rendering (rendered in the
        /// separate `for iv2 in step..k` loop) - a distinct tree because each
        /// rendering's alias expressions name its own loop variable.
        left_forever: Box<Sf>,
        /// Task 8B: conversion-assigned loop variable names - the right
        /// operand's absolute-step loop, and the two separate renderings of
        /// the left operand (prefix loop + forever loop).
        right_var: String,
        left_prefix_var: String,
        left_forever_var: String,
    },
    /// always[N](f) / eventually(f) nested under another temporal operator -
    /// FULL class (checked only with --full-properties). Top-level always[N]
    /// is the DEFAULT class and is carried as [`SmtPropKind::Always`] with a
    /// bound, not as this node.
    BoundedAlways {
        bound: usize,
        inner: Box<Sf>,
        /// Task 8B: conversion-assigned loop variable name (see
        /// [`Sf::BoundedEventually`]).
        loop_var: String,
        /// Task 8D: true when the body references `value_at(trigger_prev, ...)`;
        /// a persistent-always-consequent instance activated at sample 0 (the
        /// anchor) has no pre-trigger sample, so the whole consequent renders
        /// satisfied there (the vacuity rule). The engines gate on
        /// `step == 0 && has_trigger_prev`.
        has_trigger_prev: bool,
    },
    /// eventually(f) nested under another temporal operator - FULL class.
    /// Top-level eventually is the DEFAULT class carried as
    /// [`SmtPropKind::Eventually`] (the engine calls the per-step body fn with
    /// each candidate step as its anchor).
    Eventually {
        inner: Box<Sf>,
        /// Task 8B: conversion-assigned loop variable name for the body's
        /// absolute step (see [`Sf::BoundedEventually`]).
        loop_var: String,
    },
}

/// Task 8B: the evaluation step of a formula position, as an expression over
/// the property function's anchor `i` and conversion-assigned loop variables.
/// Value = (anchor ? i : 0) + offset + sum(env[v] for v in vars). The canonical
/// rendering (`render`) is what alias [`Se::FieldAt`] / [`Se::FirstMatch`]
/// nodes carry; the emitters thread equivalent step strings, and the
/// in-process engine evaluates the rendered form against a loop-variable
/// environment.
#[derive(Debug, Clone)]
struct StepExpr {
    anchor: bool,
    offset: i64,
    vars: Vec<String>,
}

impl StepExpr {
    fn top() -> Self {
        Self {
            anchor: true,
            offset: 0,
            vars: vec![],
        }
    }
    /// The canonical step expression ("i", "i + 1", "i + j0", "jv", ...).
    fn render(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.anchor {
            parts.push("i".to_string());
        }
        if self.offset > 0 {
            parts.push(self.offset.to_string());
        } else if self.offset < 0 {
            parts.push(format!("-{}", -self.offset));
        }
        for v in &self.vars {
            parts.push(v.clone());
        }
        if parts.is_empty() {
            "0".to_string()
        } else {
            parts.join(" + ")
        }
    }
    /// `next` semantics: one sample later, same loop context.
    fn shifted(&self) -> Self {
        Self {
            anchor: self.anchor,
            offset: self.offset + 1,
            vars: self.vars.clone(),
        }
    }
    /// Enter a bounded-loop body (BE/BA): the loop variable adds an OFFSET to
    /// the current step.
    fn with_offset_var(&self, var: String) -> Self {
        let mut vars = self.vars.clone();
        vars.push(var);
        Self {
            anchor: self.anchor,
            offset: 0,
            vars,
        }
    }
    /// Enter an absolute-step loop (Until's operands iterate sample indices
    /// directly): the loop variable IS the step.
    fn absolute(var: String) -> Self {
        Self {
            anchor: false,
            offset: 0,
            vars: vec![var],
        }
    }
}

#[derive(Debug, Clone)]
pub struct SmtVar {
    pub name: String,
    /// Bit width (1 for bool vars; `ceil_log2(variant_count)` for enum vars).
    pub width: u32,
    /// True when the IR type is `bool` (vs `bit<1>`) - witness display only
    /// (true/false vs 0/1); both encode as 1-bit z3 values.
    pub is_bool: bool,
    /// Initial value (literal inits only; an enum var's init is its variant's
    /// declaration-order index).
    pub init: u64,
    /// True when the IR type is an enum (task 3D): the value is a variant
    /// index, and witness display prints `enum_variants[value]`, not the raw
    /// index.
    pub is_enum: bool,
    /// The enum's variants in declaration order (empty for non-enum vars) -
    /// witness display only.
    pub enum_variants: Vec<String>,
}

/// One canonical input class = one event variant. Concrete fields become free
/// z3 variables per unrolled step; abstracted fields are substituted as their
/// representative literal during expression conversion.
#[derive(Debug, Clone)]
pub struct SmtClass {
    /// Display name for counterexample output (the plan's unique_name).
    pub name: String,
    /// Concrete fields only: (name, bit width; 1 for bool, is_bool - witness
    /// display only: true/false vs 0/1, enum_variants - the field's enum
    /// variants in declaration order, empty for non-enum fields; an enum
    /// field's value is a variant index, task 3D).
    pub fields: Vec<(String, u32, bool, Vec<String>)>,
}

/// One output emitted by a transition: group + variant name + argument
/// expressions converted in the transition's context (positionally aligned
/// with the output declaration's fields). Carried so `output_has` properties
/// can be evaluated over the step's fire predicates.
#[derive(Debug, Clone)]
pub struct SmtEmit {
    pub group: String,
    pub variant: Option<String>,
    pub args: Vec<Se>,
}

/// The module's `on_error` fallback (SEMANTICS 3.6): a catch-all, lowest-
/// priority transition from ANY state - no pattern bindings, no variable
/// assignments (all vars carry over unchanged). Encoded as a dedicated field
/// (NOT a [`SmtTrans`] with a fake state index) so the three engines and both
/// emitters handle it uniformly and the real-transition firing order is
/// untouched. `on_error_fire(i) = NOT any_fire_real(i)`; its emits feed the
/// step's output_has atoms exactly like a real transition's emits.
#[derive(Debug, Clone)]
pub struct SmtOnError {
    pub next_state: usize,
    pub emits: Vec<SmtEmit>,
}

#[derive(Debug, Clone)]
pub struct SmtTrans {
    /// State index into [`SmtSpec::states`] this transition fires from.
    pub state: usize,
    pub next_state: usize,
    /// Input classes (event variant) this transition fires on (task 3D):
    /// exactly one for a named-variant pattern, ALL of the group's variants
    /// for a bare group pattern (multi-variant wildcard). The engine renders
    /// `enabled_t(i)` as the OR over these classes of (state-match AND
    /// `ev_i == c` AND guard).
    pub classes: Vec<usize>,
    /// Guard over (state, vars, payload fields); None = always enabled. A
    /// bare-group-pattern transition carries no payload bindings (validator
    /// rule - `validate_event_pattern` introduces none), so ONE conversion
    /// serves every class in `classes`.
    pub guard: Option<Se>,
    /// Variable updates: (var index, expression). Vars absent here are
    /// unchanged by the transition.
    pub assignments: Vec<(usize, Se)>,
    /// Outputs emitted when this transition fires (see [`SmtEmit`]).
    pub emits: Vec<SmtEmit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtPropKind {
    Always,
    Eventually,
    /// Top-level bounded_eventually[N] - FULL class.
    BoundedEventually(usize),
    /// Top-level until - FULL class.
    Until,
}

#[derive(Debug, Clone)]
pub struct SmtProp {
    pub name: String,
    pub kind: SmtPropKind,
    /// Anchor-range clip for top-level `always[N]` (the DEFAULT class): the
    /// property is checked at steps 0..min(N, k). None = unbounded always.
    pub bound: Option<usize>,
    /// FULL class: top-level bounded_eventually/until, or a temporal operator
    /// nested under another temporal operator. Checked only when the engine
    /// runs with `--full-properties`; omitted with a per-property warning
    /// otherwise.
    pub full: bool,
    /// Maximum nesting depth of `next` in the formula (0 = none). Properties
    /// are checked only at steps i with i + depth < k (the shifted horizon
    /// must exist - dropping trailing anchors is sound, no false FAILs).
    pub next_depth: usize,
    /// Task 8C: true when the formula contains a `value_at(prev, ...)` in a
    /// position checked at the anchor sample itself (not under `next`, not
    /// inside a bounded_eventually body). Such a universal check is vacuous at
    /// sample 0 (no previous sample), so the anchor loop starts at 1 - sound,
    /// like next_depth clipping.
    pub has_prev: bool,
    /// Task 8B.5: the conversion-assigned loop variable of a routed
    /// top-level `bounded_eventually` body (the emitter's synthetic
    /// [`Sf::BoundedEventually`] wrapper must bind exactly this name - the
    /// body's trigger-step alias expressions reference it). None otherwise.
    pub top_loop_var: Option<String>,
    /// Task 8B.6: a top-level implication whose consequent is a temporal
    /// operator (`p -> bounded_eventually[N](q)` / `p -> always(q)`) is
    /// ONE-SHOT in exact mode - the trigger is checked at sample 0 only
    /// (SEMANTICS 5.5's one-shot rule; the monitor compiler anchors such
    /// obligations at Range {0}). The Always-wrapping normalization must not
    /// make it reactive: the anchor range is clamped to {0} in every engine.
    pub one_shot: bool,
    /// Task 8D: true when a top-level one-shot `bounded_eventually[N]` body
    /// references `value_at(trigger_prev, ...)` - its single instance is
    /// triggered at sample 0, which has no pre-trigger sample, so the whole
    /// property is VACUOUSLY SATISFIED (no violation is possible). The engines
    /// skip the check entirely when this is set.
    pub has_trigger_prev: bool,
    pub formula: Sf,
}

/// One assumption converted for per-sample base-constraint assertion
/// (task 3C, D3). Exact mode compiles each selected assumption to a monitor
/// and prunes any successor whose input violates it (SEMANTICS 7.5); the SMT
/// encoding expresses the same pruning as per-step constraints: only inputs
/// satisfying every active assumption are allowed.
#[derive(Debug, Clone)]
pub struct SmtAssumption {
    pub name: String,
    /// The converted formula with any top-level `always`/`always[N]` DROPPED
    /// (the per-sample assertion loop IS the universal quantification over
    /// samples). Other top forms are carried as their [`Sf`] nodes
    /// (`Eventually` / `BoundedEventually` / `Until`) and asserted at every
    /// sample from which their horizon-truncated expansion is evaluated.
    pub formula: Sf,
    /// `always[N]` clip: assert only at samples 0..N. None = all samples.
    pub bound: Option<usize>,
    /// Deepest `next` nesting in the body: the per-sample assertion is
    /// evaluated at sample i + depth, so anchors within `next_depth` of the
    /// horizon end have no shifted horizon and are dropped (same clipping as
    /// properties - without it a `next`-bearing assumption would read
    /// `alive[k]` out of bounds at the last sample).
    pub next_depth: usize,
    /// Task 8C: true when the body contains a `value_at(prev, ...)` checked at
    /// the anchor sample itself - the per-sample assertion is vacuous at sample
    /// 0 (no previous sample), so the assertion loop starts at 1.
    pub has_prev: bool,
    /// FULL class: top-level eventually/bounded_eventually/until, or a
    /// temporal operator nested under another (O(k*N) formula growth). Asserted
    /// only when the engine runs with `--full-assumptions`; omitted with a
    /// per-assumption warning otherwise. A top-level `always`/`always[N]`
    /// input-guard body is DEFAULT.
    pub full: bool,
}

/// The complete backend-neutral SMT spec.
#[derive(Debug, Clone)]
pub struct SmtSpec {
    /// State names in declaration order (the module's `State` enum).
    pub states: Vec<String>,
    pub initial_state: usize,
    /// Bit width of the state encoding: max(1, ceil_log2(states.len())).
    pub state_bits: u32,
    pub vars: Vec<SmtVar>,
    pub classes: Vec<SmtClass>,
    /// Transitions in FIRING order (priority desc, declaration order for ties)
    /// - the same order the exact engine uses for first-match selection.
    pub transitions: Vec<SmtTrans>,
    pub properties: Vec<SmtProp>,
    /// The module's on_error fallback (None = an unmatched input kills the
    /// path, as before task 3C).
    pub on_error: Option<SmtOnError>,
    /// ALL of the module's assumptions, in declaration order (selection via
    /// `--assumes` happens at RUNTIME in every engine - the same pattern exact
    /// mode uses, where generated binaries carry every assumption's monitor
    /// and activate a subset per run).
    pub assumptions: Vec<SmtAssumption>,
    /// Task 3M: per-assumption (parallel to `assumptions`) sample-0 violation
    /// status - true when the assumption monitor already fails at the initial
    /// configuration (no input consumed). Computed with the exact-mode monitor
    /// compiler; every engine rejects a SELECTED assumption with this flag set
    /// before any solver work, byte-identically to exact mode (instead of the
    /// vacuous pass an UNSAT sample-0 base constraint used to produce).
    pub assumption_sample0_violated: Vec<bool>,
    /// input_is atom definitions, indexed by `Sf::InputIs.id` (formula walk
    /// order over all properties, then all assumptions). Each: (class index,
    /// literal field constraints as (GLOBAL field index, value, is_bool)).
    pub input_atoms: Vec<Vec<(usize, Vec<(usize, u64, bool)>)>>,
    /// output_has atom definitions, indexed by `Sf::OutputHas.id`.
    pub output_atoms: Vec<(String, Option<String>, Vec<SmtOutConstraint>)>,
    /// Task 8B.5: output-capture definitions, indexed by
    /// [`Se::FirstMatch`]` .id` (formula walk order over all properties then
    /// assumptions, deduplicated by definition identity - the Until left
    /// operand's double conversion reuses one definition per captured field).
    pub capture_atoms: Vec<SmtCaptureAtom>,
}

/// Context for converting one expression: name resolution follows the
/// validator's order exactly (state -> payload bindings -> vars -> state
/// variants).
struct ExprCtx {
    var_idx: std::collections::HashMap<String, usize>,
    /// Renamed event parameter: pattern binding name -> declared payload field
    /// name (patterns match positionally, exactly as the exact-mode engines
    /// do). Resolved at the top of expression name lookup, so the width/domain
    /// lookup below still uses the declared name.
    bind_alias: std::collections::HashMap<String, String>,
    /// Payload field name -> Some(idx into the class's concrete fields) or
    /// None (abstracted; the caller substitutes the representative literal).
    field: std::collections::HashMap<String, Option<usize>>,
    state_variant_idx: std::collections::HashMap<String, usize>,
    /// Enum name -> variants in declaration order (task 3D): resolves an enum
    /// path literal (`Color::Red`) to the variant's index, exactly as exact
    /// mode does at configuration build time.
    enums: std::collections::HashMap<String, Vec<String>>,
    /// Input-class view for input_is resolution: (class index, group, variant
    /// name, per-declared-field concrete GLOBAL field index or None, per-
    /// declared-field representative value as u64 or None). Empty outside
    /// property conversion.
    input_classes: Vec<(usize, String, String, Vec<Option<usize>>, Vec<Option<u64>>)>,
    /// Task 5B: each concrete field's GLOBAL index -> (bit width, is_bool), so a
    /// formula bind can be aliased to a same-step field var with the right sort.
    /// Empty in transition contexts (formula binds are property/assumption-only).
    field_widths: std::collections::HashMap<usize, (u32, bool)>,
    /// Task 8B: output variant's declared field types - (group, variant name)
    /// -> per-field (bit width, is_bool). Resolves an `output_has` capture's
    /// z3 sort (input classes carry no output view).
    output_field_types: std::collections::HashMap<(String, String), Vec<(u32, bool)>>,
}

/// ceil(log2(n)), minimum 1 (bit width of an index space of size n).
pub fn ceil_log2_pub(n: usize) -> u32 {
    if n <= 1 {
        return 1;
    }
    usize::BITS - (n - 1).leading_zeros()
}

fn ceil_log2(n: usize) -> u32 {
    ceil_log2_pub(n)
}

/// Build the shared SMT spec from a validated module + its MC plan. Returns a
/// shared error string for unsupported constructs (identical in both
/// backends, so codegen behavior is parity-safe).
pub fn build_smt_spec(module: &Module, plan: &McPlan) -> Result<SmtSpec, String> {
    // Terminal states (task 5D): a declared terminal end is classified exactly
    // like any other trace death by the `alive[]` gate - no transition fires at
    // a terminal state, so `alive[i+1]` goes false and liveness obligations past
    // it are weak/vacuous. No formula-size change and no new SMT handling; this
    // note records that a terminal end is a DECLARED normal end, not an
    // accidental path death (the verdicts are identical either way).
    let _ = &module.terminal_states;
    // States: the module's `State` enum, declaration order.
    let state_enum = module
        .enums
        .iter()
        .find(|e| e.name == "State")
        .ok_or("module has no State enum")?;
    let states: Vec<String> = state_enum.variants.clone();
    let initial_state = match &module.initial_state {
        Some(name) => states
            .iter()
            .position(|s| s == name)
            .ok_or_else(|| format!("unknown initial state '{name}'"))?,
        None => 0,
    };

    // Enum table (task 3D): name -> variants in declaration order. An enum
    // value encodes as its variant's DECLARATION-ORDER INDEX - the same
    // encoding exact mode uses at configuration build time
    // (`ref_mc_exact.rs`: `Type::Enum { name } => ceil_log2(variant_count)`,
    // `Val::Enum(name)` replaced by the variant index), so a spec that PASSes
    // under exact mode encodes to the SAME boolean facts under smt-bounded.
    let enums: std::collections::HashMap<String, Vec<String>> = module
        .enums
        .iter()
        .map(|e| (e.name.clone(), e.variants.clone()))
        .collect();

    // Vars: bit<N>/bool/enum (task 3D).
    let mut vars: Vec<SmtVar> = Vec::new();
    let mut var_idx: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for v in &module.vars {
        let is_bool = matches!(v.ty, crate::lang::ir::Type::Bool);
        let (is_enum, enum_variants) = match &v.ty {
            crate::lang::ir::Type::Enum { name } => {
                let variants = enums.get(name).cloned().ok_or_else(|| {
                    format!("var '{}' references unknown enum '{}'", v.name, name)
                })?;
                (true, variants)
            }
            _ => (false, Vec::new()),
        };
        let width = if is_enum {
            ceil_log2(enum_variants.len())
        } else {
            match &v.ty {
                crate::lang::ir::Type::Bool => 1u32,
                crate::lang::ir::Type::Bit { width } => *width,
                _ => unreachable!("enum handled above"),
            }
        };
        // Var inits (task 3H, audit rows E4/S1): exactly what exact mode
        // accepts - constant expressions. An enum var's init is a variant path
        // - `Color::Red` (qualified) or, for a State-typed var, the bare
        // state-variant name (both type-check per resolve_path) - and encodes
        // as the variant's declaration-order index. The literal fast paths are
        // the common case; anything else is folded through the shared evaluator
        // in the exact-mode init context (see the `other` arm).
        let init = match &v.init {
            Expr::Int { value } => *value,
            Expr::Bool { value } => u64::from(*value),
            Expr::Path { path } if is_enum => {
                let (enum_name, variant) = if path.len() == 1 {
                    // Bare name: legal only for a State-typed var (a state
                    // variant); the enum is the var's own type.
                    (
                        match &v.ty {
                            crate::lang::ir::Type::Enum { name } => name.clone(),
                            _ => unreachable!("is_enum"),
                        },
                        path[0].clone(),
                    )
                } else {
                    (path[0].clone(), path[1].clone())
                };
                let variants = enums.get(&enum_name).unwrap_or(&enum_variants);
                variants.iter().position(|s| s == &variant).ok_or_else(|| {
                    format!(
                        "initial value of var '{}' references unknown variant '{}'",
                        v.name, variant
                    )
                })? as u64
            }
            other => {
                // Task 3H: constant-expression fold in the exact-mode init
                // context - `state` = the initial state, NO vars bound
                // (`ref_mc_exact.rs` rebuilds an empty vars map per var, so a
                // later var's init can never reference an earlier one). The
                // evaluator wraps arithmetic at the typed width exactly like
                // exact mode; the width check below then guards the folded
                // constant for the bit-vector encoding.
                let ctx = crate::mc::ref_mc::EvalCtx {
                    module,
                    state: crate::mc::ref_mc::Val::Enum(states[initial_state].clone()),
                    vars: std::collections::HashMap::new(),
                    binds: std::collections::HashMap::new(),
                    bind_types: std::collections::HashMap::new(),
                    prev_state: None,
                    prev_vars: None,
                    // Task 8D follow-through: init folding is trigger-free by
                    // construction (the validator rejects value_at there).
                    trig_state: None,
                    trig_vars: None,
                    trig_prev_state: None,
                    trig_prev_vars: None,
                };
                match crate::mc::ref_mc::eval_expr(other, &ctx) {
                    // Task 3L rule 4: mask the folded constant to the var's
                    // width - a two's-complement-fitting negative init (e.g.
                    // `init -5` on bit<4>) becomes its encoding (11), exactly
                    // as exact mode stores it. Validated specs always fit, so
                    // the defensive check below then passes trivially.
                    Ok(crate::mc::ref_mc::Val::Bit(n)) => {
                        (n as u128 & crate::mc::ref_mc::mask(width.min(64))) as u64
                    }
                    Ok(crate::mc::ref_mc::Val::Bool(b)) => u64::from(b),
                    // A state-variant path on an enum-typed var (the bare-name
                    // form) - encode as the variant's declaration-order index,
                    // exactly like the Expr::Path fast arm above.
                    Ok(crate::mc::ref_mc::Val::Enum(name)) => enum_variants
                        .iter()
                        .position(|s| s == &name)
                        .ok_or_else(|| {
                            format!(
                                "initial value of var '{}' references unknown variant '{}'",
                                v.name, name
                            )
                        })? as u64,
                    // Same message exact mode uses (ref_mc_exact.rs) - both
                    // modes reject identically-worded. (Val has exactly the
                    // three variants above, so every Ok case is handled.)
                    Err(_) => {
                        return Err(format!(
                            "variable '{}' initializer is not a constant expression (unsupported)",
                            v.name
                        ))
                    }
                }
            }
        };
        if init >= (1u64 << width.min(64)) {
            return Err(format!(
                "initial value of var '{}' does not fit in {} bits",
                v.name, width
            ));
        }
        var_idx.insert(v.name.clone(), vars.len());
        vars.push(SmtVar {
            name: v.name.clone(),
            width,
            is_bool,
            init,
            is_enum,
            enum_variants,
        });
    }

    // Input classes from the plan's abstraction table.
    let mut classes: Vec<SmtClass> = Vec::new();
    for vi in &plan.abstraction.variants {
        let mut fields: Vec<(String, u32, bool, Vec<String>)> = Vec::new();
        for f in &vi.fields {
            if !f.concrete {
                continue; // abstracted: substituted as a literal during conversion
            }
            let is_bool = matches!(f.domain, Some(ValueDomain::Bool));
            let (width, enum_variants) = match &f.domain {
                Some(ValueDomain::Bool) => (1u32, Vec::new()),
                Some(ValueDomain::Int { max }) => {
                    if *max == u64::MAX {
                        return Err(format!(
                            "smt-bounded mode does not support concrete payload fields wider than 64 bits (field '{}')",
                            f.name
                        ));
                    }
                    // Int domains are always 2^N-1 by construction (plan.rs::value_domain
                    // emits them only from bit<N> types), so no power-of-two test is
                    // needed - the dead check was removed in task 3F (V1_R_R_AUDIT.md S3).
                    let w = ceil_log2((*max as usize) + 1);
                    (w, Vec::new())
                }
                // Enum-typed concrete field (task 3D): the value is the
                // variant's declaration-order index in ceil_log2(N) bits.
                Some(ValueDomain::Enum { variants, .. }) => {
                    (ceil_log2(variants.len()), variants.clone())
                }
                None => unreachable!("concrete field has a domain"),
            };
            fields.push((f.name.clone(), width, is_bool, enum_variants));
        }
        classes.push(SmtClass {
            name: vi.unique_name.clone(),
            fields,
        });
    }

    // State-variant names for expression resolution.
    let mut state_variant_idx: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for (i, s) in states.iter().enumerate() {
        state_variant_idx.insert(s.clone(), i);
    }

    // Input-class view for input_is resolution: per class, the group, variant
    // name, each declared field's concrete GLOBAL index (None if abstracted)
    // and its representative value (bools as 0/1).
    let mut input_classes: Vec<(usize, String, String, Vec<Option<usize>>, Vec<Option<u64>>)> =
        Vec::new();
    // Task 5B: each concrete field's GLOBAL index -> (bit width, is_bool), so a
    // formula bind can be aliased to a same-step field var with the right sort.
    let mut field_widths: std::collections::HashMap<usize, (u32, bool)> =
        std::collections::HashMap::new();
    {
        let mut base = 0usize;
        for (ci, vi) in plan.abstraction.variants.iter().enumerate() {
            let mut concrete: Vec<Option<usize>> = Vec::new();
            let mut reps: Vec<Option<u64>> = Vec::new();
            for f in &vi.fields {
                if f.concrete {
                    concrete.push(Some(base));
                    // Width/is_bool mirror the class field built above (the same
                    // domain -> width derivation), keyed by the GLOBAL index.
                    let (w, is_b) = match &f.domain {
                        Some(crate::mc::plan::ValueDomain::Bool) => (1u32, true),
                        Some(crate::mc::plan::ValueDomain::Int { max }) => {
                            (ceil_log2((*max as usize) + 1), false)
                        }
                        Some(crate::mc::plan::ValueDomain::Enum { variants, .. }) => {
                            (ceil_log2(variants.len()), false)
                        }
                        _ => unreachable!("concrete field domain"),
                    };
                    field_widths.insert(base, (w, is_b));
                    base += 1;
                } else {
                    concrete.push(None);
                }
                reps.push(match &f.representative {
                    Some(crate::codegen::fsm::RepValue::Bool(b)) => Some(u64::from(*b)),
                    Some(crate::codegen::fsm::RepValue::Int(v)) => Some(*v),
                    // Abstracted enum field (task 3D): the representative is
                    // the FIRST declared variant - fold it to its index (0),
                    // exactly as concrete enum values encode.
                    Some(crate::codegen::fsm::RepValue::EnumVariant(path)) => {
                        f.domain.as_ref().and_then(|d| match d {
                            ValueDomain::Enum { variants, .. } => variants
                                .iter()
                                .position(|s| s == &path[path.len() - 1])
                                .map(|i| i as u64),
                            _ => None,
                        })
                    }
                    _ => None,
                });
            }
            input_classes.push((ci, vi.group.clone(), vi.variant.clone(), concrete, reps));
        }
    }

    // Task 8B: declared types of every output variant's fields - (group,
    // variant) -> per-field (bit width, is_bool). Resolves an `output_has`
    // capture's z3 sort (the abstraction plan carries no output view).
    let mut output_field_types: std::collections::HashMap<(String, String), Vec<(u32, bool)>> =
        std::collections::HashMap::new();
    for group in &module.outputs {
        for v in &group.variants {
            if let crate::lang::ir::ConstructorVariant::Struct { name, fields } = v {
                let mut fs: Vec<(u32, bool)> = Vec::new();
                for f in fields {
                    let (w, b) = match &f.ty {
                        crate::lang::ir::Type::Bool => (1u32, true),
                        crate::lang::ir::Type::Bit { width } => (*width, false),
                        crate::lang::ir::Type::Enum { name: en } => {
                            let n = module
                                .enums
                                .iter()
                                .find(|e| e.name == *en)
                                .map(|e| e.variants.len())
                                .unwrap_or(0) as u64;
                            (ceil_log2(n as usize), false)
                        }
                    };
                    fs.push((w, b));
                }
                output_field_types.insert((group.name.clone(), name.clone()), fs);
            }
        }
    }

    // Transitions in firing order (priority desc, stable).
    let mut order: Vec<usize> = (0..module.transitions.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(module.transitions[i].priority.unwrap_or(0)));
    let mut transitions: Vec<SmtTrans> = Vec::new();
    for &ti in &order {
        let t = &module.transitions[ti];
        let state = states
            .iter()
            .position(|s| *s == t.state)
            .ok_or_else(|| format!("transition {} references unknown state '{}'", t.id, t.state))?;
        let next_state = states
            .iter()
            .position(|s| *s == t.next_state)
            .ok_or_else(|| {
                format!(
                    "transition {} references unknown next state '{}'",
                    t.id, t.next_state
                )
            })?;
        // Match the transition's pattern to its input classes (task 3D). A
        // bare group pattern (variant: None) fires on ANY of the group's
        // variants - all of them go into `classes` (the multi-variant
        // wildcard; exact mode's input_matches_variant returns true for every
        // variant of the group). A named-variant pattern yields exactly one.
        let t_classes: Vec<usize> = if t.pattern.variant.is_none() {
            plan.abstraction
                .variants
                .iter()
                .enumerate()
                .filter(|(_, v)| v.group == t.pattern.group)
                .map(|(i, _)| i)
                .collect()
        } else {
            vec![plan
                .abstraction
                .variants
                .iter()
                .position(|v| {
                    v.group == t.pattern.group
                        && variant_name(&t.pattern.variant).as_deref() == Some(v.variant.as_str())
                })
                .ok_or_else(|| format!("transition {} has no matching input class", t.id))?]
        };
        if t_classes.is_empty() {
            return Err(format!(
                "transition {} matches no input class (group '{}')",
                t.id, t.pattern.group
            ));
        }
        // The single-class case is the common one; multi-class transitions
        // carry no payload references (see below), so t_classes[0] is a valid
        // field-resolution context for every expression of this transition.
        let class = t_classes[0];

        // Conversion context for this transition's payload fields. Exact mode
        // introduces bindings ONLY for a struct pattern matching the input's
        // variant (pattern_bindings returns empty maps otherwise - bare group
        // patterns and unit variants), so the field map + bind aliases are
        // built only in that case: a bare-group-pattern guard/assignment/emit
        // can reference state, vars and literals only, exactly as the
        // validator's binding-free environment allows. Declared field names
        // resolve directly; the pattern's BINDING names (which may rename a
        // field, e.g. `R(k)` for declared field `rkey`) are aliased to the
        // declared name at the same POSITION - patterns match positionally,
        // exactly as the exact-mode engines do.
        let mut field: std::collections::HashMap<String, Option<usize>> =
            std::collections::HashMap::new();
        let mut bind_alias: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        if let Some(crate::lang::ir::PatternVariant::Struct { fields, .. }) = &t.pattern.variant {
            for f in &plan.abstraction.variants[class].fields {
                field.insert(
                    f.name.clone(),
                    if f.concrete {
                        Some(fi_concrete(&classes[class], &f.name))
                    } else {
                        None
                    },
                );
            }
            for (pos, pf) in fields.iter().enumerate() {
                if let crate::lang::ir::PatternExpr::Bind { name } = &pf.pattern {
                    if let Some(declared) = plan.abstraction.variants[class]
                        .fields
                        .get(pos)
                        .map(|f| f.name.clone())
                    {
                        bind_alias.insert(name.clone(), declared);
                    }
                }
            }
        }
        let ctx = ExprCtx {
            var_idx: var_idx.clone(),
            field,
            state_variant_idx: state_variant_idx.clone(),
            bind_alias,
            input_classes: Vec::new(),
            enums: enums.clone(),
            field_widths: std::collections::HashMap::new(),
            output_field_types: std::collections::HashMap::new(),
        };

        // Transition context: no formula binds (those are property/assumption-only).
        let empty_binds = std::collections::HashMap::new();
        let guard = match &t.guard {
            Some(g) => Some(convert_expr(
                g,
                &ctx,
                &plan.abstraction.variants[class],
                &empty_binds,
            )?),
            None => None,
        };
        let mut assignments: Vec<(usize, Se)> = Vec::new();
        for a in &t.assignments {
            let vi = var_idx
                .get(&a.var)
                .copied()
                .ok_or_else(|| format!("transition {} assigns unknown var '{}'", t.id, a.var))?;
            assignments.push((
                vi,
                convert_expr(
                    &a.value,
                    &ctx,
                    &plan.abstraction.variants[class],
                    &empty_binds,
                )?,
            ));
        }
        // Emitted outputs: argument expressions converted in this transition's
        // context (an enum-path argument resolves to the variant's index,
        // task 3D).
        let mut emits: Vec<SmtEmit> = Vec::new();
        for o in &t.emits {
            let args = o
                .args
                .iter()
                .map(|a| convert_expr(a, &ctx, &plan.abstraction.variants[class], &empty_binds))
                .collect::<Result<Vec<_>, _>>()?;
            emits.push(SmtEmit {
                group: o.group.clone(),
                variant: o.variant.clone(),
                args,
            });
        }
        transitions.push(SmtTrans {
            state,
            next_state,
            classes: t_classes,
            guard,
            assignments,
            emits,
        });
    }

    // on_error fallback (task 3C, D4): a catch-all lowest-priority transition
    // from ANY state - no pattern bindings, no variable assignments. Emit
    // argument expressions convert in a no-binding context (an enum-path
    // argument still hits the shared enum rejection until task 3D).
    let on_error = match &module.on_error {
        Some(oe) => {
            let next_state = states
                .iter()
                .position(|s| s == &oe.next_state)
                .ok_or_else(|| format!("on_error targets unknown state '{}'", oe.next_state))?;
            // No input class: an empty variant spec (field references in emit
            // arguments are impossible - on_error carries no pattern bindings).
            let empty_variant = crate::mc::plan::VariantInputSpec {
                group: String::new(),
                variant: String::new(),
                unique_name: String::new(),
                fields: Vec::new(),
            };
            let ctx = ExprCtx {
                var_idx: var_idx.clone(),
                field: std::collections::HashMap::new(),
                state_variant_idx: state_variant_idx.clone(),
                bind_alias: std::collections::HashMap::new(),
                input_classes: Vec::new(),
                enums: enums.clone(),
                field_widths: std::collections::HashMap::new(),
                output_field_types: std::collections::HashMap::new(),
            };
            let emits = oe
                .emits
                .iter()
                .map(|o| -> Result<SmtEmit, String> {
                    let args = o
                        .args
                        .iter()
                        .map(|a| {
                            convert_expr(a, &ctx, &empty_variant, &std::collections::HashMap::new())
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(SmtEmit {
                        group: o.group.clone(),
                        variant: o.variant.clone(),
                        args,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Some(SmtOnError { next_state, emits })
        }
        None => None,
    };

    // Properties: the top forms always, always[N] and eventually are the
    // DEFAULT class (checked without any flag); top-level
    // bounded_eventually/until and any
    // temporal operator nested under another temporal operator form the FULL
    // class (converted here, checked only with --full-properties). Task 3G: a
    // top form that is none of those five (a bare boolean formula, a top-level
    // next, ...) is desugared to always(...) BEFORE the kind match - exact mode
    // anchors such formulas at Range::all() (checked at every sample; a
    // top-level next shifts by one), so smt-bounded reproduces the same
    // verdicts with zero formula-size change for the common cases.
    let mut properties: Vec<SmtProp> = Vec::new();
    // Task 8B.5: ONE capture-atom table for the whole spec - FirstMatch ids
    // are assigned at conversion time (walk order over properties, then
    // assumptions) and must index a single global table in every engine.
    let mut capture_atoms: Vec<SmtCaptureAtom> = Vec::new();
    for p in &module.properties {
        // Task 3G normalization: the five accepted top forms pass through
        // unchanged (every existing pin stays byte-identical); anything else is
        // wrapped in Always, which the kind match below takes as a plain always
        // (bound None) and whose inner is converted as a nested node by
        // convert_formula.
        let top = match &p.formula {
            Formula::Always { .. }
            | Formula::BoundedAlways { .. }
            | Formula::Eventually { .. }
            | Formula::BoundedEventually { .. }
            | Formula::Until { .. } => p.formula.clone(),
            other => Formula::Always {
                inner: Box::new(other.clone()),
            },
        };
        let (kind, bound) = match &top {
            Formula::Always { .. } => (SmtPropKind::Always, None),
            Formula::BoundedAlways { bound, .. } => (SmtPropKind::Always, Some(*bound as usize)),
            Formula::Eventually { .. } => (SmtPropKind::Eventually, None),
            Formula::BoundedEventually { bound, .. } => {
                (SmtPropKind::BoundedEventually(*bound as usize), None)
            }
            Formula::Until { .. } => (SmtPropKind::Until, None),
            _ => unreachable!("top form normalized above"),
        };
        // Property context: no payload bindings (input_is/output_has atoms
        // carry their own pre-resolved data).
        let ctx = ExprCtx {
            var_idx: var_idx.clone(),
            field: std::collections::HashMap::new(),
            state_variant_idx: state_variant_idx.clone(),
            bind_alias: std::collections::HashMap::new(),
            input_classes: input_classes.clone(),
            enums: enums.clone(),
            field_widths: field_widths.clone(),
            output_field_types: output_field_types.clone(),
        };
        let mut loop_counter = 0usize;
        // Task 8B.5: the body renders at the anchor `i` for every non-routed
        // top form - the engine calls expr_p(step) with each candidate/anchor
        // step, so a trigger-step alias recorded as "i" reads exactly that
        // step's field. Only the routed bounded_eventually wraps its body in a
        // synthetic loop (the emitter), whose variable the conversion assigns.
        let (formula, top_loop_var) = match &top {
            Formula::Always { inner }
            | Formula::BoundedAlways { inner, .. }
            | Formula::Eventually { inner } => {
                let mut binds: std::collections::HashMap<String, Se> =
                    std::collections::HashMap::new();
                (
                    convert_formula(
                        inner,
                        &ctx,
                        &mut binds,
                        &StepExpr::top(),
                        &mut capture_atoms,
                        &mut loop_counter,
                    )?,
                    None,
                )
            }
            Formula::BoundedEventually { inner, .. } => {
                let mut binds: std::collections::HashMap<String, Se> =
                    std::collections::HashMap::new();
                let lv = fresh_loop_var(&mut loop_counter);
                (
                    convert_formula(
                        inner,
                        &ctx,
                        &mut binds,
                        &StepExpr::top().with_offset_var(lv.clone()),
                        &mut capture_atoms,
                        &mut loop_counter,
                    )?,
                    Some(lv),
                )
            }
            Formula::Until { left, right } => {
                // Task 8B.5: the left operand is rendered TWICE by the engines
                // (prefix loop + forever loop) - one converted tree per
                // rendering, each with its own absolute loop variable; the
                // right operand iterates absolute sample indices.
                let right_var = fresh_loop_var(&mut loop_counter);
                let left_prefix_var = fresh_loop_var(&mut loop_counter);
                let left_forever_var = fresh_loop_var(&mut loop_counter);
                let mut rb: std::collections::HashMap<String, Se> =
                    std::collections::HashMap::new();
                let r = convert_formula(
                    right,
                    &ctx,
                    &mut rb,
                    &StepExpr::absolute(right_var.clone()),
                    &mut capture_atoms,
                    &mut loop_counter,
                )?;
                let mut lb1: std::collections::HashMap<String, Se> =
                    std::collections::HashMap::new();
                let l1 = convert_formula(
                    left,
                    &ctx,
                    &mut lb1,
                    &StepExpr::absolute(left_prefix_var.clone()),
                    &mut capture_atoms,
                    &mut loop_counter,
                )?;
                let mut lb2: std::collections::HashMap<String, Se> =
                    std::collections::HashMap::new();
                let l2 = convert_formula(
                    left,
                    &ctx,
                    &mut lb2,
                    &StepExpr::absolute(left_forever_var.clone()),
                    &mut capture_atoms,
                    &mut loop_counter,
                )?;
                (
                    Sf::Until {
                        left: Box::new(l1),
                        right: Box::new(r),
                        left_forever: Box::new(l2),
                        right_var,
                        left_prefix_var,
                        left_forever_var,
                    },
                    None,
                )
            }
            _ => unreachable!("top form matched above"),
        };
        // Task 8B.6: one-shot detection on the ORIGINAL top form (before the
        // Always-wrapping normalization): a top-level implication with a
        // temporal consequent triggers only at sample 0 in exact mode.
        let one_shot = match &p.formula {
            Formula::Implies { right, .. } => matches!(
                right.as_ref(),
                Formula::BoundedEventually { .. } | Formula::Always { .. }
            ),
            _ => false,
        };
        properties.push(SmtProp {
            name: p.name.clone(),
            kind,
            bound,
            full: classify_full(&top),
            next_depth: next_depth(&top),
            has_prev: formula_has_unshifted_prev(&top),
            top_loop_var,
            one_shot,
            // Task 8D: a top-level one-shot bounded_eventually[N] is a single
            // instance triggered at sample 0 - if its body references
            // value_at(trigger_prev, ...) there is no pre-trigger sample, so the
            // whole property is vacuously satisfied. Gated on the BE kind: for
            // any other top form a trigger reference lives inside a nested
            // obligation node (handled per-instance by that node's own flag),
            // not at this level.
            has_trigger_prev: matches!(kind, SmtPropKind::BoundedEventually(_))
                && formula_has_trigger_prev(&top),
            formula,
        });
    }

    // Assumptions (task 3C, D3): every assumption of the module is converted
    // with the SAME convert_formula path as properties (input_is/output_has/
    // expr/guards all work) and carried for per-sample base-constraint
    // assertion. Selection (`--assumes all|none|labels`) happens at RUNTIME in
    // every engine - the same pattern exact mode uses, where generated
    // binaries carry every assumption's monitor and activate a subset per run.
    // Assumption context: no payload bindings (input_is/output_has atoms carry
    // their own pre-resolved data) - identical to the property context.
    let assume_ctx = ExprCtx {
        var_idx: var_idx.clone(),
        field: std::collections::HashMap::new(),
        state_variant_idx: state_variant_idx.clone(),
        bind_alias: std::collections::HashMap::new(),
        input_classes: input_classes.clone(),
        enums: enums.clone(),
        field_widths: field_widths.clone(),
        output_field_types: output_field_types.clone(),
    };
    let mut assumptions: Vec<SmtAssumption> = Vec::new();
    for a in &module.assumptions {
        assumptions.push(convert_assumption(a, &assume_ctx, &mut capture_atoms)?);
    }

    // Atom ids: walk every property formula, then every assumption formula,
    // in pre-order and number the input_is/output_has occurrences; collect
    // their definitions for the engines' per-step precomputation.
    let mut input_atoms: Vec<Vec<(usize, Vec<(usize, u64, bool)>)>> = Vec::new();
    let mut output_atoms: Vec<(String, Option<String>, Vec<SmtOutConstraint>)> = Vec::new();
    for prop in &mut properties {
        assign_atom_ids(&mut prop.formula, &mut input_atoms, &mut output_atoms);
    }
    for a in &mut assumptions {
        assign_atom_ids(&mut a.formula, &mut input_atoms, &mut output_atoms);
    }

    let state_bits = ceil_log2(states.len());
    // Task 3M: sample-0 violation status of every assumption (selection = all
    // - runtime --assumes filtering happens in each engine). Computed with the
    // exact-mode monitor compiler, so all three SMT engines reject a selected
    // assumption already violated at the initial configuration identically to
    // exact mode instead of returning a vacuous pass.
    let violated0 = crate::mc::ref_mc::sample0_violated_assumptions(
        module,
        &assumptions
            .iter()
            .map(|a| a.name.clone())
            .collect::<Vec<String>>(),
    )?;
    let assumption_sample0_violated: Vec<bool> = assumptions
        .iter()
        .map(|a| violated0.iter().any(|v| v == &a.name))
        .collect();
    Ok(SmtSpec {
        states,
        initial_state,
        state_bits,
        vars,
        classes,
        transitions,
        properties,
        on_error,
        assumptions,
        assumption_sample0_violated,
        input_atoms,
        output_atoms,
        capture_atoms,
    })
}

/// Convert one assumption formula for per-sample assertion (task 3C, D3).
/// A top-level `always`/`always[N]` is DROPPED - the per-sample assertion loop
/// IS the universal quantification over samples (exact mode steps the
/// assumption monitor at every sample, SEMANTICS 7.3/7.5). Other top forms are
/// carried as their [`Sf`] nodes and asserted at every sample from which their
/// horizon-truncated expansion is evaluated. Task 3G: a top form that is none
/// of the listed ones (a bare boolean formula, a top-level `next`, ...) is
/// likewise asserted per-sample as its converted [`Sf`] node - a bare boolean
/// means "holds at every sample", a top-level `next` shifts by one, both
/// matching exact mode's Range::all() anchoring. FULL class: top-level
/// eventually/bounded_eventually/until (the liveness forms) or a temporal
/// operator nested under another - asserted only with `--full-assumptions`;
/// the classification still comes from `nested_temporal` on the original
/// formula, so expensive shapes stay behind the flag.
fn convert_assumption(
    a: &crate::lang::ir::Property,
    ctx: &ExprCtx,
    capture_atoms: &mut Vec<SmtCaptureAtom>,
) -> Result<SmtAssumption, String> {
    // Task 5B: a fresh bind-alias table per assumption (evaluation order).
    // Task 8B.5: the capture-atom table + loop counter are threaded through the
    // conversion; `step` is the top-level step expression (the unrolled trace's
    // sample index) used by every temporal arm.
    let mut binds: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
    let mut loop_counter = 0usize;
    let step = StepExpr::top();
    let (formula, bound, full) = match &a.formula {
        Formula::Always { inner } => (
            convert_formula(
                inner,
                ctx,
                &mut binds,
                &step,
                capture_atoms,
                &mut loop_counter,
            )?,
            None,
            nested_temporal(&a.formula),
        ),
        Formula::BoundedAlways { bound: n, inner } => (
            convert_formula(
                inner,
                ctx,
                &mut binds,
                &step,
                capture_atoms,
                &mut loop_counter,
            )?,
            Some(*n as usize),
            nested_temporal(&a.formula),
        ),
        Formula::Eventually { inner } => {
            let mut ib: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
            let lv = fresh_loop_var(&mut loop_counter);
            (
                Sf::Eventually {
                    inner: Box::new(convert_formula(
                        inner,
                        ctx,
                        &mut ib,
                        &StepExpr::absolute(lv.clone()),
                        capture_atoms,
                        &mut loop_counter,
                    )?),
                    loop_var: lv,
                },
                None,
                true,
            )
        }
        Formula::BoundedEventually { bound: n, inner } => {
            let mut ib: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
            let lv = fresh_loop_var(&mut loop_counter);
            (
                Sf::BoundedEventually {
                    bound: *n as usize,
                    inner: Box::new(convert_formula(
                        inner,
                        ctx,
                        &mut ib,
                        &StepExpr::top().with_offset_var(lv.clone()),
                        capture_atoms,
                        &mut loop_counter,
                    )?),
                    loop_var: lv,
                    anchored: true,
                    // Task 8D: a top-level BE assumption is asserted per-sample
                    // (each sample is an anchor) - the anchor-0 instance is
                    // vacuously satisfied when the body references trigger_prev.
                    has_trigger_prev: formula_has_trigger_prev(inner),
                },
                None,
                true,
            )
        }
        Formula::Until { left, right } => {
            // Task 8B.5: the left operand is rendered TWICE by the engines
            // (prefix loop + forever loop) - one converted tree per rendering,
            // each with its own absolute loop variable; the right operand
            // iterates absolute sample indices.
            let right_var = fresh_loop_var(&mut loop_counter);
            let left_prefix_var = fresh_loop_var(&mut loop_counter);
            let left_forever_var = fresh_loop_var(&mut loop_counter);
            let mut rb: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
            let r = convert_formula(
                right,
                ctx,
                &mut rb,
                &StepExpr::absolute(right_var.clone()),
                capture_atoms,
                &mut loop_counter,
            )?;
            let mut lb1: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
            let l1 = convert_formula(
                left,
                ctx,
                &mut lb1,
                &StepExpr::absolute(left_prefix_var.clone()),
                capture_atoms,
                &mut loop_counter,
            )?;
            let mut lb2: std::collections::HashMap<String, Se> = std::collections::HashMap::new();
            let l2 = convert_formula(
                left,
                ctx,
                &mut lb2,
                &StepExpr::absolute(left_forever_var.clone()),
                capture_atoms,
                &mut loop_counter,
            )?;
            (
                Sf::Until {
                    left: Box::new(l1),
                    right: Box::new(r),
                    left_forever: Box::new(l2),
                    right_var,
                    left_prefix_var,
                    left_forever_var,
                },
                None,
                true,
            )
        }
        // Task 3G: any other top form is asserted per-sample as its converted
        // Sf node - the Always arm's shape verbatim, with nested_temporal on
        // the ORIGINAL (unwrapped) formula so classification is not fooled by
        // a wrapper.
        other => (
            convert_formula(
                other,
                ctx,
                &mut binds,
                &step,
                capture_atoms,
                &mut loop_counter,
            )?,
            None,
            nested_temporal(&a.formula),
        ),
    };
    Ok(SmtAssumption {
        name: a.name.clone(),
        formula,
        bound,
        next_depth: next_depth(&a.formula),
        has_prev: formula_has_unshifted_prev(&a.formula),
        full,
    })
}

fn variant_name(v: &Option<crate::lang::ir::PatternVariant>) -> Option<String> {
    match v {
        Some(crate::lang::ir::PatternVariant::Unit { name }) => Some(name.clone()),
        Some(crate::lang::ir::PatternVariant::Struct { name, .. }) => Some(name.clone()),
        None => None,
    }
}

/// Index of a concrete field within the class's concrete-fields list.
fn fi_concrete(class: &SmtClass, name: &str) -> usize {
    class
        .fields
        .iter()
        .position(|(n, _, _, _)| n == name)
        .expect("concrete field listed")
}

fn convert_expr(
    e: &Expr,
    ctx: &ExprCtx,
    variant: &crate::mc::plan::VariantInputSpec,
    binds: &std::collections::HashMap<String, Se>,
) -> Result<Se, String> {
    // Task 3L: fold a maximal constant subexpression to a SINGLE literal (full
    // precision; the emitter masks it to the context width). A bare Int is
    // already one literal, so only compound constant trees are rewritten.
    if !matches!(e, Expr::Int { .. }) && is_const_expr(e) {
        let v = fold_const(e)?;
        return Ok(Se::Lit {
            value: v as u128,
            is_bool: false,
        });
    }
    match e {
        // Explicit conversion cast (task 3L): zero-extension / truncation to
        // `width` bits - the emitter masks the operand.
        Expr::Cast { width, expr } => Ok(Se::Cast {
            width: *width,
            inner: Box::new(convert_expr(expr, ctx, variant, binds)?),
        }),
        // Task 8C + 8D: sample-designated evaluation. `now` desugars to the bare
        // expression; `prev` wraps the converted inner in ValueAtPrev (the
        // engines render it against step-1); `trigger` / `trigger_prev` wrap it
        // in ValueAtTrigger / ValueAtTriggerPrev (rendered against the anchor /
        // anchor-1 - the enclosing obligation's trigger sample, which is the
        // property function's anchor `i` in every legal position).
        Expr::ValueAt { time, inner } => match time {
            ValueAtTime::Now => convert_expr(inner, ctx, variant, binds),
            ValueAtTime::Prev => Ok(Se::ValueAtPrev(Box::new(convert_expr(
                inner, ctx, variant, binds,
            )?))),
            ValueAtTime::Trigger => Ok(Se::ValueAtTrigger(Box::new(convert_expr(
                inner, ctx, variant, binds,
            )?))),
            ValueAtTime::TriggerPrev => Ok(Se::ValueAtTriggerPrev(Box::new(convert_expr(
                inner, ctx, variant, binds,
            )?))),
        },
        Expr::Int { value } => Ok(Se::Lit {
            value: *value as u128,
            is_bool: false,
        }),
        Expr::Bool { value } => Ok(Se::Lit {
            value: u128::from(*value),
            is_bool: true,
        }),
        Expr::Path { path } => {
            if path.len() > 1 {
                // Enum path literal (task 3D): `Color::Red` resolves to the
                // variant's DECLARATION-ORDER INDEX - the same value exact
                // mode substitutes for Val::Enum at configuration build time.
                // The enum type is fixed by context (the validator already
                // checked the path against the module's enums).
                let variants = ctx
                    .enums
                    .get(&path[0])
                    .ok_or_else(|| format!("unknown enum type '{}' in expression", path[0]))?;
                return variants
                    .iter()
                    .position(|s| s == &path[1])
                    .map(|i| Se::Lit {
                        value: i as u128,
                        is_bool: false,
                    })
                    .ok_or_else(|| format!("unknown variant '{}' in enum '{}'", path[1], path[0]));
            }
            let name = &path[0];
            if name == "state" {
                return Ok(Se::State);
            }
            // Task 5B + 8B.5: a formula bind resolves to its trigger-step
            // alias - a FieldAt at the establishing atom's sample or a
            // FirstMatch output capture (the V1 same-step case is the alias
            // whose step expression equals the current one). Returned verbatim:
            // the alias carries its own width/sort and step expression.
            if let Some(alias) = binds.get(name) {
                return Ok(alias.clone());
            }
            // Renamed event parameter: the pattern bound this name to a
            // declared payload field positionally - resolve the alias first so
            // the width/domain lookup below uses the declared name.
            let name = ctx.bind_alias.get(name).map(|s| s.as_str()).unwrap_or(name);
            if let Some(f) = ctx.field.get(name) {
                match f {
                    Some(idx) => {
                        let fs = variant
                            .fields
                            .iter()
                            .find(|fs| fs.name == *name)
                            .expect("field listed in class");
                        let (width, is_b) = match &fs.domain {
                            Some(crate::mc::plan::ValueDomain::Bool) => (1u32, true),
                            Some(crate::mc::plan::ValueDomain::Int { max }) => {
                                (ceil_log2((*max as usize) + 1), false)
                            }
                            // Enum-typed concrete field (task 3D): the value
                            // is the variant's declaration-order index.
                            Some(crate::mc::plan::ValueDomain::Enum { variants, .. }) => {
                                (ceil_log2(variants.len()), false)
                            }
                            _ => unreachable!("concrete field domain"),
                        };
                        return Ok(Se::Field {
                            idx: *idx,
                            width,
                            is_bool: is_b,
                        });
                    }
                    None => {
                        // Abstracted field: substitute the representative literal.
                        let spec = variant
                            .fields
                            .iter()
                            .find(|fs| fs.name == *name)
                            .ok_or_else(|| format!("unknown payload field '{name}'"))?;
                        return match &spec.representative {
                            Some(crate::codegen::fsm::RepValue::Bool(b)) => {
                                Ok(Se::Lit { value: u128::from(*b), is_bool: true })
                            }
                            Some(crate::codegen::fsm::RepValue::Int(v)) => {
                                Ok(Se::Lit { value: *v as u128, is_bool: false })
                            }
                            other => Err(format!(
                                "smt-bounded mode cannot substitute representative {:?} for field '{name}'",
                                other.as_ref().map(|_| "enum")
                            )),
                        };
                    }
                }
            }
            if let Some(vi) = ctx.var_idx.get(name) {
                return Ok(Se::Var(*vi));
            }
            if let Some(si) = ctx.state_variant_idx.get(name) {
                return Ok(Se::Lit {
                    value: *si as u128,
                    is_bool: false,
                });
            }
            Err(format!("unknown identifier '{name}' in expression"))
        }
        Expr::Unary { op, expr } => {
            let inner = convert_expr(expr, ctx, variant, binds)?;
            Ok(match op {
                crate::lang::ir::UnaryOp::Not => Se::Not(Box::new(inner)),
                crate::lang::ir::UnaryOp::BitNot => Se::BitNot(Box::new(inner)),
                crate::lang::ir::UnaryOp::Neg => Se::Neg(Box::new(inner)),
            })
        }
        Expr::Binary { op, left, right } => {
            let l = convert_expr(left, ctx, variant, binds)?;
            let r = convert_expr(right, ctx, variant, binds)?;
            let sb = match op {
                crate::lang::ir::BinOp::Plus => Sb::Plus,
                crate::lang::ir::BinOp::Minus => Sb::Minus,
                crate::lang::ir::BinOp::Star => Sb::Star,
                crate::lang::ir::BinOp::ShiftLeft => Sb::ShiftLeft,
                crate::lang::ir::BinOp::ShiftRight => Sb::ShiftRight,
                crate::lang::ir::BinOp::Eq => Sb::Eq,
                crate::lang::ir::BinOp::NotEq => Sb::NotEq,
                crate::lang::ir::BinOp::Lt => Sb::Lt,
                crate::lang::ir::BinOp::Le => Sb::Le,
                crate::lang::ir::BinOp::Gt => Sb::Gt,
                crate::lang::ir::BinOp::Ge => Sb::Ge,
                crate::lang::ir::BinOp::BitOr => Sb::BitOr,
                crate::lang::ir::BinOp::BitXor => Sb::BitXor,
                crate::lang::ir::BinOp::BitAnd => Sb::BitAnd,
                crate::lang::ir::BinOp::LogicOr => Sb::LogicOr,
                crate::lang::ir::BinOp::LogicAnd => Sb::LogicAnd,
            };
            Ok(Se::Bin(sb, Box::new(l), Box::new(r)))
        }
    }
}

/// Task 5B: record the FRESH binds of an input_is pattern (a named field whose
/// name is not yet bound aliases to that field's same-step GLOBAL var). In-scope
/// names are constraints - a no-op in the SMT encoding (same-class tautology or
/// an always-false different-class conjunction, one input per step).
fn record_input_is_binds(
    pattern: &crate::lang::ir::EventPattern,
    ctx: &ExprCtx,
    binds: &mut std::collections::HashMap<String, Se>,
    step: &StepExpr,
    bind_constraints: &mut Vec<(usize, Se)>,
) -> Result<(), String> {
    let Some(crate::lang::ir::PatternVariant::Struct { fields, .. }) = &pattern.variant else {
        return Ok(());
    };
    let vname = variant_name(&pattern.variant).expect("struct pattern");
    for (_ci, group, variant, concrete, _reps) in &ctx.input_classes {
        if group != &pattern.group || variant != &vname {
            continue;
        }
        for (pos, pf) in fields.iter().enumerate() {
            if let crate::lang::ir::PatternExpr::Bind { name } = &pf.pattern {
                // Only concrete fields have a z3 var to alias to; an abstracted
                // field is fixed to its representative (no bind).
                let Some(g) = concrete[pos] else { continue };
                match binds.get(name) {
                    None => {
                        // Task 8B.5: fresh bind - alias the name to THIS atom's
                        // own field at the current evaluation step (the trigger
                        // sample). Uses render the recorded step expression, so
                        // a later-step use reads the trigger-time value.
                        let (width, is_bool) = ctx.field_widths[&g];
                        binds.insert(
                            name.clone(),
                            Se::FieldAt {
                                idx: g,
                                width,
                                is_bool,
                                step_expr: step.render(),
                            },
                        );
                    }
                    Some(alias) => {
                        // Already bound: this atom's field must equal the
                        // trigger-time capture. A same-step alias is a tautology
                        // (the very same field var) - skip it.
                        if !alias_step_is_current(alias, step) {
                            bind_constraints.push((g, alias.clone()));
                        }
                    }
                }
            }
        }
        break; // a struct pattern names exactly one class
    }
    Ok(())
}

/// Convert a formula to an [`Sf`], threading the bind-alias table in
/// evaluation order (the same dominance walk as the validator): And/Implies
/// extend the table left-to-right, Or/Not clone it (a capture never crosses
/// those boundaries). Task 8B: temporal nodes CARRY the outer aliases into
/// their bodies (outside-in - a use inside references the trigger-time
/// capture) and discard inner extensions (the inside-out barrier); `step`
/// threads the evaluation-step expression so alias references record the
/// TRIGGER sample, and `capture_atoms` collects output-capture definitions.
fn convert_formula(
    f: &Formula,
    ctx: &ExprCtx,
    binds: &mut std::collections::HashMap<String, Se>,
    step: &StepExpr,
    capture_atoms: &mut Vec<SmtCaptureAtom>,
    loop_counter: &mut usize,
) -> Result<Sf, String> {
    match f {
        Formula::Expr { expr } => {
            // No payload context in properties: use an empty variant view; bound
            // names resolve through `binds` (task 5B, generalized to trigger-
            // step aliases by task 8B).
            let variant = crate::mc::plan::VariantInputSpec {
                group: String::new(),
                variant: String::new(),
                unique_name: String::new(),
                fields: Vec::new(),
            };
            Ok(Sf::Se(convert_expr(expr, ctx, &variant, binds)?))
        }
        Formula::Not { inner } => {
            let mut nb = binds.clone();
            Ok(Sf::Not(Box::new(convert_formula(
                inner,
                ctx,
                &mut nb,
                step,
                capture_atoms,
                loop_counter,
            )?)))
        }
        Formula::And { left, right } => Ok(Sf::And(
            Box::new(convert_formula(
                left,
                ctx,
                binds,
                step,
                capture_atoms,
                loop_counter,
            )?),
            Box::new(convert_formula(
                right,
                ctx,
                binds,
                step,
                capture_atoms,
                loop_counter,
            )?),
        )),
        Formula::Or { left, right } => {
            let mut lb = binds.clone();
            let l = convert_formula(left, ctx, &mut lb, step, capture_atoms, loop_counter)?;
            let mut rb = binds.clone();
            let r = convert_formula(right, ctx, &mut rb, step, capture_atoms, loop_counter)?;
            Ok(Sf::Or(Box::new(l), Box::new(r)))
        }
        Formula::Implies { left, right } => Ok(Sf::Implies(
            Box::new(convert_formula(
                left,
                ctx,
                binds,
                step,
                capture_atoms,
                loop_counter,
            )?),
            Box::new(convert_formula(
                right,
                ctx,
                binds,
                step,
                capture_atoms,
                loop_counter,
            )?),
        )),
        Formula::InputIs { pattern } => {
            // Record fresh binds (this atom dominates the positions to its
            // right) and collect cross-step constraints on already-bound names,
            // then resolve against the abstraction table: one arm per matching
            // input class with its literal field constraints in GLOBAL field
            // indices. Abstracted fields fold against their representative at
            // conversion time (the abstraction fixes them to that value).
            let mut bind_constraints: Vec<(usize, Se)> = Vec::new();
            record_input_is_binds(pattern, ctx, binds, step, &mut bind_constraints)?;
            let arms = resolve_input_is(pattern, ctx)?;
            Ok(Sf::InputIs {
                id: 0,
                arms,
                bind_constraints,
            })
        }
        Formula::OutputHas { pattern } => {
            // Task 8B: a named field CAPTURES when not yet bound (first match
            // in emission order - the recorded determinism rule) and CONSTRAINS
            // when already bound. Same-step constraints bake into the
            // precomputed atom row (task 5B's InputFieldEq); cross-step ones
            // force inline evaluation (anchor-dependent targets).
            let mut constraints: Vec<SmtOutConstraint> = Vec::new();
            let mut cross: Vec<(usize, Se)> = Vec::new();
            // Task 8B.5: (name, field position) of this pattern's fresh
            // captures - registered below with the pattern's full constraint
            // set (which constrains WHICH output instance matches).
            let mut fresh: Vec<(String, usize)> = Vec::new();
            if let Some(crate::lang::ir::PatternVariant::Struct { fields, .. }) = &pattern.variant {
                for (pos, pf) in fields.iter().enumerate() {
                    match &pf.pattern {
                        crate::lang::ir::PatternExpr::Wildcard => {}
                        crate::lang::ir::PatternExpr::Bind { name } => {
                            match binds.get(name) {
                                Some(alias) => {
                                    // In-scope: a constraint against the capture.
                                    match alias {
                                        Se::FieldAt { idx: g_est, .. } => {
                                            if alias_step_is_current(alias, step) {
                                                constraints.push(SmtOutConstraint::InputFieldEq {
                                                    pos,
                                                    g_est: *g_est,
                                                });
                                            } else {
                                                cross.push((pos, alias.clone()));
                                            }
                                        }
                                        other => cross.push((pos, other.clone())),
                                    }
                                }
                                None => {
                                    // Task 8B.5: fresh capture - register the
                                    // definition AFTER the field walk (the full
                                    // constraint set must be known first) and
                                    // alias the name to it.
                                    fresh.push((name.clone(), pos));
                                }
                            }
                        }
                        crate::lang::ir::PatternExpr::Int { value } => {
                            constraints.push(SmtOutConstraint::Lit {
                                pos,
                                v: *value,
                                is_bool: false,
                            })
                        }
                        crate::lang::ir::PatternExpr::Bool { value } => {
                            constraints.push(SmtOutConstraint::Lit {
                                pos,
                                v: u64::from(*value),
                                is_bool: true,
                            })
                        }
                        // Enum-variant output pattern (task 3D): the emitted
                        // enum argument encodes as its variant's index, so the
                        // constraint is an index equality.
                        crate::lang::ir::PatternExpr::EnumVariant { path } => {
                            let variants = ctx.enums.get(&path[0]).ok_or_else(|| {
                                format!("unknown enum type '{}' in output pattern", path[0])
                            })?;
                            let idx =
                                variants.iter().position(|s| s == &path[1]).ok_or_else(|| {
                                    format!("unknown variant '{}' in enum '{}'", path[1], path[0])
                                })?;
                            constraints.push(SmtOutConstraint::Lit {
                                pos,
                                v: idx as u64,
                                is_bool: false,
                            })
                        }
                    }
                }
            }
            // Task 8B.5: register this pattern's fresh capture definitions -
            // each carries the pattern's FULL literal / same-step bind
            // constraint set (those constrain WHICH output instance matches,
            // so every captured field of the pattern shares them). Deduplicated
            // by definition identity: Until's left operand is converted twice
            // and re-registers the same definitions.
            for (name, pos) in fresh {
                let mut def = SmtCaptureAtom {
                    group: pattern.group.clone(),
                    variant: variant_name(&pattern.variant),
                    pos,
                    width: 0,
                    is_bool: false,
                    lit_constraints: constraints
                        .iter()
                        .filter_map(|c| match c {
                            SmtOutConstraint::Lit { pos, v, is_bool } => Some((*pos, *v, *is_bool)),
                            _ => None,
                        })
                        .collect(),
                    bind_constraints: constraints
                        .iter()
                        .filter_map(|c| match c {
                            SmtOutConstraint::InputFieldEq { pos, g_est } => Some((*pos, *g_est)),
                            _ => None,
                        })
                        .collect(),
                };
                let (width, is_bool) = capture_field_type(ctx, pattern, pos)?;
                def.width = width;
                def.is_bool = is_bool;
                let id = match capture_atoms.iter().position(|d| *d == def) {
                    Some(i) => i,
                    None => {
                        capture_atoms.push(def);
                        capture_atoms.len() - 1
                    }
                };
                binds.insert(
                    name,
                    Se::FirstMatch {
                        id,
                        width,
                        is_bool,
                        step_expr: step.render(),
                    },
                );
            }
            Ok(Sf::OutputHas {
                id: 0,
                group: pattern.group.clone(),
                variant: variant_name(&pattern.variant),
                constraints,
                cross,
            })
        }
        // Temporal nodes (task 8B): the V1 co-evaluation gate is deleted -
        // outer aliases flow INTO the body (outside-in: a use inside
        // references the trigger-time capture established outside), while binds
        // introduced INSIDE never escape it (the parent's other side is reached
        // independently of any inner capture) - walk a clone, discard its
        // extensions. The body's step expression shifts per operator.
        Formula::Next { inner } => {
            let mut ib = binds.clone();
            Ok(Sf::Next(Box::new(convert_formula(
                inner,
                ctx,
                &mut ib,
                &step.shifted(),
                capture_atoms,
                loop_counter,
            )?)))
        }
        Formula::BoundedEventually { bound, inner } => {
            let mut ib = binds.clone();
            let loop_var = fresh_loop_var(loop_counter);
            Ok(Sf::BoundedEventually {
                bound: *bound as usize,
                inner: Box::new(convert_formula(
                    inner,
                    ctx,
                    &mut ib,
                    &step.with_offset_var(loop_var.clone()),
                    capture_atoms,
                    loop_counter,
                )?),
                loop_var,
                anchored: true,
                // Task 8D: the body's trigger_prev references make the
                // anchor-0 instance vacuously satisfied.
                has_trigger_prev: formula_has_trigger_prev(inner),
            })
        }
        Formula::Until { left, right } => {
            // Task 8B: the left operand is rendered TWICE by the engines
            // (prefix loop + forever loop), so it is converted twice - one tree
            // per rendering, each with its own loop variable in scope. The
            // right operand iterates absolute sample indices.
            let right_var = fresh_loop_var(loop_counter);
            let left_prefix_var = fresh_loop_var(loop_counter);
            let left_forever_var = fresh_loop_var(loop_counter);
            let mut rb = binds.clone();
            let r = convert_formula(
                right,
                ctx,
                &mut rb,
                &StepExpr::absolute(right_var.clone()),
                capture_atoms,
                loop_counter,
            )?;
            let mut lb1 = binds.clone();
            let l1 = convert_formula(
                left,
                ctx,
                &mut lb1,
                &StepExpr::absolute(left_prefix_var.clone()),
                capture_atoms,
                loop_counter,
            )?;
            let mut lb2 = binds.clone();
            let l2 = convert_formula(
                left,
                ctx,
                &mut lb2,
                &StepExpr::absolute(left_forever_var.clone()),
                capture_atoms,
                loop_counter,
            )?;
            Ok(Sf::Until {
                left: Box::new(l1),
                right: Box::new(r),
                left_forever: Box::new(l2),
                right_var,
                left_prefix_var,
                left_forever_var,
            })
        }
        // Nested under another temporal operator (top-level forms are handled
        // by the caller) - FULL class.
        Formula::Always { inner } => {
            let mut ib = binds.clone();
            Ok(Sf::BoundedAlways {
                bound: usize::MAX,
                inner: Box::new(convert_formula(
                    inner,
                    ctx,
                    &mut ib,
                    step,
                    capture_atoms,
                    loop_counter,
                )?),
                loop_var: fresh_loop_var(loop_counter),
                // Task 8D: a persistent-always-consequent body's trigger_prev
                // references make the anchor-0 instance vacuously satisfied.
                has_trigger_prev: formula_has_trigger_prev(inner),
            })
        }
        Formula::BoundedAlways { bound, inner } => {
            let mut ib = binds.clone();
            Ok(Sf::BoundedAlways {
                bound: *bound as usize,
                inner: Box::new(convert_formula(
                    inner,
                    ctx,
                    &mut ib,
                    step,
                    capture_atoms,
                    loop_counter,
                )?),
                loop_var: fresh_loop_var(loop_counter),
                // Task 8D: a bounded-always obligation body's trigger_prev
                // references make the anchor-0 instance vacuously satisfied.
                has_trigger_prev: formula_has_trigger_prev(inner),
            })
        }
        Formula::Eventually { inner } => {
            let mut ib = binds.clone();
            let loop_var = fresh_loop_var(loop_counter);
            Ok(Sf::Eventually {
                inner: Box::new(convert_formula(
                    inner,
                    ctx,
                    &mut ib,
                    &StepExpr::absolute(loop_var.clone()),
                    capture_atoms,
                    loop_counter,
                )?),
                loop_var,
            })
        }
    }
}

/// Task 8B: the next conversion-assigned loop variable name (`j0`, `j1`, ...).
/// Names are unique per formula conversion, so alias step expressions and the
/// emitters' loop bindings always agree.
fn fresh_loop_var(counter: &mut usize) -> String {
    let n = *counter;
    *counter += 1;
    format!("j{n}")
}

/// Task 8B: true when an alias's recorded trigger step IS the current
/// evaluation step (a same-step constraint - precomputable in the atom row).
fn alias_step_is_current(alias: &Se, step: &StepExpr) -> bool {
    match alias {
        Se::FieldAt { step_expr, .. } => *step_expr == step.render(),
        _ => false,
    }
}

/// Task 8B: the declared type of an output pattern's field at `pos` - the
/// capture's z3 sort. The validator proved the pattern structurally fits the
/// variant, so the position is in range.
fn capture_field_type(
    ctx: &ExprCtx,
    pattern: &crate::lang::ir::OutputPattern,
    pos: usize,
) -> Result<(u32, bool), String> {
    let vname = variant_name(&pattern.variant).unwrap_or_default();
    ctx.output_field_types
        .get(&(pattern.group.clone(), vname.clone()))
        .and_then(|fs| fs.get(pos))
        .map(|(w, b)| (*w, *b))
        .ok_or_else(|| {
            format!(
                "cannot resolve output field type for {}.{}[{}]",
                pattern.group, vname, pos
            )
        })
}

/// Resolve an input_is pattern against the abstraction table into per-class
/// arms. `ctx.input_classes` carries the (class index, group, variant name,
/// per-declared-field concreteness + representative) view built once per spec.
fn resolve_input_is(
    pattern: &crate::lang::ir::EventPattern,
    ctx: &ExprCtx,
) -> Result<Vec<(usize, Vec<(usize, u64, bool)>)>, String> {
    let mut arms: Vec<(usize, Vec<(usize, u64, bool)>)> = Vec::new();
    for (ci, group, variant, concrete, reps) in &ctx.input_classes {
        if group != &pattern.group {
            continue;
        }
        let variant_ok = match &pattern.variant {
            None => true,
            Some(crate::lang::ir::PatternVariant::Unit { name }) => variant == name,
            Some(crate::lang::ir::PatternVariant::Struct { name, fields }) => {
                variant == name && concrete.len() == fields.len()
            }
        };
        if !variant_ok {
            continue;
        }
        let mut constraints: Vec<(usize, u64, bool)> = Vec::new();
        let mut impossible = false;
        if let Some(crate::lang::ir::PatternVariant::Struct { fields, .. }) = &pattern.variant {
            for (pos, pf) in fields.iter().enumerate() {
                match &pf.pattern {
                    crate::lang::ir::PatternExpr::Wildcard
                    | crate::lang::ir::PatternExpr::Bind { .. } => {}
                    crate::lang::ir::PatternExpr::Int { value } => {
                        if let Some(g) = concrete[pos] {
                            constraints.push((g, *value, false));
                        } else {
                            // Abstracted field: fold against the representative.
                            match &reps[pos] {
                                Some(v) if *v == *value => {}
                                _ => impossible = true,
                            }
                        }
                    }
                    crate::lang::ir::PatternExpr::Bool { value } => {
                        if let Some(g) = concrete[pos] {
                            constraints.push((g, u64::from(*value), true));
                        } else {
                            match &reps[pos] {
                                Some(v) if *v == u64::from(*value) => {}
                                _ => impossible = true,
                            }
                        }
                    }
                    // Enum-variant input pattern (task 3D): the field encodes
                    // as its variant's index - a concrete field gets an index
                    // constraint; an abstracted field folds against its
                    // representative's index (the first declared variant),
                    // exactly like the Int/Bool folding above.
                    crate::lang::ir::PatternExpr::EnumVariant { path } => {
                        let variants = ctx.enums.get(&path[0]).ok_or_else(|| {
                            format!("unknown enum type '{}' in input pattern", path[0])
                        })?;
                        let idx = variants.iter().position(|s| s == &path[1]).ok_or_else(|| {
                            format!("unknown variant '{}' in enum '{}'", path[1], path[0])
                        })? as u64;
                        if let Some(g) = concrete[pos] {
                            constraints.push((g, idx, false));
                        } else {
                            match &reps[pos] {
                                Some(v) if *v == idx => {}
                                _ => impossible = true,
                            }
                        }
                    }
                }
            }
        }
        if !impossible {
            arms.push((*ci, constraints));
        }
    }
    Ok(arms)
}

/// FULL class iff the top form is bounded_eventually/until, or a temporal
/// operator (other than `next`) occurs strictly inside another temporal
/// operator. `next` alone is never full (a pure step shift).
fn classify_full(top: &Formula) -> bool {
    match top {
        // Top-level until is FULL (horizon-truncated expansion). Top-level
        // bounded_eventually[N] is DEFAULT class: the engine checks it as a
        // one-shot with the pending rule (no formula blowup).
        Formula::Until { .. } => true,
        Formula::BoundedEventually { .. } => false,
        _ => nested_temporal(top),
    }
}

/// True iff a temporal operator (other than `next`) occurs strictly inside
/// another temporal operator of `f`.
fn nested_temporal(f: &Formula) -> bool {
    match f {
        Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::Eventually { inner }
        | Formula::BoundedEventually { inner, .. } => contains_temporal(inner),
        Formula::Until { left, right } => contains_temporal(left) || contains_temporal(right),
        // A temporal under `next` is still nested (the shift moves the whole
        // temporal structure).
        Formula::Next { inner } => contains_temporal(inner),
        _ => false,
    }
}

fn contains_temporal(f: &Formula) -> bool {
    match f {
        Formula::Always { .. }
        | Formula::BoundedAlways { .. }
        | Formula::Eventually { .. }
        | Formula::BoundedEventually { .. }
        | Formula::Until { .. } => true,
        Formula::Next { inner } => contains_temporal(inner),
        Formula::Not { inner } => contains_temporal(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right } => contains_temporal(left) || contains_temporal(right),
        Formula::Expr { .. } | Formula::InputIs { .. } | Formula::OutputHas { .. } => false,
    }
}

/// Maximum nesting depth of `next` in the formula (0 = none). Every temporal
/// wrapper is descended through explicitly - a `next` under `always`/`eventually`
/// still shifts its evaluation one step and must be clipped at the horizon.
/// Task 8C: true when `f` contains a `value_at(prev, ...)` in a position
/// checked at the anchor sample itself - i.e. NOT under `next` (which shifts
/// past sample 0) and NOT inside a `bounded_eventually`/`eventually`/`until`
/// body (deferred to a window, where the sample-0 disjunct is handled by the
/// neutral-value rendering instead of an anchor drop). Such a universal check
/// is vacuous at sample 0, so its anchor loop must start at 1.
fn formula_has_unshifted_prev(f: &Formula) -> bool {
    match f {
        Formula::Expr { expr } => crate::lang::validator::expr_uses_value_at_prev(expr),
        Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::Not { inner } => formula_has_unshifted_prev(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right } => {
            formula_has_unshifted_prev(left) || formula_has_unshifted_prev(right)
        }
        // Deferred or shifted: the prev is not checked at the anchor sample.
        Formula::Next { .. }
        | Formula::BoundedEventually { .. }
        | Formula::Eventually { .. }
        | Formula::Until { .. } => false,
        Formula::InputIs { .. } | Formula::OutputHas { .. } => false,
    }
}

/// Task 8D: true when the formula contains a `value_at(trigger_prev, ...)` in
/// ANY expression position. The scoping rule keeps trigger references inside
/// obligation bodies only, so on an obligation node (an anchored BE or a
/// persistent-always consequent) this is exactly "the body references
/// trigger_prev" - which makes the instance triggered at sample 0 vacuously
/// satisfied (no pre-trigger sample exists). Unlike `has_prev`, a trigger_prev
/// under `next` still counts: it references anchor-1 regardless of the body's
/// evaluation offset, so the anchor-0 instance is vacuous either way.
fn formula_has_trigger_prev(f: &Formula) -> bool {
    match f {
        Formula::Expr { expr } => crate::lang::validator::expr_uses_value_at_trigger_prev(expr),
        Formula::Not { inner }
        | Formula::Next { inner }
        | Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::Eventually { inner }
        | Formula::BoundedEventually { inner, .. } => formula_has_trigger_prev(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right } => {
            formula_has_trigger_prev(left) || formula_has_trigger_prev(right)
        }
        Formula::Until { left, right } => {
            formula_has_trigger_prev(left) || formula_has_trigger_prev(right)
        }
        Formula::InputIs { .. } | Formula::OutputHas { .. } => false,
    }
}

fn next_depth(f: &Formula) -> usize {
    match f {
        Formula::Next { inner } => 1 + next_depth(inner),
        Formula::Not { inner } => next_depth(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right } => next_depth(left).max(next_depth(right)),
        Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::BoundedEventually { inner, .. }
        | Formula::Eventually { inner } => next_depth(inner),
        Formula::Until { left, right } => next_depth(left).max(next_depth(right)),
        _ => 0,
    }
}

/// Number the input_is/output_has occurrences of a formula in pre-order and
/// append their definitions to the atom lists (ids are the list indices).
fn assign_atom_ids(
    sf: &mut Sf,
    input_atoms: &mut Vec<Vec<(usize, Vec<(usize, u64, bool)>)>>,
    output_atoms: &mut Vec<(String, Option<String>, Vec<SmtOutConstraint>)>,
) {
    match sf {
        Sf::InputIs { id, arms, .. } => {
            *id = input_atoms.len();
            input_atoms.push(std::mem::take(arms));
        }
        Sf::OutputHas {
            id,
            group,
            variant,
            constraints,
            ..
        } => {
            *id = output_atoms.len();
            output_atoms.push((group.clone(), variant.clone(), std::mem::take(constraints)));
        }
        Sf::Not(inner) | Sf::Next(inner) => assign_atom_ids(inner, input_atoms, output_atoms),
        Sf::BoundedEventually { inner, .. }
        | Sf::BoundedAlways { inner, .. }
        | Sf::Eventually { inner, .. } => assign_atom_ids(inner, input_atoms, output_atoms),
        Sf::And(l, r) | Sf::Or(l, r) | Sf::Implies(l, r) => {
            assign_atom_ids(l, input_atoms, output_atoms);
            assign_atom_ids(r, input_atoms, output_atoms);
        }
        // Task 8B.5: Until's left operand is converted TWICE (prefix + forever
        // renderings) - both trees carry atoms that must be numbered.
        Sf::Until {
            left: l,
            right: r,
            left_forever: lf,
            ..
        } => {
            assign_atom_ids(l, input_atoms, output_atoms);
            assign_atom_ids(r, input_atoms, output_atoms);
            assign_atom_ids(lf, input_atoms, output_atoms);
        }
        Sf::Se(_) => {}
    }
}

/// Type of an [`Se`] node after name resolution. Mirrors
/// `validator::ExprType` with Enum already resolved to concrete widths;
/// `IntLit` is kept distinct (as in the validator) so binary-op rules can lift
/// it to a sibling's width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeType {
    Bool,
    Bit(u32),
    IntLit,
}

impl SeType {
    /// Bit width used for z3 sort selection (bool = 1 bit; IntLit defaults to
    /// 8 - only valid when no parent context applies).
    pub fn width(self) -> u32 {
        match self {
            SeType::Bool => 1,
            SeType::Bit(w) => w,
            SeType::IntLit => 8,
        }
    }
}

/// Bottom-up type of an expression node, computed with EXACTLY the validator's
/// rules (`type_expr`/`binary_type`/`bit_op_type`): integer constants are
/// FULL-PRECISION (task 3L rule 1 - no bit<8> default) and lift to a
/// bitvector operand's width per the binary-op rules. The spec is already
/// validated, so this never fails; both emitters use it to pick z3
/// constructors (Bool vs bitvector) and to mask literals to the right width.
pub fn se_type(se: &Se, spec: &SmtSpec) -> SeType {
    match se {
        Se::Lit { is_bool: true, .. } => SeType::Bool,
        Se::Lit { is_bool: false, .. } => SeType::IntLit,
        Se::State => SeType::Bit(spec.state_bits),
        Se::Var(i) => {
            if spec.vars[*i].is_bool {
                SeType::Bool
            } else {
                SeType::Bit(spec.vars[*i].width)
            }
        }
        Se::Field { width, is_bool, .. } => {
            if *is_bool {
                SeType::Bool
            } else {
                SeType::Bit(*width)
            }
        }
        // Task 8B.5: trigger-step field reads and output captures are plain
        // bitvectors of their recorded width (bool fields encode as bit<1>).
        Se::FieldAt { width, .. } => SeType::Bit(*width),
        Se::FirstMatch { width, .. } => SeType::Bit(*width),
        // Task 8C: value_at(prev, e) has its inner expression's type.
        Se::ValueAtPrev(inner) => se_type(inner, spec),
        // Task 8D: the trigger designators type as their inner expression.
        Se::ValueAtTrigger(inner) | Se::ValueAtTriggerPrev(inner) => se_type(inner, spec),
        Se::Not(_) => SeType::Bool,
        // Explicit conversion cast (task 3L): the result is Bit(width); the
        // operand must be a bitvector (a constant is legal - the validator
        // rejects bool/enum before SMT ever sees the spec).
        Se::Cast { width, inner } => {
            let t = se_type(inner, spec);
            debug_assert!(
                matches!(t, SeType::Bit(_) | SeType::IntLit),
                "validated spec: cast operand must be a bitvector"
            );
            SeType::Bit(*width)
        }
        Se::BitNot(inner) | Se::Neg(inner) => match se_type(inner, spec) {
            // A constant under ~ / - stays a full-precision constant (task 3L
            // rule 1 - no bit<8> default). Unreachable in practice: convert_expr
            // folds such trees to a single literal first.
            SeType::IntLit => SeType::IntLit,
            t @ SeType::Bit(_) => t,
            _ => SeType::Bit(8),
        },
        Se::Bin(op, l, r) => {
            let lt = se_type(l, spec);
            let rt = se_type(r, spec);
            match op {
                Sb::LogicAnd | Sb::LogicOr => SeType::Bool,
                Sb::Eq | Sb::NotEq | Sb::Lt | Sb::Le | Sb::Gt | Sb::Ge => SeType::Bool,
                Sb::Plus | Sb::Minus | Sb::Star | Sb::BitXor => bit_op_type(lt, rt),
                Sb::ShiftLeft | Sb::ShiftRight => {
                    // Task 3L: result = shifted value's width; a constant
                    // value shifted by a VARIABLE amount takes the shift
                    // amount's width (refinement); two constants form a
                    // full-precision constant.
                    match (lt, rt) {
                        (SeType::IntLit, SeType::Bit(b)) => SeType::Bit(b),
                        (SeType::IntLit, SeType::IntLit) => SeType::IntLit,
                        t @ (SeType::Bit(_), _) => t.0,
                        _ => SeType::Bit(8),
                    }
                }
                Sb::BitAnd | Sb::BitOr => {
                    if lt == SeType::Bool && rt == SeType::Bool {
                        SeType::Bool
                    } else {
                        bit_op_type(lt, rt)
                    }
                }
            }
        }
    }
}

/// Validator `bit_op_type`: (Bit(a),Bit(b)) requires a==b; IntLit lifts to the
/// other operand's width; (IntLit,IntLit) -> full-precision IntLit (task 3L
/// rule 1 - unreachable: convert_expr folds constant pairs first).
fn bit_op_type(lt: SeType, rt: SeType) -> SeType {
    match (lt, rt) {
        (SeType::Bit(a), SeType::Bit(b)) => {
            debug_assert_eq!(a, b, "validated spec: equal widths");
            SeType::Bit(a)
        }
        (SeType::IntLit, SeType::Bit(b)) | (SeType::Bit(b), SeType::IntLit) => SeType::Bit(b),
        (SeType::IntLit, SeType::IntLit) => SeType::IntLit,
        // Bool operands are rejected by the validator for these ops; a
        // validated spec never reaches this arm.
        _ => SeType::Bit(8),
    }
}

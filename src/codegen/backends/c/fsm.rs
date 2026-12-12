//! C backend: production FSM source generation.
//!
//! Renders the module into a self-contained C translation unit: state/input/
//! output types, vars struct, trace recording, online property and assumption
//! monitors (rendered from the shared `MonitorPlan` of `crate::codegen::monitor` -
//! identical semantics to the Rust backend), assumption handling (function
//! pointer mirroring the Rust `AssumptionHandler`), and the priority-ordered
//! `fsm_step`. Simultaneous variable updates use temporary next variables,
//! exactly like the Rust backend (DESIGN.md section 19).
//! Docs: dev:backend-c-overview, dev:backend-c-fsm, llm:backend-c

use crate::codegen::backends::c::{c_binding_ident, c_ident, c_type, int_c_literal, mask_c_expr};
use crate::codegen::fsm::{self, FsmVariants, VariantInfo};
use crate::codegen::monitor::{
    self, bind_used_elsewhere, collect_establishing, AnchorRange, MonNode, MonitorPlan, SignalAtom,
    SignalExpr,
};
use crate::codegen::{self, BackendOptions, PropertyMonitorMode};
use crate::lang::fold::{fold_const, is_const_expr};
use crate::lang::ir::*;
use crate::lang::validator::{self, Env, ExprType};
use std::fmt::Write as _;

/// Entry point for the `production` command: production FSM code without
/// tests. Property monitors are emitted only with `--with-property-monitors`
/// (D-P3-6), gated behind `#ifdef RFS_PROPERTY_MONITORS`.
pub fn generate_production(
    module: &Module,
    options: &BackendOptions,
) -> Result<crate::codegen::CodegenOutput, Vec<String>> {
    let mode = if options.with_property_monitors {
        PropertyMonitorMode::Gated
    } else {
        PropertyMonitorMode::Off
    };
    generate_fsm_pair(module, options, mode)
}

/// The C production header/source pair (Phase 14 task 2), shared by the
/// `production` command and any command that co-emits or references the fsm
/// artifact (task 3: `mc`). The header carries the include guard + types +
/// public prototypes; the source includes its own header (by the resolved
/// name) and carries the pragma + all bodies. Both carry their own line-1
/// artifact header (D-P6-3). Fills BOTH fsm slots so the CLI write loop can
/// apply take-or-emit to them.
pub(crate) fn generate_fsm_pair(
    module: &Module,
    options: &crate::codegen::BackendOptions,
    mode: PropertyMonitorMode,
) -> Result<crate::codegen::CodegenOutput, Vec<String>> {
    let mut warnings = Vec::new();
    let gen = Gen::new(module, options, mode, &mut warnings)?;
    let guard = format!("{}_FSM_H", c_ident(&module.name).to_uppercase());
    let own_header = options
        .fsm_header_name
        .clone()
        .unwrap_or_else(|| "rfs_fsm.h".into());
    let header_file = format!(
        "{}#ifndef {}\n#define {}\n{}#endif\n",
        gen.line1, guard, guard, gen.header
    );
    let source_file = format!("{}#include \"{}\"\n{}", gen.line1, own_header, gen.source);
    Ok(crate::codegen::CodegenOutput {
        fsm_header: Some(header_file),
        fsm_code: Some(source_file),
        warnings,
        ..Default::default()
    })
}

/// Legacy single self-contained .c generator. Phase 14 tasks 2-4 moved
/// `production`, `mc` and `test` onto [`generate_fsm_pair`] (the header/source
/// split), so no root-workspace caller remains - but the external
/// `cargo test-generated-code` suite (Phase 14 plan, task 11) still consumes it
/// directly, so it is retained. The allow keeps clippy at baseline.
#[allow(dead_code)]
pub(crate) fn generate_core(
    module: &Module,
    options: &BackendOptions,
    prop_mode: PropertyMonitorMode,
) -> Result<crate::codegen::CodegenOutput, Vec<String>> {
    let mut warnings = Vec::new();
    let gen = Gen::new(module, options, prop_mode, &mut warnings)?;
    // Phase 14 task 1: the single self-contained .c goes into the fsm-code
    // slot; the header/source split lands in task 2.
    Ok(crate::codegen::CodegenOutput {
        fsm_code: Some(gen.code),
        warnings,
        ..Default::default()
    })
}

struct Gen<'a> {
    module: &'a Module,
    options: &'a BackendOptions,
    variants: FsmVariants,
    prop_mode: PropertyMonitorMode,
    /// Compiled assumption monitors (selected via `--assumes`), in declaration order.
    assume_plans: Vec<MonitorPlan>,
    /// Compiled property monitors, in declaration order.
    prop_plans: Vec<MonitorPlan>,
    active_assumes: Vec<String>,
    property_names: Vec<String>,
    /// The legacy single self-contained .c (byte-identity anchor for
    /// `generate_core`, which `test`/`mc` inline). Every emitted piece lands
    /// here in emission order.
    code: String,
    /// Line-1 artifact header (D-P6-3); each split file carries its own copy.
    line1: String,
    /// Header-file body (types + public prototypes), WITHOUT line-1 - the
    /// include guard is inserted around it at assembly time.
    header: String,
    /// Source-file body (impl includes + pragma + all function bodies),
    /// WITHOUT line-1 - the `#include` of the own header is prepended at
    /// assembly time.
    source: String,
}

/// Which split buffer a piece of emitted C routes into, in addition to the
/// legacy single `code` buffer (which always receives every piece, in order -
/// the byte-identity anchor for `generate_core`). Line-1 is stored separately
/// so each assembled file starts with its own copy.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    /// Types / public declarations - header file.
    Header,
    /// Static helpers / function bodies - source file.
    Source,
}

/// Render a per-sample signal expression against `s: const rfs_sample_t*`,
/// referencing pattern helpers named `{prefix}_in_<i>` / `{prefix}_out_<i>`.
/// Shared by the monitor renderer (prefix `mon_<m>`), the liveness sample
/// evaluator and the generated invariant tests (Phase 5 task 6).
// Task 8D.4: the trig_names / trig_prev_maps push this over clippy's 7-arg
// limit - they are a cohesive trigger-snapshot accessor pair, not splittable.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_signal_expr_c(
    module: &Module,
    sig: &SignalExpr,
    prefix: &str,
    input_pats: &[&EventPattern],
    output_pats: &[&OutputPattern],
    caps: &[(String, String, crate::lang::validator::ExprType)],
    trig_names: Option<&std::collections::HashMap<String, String>>,
    trig_prev_names: Option<&std::collections::HashMap<String, String>>,
) -> Result<String, String> {
    match sig {
        SignalExpr::Atom(SignalAtom::True) => Ok("(true)".into()),
        SignalExpr::Atom(SignalAtom::VarExpr(expr)) => {
            let mut env = Env::for_module(module);
            let mut ctx = Ctx::default();
            for v in &module.vars {
                ctx.names
                    .insert(v.name.clone(), format!("s->vars.{}", c_ident(&v.name)));
            }
            ctx.state_variants = module
                .enums
                .iter()
                .find(|e| e.name == "State")
                .map(|e| e.variants.iter().cloned().collect())
                .unwrap_or_default();
            ctx.names.insert("state".into(), "s->to_state".into());
            // Task 8C: previous-sample accessors for value_at(prev, ...).
            let mut prev_names = std::collections::HashMap::new();
            prev_names.insert("state".into(), "s->prev_state".into());
            for v in &module.vars {
                prev_names.insert(v.name.clone(), format!("s->prev_vars.{}", c_ident(&v.name)));
            }
            ctx.prev_names = Some(prev_names);
            // Task 8D: trigger-designated expressions resolve against the
            // obligation's snapshot fields (the provider is fixed at codegen
            // time - the expression reads them through `m` at run time).
            ctx.trig_names = trig_names.cloned();
            ctx.trig_prev_names = trig_prev_names.cloned();
            // Task 8B: carried captures resolve to the monitor's capture fields.
            for (n, e, t) in caps {
                ctx.names.insert(n.clone(), e.clone());
                env.bindings.insert(n.clone(), t.clone());
            }
            gen_expr_c(expr, &env, &ctx, module).map(|e| format!("({e})"))
        }
        SignalExpr::Atom(SignalAtom::InputIs(p)) => {
            let idx = input_pats
                .iter()
                .position(|x| *x == p)
                .ok_or("unresolvable input pattern")?;
            Ok(format!("{prefix}_in_{idx}(s)"))
        }
        SignalExpr::Atom(SignalAtom::OutputHas(p)) => {
            let idx = output_pats
                .iter()
                .position(|x| *x == p)
                .ok_or("unresolvable output pattern")?;
            Ok(format!("{prefix}_out_{idx}(s)"))
        }
        SignalExpr::Not(inner) => Ok(format!(
            "(!({}))",
            render_signal_expr_c(
                module,
                inner,
                prefix,
                input_pats,
                output_pats,
                caps,
                trig_names,
                trig_prev_names
            )?
        )),
        SignalExpr::And(l, r) => Ok(format!(
            "({}) && ({})",
            render_signal_expr_c(
                module,
                l,
                prefix,
                input_pats,
                output_pats,
                caps,
                trig_names,
                trig_prev_names
            )?,
            render_signal_expr_c(
                module,
                r,
                prefix,
                input_pats,
                output_pats,
                caps,
                trig_names,
                trig_prev_names
            )?
        )),
        SignalExpr::Or(l, r) => Ok(format!(
            "({}) || ({})",
            render_signal_expr_c(
                module,
                l,
                prefix,
                input_pats,
                output_pats,
                caps,
                trig_names,
                trig_prev_names
            )?,
            render_signal_expr_c(
                module,
                r,
                prefix,
                input_pats,
                output_pats,
                caps,
                trig_names,
                trig_prev_names
            )?
        )),
    }
}

/// Task 5B: render a bind-bearing signal as ONE self-contained C check function.
/// A sample carries exactly one input, so the preamble switches on `inp->kind`,
/// captures every bound field into a local (defaults elsewhere), and sets a
/// per-atom matched flag; the boolean structure is then evaluated inline with
/// those locals in scope. Returns the full `static bool {prefix}_check(...)` body.
// Task 8D.4: the trig_names / trig_prev_maps push this over clippy's 7-arg
// limit - they are a cohesive trigger-snapshot accessor pair, not splittable.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_fused_check_c(
    module: &Module,
    variants: &FsmVariants,
    sig: &SignalExpr,
    prefix: &str,
    m_name: Option<&str>,
    caps: &[(String, String, crate::lang::validator::ExprType)],
    stores: &[(String, String)],
    trig_names: Option<&std::collections::HashMap<String, String>>,
    trig_prev_names: Option<&std::collections::HashMap<String, String>>,
) -> Result<String, String> {
    let mut establishing = Vec::new();
    collect_establishing(sig, &mut establishing);
    if establishing.is_empty() && caps.is_empty() && stores.is_empty() {
        return Err("no binds to fuse".into());
    }
    // Distinct bind names in collection order -> one local each.
    let mut locals_order: Vec<String> = Vec::new();
    for (_g, _v, binds) in &establishing {
        for (name, _pos) in binds {
            if !locals_order.contains(name) {
                locals_order.push(name.clone());
            }
        }
    }
    // For each local, which variant provides it and at what field position.
    let mut provider: std::collections::HashMap<String, (String, String, usize)> =
        std::collections::HashMap::new();
    for (g, v, binds) in &establishing {
        for (name, pos) in binds {
            provider
                .entry(name.clone())
                .or_insert_with(|| (g.clone(), v.clone(), *pos));
        }
    }
    // Task 8B: the FIRST establishing atom that names a bind is its provider;
    // later atoms naming the same bind are constraints against the captured
    // value (a re-capture would shadow the provider's value). A name carried
    // in `caps` is provided by NO atom of this signal (the sentinel index
    // matches none) - every atom naming it is a constraint against the
    // carried value.
    let mut first_provider: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for (n, _e, _t) in caps {
        first_provider.entry(n.clone()).or_insert(usize::MAX);
    }
    for (i, (_g, _v, binds)) in establishing.iter().enumerate() {
        for (name, _pos) in binds {
            first_provider.entry(name.clone()).or_insert(i);
        }
    }
    // Capture only the bound names referenced OUTSIDE their own establishing
    // position - a pure capture nothing else reads would be a dead store
    // (-Wunused-but-set-variable). Task 8B: a name with a SNAPSHOT STORE is
    // kept too (the store is its use - the reader lives in another signal).
    // Carried names get NO local: constraint and expression rendering resolve
    // them straight to the monitor-field expression via ctx.names.
    let store_names: std::collections::HashSet<&str> =
        stores.iter().map(|(n, _)| n.as_str()).collect();
    let locals_order: Vec<String> = locals_order
        .into_iter()
        .filter(|n| {
            store_names.contains(n.as_str())
                || bind_used_elsewhere(sig, n, first_provider.get(n).copied().unwrap_or(usize::MAX))
        })
        .collect();
    let local_names: Vec<String> = locals_order
        .iter()
        .map(|n| format!("__b_{}", c_ident(n)))
        .collect();
    // One matched flag per atom that captures fresh values (first provider of a
    // used local); constraint atoms have no flag and render as field equalities.
    let mut flag_names: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    for (i, (_g, _v, binds)) in establishing.iter().enumerate() {
        if binds
            .iter()
            .any(|(n, _)| locals_order.contains(n) && first_provider.get(n) == Some(&i))
        {
            flag_names.insert(i, format!("__m{}", flag_names.len()));
        }
    }
    // Distinct establishing variants in collection order, split by direction -
    // the input capture switch and the output capture loops are separate.
    let mut distinct_in: Vec<(String, String)> = Vec::new();
    let mut distinct_out: Vec<(String, String)> = Vec::new();
    for (g, v, _b) in &establishing {
        let is_input = module.events.iter().any(|gr| gr.name == *g);
        let list = if is_input {
            &mut distinct_in
        } else {
            &mut distinct_out
        };
        if !list.iter().any(|(dg, dv)| dg == g && dv == v) {
            list.push((g.clone(), v.clone()));
        }
    }
    // Local declarations with type-correct defaults (the provider may be an
    // input OR an output variant - task 8B output capture).
    let decls: Vec<String> = locals_order
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (pg, pv, pos) = &provider[name];
            let vi = variants
                .input_variant(pg, pv)
                .or_else(|| variants.output_variant(pg, pv))
                .ok_or_else(|| format!("unresolvable provider variant {pg}.{pv}"))?;
            let ty = c_type(&vi.fields[*pos].1).unwrap_or_else(|_| "uint8_t".into());
            Ok(format!(
                "{ty} {} = {};",
                local_names[i],
                default_c_val(module, &vi.fields[*pos].1)
            ))
        })
        .collect::<Result<Vec<String>, String>>()?;
    let flag_decls: Vec<String> = flag_names
        .values()
        .map(|f| format!("int {f} = 0;"))
        .collect();
    // Input capture switch arms: one per distinct INPUT variant.
    let mut arms = Vec::new();
    for (g, v) in &distinct_in {
        let vi = variants
            .input_variant(g, v)
            .ok_or_else(|| format!("unresolvable input variant {g}.{v}"))?;
        let pl = format!("inp->payload.input_{}", vi.unique_name.to_lowercase());
        // Capture each local this variant provides from its real field.
        let mut assigns = Vec::new();
        for (i, name) in locals_order.iter().enumerate() {
            let (pg, pv, pos) = &provider[name];
            if pg == g && pv == v {
                let fname = c_ident(&vi.fields[*pos].0);
                assigns.push(format!("{} = {}.{};", local_names[i], pl, fname));
            }
        }
        let flags: Vec<String> = establishing
            .iter()
            .enumerate()
            .filter_map(|(i, (ag, av, _))| {
                if ag == g && av == v {
                    flag_names.get(&i).map(|f| format!("{f} = 1;"))
                } else {
                    None
                }
            })
            .collect();
        arms.push(format!(
            "case INPUT_{}: {} {} break;",
            vi.unique_name.to_uppercase(),
            assigns.join(" "),
            flags.join(" ")
        ));
    }
    // `inp` is hoisted to function scope so constraint atoms (no flag) can
    // test the current input directly.
    let capture = format!(
        "const input_t* inp = s->input;\n    if (inp) {{ switch (inp->kind) {{ {} default: break; }} }}",
        arms.join(" ")
    );
    // Task 8B: output capture loops - one per distinct OUTPUT variant that is
    // the first provider of a local. First match in emission order captures
    // (the recorded determinism rule); literal pattern fields guard the match.
    let atom_fields = establishing_atom_fields_all(sig);
    let mut out_captures = Vec::new();
    for (g, v) in &distinct_out {
        let vi = variants
            .output_variant(g, v)
            .ok_or_else(|| format!("unresolvable output variant {g}.{v}"))?;
        let pl = format!("o->payload.output_{}", vi.unique_name.to_lowercase());
        // The establishing atom(s) for this variant contribute their literal
        // guards, their captures and their flag.
        let mut guards: Vec<String> = vec![format!(
            "o->kind == OUTPUT_{}",
            vi.unique_name.to_uppercase()
        )];
        let mut assigns = Vec::new();
        for (i, (ag, av, binds)) in establishing.iter().enumerate() {
            if ag != g || av != v {
                continue;
            }
            let pfields = atom_fields[i];
            for (pos, pf) in pfields.iter().enumerate() {
                if !matches!(pf.pattern, PatternExpr::Bind { .. }) {
                    if let Some(lit) = literal_field_c(&pf.pattern, &vi.fields[pos].0, &pl) {
                        guards.push(lit);
                    }
                }
            }
            for (name, pos) in binds {
                if !locals_order.contains(name) || first_provider.get(name) != Some(&i) {
                    continue;
                }
                let li = locals_order.iter().position(|n| n == name).unwrap();
                assigns.push(format!(
                    "{} = {}.{};",
                    local_names[li],
                    pl,
                    c_ident(&vi.fields[*pos].0)
                ));
            }
        }
        let flag: Vec<String> = establishing
            .iter()
            .enumerate()
            .filter_map(|(i, (ag, av, _))| {
                (ag == g && av == v)
                    .then(|| flag_names.get(&i).map(|f| format!("{f} = 1;")))
                    .flatten()
            })
            .collect();
        out_captures.push(format!(
            "for (int __i = 0; __i < s->n_outputs && !__found_{g}_{v}; __i++) {{ const output_t* o = &s->outputs[__i]; if ({}) {{ {}{} __found_{g}_{v} = 1; }} }}",
            guards.join(" && "),
            assigns.join(" "),
            flag.join(" ")
        ));
    }
    let found_decls: Vec<String> = distinct_out
        .iter()
        .map(|(g, v)| format!("int __found_{g}_{v} = 0;"))
        .collect();
    // Precompute every CONSTRAINT output_has atom into a local (C has no
    // statement-expressions, so the per-output loop cannot live inside the
    // return). Task 8B: ESTABLISHING output atoms are not precomputed - they
    // render as their matched flag (the capture loop already did the match),
    // and a dead __oh local would trip -Wunused-but-set-variable.
    let out_est = output_atom_establishing(sig, &first_provider, &locals_order);
    let mut out_pats: Vec<&OutputPattern> = Vec::new();
    collect_output_atoms(sig, &mut out_pats);
    let oh_pats: Vec<&OutputPattern> = out_pats
        .iter()
        .zip(out_est.iter())
        .filter(|(_, est)| !**est)
        .map(|(p, _)| *p)
        .collect();
    let oh_decls: Vec<String> = (0..oh_pats.len())
        .map(|i| format!("bool __oh_{i} = false;"))
        .collect();
    let mut oh_bodies = Vec::new();
    for (i, p) in oh_pats.iter().enumerate() {
        // A constraint bind compares against the captured locals; a bind-less
        // pattern uses the plain match condition. Both loop over s->outputs.
        let inner = if matches!(p.variant.as_ref(), Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })))
        {
            render_output_has_fused_c(
                variants,
                p,
                &ctx_for_locals(
                    &locals_order,
                    &local_names,
                    &caps
                        .iter()
                        .map(|(n, e, _t)| (n.clone(), e.clone()))
                        .collect::<Vec<_>>(),
                ),
            )?
        } else {
            output_match_cond_c(variants, p).ok_or("unresolvable output pattern")?
        };
        oh_bodies.push(format!(
            "for (int __i = 0; __i < s->n_outputs; __i++) {{ const output_t* o = &s->outputs[__i]; if ({inner}) {{ __oh_{i} = true; break; }} }}"
        ));
    }
    // Render the boolean structure inline with bound names mapped to locals.
    let mut env = Env::for_module(module);
    for name in &locals_order {
        env.bindings
            .insert(name.clone(), expr_type_of(module, name, &provider));
    }
    let mut ctx = Ctx::default();
    for v in &module.vars {
        ctx.names
            .insert(v.name.clone(), format!("s->vars.{}", c_ident(&v.name)));
    }
    ctx.state_variants = module
        .enums
        .iter()
        .find(|e| e.name == "State")
        .map(|e| e.variants.iter().cloned().collect())
        .unwrap_or_default();
    ctx.names.insert("state".into(), "s->to_state".into());
    // Task 8C: previous-sample accessors for value_at(prev, ...) - the fused
    // path must carry them too (the plain VarExpr arm already does; without
    // this a bind-bearing signal containing value_at(prev) fails codegen).
    let mut prev_names = std::collections::HashMap::new();
    prev_names.insert("state".into(), "s->prev_state".into());
    for v in &module.vars {
        prev_names.insert(v.name.clone(), format!("s->prev_vars.{}", c_ident(&v.name)));
    }
    ctx.prev_names = Some(prev_names);
    // Task 8D: trigger-designated expressions resolve against the obligation's
    // snapshot fields (the fused path must carry them too - without this a
    // bind-bearing signal containing value_at(trigger) fails codegen).
    ctx.trig_names = trig_names.cloned();
    ctx.trig_prev_names = trig_prev_names.cloned();
    for (name, local) in locals_order.iter().zip(local_names.iter()) {
        ctx.names.insert(name.clone(), local.clone());
    }
    // Task 8B: carried captures resolve to the monitor's capture fields - in
    // BOTH the name table (rendering) and the typing Env (validator pass).
    for (name, expr, ty) in caps {
        ctx.names.insert(name.clone(), expr.clone());
        env.bindings.insert(name.clone(), ty.clone());
    }
    let mut fctx = FusedCCtx {
        est_idx: 0,
        out_idx: 0,
        out_all_idx: 0,
        out_est: out_est.clone(),
        flag_names: flag_names.clone(),
    };
    let body = render_fused_node_c(module, variants, sig, &env, &ctx, &mut fctx)?;
    // Task 8B: snapshot stores - after every capture has run, write the fresh
    // values into the monitor's carried-capture fields, gated on each atom's
    // matched flag (a non-match must not clobber a previous snapshot).
    let mut store_stmts = Vec::new();
    for (i, (_g, _v, binds)) in establishing.iter().enumerate() {
        let Some(flag) = flag_names.get(&i) else {
            continue;
        };
        let stmts: Vec<String> = binds
            .iter()
            .filter_map(|(name, _pos)| {
                stores
                    .iter()
                    .find(|(sn, _)| sn == name)
                    .and_then(|(_sn, field)| {
                        locals_order
                            .iter()
                            .position(|n| n == name)
                            .map(|li| format!("{field} = {};", local_names[li]))
                    })
            })
            .collect();
        if !stmts.is_empty() {
            store_stmts.push(format!("if ({flag}) {{ {} }}", stmts.join(" ")));
        }
    }
    let m_param = match m_name {
        Some(mn) => format!(", mon_{mn}_t* m"),
        None => String::new(),
    };
    Ok(format!(
        "static bool {prefix}_check(const rfs_sample_t* s{m_param}) {{\n    {}{}{}{}\n    {}\n    {}{}{}\n    return {body};\n}}\n",
        decls.join(" "),
        flag_decls.join(" "),
        found_decls.join(" "),
        oh_decls.join(" "),
        capture,
        out_captures.join("\n    "),
        store_stmts.join("\n    "),
        oh_bodies.join(" ")
    ))
}

/// Task 8B: the pattern fields of every establishing atom, walked in
/// [`collect_establishing`] order (pre-order, And/Or left-to-right) - index-
/// aligned with the establishing list.
fn establishing_atom_fields_all(sig: &SignalExpr) -> Vec<&[PatternField]> {
    let mut out = Vec::new();
    fn walk<'a>(e: &'a SignalExpr, out: &mut Vec<&'a [PatternField]>) {
        use crate::lang::ir::{PatternExpr, PatternVariant};
        match e {
            SignalExpr::Atom(SignalAtom::InputIs(p)) => {
                if let Some(PatternVariant::Struct { fields, .. }) = &p.variant {
                    if fields
                        .iter()
                        .any(|f| matches!(f.pattern, PatternExpr::Bind { .. }))
                    {
                        out.push(fields);
                    }
                }
            }
            SignalExpr::Atom(SignalAtom::OutputHas(p)) => {
                if let Some(PatternVariant::Struct { fields, .. }) = &p.variant {
                    if fields
                        .iter()
                        .any(|f| matches!(f.pattern, PatternExpr::Bind { .. }))
                    {
                        out.push(fields);
                    }
                }
            }
            SignalExpr::Atom(_) => {}
            SignalExpr::Not(i) => walk(i, out),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                walk(l, out);
                walk(r, out);
            }
        }
    }
    walk(sig, &mut out);
    out
}

/// Task 8B: a literal pattern field rendered as a C guard against the payload
/// prefix (`None` for wildcard/bind - no constraint).
fn literal_field_c(pat: &PatternExpr, fname: &str, pl: &str) -> Option<String> {
    match pat {
        PatternExpr::Int { value } => {
            Some(format!("{pl}.{fname} == {}", int_c_literal(*value, None)))
        }
        PatternExpr::Bool { value } => Some(format!(
            "{pl}.{fname} == {}",
            if *value { "true" } else { "false" }
        )),
        PatternExpr::EnumVariant { path } => {
            let base = c_ident(&path[0]);
            let rest = path[1..]
                .iter()
                .map(|x| c_ident(x).to_uppercase())
                .collect::<Vec<_>>()
                .join("_");
            Some(format!("{pl}.{fname} == {}_{}", base.to_uppercase(), rest))
        }
        _ => None,
    }
}

/// Task 8B: render a constraint `input_is` atom in C - every bind resolves to
/// a value captured by an earlier atom, so the atom is a pure constraint on the
/// current input (kind match + field equalities against the captured locals).
fn input_is_constraint_expr_c(
    variants: &FsmVariants,
    pattern: &EventPattern,
    ctx: &Ctx,
) -> Result<String, String> {
    let Some(PatternVariant::Struct { name, fields }) = &pattern.variant else {
        return input_match_cond_c(variants, pattern)
            .map(|c| format!("(inp && ({c}))"))
            .ok_or_else(|| "unresolvable input pattern".into());
    };
    let v = variants
        .input_variant(&pattern.group, name)
        .ok_or_else(|| "unresolvable input variant".to_string())?;
    if v.fields.len() != fields.len() {
        return Err("input pattern arity mismatch".into());
    }
    let pl = format!("inp->payload.input_{}", v.unique_name.to_lowercase());
    let mut conjs = vec![format!(
        "inp->kind == INPUT_{}",
        v.unique_name.to_uppercase()
    )];
    for (i, pf) in fields.iter().enumerate() {
        let fname = c_ident(&v.fields[i].0);
        match &pf.pattern {
            PatternExpr::Bind { name } => {
                if let Some(local) = ctx.names.get(name).cloned() {
                    conjs.push(format!("{pl}.{fname} == {local}"));
                }
                // Task 8B: a pure capture with no other reference has no local
                // - it constrains nothing (wildcard).
            }
            _ => {
                if let Some(lit) = literal_field_c(&pf.pattern, &fname, &pl) {
                    conjs.push(lit);
                }
            }
        }
    }
    Ok(format!("(inp && ({})", conjs.join(" && ")) + ")")
}

/// A Ctx carrying only the bound-name -> local mappings (for output_has
/// constraint rendering before the main ctx is built). Task 8B: carried
/// captures are mapped too - a constraint may compare against a value captured
/// in an earlier sample.
fn ctx_for_locals(
    locals_order: &[String],
    local_names: &[String],
    caps: &[(String, String)],
) -> Ctx {
    let mut ctx = Ctx::default();
    for (name, local) in locals_order.iter().zip(local_names.iter()) {
        ctx.names.insert(name.clone(), local.clone());
    }
    for (name, expr) in caps {
        ctx.names.insert(name.clone(), expr.clone());
    }
    ctx
}

/// Task 8B: per output_has atom (tree order), whether it ESTABLISHES captures
/// (first provider of a used local - renders as its matched flag) or is a
/// constraint (precomputed into __oh_<i>). The establishing index must track
/// [`collect_establishing`]'s order, so bind-bearing input atoms advance the
/// counter too.
fn output_atom_establishing(
    sig: &SignalExpr,
    first_provider: &std::collections::HashMap<String, usize>,
    locals_order: &[String],
) -> Vec<bool> {
    let mut out = Vec::new();
    fn walk(
        e: &SignalExpr,
        fp: &std::collections::HashMap<String, usize>,
        locals: &[String],
        out: &mut Vec<bool>,
        est: &mut usize,
    ) {
        use crate::lang::ir::{PatternExpr, PatternVariant};
        match e {
            SignalExpr::Atom(SignalAtom::InputIs(p)) => {
                if matches!(&p.variant, Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })))
                {
                    *est += 1;
                }
            }
            SignalExpr::Atom(SignalAtom::OutputHas(p)) => {
                let has_binds = matches!(&p.variant, Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })));
                let my_idx = *est;
                let is_est = has_binds
                    && fields_of(p).iter().any(|f| {
                        if let PatternExpr::Bind { name } = &f.pattern {
                            locals.contains(name) && fp.get(name) == Some(&my_idx)
                        } else {
                            false
                        }
                    });
                out.push(is_est);
                if has_binds {
                    *est += 1;
                }
            }
            SignalExpr::Atom(_) => {}
            SignalExpr::Not(i) => walk(i, fp, locals, out, est),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                walk(l, fp, locals, out, est);
                walk(r, fp, locals, out, est);
            }
        }
    }
    fn fields_of(p: &OutputPattern) -> &[PatternField] {
        match &p.variant {
            Some(PatternVariant::Struct { fields, .. }) => fields,
            _ => &[],
        }
    }
    let mut est = 0usize;
    walk(sig, first_provider, locals_order, &mut out, &mut est);
    out
}

/// Collect the output_has atoms of a signal in tree order (matching
/// render_fused_node_c's traversal so the __oh_<i> indices align).
fn collect_output_atoms<'a>(sig: &'a SignalExpr, out: &mut Vec<&'a OutputPattern>) {
    match sig {
        SignalExpr::Atom(SignalAtom::OutputHas(p)) => out.push(p),
        SignalExpr::Atom(_) => {}
        SignalExpr::Not(i) => collect_output_atoms(i, out),
        SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
            collect_output_atoms(l, out);
            collect_output_atoms(r, out);
        }
    }
}

/// The RFS type of a bound name (from its providing field), for Env typing.
fn expr_type_of(
    module: &Module,
    name: &str,
    provider: &std::collections::HashMap<String, (String, String, usize)>,
) -> crate::lang::validator::ExprType {
    let (g, v, pos) = &provider[name];
    // Re-locate the declared field type through the module's events or outputs
    // (task 8B: a bind may be provided by an output_has atom).
    for groups in [&module.events, &module.outputs] {
        if let Some(group) = groups.iter().find(|gr| gr.name == *g) {
            for cv in &group.variants {
                if let ConstructorVariant::Struct { name: vn, fields } = cv {
                    if vn == v && *pos < fields.len() {
                        return crate::lang::validator::type_to_expr_type(&fields[*pos].ty);
                    }
                }
            }
        }
    }
    // Fallback: bit<8> (the common case); the validator already type-checked.
    crate::lang::validator::ExprType::Bit(8)
}

/// A field's neutral C default for a fused-capture preamble (never read when the
/// providing variant did not match - it only types the declaration).
fn default_c_val(module: &Module, ty: &Type) -> String {
    match ty {
        Type::Bool => "false".to_string(),
        Type::Bit { .. } => "0".to_string(),
        Type::Enum { name } => module
            .enums
            .iter()
            .find(|e| e.name.as_str() == name.as_str())
            .and_then(|e| e.variants.first())
            .map(|v| {
                format!(
                    "{}_{}",
                    c_ident(name).to_uppercase(),
                    c_ident(v).to_uppercase()
                )
            })
            .unwrap_or_else(|| "0".to_string()),
    }
}

/// The fused-C rendering context: a running atom index so each establishing
/// `input_is` renders its own matched flag (tree order matches collect_establishing).
struct FusedCCtx {
    /// Running ESTABLISHING-atom index (bind-bearing InputIs/OutputHas atoms
    /// only - must match [`collect_establishing`]'s order).
    est_idx: usize,
    /// Index into the precomputed __oh locals (constraint output atoms only).
    out_idx: usize,
    /// Position in the ALL-output-atoms walk (parallel to `out_est`).
    out_all_idx: usize,
    /// Per output_has atom (tree order): true when ESTABLISHING (renders as
    /// its matched flag) vs constraint (precomputed into __oh_<i>).
    out_est: Vec<bool>,
    /// Establishing index -> matched flag; constraint atoms have no entry.
    flag_names: std::collections::HashMap<usize, String>,
}

/// Render one node of a bind-bearing signal inline in C, with bound names mapped
/// to their captured locals via `ctx.names`.
fn render_fused_node_c(
    module: &Module,
    variants: &FsmVariants,
    sig: &SignalExpr,
    env: &Env,
    ctx: &Ctx,
    fctx: &mut FusedCCtx,
) -> Result<String, String> {
    match sig {
        SignalExpr::Atom(SignalAtom::True) => Ok("(true)".into()),
        SignalExpr::Atom(SignalAtom::VarExpr(expr)) => {
            gen_expr_c(expr, env, ctx, module).map(|e| format!("({e})"))
        }
        SignalExpr::Atom(SignalAtom::InputIs(p)) => {
            let has_binds = matches!(&p.variant, Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })));
            if !has_binds {
                // Bind-less atom: inline the plain match condition over inp.
                let cond = input_match_cond_c(variants, p).ok_or("unresolvable input pattern")?;
                return Ok(format!("(inp && ({cond}))"));
            }
            let i = fctx.est_idx;
            fctx.est_idx += 1;
            // Task 8B: a constraint atom (its bind is provided by an earlier
            // atom) renders as field equalities against the captured locals.
            if !fctx.flag_names.contains_key(&i) {
                return input_is_constraint_expr_c(variants, p, ctx);
            }
            let flag = fctx.flag_names[&i].clone();
            // The establishing atom is its matched flag AND its literal constraints
            // on the captured locals.
            let mut conjs = vec![format!("({flag})")];
            if let Some(PatternVariant::Struct { fields, .. }) = &p.variant {
                for pf in fields {
                    match &pf.pattern {
                        PatternExpr::Int { value } => {
                            if let Some(name) = &pf.name {
                                let local = ctx.names.get(name).cloned().ok_or("missing local")?;
                                conjs.push(format!("({local} == {})", int_c_literal(*value, None)));
                            }
                        }
                        PatternExpr::Bool { value } => {
                            if let Some(name) = &pf.name {
                                let local = ctx.names.get(name).cloned().ok_or("missing local")?;
                                conjs.push(format!(
                                    "({local} == {})",
                                    if *value { "true" } else { "false" }
                                ));
                            }
                        }
                        PatternExpr::EnumVariant { path } => {
                            if let Some(name) = &pf.name {
                                let local = ctx.names.get(name).cloned().ok_or("missing local")?;
                                let base = c_ident(&path[0]);
                                let rest = path[1..]
                                    .iter()
                                    .map(|x| c_ident(x).to_uppercase())
                                    .collect::<Vec<_>>()
                                    .join("_");
                                conjs.push(format!(
                                    "({local} == {}_{})",
                                    base.to_uppercase(),
                                    rest
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(conjs.join(" && "))
        }
        SignalExpr::Atom(SignalAtom::OutputHas(_p)) => {
            // Task 8B: an ESTABLISHING output atom renders as its matched flag
            // (the capture loop performed the first-match-in-emission-order
            // capture); a constraint atom references its precomputed __oh local.
            let is_est = fctx.out_est[fctx.out_all_idx];
            fctx.out_all_idx += 1;
            if is_est {
                let i = fctx.est_idx;
                fctx.est_idx += 1;
                let flag = fctx
                    .flag_names
                    .get(&i)
                    .cloned()
                    .ok_or("establishing output atom without a flag")?;
                return Ok(format!("({flag})"));
            }
            let i = fctx.out_idx;
            fctx.out_idx += 1;
            Ok(format!("(__oh_{i})"))
        }
        SignalExpr::Not(i) => Ok(format!(
            "(!({}))",
            render_fused_node_c(module, variants, i, env, ctx, fctx)?
        )),
        SignalExpr::And(l, r) => Ok(format!(
            "({}) && ({})",
            render_fused_node_c(module, variants, l, env, ctx, fctx)?,
            render_fused_node_c(module, variants, r, env, ctx, fctx)?
        )),
        SignalExpr::Or(l, r) => Ok(format!(
            "({}) || ({})",
            render_fused_node_c(module, variants, l, env, ctx, fctx)?,
            render_fused_node_c(module, variants, r, env, ctx, fctx)?
        )),
    }
}

/// Render an output_has pattern's body inline in C with bound-name constraints as
/// field equalities against the captured locals (task 5B).
fn render_output_has_fused_c(
    variants: &FsmVariants,
    pattern: &OutputPattern,
    ctx: &Ctx,
) -> Result<String, String> {
    let Some(PatternVariant::Struct { name, fields }) = &pattern.variant else {
        return Err("fused output_has requires a struct pattern".into());
    };
    let v = variants
        .output_variant(&pattern.group, name)
        .ok_or("unresolvable output variant")?;
    if v.fields.len() != fields.len() {
        return Err("output pattern arity mismatch".into());
    }
    let pl = format!("o->payload.output_{}", v.unique_name.to_lowercase());
    let mut guards = vec![format!(
        "o->kind == OUTPUT_{}",
        v.unique_name.to_uppercase()
    )];
    for (i, pf) in fields.iter().enumerate() {
        let fname = c_ident(&v.fields[i].0);
        match &pf.pattern {
            PatternExpr::Int { value } => guards.push(format!(
                "{}.{} == {}",
                pl,
                fname,
                int_c_literal(*value, None)
            )),
            PatternExpr::Bool { value } => guards.push(format!(
                "{}.{} == {}",
                pl,
                fname,
                if *value { "true" } else { "false" }
            )),
            PatternExpr::EnumVariant { path } => {
                let base = c_ident(&path[0]);
                let rest = path[1..]
                    .iter()
                    .map(|x| c_ident(x).to_uppercase())
                    .collect::<Vec<_>>()
                    .join("_");
                guards.push(format!(
                    "{}.{} == {}_{}",
                    pl,
                    fname,
                    base.to_uppercase(),
                    rest
                ));
            }
            // Task 5B: a bound-name constraint - the field equals the captured local.
            PatternExpr::Bind { name } => {
                if let Some(local) = ctx.names.get(name).cloned() {
                    guards.push(format!("{}.{} == {}", pl, fname, local));
                }
                // Task 8B: a pure capture with no other reference has no local
                // - it constrains nothing (wildcard).
            }
            _ => {}
        }
    }
    Ok(guards.join(" && "))
}

/// Helper: does the sample input match this pattern? (`NULL` input - sample 0
/// - never matches.) Emits a `static inline bool {prefix}_in_<idx>` function.
pub(crate) fn input_is_sample_helper_c(
    prefix: &str,
    idx: usize,
    pattern: &EventPattern,
    variants: &FsmVariants,
) -> Option<String> {
    let cond = input_match_cond_c(variants, pattern)?;
    Some(format!(
        "static inline bool {prefix}_in_{idx}(const rfs_sample_t* s) {{ if (!s->input) return false; const input_t* inp = s->input; return {cond}; }}\n"
    ))
}

/// Helper: does the sample contain an output matching this pattern? Emits a
/// `static inline bool {prefix}_out_<idx>` function.
pub(crate) fn output_has_sample_helper_c(
    prefix: &str,
    idx: usize,
    pattern: &OutputPattern,
    variants: &FsmVariants,
) -> Option<String> {
    let cond = output_match_cond_c(variants, pattern)?;
    Some(format!(
        "static inline bool {prefix}_out_{idx}(const rfs_sample_t* s) {{ for (int i = 0; i < s->n_outputs; i++) {{ const output_t* o = &s->outputs[i]; if ({cond}) return true; }} return false; }}\n"
    ))
}

/// C condition for an input matching a pattern (over `inp`).
pub(crate) fn input_match_cond_c(variants: &FsmVariants, pattern: &EventPattern) -> Option<String> {
    match &pattern.variant {
        None => {
            let variants: Vec<&VariantInfo> = variants
                .inputs
                .iter()
                .filter(|v| v.group == pattern.group)
                .collect();
            if variants.is_empty() {
                return None;
            }
            let arms: Vec<String> = variants
                .iter()
                .map(|v| format!("inp->kind == INPUT_{}", v.unique_name.to_uppercase()))
                .collect();
            Some(arms.join(" || "))
        }
        Some(PatternVariant::Unit { name }) => {
            let v = variants.input_variant(&pattern.group, name)?;
            if !v.fields.is_empty() {
                return None;
            }
            Some(format!(
                "inp->kind == INPUT_{}",
                v.unique_name.to_uppercase()
            ))
        }
        Some(PatternVariant::Struct { name, fields }) => {
            let v = variants.input_variant(&pattern.group, name)?;
            if v.fields.len() != fields.len() {
                return None;
            }
            let pl = format!("inp->payload.input_{}", v.unique_name.to_lowercase());
            let mut guards: Vec<String> = vec![format!(
                "inp->kind == INPUT_{}",
                v.unique_name.to_uppercase()
            )];
            for (i, pf) in fields.iter().enumerate() {
                let fname = c_ident(&v.fields[i].0);
                match &pf.pattern {
                    PatternExpr::Int { value } => guards.push(format!(
                        "{}.{} == {}",
                        pl,
                        fname,
                        int_c_literal(*value, None)
                    )),
                    PatternExpr::Bool { value } => guards.push(format!(
                        "{}.{} == {}",
                        pl,
                        fname,
                        if *value { "true" } else { "false" }
                    )),
                    PatternExpr::EnumVariant { path } => {
                        let base = c_ident(&path[0]);
                        let rest = path[1..]
                            .iter()
                            .map(|x| c_ident(x).to_uppercase())
                            .collect::<Vec<_>>()
                            .join("_");
                        guards.push(format!(
                            "{}.{} == {}_{}",
                            pl,
                            fname,
                            base.to_uppercase(),
                            rest
                        ));
                    }
                    _ => {} // wildcard / bind: no constraint
                }
            }
            Some(guards.join(" && "))
        }
    }
}

/// C condition for an output matching a pattern (over `o`).
pub(crate) fn output_match_cond_c(
    variants: &FsmVariants,
    pattern: &OutputPattern,
) -> Option<String> {
    match &pattern.variant {
        None => {
            let variants: Vec<&VariantInfo> = variants
                .outputs
                .iter()
                .filter(|v| v.group == pattern.group)
                .collect();
            if variants.is_empty() {
                return None;
            }
            let arms: Vec<String> = variants
                .iter()
                .map(|v| format!("o->kind == OUTPUT_{}", v.unique_name.to_uppercase()))
                .collect();
            Some(arms.join(" || "))
        }
        Some(PatternVariant::Unit { name }) => {
            let v = variants.output_variant(&pattern.group, name)?;
            if !v.fields.is_empty() {
                return None;
            }
            Some(format!(
                "o->kind == OUTPUT_{}",
                v.unique_name.to_uppercase()
            ))
        }
        Some(PatternVariant::Struct { name, fields }) => {
            let v = variants.output_variant(&pattern.group, name)?;
            if v.fields.len() != fields.len() {
                return None;
            }
            let pl = format!("o->payload.output_{}", v.unique_name.to_lowercase());
            let mut guards: Vec<String> = vec![format!(
                "o->kind == OUTPUT_{}",
                v.unique_name.to_uppercase()
            )];
            for (i, pf) in fields.iter().enumerate() {
                let fname = c_ident(&v.fields[i].0);
                match &pf.pattern {
                    PatternExpr::Int { value } => guards.push(format!(
                        "{}.{} == {}",
                        pl,
                        fname,
                        int_c_literal(*value, None)
                    )),
                    PatternExpr::Bool { value } => guards.push(format!(
                        "{}.{} == {}",
                        pl,
                        fname,
                        if *value { "true" } else { "false" }
                    )),
                    PatternExpr::EnumVariant { path } => {
                        let base = c_ident(&path[0]);
                        let rest = path[1..]
                            .iter()
                            .map(|x| c_ident(x).to_uppercase())
                            .collect::<Vec<_>>()
                            .join("_");
                        guards.push(format!(
                            "{}.{} == {}_{}",
                            pl,
                            fname,
                            base.to_uppercase(),
                            rest
                        ));
                    }
                    _ => {}
                }
            }
            Some(guards.join(" && "))
        }
    }
}

impl<'a> Gen<'a> {
    fn new(
        module: &'a Module,
        options: &'a BackendOptions,
        prop_mode: PropertyMonitorMode,
        warnings: &mut Vec<String>,
    ) -> Result<Self, Vec<String>> {
        // Reject unsupported bit widths up front (decision D8).
        let mut bad = Vec::new();
        let mut check_ty = |ty: &Type| match ty {
            Type::Bit { width } => {
                if !matches!(width, 0..=8 | 16 | 32 | 64) {
                    bad.push(format!("bit<{}>", width));
                }
            }
            _ => {}
        };
        for v in &module.vars {
            check_ty(&v.ty);
        }
        for g in module.events.iter().chain(module.outputs.iter()) {
            for v in &g.variants {
                if let ConstructorVariant::Struct { fields, .. } = v {
                    for f in fields {
                        check_ty(&f.ty);
                    }
                }
            }
        }
        if !bad.is_empty() {
            return Err(vec![format!(
                "C backend supports bit widths 8/16/32/64; unsupported: {}",
                bad.join(", ")
            )]);
        }

        let mut g = Gen {
            module,
            options,
            variants: fsm::build_variants(module),
            prop_mode,
            assume_plans: Vec::new(),
            prop_plans: Vec::new(),
            property_names: Vec::new(),
            active_assumes: Vec::new(),
            code: String::new(),
            line1: String::new(),
            header: String::new(),
            source: String::new(),
        };
        g.compile_monitors(warnings);
        g.emit_header();
        g.emit_types();
        g.emit_monitors().map_err(|e| vec![e])?;
        g.emit_fsm_impl().map_err(|e| vec![e])?;
        Ok(g)
    }

    /// Route a piece of emitted C into the legacy single `code` buffer (always,
    /// in emission order - the byte-identity anchor) and into the header/source
    /// split buffers per `piece`. Line-1 is stored separately (not routed here)
    /// so each assembled file can start with its own copy.
    fn emit(&mut self, piece: Piece, text: &str) {
        self.code.push_str(text);
        match piece {
            Piece::Header => self.header.push_str(text),
            Piece::Source => self.source.push_str(text),
        }
    }

    /// Whether property-monitor machinery is emitted at all (D-P3-6).
    fn has_prop(&self) -> bool {
        self.prop_mode != PropertyMonitorMode::Off
    }

    /// Wrap a chunk of generated C in the property-monitor guard. In Gated
    /// mode the code sits behind `#ifdef RFS_PROPERTY_MONITORS` (enabled by
    /// the `--with-property-monitors` header define or `-D` on the command
    /// line); Always/Off emit it bare.
    fn prop_wrap(&self, code: &str) -> String {
        match self.prop_mode {
            PropertyMonitorMode::Gated => {
                // The directive lines must stand alone: start on a fresh line
                // (call sites may be mid-line) and end one before the next.
                format!("\n#ifdef RFS_PROPERTY_MONITORS\n{code}\n#endif\n")
            }
            _ => code.to_string(),
        }
    }

    /// Property-monitor-only generated C: present in Gated (behind the
    /// `#ifdef`) and Always modes, absent in Off.
    fn prop_emit(&self, code: &str) -> String {
        if self.has_prop() {
            self.prop_wrap(code)
        } else {
            String::new()
        }
    }

    fn emit_header(&mut self) {
        // Line 1 is the v1.0 unified artifact header (Phase 6, D-P6-3): same
        // text as the Rust backend's line 1 (`//` is a valid C comment), so
        // artifacts are recognizable and drift is detectable in both. Each
        // split file carries its own copy, so it is stored separately and
        // written to the legacy single buffer only (the header/source bodies
        // are assembled around it at generation time).
        self.line1 = format!(
            "// Generated by RFS v{} | spec sha256:{} | module {}\n",
            env!("CARGO_PKG_VERSION"),
            self.options.spec_hash,
            self.module.name
        );
        self.code.push_str(&self.line1);
        // The std includes the TYPE definitions need go to the header; the
        // implementation needs (stdio/stdlib) go to the source. The legacy
        // single file keeps all five, in this order.
        self.emit(
            Piece::Header,
            "#include <stdint.h>\n#include <stdbool.h>\n#include <string.h>\n",
        );
        self.emit(Piece::Source, "#include <stdio.h>\n#include <stdlib.h>\n");
        // The C backend emits a shared helper API (trace helpers, debug
        // printers, monitor constructors) of which any single generated program
        // uses only a subset. A strict -Wall compiler flags the unused ones with
        // -Wunused-function: clang always does, gcc is lenient on `static inline`.
        // Under nix the C toolchain may be clang (the resolver honours CC), so the
        // "generated C compiles warning-free" invariant would otherwise trip. The
        // dead helpers are intentional API surface, not a codegen bug, so suppress
        // exactly that category - every other -Wall diagnostic (unused vars,
        // sign-compare, set-but-unused) still fires and is caught. `__GNUC__` is
        // defined by both gcc and clang; the guard keeps non-GNU compilers quiet.
        // The pragma suppresses -Wunused-function for the shared static helper
        // API; it must stay with the IMPLEMENTATION file (where the statics
        // live), not the header.
        self.emit(
            Piece::Source,
            "// Shared helper API: a given program uses only a subset of these, so\n\
             // -Wunused-function on the rest is expected, not a codegen defect.\n\
             #ifdef __GNUC__\n\
             #pragma GCC diagnostic ignored \"-Wunused-function\"\n\
             #endif\n",
        );
        // --no-std (Phase 5 task 9): accepted for CLI symmetry with the Rust
        // backend; plain C is already dependency-free, so it is a no-op here.
        if self.options.no_std {
            self.emit(
                Piece::Source,
                "// --no-std accepted: the C backend is already dependency-free; the flag has no effect on this output.\n",
            );
        }
        // The spec-version and property-monitor defines are consumed by
        // header users (and gate header declarations), so they live in the
        // header.
        if let Some(v) = &self.module.version {
            self.emit(
                Piece::Header,
                &format!("#define RFS_SPEC_VERSION \"{}\"\n", v),
            );
        }
        // --with-property-monitors (D-P3-6): enable the #ifdef-guarded
        // property-monitor code in this translation unit.
        if self.prop_mode == PropertyMonitorMode::Gated {
            self.emit(Piece::Header, "#define RFS_PROPERTY_MONITORS 1\n");
        }
    }

    fn emit_types(&mut self) {
        let m = self.module;
        // Every piece is routed through exactly one `emit` call: the legacy
        // single `code` buffer receives it in emission order (byte-identity
        // anchor), and the header/source split buffers receive it per kind.
        // Non-State enums first (vars/fields may reference them) - pure types.
        for e in &m.enums {
            if e.name == "State" {
                continue;
            }
            let et = format!("{}_t", c_ident(&e.name));
            self.emit(Piece::Header, "typedef enum {\n");
            for (i, v) in e.variants.iter().enumerate() {
                let sep = if i + 1 < e.variants.len() { "," } else { "" };
                self.emit(
                    Piece::Header,
                    &format!(
                        "    {}_{}{}\n",
                        c_ident(&e.name).to_uppercase(),
                        c_ident(v).to_uppercase(),
                        sep
                    ),
                );
            }
            self.emit(Piece::Header, &format!("}} {};\n", et));
        }
        // State enum.
        if let Some(se) = m.enums.iter().find(|e| e.name == "State") {
            self.emit(Piece::Header, "typedef enum {\n");
            for (i, v) in se.variants.iter().enumerate() {
                let sep = if i + 1 < se.variants.len() { "," } else { "" };
                self.emit(
                    Piece::Header,
                    &format!("    STATE_{}{}\n", c_ident(v).to_uppercase(), sep),
                );
            }
            self.emit(Piece::Header, "} state_t;\n");
        } else {
            self.emit(
                Piece::Header,
                "typedef int state_t; // no State enum declared\n",
            );
        }

        // Vars struct.
        if m.vars.is_empty() {
            self.emit(Piece::Header, "typedef struct { int _unused; } vars_t;\n");
        } else {
            self.emit(Piece::Header, "typedef struct {\n");
            for v in &m.vars {
                let ty = c_type(&v.ty).unwrap_or_else(|_| "uint64_t".into());
                self.emit(
                    Piece::Header,
                    &format!("    {} {};\n", ty, c_ident(&v.name)),
                );
            }
            self.emit(Piece::Header, "} vars_t;\n");
        }

        // Input/output payloads + tagged unions (clone to avoid borrow clash).
        // emit_tagged routes its (pure-type) output to the header.
        let inputs = self.variants.inputs.clone();
        let outputs = self.variants.outputs.clone();
        self.emit_tagged("input", &inputs);
        self.emit_tagged("output", &outputs);

        let max_outputs = m
            .transitions
            .iter()
            .map(|t| t.emits.len())
            .chain(m.on_error.iter().map(|o| o.emits.len()))
            .max()
            .unwrap_or(0)
            .max(1);
        self.emit(
            Piece::Header,
            &format!("#define MAX_OUTPUTS {}\n", max_outputs),
        );

        // Trace types.
        self.emit(
            Piece::Header,
            "typedef struct { input_t input; output_t outputs[MAX_OUTPUTS]; int n_outputs; state_t from; state_t to; vars_t vars; } trace_step_t;\n\
             typedef struct { state_t initial_state; vars_t initial_vars; trace_step_t* steps; int len; int cap; } rfs_trace_t;\n",
        );

        // Status / policies / handler (mirrors the Rust StepError + AssumptionHandler).
        // The types route to the header; the two static helpers route to the
        // source. The legacy single file keeps all six in this exact order.
        self.emit(
            Piece::Header,
            "typedef enum { RFS_OK, RFS_UNEXPECTED_EVENT, RFS_ASSUMPTION_VIOLATION, RFS_PROPERTY_VIOLATION } rfs_status_t;\n",
        );
        self.emit(
            Piece::Header,
            "typedef struct { rfs_status_t status; output_t outputs[MAX_OUTPUTS]; int n_outputs; char assume_label[64]; char prop_label[64]; int prop_step; int prop_trigger_step; } step_result_t;\n",
        );
        self.emit(
            Piece::Source,
            "static inline step_result_t rfs_make_result(rfs_status_t status) { step_result_t r; memset(&r, 0, sizeof(r)); r.status = status; return r; }\n",
        );
        self.emit(
            Piece::Header,
            "typedef enum { RFS_CONTINUE, RFS_STOP, RFS_PANIC } rfs_policy_t;\n",
        );
        self.emit(
            Piece::Header,
            "typedef rfs_policy_t (*rfs_assumption_handler)(void* user_data, const char* label);\n",
        );
        self.emit(
            Piece::Source,
            "static rfs_policy_t rfs_panic_handler(void* user_data, const char* label) { (void)user_data; fprintf(stderr, \"RFS assumption violated: %s\\n\", label); abort(); }\n",
        );

        // Trace helpers (all static -> source).
        self.emit(
            Piece::Source,
            "static inline state_t trace_state(const rfs_trace_t* t, int pos) { return pos == 0 ? t->initial_state : t->steps[pos - 1].to; }\n",
        );
        // Phase 14 task 3: `trace_vars` is part of the engine-facing API the
        // separately compiled model checker links against, so it is external
        // (declared in the header) rather than a source-local static.
        self.emit(
            Piece::Source,
            "vars_t trace_vars(const rfs_trace_t* t, int pos) { return pos == 0 ? t->initial_vars : t->steps[pos - 1].vars; }\n",
        );
        self.emit(
            Piece::Source,
            "static void trace_push(rfs_trace_t* t, const trace_step_t* s) { if (t->len == t->cap) { t->cap = t->cap == 0 ? 8 : t->cap * 2; t->steps = (trace_step_t*)realloc(t->steps, (size_t)t->cap * sizeof(trace_step_t)); } t->steps[t->len++] = *s; }\n",
        );
    }

    /// Emit a tagged-union type for inputs or outputs: payload structs, kind
    /// enum, and the union wrapper.
    fn emit_tagged(&mut self, kw: &str, variants: &[VariantInfo]) {
        // A tagged union is pure type surface (payload structs, kind enum,
        // union wrapper) - it routes wholly to the header.
        let mut out = String::new();
        let _ = writeln!(out, "// {} constructors", kw);
        for v in variants {
            if !v.fields.is_empty() {
                let _ = writeln!(out, "typedef struct {{");
                for (fname, fty) in &v.fields {
                    let ty = c_type(fty).unwrap_or_else(|_| "uint64_t".into());
                    let _ = writeln!(out, "    {} {};", ty, c_ident(fname));
                }
                let _ = writeln!(out, "}} {}_{}_payload_t;", kw, v.unique_name.to_lowercase());
            }
        }
        if variants.is_empty() {
            let _ = writeln!(
                out,
                "typedef enum {{ {}_NONE }} {}_kind_t;",
                kw.to_uppercase(),
                kw
            );
            let _ = writeln!(
                out,
                "typedef struct {{ int kind; union {{ int _none; }} payload; }} {}_t;",
                kw
            );
            self.emit(Piece::Header, &out);
            return;
        }
        let _ = writeln!(out, "typedef enum {{");
        for (i, v) in variants.iter().enumerate() {
            let sep = if i + 1 < variants.len() { "," } else { "" };
            let _ = writeln!(
                out,
                "    {}_{}{}",
                kw.to_uppercase(),
                v.unique_name.to_uppercase(),
                sep
            );
        }
        let _ = writeln!(out, "}} {}_kind_t;", kw);
        let _ = writeln!(out, "typedef struct {{ int kind; union {{");
        for v in variants {
            if v.fields.is_empty() {
                let _ = writeln!(out, "        int {}_{};", kw, v.unique_name.to_lowercase());
            } else {
                let _ = writeln!(
                    out,
                    "        {}_{}_payload_t {}_{};",
                    kw,
                    v.unique_name.to_lowercase(),
                    kw,
                    v.unique_name.to_lowercase()
                );
            }
        }
        let _ = writeln!(out, "    }} payload; }} {}_t;", kw);
        self.emit(Piece::Header, &out);
    }
}

// ---------------------------------------------------------------------------
// Expression lowering (C)
// ---------------------------------------------------------------------------

/// Name context for expression lowering.
#[derive(Default)]
struct Ctx {
    names: std::collections::HashMap<String, String>,
    state_variants: std::collections::HashSet<String>,
    /// Task 8C: previous-sample accessors for value_at(prev, ...) - the
    /// generated Sample carries prev_vars / prev_state (NULL at sample 0).
    prev_names: Option<std::collections::HashMap<String, String>>,
    /// Task 8D: trigger-sample snapshot accessors for value_at(trigger, ...)
    /// (`m->n{id}_trig_{name}` / `m->n{id}_trig_state`). None outside a
    /// trigger-designated expression.
    trig_names: Option<std::collections::HashMap<String, String>>,
    /// Task 8D: pre-trigger snapshot accessors for value_at(trigger_prev, ...).
    trig_prev_names: Option<std::collections::HashMap<String, String>>,
}

/// True iff `ident` occurs in `s` as a whole C identifier (word boundaries).
fn c_contains_ident(s: &str, ident: &str) -> bool {
    let b = s.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = s[start..].find(ident) {
        let p = start + rel;
        let after = p + ident.len();
        let before_ok = p == 0 || !(b[p - 1].is_ascii_alphanumeric() || b[p - 1] == b'_');
        let after_ok = after >= b.len() || !(b[after].is_ascii_alphanumeric() || b[after] == b'_');
        if before_ok && after_ok {
            return true;
        }
        start = p + 1;
    }
    false
}

/// If `s` is exactly one fully-parenthesized expression - a leading `(` whose
/// matching close is the final character - return the inner text; otherwise
/// return `s` unchanged. Used to drop the redundant outer parens that
/// `gen_expr_c` adds around a binary op before it is wrapped again by an
/// `if (...)`: without this, a single-equality guard renders as
/// `if ((c == COLOR_GREEN))`, which clang's -Wparentheses-equality (part of
/// -Wall) flags as "extraneous parentheses" while gcc stays silent. Unwrapping
/// one layer is always safe: the `if`-parens remain, and a bare identifier guard
/// (no outer parens) passes through untouched.
fn strip_redundant_outer_parens(s: &str) -> String {
    let b = s.as_bytes();
    if b.first() != Some(&b'(') || b.last() != Some(&b')') {
        return s.to_string();
    }
    let mut depth = 0i32;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    // The opening paren closes before the end: not a single
                    // wrapping pair (e.g. "(a) + (b)") - leave it alone.
                    if i != b.len() - 1 {
                        return s.to_string();
                    }
                    break;
                }
            }
            _ => {}
        }
    }
    s[1..b.len() - 1].to_string()
}

fn gen_expr_c(e: &Expr, env: &Env, ctx: &Ctx, module: &Module) -> Result<String, String> {
    // Phase 15 task 2a: fold tautological/contradictory boolean forms before
    // rendering - the shared simplify_expr keeps generated C warning-free under
    // clang's -Wtautological-overlap-compare and in parity with the Rust
    // backend (which applies the same fold at its gen_expr entry).
    let e = &crate::lang::ir::simplify_expr(e);
    let ty = validator::type_expr(e, env, &mut Vec::new())?;
    // Task 3L: fold constant subexpressions to bare literals. A const-const
    // comparison folds to a boolean literal (signed full precision); any other
    // maximal constant subtree folds to its exact decimal value - the parent
    // masks it to the context width (two's complement for negatives).
    if matches!(
        e,
        Expr::Binary {
            op: BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge,
            ..
        }
    ) {
        if let Expr::Binary { op, left, right } = e {
            if is_const_expr(left) && is_const_expr(right) {
                let a = fold_const(left)?;
                let b = fold_const(right)?;
                let c = match op {
                    BinOp::Eq => a == b,
                    BinOp::NotEq => a != b,
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    _ => a >= b,
                };
                return Ok(if c { "true".into() } else { "false".into() });
            }
        }
    }
    if !matches!(e, Expr::Int { .. }) && is_const_expr(e) {
        return Ok(fold_const(e)?.to_string());
    }
    let width = match &ty {
        ExprType::Bit(w) => Some(*w),
        _ => None,
    };
    let ctype = |t: &ExprType| -> String {
        match t {
            ExprType::Bool => "bool".into(),
            ExprType::Bit(w) => crate::codegen::backends::c::bit_c_type(*w)
                .unwrap_or("uint64_t")
                .into(),
            ExprType::IntLit => "uint64_t".into(),
            ExprType::Enum(name) => format!("{}_t", c_ident(name)),
        }
    };
    match e {
        // Explicit conversion cast (task 3L): zero-extension or high-bit
        // truncation to `width` bits - the mask handles both, mirroring Rust.
        Expr::Cast { width: w, expr } => {
            let inner = gen_expr_c(expr, env, ctx, module)?;
            Ok(format!(
                "({})((((uint64_t)({})) & ({})))",
                crate::codegen::backends::c::bit_c_type(*w).unwrap_or("uint64_t"),
                inner,
                mask_c_expr(*w)
            ))
        }
        // Task 8C: sample-designated evaluation. `now` is the bare expression;
        // `prev` renders the inner against the previous sample's valuation
        // (the generated Sample carries prev_vars / prev_state). `trigger` /
        // `trigger_prev` are task 8D.
        Expr::ValueAt { time, inner } => match time {
            ValueAtTime::Now => gen_expr_c(inner, env, ctx, module),
            ValueAtTime::Prev => {
                let pctx = Ctx {
                    names: ctx
                        .prev_names
                        .clone()
                        .ok_or("value_at(prev) rendered without prev accessors")?,
                    state_variants: ctx.state_variants.clone(),
                    prev_names: None, // no nesting (validator rejects it)
                    trig_names: None,
                    trig_prev_names: None,
                };
                gen_expr_c(inner, env, &pctx, module)
            }
            // Task 8D: trigger / trigger_prev resolve against the enclosing
            // obligation's snapshot fields (the provider is fixed at codegen
            // time - the expression reads them through `m` at run time).
            ValueAtTime::Trigger => {
                let pctx = Ctx {
                    names: ctx
                        .trig_names
                        .clone()
                        .ok_or("value_at(trigger) rendered without trigger accessors")?,
                    state_variants: ctx.state_variants.clone(),
                    prev_names: None,
                    trig_names: None,
                    trig_prev_names: None,
                };
                gen_expr_c(inner, env, &pctx, module)
            }
            ValueAtTime::TriggerPrev => {
                let pctx = Ctx {
                    names: ctx
                        .trig_prev_names
                        .clone()
                        .ok_or("value_at(trigger_prev) rendered without pre-trigger accessors")?,
                    state_variants: ctx.state_variants.clone(),
                    prev_names: None,
                    trig_names: None,
                    trig_prev_names: None,
                };
                gen_expr_c(inner, env, &pctx, module)
            }
        },
        Expr::Int { value } => Ok(int_c_literal(*value, width)),
        Expr::Bool { value } => Ok(if *value {
            "true".into()
        } else {
            "false".into()
        }),
        Expr::Path { path } => {
            if path.len() == 1 {
                let name = &path[0];
                if let Some(expr) = ctx.names.get(name) {
                    return Ok(expr.clone());
                }
                if ctx.state_variants.contains(name) {
                    return Ok(format!("STATE_{}", c_ident(name).to_uppercase()));
                }
                Err(format!("unknown identifier {}", name))
            } else {
                // Enum variant path: EnumName_VARIANTNAME
                let base = c_ident(&path[0]);
                let rest = path[1..]
                    .iter()
                    .map(|x| c_ident(x).to_uppercase())
                    .collect::<Vec<_>>()
                    .join("_");
                Ok(format!("{}_{}", base.to_uppercase(), rest))
            }
        }
        Expr::Unary { op, expr } => {
            let inner = gen_expr_c(expr, env, ctx, module)?;
            match op {
                UnaryOp::Not => Ok(format!("(!({}))", inner)),
                UnaryOp::BitNot => Ok(format!("(({})((~({}))))", ctype(&ty), inner)),
                UnaryOp::Neg => Ok(format!("(({})(0ULL - ({})))", ctype(&ty), inner)),
            }
        }
        Expr::Binary { op, left, right } => {
            let l = gen_expr_c(left, env, ctx, module)?;
            let r = gen_expr_c(right, env, ctx, module)?;
            match op {
                BinOp::Plus | BinOp::Minus | BinOp::Star => {
                    let sym = match op {
                        BinOp::Plus => "+",
                        BinOp::Minus => "-",
                        _ => "*",
                    };
                    // Phase 6 task 2a: multiplication computes in a
                    // uint64_t-wide intermediate so bit<16> products above
                    // INT_MAX are not signed overflow (UB); the low w bits are
                    // exactly RFS's modular result. `+`/`-` stay as-is (no
                    // overflow possible after promotion for width <= 16;
                    // unsigned wrap is defined for 32/64) - minimal byte churn.
                    let body = match (op, width) {
                        (BinOp::Star, Some(_)) => {
                            format!("((uint64_t)({}) * (uint64_t)({}))", l, r)
                        }
                        _ => format!("({}) {} ({})", l, sym, r),
                    };
                    if let Some(w) = width {
                        // bit<N> arithmetic is modular at N bits (parity with
                        // the Rust backend's wrapping ops): C types are wider
                        // than sub-byte RFS widths, so mask after the cast.
                        Ok(format!(
                            "({})(({}) & ({}))",
                            ctype(&ty),
                            body,
                            mask_c_expr(w)
                        ))
                    } else {
                        Ok(format!("({})", body))
                    }
                }
                BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let sym = match op {
                        BinOp::Eq => "==",
                        BinOp::NotEq => "!=",
                        BinOp::Lt => "<",
                        BinOp::Le => "<=",
                        BinOp::Gt => ">",
                        _ => ">=",
                    };
                    Ok(format!("({} {} {})", l, sym, r))
                }
                BinOp::LogicAnd | BinOp::LogicOr => {
                    let sym = if matches!(op, BinOp::LogicAnd) {
                        "&&"
                    } else {
                        "||"
                    };
                    Ok(format!("({} {} {})", l, sym, r))
                }
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                    let sym = match op {
                        BinOp::BitAnd => "&",
                        BinOp::BitOr => "|",
                        _ => "^",
                    };
                    let body = format!("({}) {} ({})", l, sym, r);
                    if width.is_some() {
                        Ok(format!(
                            "({})(({}) & ({}))",
                            ctype(&ty),
                            body,
                            mask_c_expr(width.unwrap())
                        ))
                    } else {
                        Ok(format!("({})", body))
                    }
                }
                BinOp::ShiftLeft | BinOp::ShiftRight => {
                    let sym = if matches!(op, BinOp::ShiftLeft) {
                        "<<"
                    } else {
                        ">>"
                    };
                    match width {
                        Some(w) => {
                            // Phase 6 task 2a: RFS shifts are (l op r) mod 2^w
                            // with `amount >= w -> 0` (docs/SEMANTICS.md
                            // section 2.2). The old rendering `(l) op
                            // (uint64_t)(r)` relied on C integer promotion and
                            // was UNDEFINED when the variable amount reached
                            // the promoted LHS width (>= 32 for bit<8..32>,
                            // >= 64 for bit<64>) - e.g. gcc wraps the count
                            // mod 32, diverging from Rust. The operands are
                            // widened to uint64_t (wide enough for every
                            // C-legal width 8/16/32/64) and a runtime guard
                            // implements `amount >= w -> 0`; one uniform form
                            // for literal and variable amounts, matching the
                            // Rust backend's `if amount >= width { 0 } else
                            // { ... }`.
                            Ok(format!(
                                "({})((((uint64_t)({})) < {} ? ((uint64_t)({}) {} (uint64_t)({})) : ((uint64_t)0)) & ({}))",
                                ctype(&ty),
                                r,
                                w,
                                l,
                                sym,
                                r,
                                mask_c_expr(w)
                            ))
                        }
                        None => Ok(format!("({} {} (uint64_t)({}))", l, sym, r)),
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Formula translation (C) - same translated safety subset as the Rust backend
// ---------------------------------------------------------------------------

impl<'a> Gen<'a> {
    // ------------------------------------------------------------------
    // Online monitors (Phase 3): rendered from the shared MonitorPlan
    // (`crate::codegen::monitor`) with identical semantics to the Rust backend.
    // ------------------------------------------------------------------

    /// Compile all property/assumption formulas into monitor plans. Formulas
    /// outside the monitor subset (R1-R4) are skipped with a warning - the
    /// same text in every backend (D-P3-5).
    fn compile_monitors(&mut self, warnings: &mut Vec<String>) {
        for p in &self.module.properties {
            match monitor::compile_formula(&p.name, false, &p.formula) {
                Ok(plan) => {
                    self.property_names.push(p.name.clone());
                    self.prop_plans.push(plan);
                }
                Err(_) => warnings.push(format!(
                    "property '{}' is outside the monitor subset; skipped",
                    p.name
                )),
            }
        }
        for a in &self.module.assumptions {
            let selected = matches!(self.options.assumptions, codegen::AssumptionSelection::All)
                || matches!(&self.options.assumptions, codegen::AssumptionSelection::Labels(l) if l.iter().any(|x| x == &a.name));
            if !selected {
                continue;
            }
            match monitor::compile_formula(&a.name, true, &a.formula) {
                Ok(plan) => {
                    self.active_assumes.push(a.name.clone());
                    self.assume_plans.push(plan);
                }
                Err(_) => warnings.push(format!(
                    "assume '{}' is outside the monitor subset; skipped",
                    a.name
                )),
            }
        }
    }

    fn emit_monitors(&mut self) -> Result<(), String> {
        // One sample of the trace - the unit the online monitors evaluate.
        // `input` is NULL for sample 0 (the initial configuration, so
        // `input_is` is false there). Pure type -> header.
        self.emit(
            Piece::Header,
            // Task 8C: prev_state/prev_vars carry the previous sample's
            // valuation (saturating to the initial config at sample 0 -
            // prev-bearing universal checks skip sample 0 via their idx>=1 guard).
            "typedef struct { const input_t* input; const output_t* outputs; int n_outputs; state_t from_state; state_t to_state; vars_t vars; state_t prev_state; vars_t prev_vars; } rfs_sample_t;\n",
        );
        // Per-label assumption monitors (declaration order). Each renderer
        // returns (code, types, fns); the three buffers get their parts.
        for plan in &self.assume_plans {
            let (code_part, types_part, fns_part) = self.render_monitor(plan)?;
            self.code.push_str(&code_part);
            self.header.push_str(&types_part);
            self.source.push_str(&fns_part);
        }
        // Property-monitor machinery: violation record type, per-label
        // structs, and the aggregate - gated together in Gated mode so a
        // build without the debug switch carries nothing (D-P3-6). The
        // #ifdef wrap applies to each buffer's part independently.
        if self.has_prop() {
            let violation = "/// A property violation confirmed by the online monitors. `step` is the\n/// sample where the failure was confirmed; `trigger_step` is the sample that\n/// started the failing obligation (-1 for plain per-sample checks).\ntypedef struct { const char* label; int step; int trigger_step; } rfs_property_violation_t;\n";
            let mut prop_code = violation.to_string();
            let mut prop_types = violation.to_string();
            let mut prop_fns = String::new();
            for plan in &self.prop_plans {
                let (code_part, types_part, fns_part) = self.render_monitor(plan)?;
                prop_code.push_str(&code_part);
                prop_types.push_str(&types_part);
                prop_fns.push_str(&fns_part);
            }
            let (agg_code, agg_types, agg_fns) = self.render_prop_monitors();
            prop_code.push_str(&agg_code);
            prop_types.push_str(&agg_types);
            prop_fns.push_str(&agg_fns);
            self.code.push_str(&self.prop_wrap(&prop_code));
            self.header.push_str(&self.prop_wrap(&prop_types));
            self.source.push_str(&self.prop_wrap(&prop_fns));
        }
        // Aggregate assumption monitors (always on; the handler path enforces).
        if !self.assume_plans.is_empty() {
            let (code_part, types_part, fns_part) = self.render_assume_monitors();
            self.code.push_str(&code_part);
            self.header.push_str(&types_part);
            self.source.push_str(&fns_part);
        } else {
            // Empty aggregate keeps the fsm_t shape and call sites uniform.
            let types = "typedef struct { int _unused; } assume_monitors_t;\n";
            let fns = "static inline void assume_monitors_new(assume_monitors_t* m) { (void)m; }\nconst char* assume_monitors_step(assume_monitors_t* m, const rfs_sample_t* s, int idx, const char** active_assumes, int n_active) { (void)m; (void)s; (void)idx; (void)active_assumes; (void)n_active; return 0; }\n";
            self.code.push_str(types);
            self.code.push_str(fns);
            self.header.push_str(types);
            self.source.push_str(fns);
        }
        // Label constants (kept for MC/test runtimes and user code; D-P3-4).
        let props: Vec<String> = if self.property_names.is_empty() {
            vec!["0".into()]
        } else {
            self.property_names
                .iter()
                .map(|s| format!("\"{}\"", s))
                .collect()
        };
        let assumes: Vec<String> = if self.active_assumes.is_empty() {
            vec!["0".into()]
        } else {
            self.active_assumes
                .iter()
                .map(|s| format!("\"{}\"", s))
                .collect()
        };
        // Label constants (D-P3-4): kept for MC/test runtimes and user code.
        // Phase 14 task 3: the model checker links against the fsm object and
        // reads ASSUME_LABELS/N_ASSUME_LABELS, so the tables are external
        // definitions (declared `extern` in the header) rather than source-local
        // statics - an exported symbol is never flagged by -Wall as unused.
        self.emit(
            Piece::Source,
            &format!(
                "const char* PROPERTY_LABELS[] = {{{}}};\n",
                props.join(", ")
            ),
        );
        self.emit(
            Piece::Source,
            &format!(
                "const int N_PROPERTY_LABELS = {};\n",
                self.property_names.len()
            ),
        );
        self.emit(
            Piece::Source,
            &format!(
                "const char* ASSUME_LABELS[] = {{{}}};\n",
                assumes.join(", ")
            ),
        );
        self.emit(
            Piece::Source,
            &format!(
                "const int N_ASSUME_LABELS = {};\n",
                self.active_assumes.len()
            ),
        );
        Ok(())
    }

    /// Render one monitor struct from a compiled plan. Nodes are numbered in
    /// DFS pre-order over the plan tree; the step body evaluates them in
    /// post-order (children before parents), mirroring the reference
    /// interpreter in `crate::codegen::monitor`.
    /// Returns `(code, types, fns)`: the legacy single-file text (byte-
    /// identical to before the split), the per-label struct typedef (header),
    /// and the static helper/step functions (source).
    fn render_monitor(&self, plan: &MonitorPlan) -> Result<(String, String, String), String> {
        let m = crate::codegen::ident::snake(&plan.label);
        // Distinct InputIs/OutputHas patterns (first-seen DFS order) get one
        // helper function each.
        let mut input_pats: Vec<&EventPattern> = Vec::new();
        let mut output_pats: Vec<&OutputPattern> = Vec::new();
        collect_signal_patterns(&plan.root, &mut input_pats, &mut output_pats);

        let mut fields: Vec<String> = Vec::new();
        let mut inits: Vec<String> = Vec::new();
        let mut sigs: Vec<String> = Vec::new();
        let mut blocks: Vec<String> = Vec::new();
        // Task 5B: fused check functions for bind-bearing node signals (C has
        // no statement expressions, so the capture preamble cannot be inlined).
        let mut fused_fns: Vec<String> = Vec::new();
        let mut next_id = 0usize;
        self.render_node(
            &plan.root,
            &mut next_id,
            &mut fields,
            &mut inits,
            &mut sigs,
            &mut blocks,
            &m,
            &input_pats,
            &output_pats,
            &mut fused_fns,
            "",
            &[],
            None, // Task 8D: no enclosing persistent at the top level
        )?;

        let kind = if plan.is_assumption {
            "assumption"
        } else {
            "property"
        };
        // Static sample helpers (source). Accumulated first, exactly as in the
        // legacy single file.
        let mut helpers = String::new();
        for f in &fused_fns {
            helpers.push_str(f);
        }
        for (i, p) in input_pats.iter().enumerate() {
            match self.input_is_sample_helper_c(&m, i, p) {
                Some(h) => helpers.push_str(&h),
                None => {
                    return Err(format!(
                        "monitor '{}': unresolvable input pattern",
                        plan.label
                    ))
                }
            }
        }
        for (i, p) in output_pats.iter().enumerate() {
            match self.output_has_sample_helper_c(&m, i, p) {
                Some(h) => helpers.push_str(&h),
                None => {
                    return Err(format!(
                        "monitor '{}': unresolvable output pattern",
                        plan.label
                    ))
                }
            }
        }
        let sig_fns: Vec<String> = sigs
            .iter()
            .enumerate()
            .map(|(i, e)| {
                // Task 8B: the monitor pointer is part of the signal API - a
                // carried-capture body reads the capture fields through it.
                format!(
                    "static inline bool mon_{m}_sig_{i}(const rfs_sample_t* s, mon_{m}_t* m) {{ (void)m; return {e}; }}\n"
                )
            })
            .collect();
        let sigs_joined = sig_fns.join("");
        // The per-label struct typedef is the only pure-type piece (header);
        // the constructor, signal fns, step and trigger-step are static (source).
        let struct_part = format!(
            "/// Online monitor for {kind} '{label}' (compiled from the RFS formula).\ntypedef struct {{\n{fields}\n}} mon_{m}_t;\n",
            label = plan.label,
            fields = fields.join("\n"),
        );
        let new_part = format!(
            "static inline void mon_{m}_new(mon_{m}_t* m) {{ {inits} }}\n",
            inits = inits.join(" ")
        );
        let step_part = format!(
            "/// Step the monitor on sample `idx`. Returns true when the failure is\n/// newly confirmed at this sample.\nstatic inline bool mon_{m}_step(mon_{m}_t* m, const rfs_sample_t* s, int idx) {{\n    bool before = m->n0_failed;\n{blocks}\n    return m->n0_failed && !before;\n}}\n/// The sample that started the currently failing obligation (-1 for plain\n/// per-sample check failures).\nstatic inline int mon_{m}_trigger_step(const mon_{m}_t* m) {{ return m->n0_trigger_step; }}\n",
            blocks = blocks.join("\n"),
        );
        // Legacy single-file order: helpers, struct, new, sigs, step.
        let code = format!("{helpers}{struct_part}{new_part}{sigs_joined}{step_part}");
        let fns = format!("{helpers}{new_part}{sigs_joined}{step_part}");
        Ok((code, struct_part, fns))
    }

    /// Task 5B: if `sig` carries an establishing `input_is` bind, emit its
    /// fused check function as `mon_{m}_n{id}{tag}_check` and return the call
    /// expression; otherwise None (the plain gen_signal_c path applies). The
    /// tag disambiguates a node's two signals (trigger/body, antecedent/
    /// consequent) when BOTH carry binds.
    fn fused_sig_expr_c(
        &self,
        sig: &SignalExpr,
        m: &str,
        id: usize,
        tag: &str,
        fused_fns: &mut Vec<String>,
        caps: &[(String, String, crate::lang::validator::ExprType)],
        stores: &[(String, String)],
        trig_names: Option<&std::collections::HashMap<String, String>>,
        trig_prev_names: Option<&std::collections::HashMap<String, String>>,
    ) -> Option<Result<String, String>> {
        // Task 8D.4 correction: a trigger-ONLY signal (no binds, no caps, no
        // stores) must take the PLAIN path - the fused renderer fails with
        // "no binds to fuse" when there is nothing to fuse. The plain path
        // (`gen_signal_c_capped`) resolves trig names just fine. The fused path
        // is entered only when there are real binds/caps/stores, and it still
        // receives the trig maps for a bind-bearing signal that also references
        // a trigger (the 8C fused-correction shape).
        if !crate::codegen::monitor::needs_fused_rendering(sig)
            && caps.is_empty()
            && stores.is_empty()
        {
            return None;
        }
        let prefix = format!("mon_{m}_n{id}{tag}");
        // The check function needs the monitor pointer when it reads or writes
        // carried-capture fields OR trigger-snapshot fields (task 8D).
        let needs_m = !caps.is_empty() || !stores.is_empty() || trig_names.is_some();
        Some(
            render_fused_check_c(
                self.module,
                &self.variants,
                sig,
                &prefix,
                needs_m.then_some(m),
                caps,
                stores,
                trig_names,
                trig_prev_names,
            )
            .map(|f| {
                fused_fns.push(f);
                if needs_m {
                    format!("{prefix}_check(s, m)")
                } else {
                    format!("{prefix}_check(s)")
                }
            }),
        )
    }

    // Task 8D: the trigger-snapshot accessor maps for provider node `p` -
    // variable paths and `state` resolve to the monitor's snapshot fields.
    fn trig_names_for_c(module: &Module, p: usize) -> std::collections::HashMap<String, String> {
        let mut tn = std::collections::HashMap::new();
        tn.insert("state".into(), format!("m->n{p}_trig_state"));
        for v in &module.vars {
            tn.insert(v.name.clone(), format!("m->n{p}_trig_{}", c_ident(&v.name)));
        }
        tn
    }

    fn trig_prev_names_for_c(
        module: &Module,
        p: usize,
    ) -> std::collections::HashMap<String, String> {
        let mut tpn = std::collections::HashMap::new();
        tpn.insert("state".into(), format!("m->n{p}_trig_prev_state"));
        for v in &module.vars {
            tpn.insert(
                v.name.clone(),
                format!("m->n{p}_trig_prev_{}", c_ident(&v.name)),
            );
        }
        tpn
    }

    /// Task 8D: true when a signal contains a `value_at(trigger, ...)` or
    /// `value_at(trigger_prev, ...)` anywhere.
    fn sig_uses_trigger_c(sig: &SignalExpr) -> bool {
        match sig {
            SignalExpr::Atom(SignalAtom::VarExpr(e)) => validator::expr_uses_value_at_trigger(e),
            SignalExpr::Not(i) => Self::sig_uses_trigger_c(i),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                Self::sig_uses_trigger_c(l) || Self::sig_uses_trigger_c(r)
            }
            SignalExpr::Atom(_) => false,
        }
    }

    /// Task 8D: true when a signal contains a `value_at(trigger_prev, ...)`
    /// (the trigger designator alone is well-defined at sample 0).
    fn sig_uses_trigger_prev_c(sig: &SignalExpr) -> bool {
        match sig {
            SignalExpr::Atom(SignalAtom::VarExpr(e)) => {
                validator::expr_uses_value_at_trigger_prev(e)
            }
            SignalExpr::Not(i) => Self::sig_uses_trigger_prev_c(i),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                Self::sig_uses_trigger_prev_c(l) || Self::sig_uses_trigger_prev_c(r)
            }
            SignalExpr::Atom(_) => false,
        }
    }

    /// Task 8D: true when any signal in a monitor subtree references a trigger
    /// designator - decides whether a Persistent emits snapshot fields.
    fn mon_uses_trigger_c(node: &MonNode) -> bool {
        match node {
            MonNode::RangeCheck { expr, .. } => Self::sig_uses_trigger_c(expr),
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                ..
            } => Self::sig_uses_trigger_c(antecedent) || Self::sig_uses_trigger_c(consequent),
            MonNode::Obligation { trigger, body, .. } => {
                Self::sig_uses_trigger_c(trigger) || Self::sig_uses_trigger_c(body)
            }
            MonNode::Persistent { trigger, inner, .. } => {
                Self::sig_uses_trigger_c(trigger) || Self::mon_uses_trigger_c(inner)
            }
            MonNode::And(children) | MonNode::Or(children) => {
                children.iter().any(Self::mon_uses_trigger_c)
            }
        }
    }

    /// Task 8D: true when any signal in a monitor subtree references
    /// `value_at(trigger_prev, ...)` - the vacuity gate for a Persistent's
    /// activation at sample 0.
    fn mon_uses_trigger_prev_c(node: &MonNode) -> bool {
        match node {
            MonNode::RangeCheck { expr, .. } => Self::sig_uses_trigger_prev_c(expr),
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                ..
            } => {
                Self::sig_uses_trigger_prev_c(antecedent)
                    || Self::sig_uses_trigger_prev_c(consequent)
            }
            MonNode::Obligation { trigger, body, .. } => {
                Self::sig_uses_trigger_prev_c(trigger) || Self::sig_uses_trigger_prev_c(body)
            }
            MonNode::Persistent { trigger, inner, .. } => {
                Self::sig_uses_trigger_prev_c(trigger) || Self::mon_uses_trigger_prev_c(inner)
            }
            MonNode::And(children) | MonNode::Or(children) => {
                children.iter().any(Self::mon_uses_trigger_prev_c)
            }
        }
    }

    /// Task 8B: the trigger signal's fresh bind names with their C field type,
    /// neutral default and expression type - one carried-capture field per name.
    fn trigger_captures_c(
        &self,
        sig: &SignalExpr,
    ) -> Vec<(String, String, String, crate::lang::validator::ExprType)> {
        let mut establishing = Vec::new();
        collect_establishing(sig, &mut establishing);
        if establishing.is_empty() {
            return Vec::new();
        }
        // First provider per name.
        let mut provider: std::collections::HashMap<String, (String, String, usize)> =
            std::collections::HashMap::new();
        for (g, v, binds) in &establishing {
            for (name, pos) in binds {
                provider
                    .entry(name.clone())
                    .or_insert_with(|| (g.clone(), v.clone(), *pos));
            }
        }
        let mut out: Vec<(String, String, String, crate::lang::validator::ExprType)> = Vec::new();
        for (_g, _v, binds) in &establishing {
            for (n, _) in binds {
                if out.iter().any(|(x, _, _, _)| x == n) {
                    continue;
                }
                let (pg, pv, pos) = &provider[n];
                match self
                    .variants
                    .input_variant(pg, pv)
                    .or_else(|| self.variants.output_variant(pg, pv))
                {
                    Some(v) => {
                        let fty = &v.fields[*pos].1;
                        let ty = c_type(fty).unwrap_or_else(|_| "uint8_t".into());
                        let ety = crate::lang::validator::type_to_expr_type(fty);
                        out.push((n.clone(), ty, default_c_val(self.module, fty), ety));
                    }
                    None => out.push((
                        n.clone(),
                        "uint8_t".into(),
                        "0".into(),
                        crate::lang::validator::ExprType::Bit(8),
                    )),
                }
            }
        }
        out
    }

    /// Task 8B: merge carried-capture mappings - `inner` (this node's trigger
    /// captures) shadows `outer` on a name collision.
    fn merge_caps_c(
        outer: &[(String, String, crate::lang::validator::ExprType)],
        inner: &[(String, String, crate::lang::validator::ExprType)],
    ) -> Vec<(String, String, crate::lang::validator::ExprType)> {
        let mut out: Vec<(String, String, crate::lang::validator::ExprType)> = outer.to_vec();
        for c in inner {
            if let Some(slot) = out.iter_mut().find(|(n, _, _)| n == &c.0) {
                *slot = c.clone();
            } else {
                out.push(c.clone());
            }
        }
        out
    }

    /// Task 8B: unified node-signal dispatch - a fused check function when the
    /// signal has binds or carries/stores captures, else plain rendering with
    /// cap names injected.
    fn gen_signal_capped_c(
        &self,
        sig: &SignalExpr,
        m: &str,
        id: usize,
        tag: &str,
        caps: &[(String, String, crate::lang::validator::ExprType)],
        stores: &[(String, String)],
        input_pats: &[&EventPattern],
        output_pats: &[&OutputPattern],
        fused_fns: &mut Vec<String>,
        trig_names: Option<&std::collections::HashMap<String, String>>,
        trig_prev_names: Option<&std::collections::HashMap<String, String>>,
    ) -> Result<String, String> {
        if let Some(r) = self.fused_sig_expr_c(
            sig,
            m,
            id,
            tag,
            fused_fns,
            caps,
            stores,
            trig_names,
            trig_prev_names,
        ) {
            r
        } else {
            self.gen_signal_c_capped(
                sig,
                m,
                caps,
                input_pats,
                output_pats,
                trig_names,
                trig_prev_names,
            )
        }
    }

    fn render_node(
        &self,
        node: &MonNode,
        next_id: &mut usize,
        fields: &mut Vec<String>,
        inits: &mut Vec<String>,
        sigs: &mut Vec<String>,
        blocks: &mut Vec<String>,
        m: &str,
        input_pats: &[&EventPattern],
        output_pats: &[&OutputPattern],
        fused_fns: &mut Vec<String>,
        gate: &str,
        caps: &[(String, String, crate::lang::validator::ExprType)],
        trig_provider: Option<usize>,
    ) -> Result<(), String> {
        let id = *next_id;
        *next_id += 1;
        // Task 8D: the enclosing persistent's trigger-snapshot accessors (None
        // at top level) - a trigger reference in this subtree resolves to that
        // node's snapshot fields.
        let (flowing_trig, flowing_trig_prev) = match trig_provider {
            Some(p) => {
                let tn = Self::trig_names_for_c(self.module, p);
                let tpn = Self::trig_prev_names_for_c(self.module, p);
                (Some(tn), Some(tpn))
            }
            None => (None, None),
        };
        // Task 8B: a node under a not-yet-activated Persistent must not step
        // (the reference interpreter short-circuits `step_node(inner)` until
        // activation) - wrap its per-sample block in the gate.
        let push_block = |b: &mut Vec<String>, text: String| {
            if gate.is_empty() {
                b.push(text);
            } else {
                b.push(format!("    if ({gate}) {{\n{text}\n    }}"));
            }
        };
        match node {
            MonNode::RangeCheck {
                expr,
                range,
                has_prev,
            } => {
                // Task 8D: a check under a persistent-always consequent sees
                // the activation's trigger snapshots.
                let sig_expr = self.gen_signal_capped_c(
                    expr,
                    m,
                    id,
                    "",
                    caps,
                    &[],
                    input_pats,
                    output_pats,
                    fused_fns,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?;
                sigs.push(sig_expr.clone());
                fields.push(format!("    bool n{id}_failed;"));
                fields.push(format!("    int n{id}_trigger_step;"));
                fields.push(format!("    bool n{id}_now;"));
                inits.push(format!(
                    "m->n{id}_failed = false; m->n{id}_trigger_step = -1; m->n{id}_now = false;"
                ));
                let mut cond = Self::range_cond_c(range);
                // Task 8C: a prev-bearing universal check is vacuous at sample 0
                // (no previous sample) - exclude it from the check range.
                if *has_prev {
                    cond = format!("({cond}) && ((long long)(idx) >= 1)");
                }
                // Per-sample check: `now` is recomputed every sample (the
                // child may recover); `failed` is sticky for reporting.
                push_block(
                    blocks,
                    format!(
                        "    m->n{id}_now = ({cond}) && !({sig_expr});\n    if (m->n{id}_now) {{ m->n{id}_failed = true; }}"
                    ),
                );
            }
            MonNode::Obligation {
                bound,
                trigger,
                body,
                range,
            } => {
                // Task 8B: carried captures - the trigger's fresh binds are
                // snapshotted into per-node fields at the trigger transition.
                let cap_names = self.trigger_captures_c(trigger);
                for (n, ty, dflt, _e) in &cap_names {
                    fields.push(format!("    {ty} n{id}_cap_{n};"));
                    inits.push(format!("m->n{id}_cap_{n} = {dflt};"));
                }
                let stores: Vec<(String, String)> = cap_names
                    .iter()
                    .map(|(n, _, _, _)| (n.clone(), format!("m->n{id}_cap_{n}")))
                    .collect();
                // Task 8D: the trigger signal may reference an enclosing
                // persistent's trigger - render it with the flowing snapshots.
                let tsig_expr = self.gen_signal_capped_c(
                    trigger,
                    m,
                    id,
                    "t",
                    &[],
                    &stores,
                    input_pats,
                    output_pats,
                    fused_fns,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?;
                sigs.push(tsig_expr.clone());
                let own_caps: Vec<(String, String, crate::lang::validator::ExprType)> = cap_names
                    .iter()
                    .map(|(n, _t, _d, e)| (n.clone(), format!("m->n{id}_cap_{n}"), e.clone()))
                    .collect();
                let body_caps = Self::merge_caps_c(caps, &own_caps);
                // Task 8D: the body's trigger references resolve to the
                // enclosing persistent's snapshot when present, else to THIS
                // node's own snapshot fields.
                let body_provider =
                    trig_provider.or((Self::sig_uses_trigger_c(body)).then_some(id));
                let (body_trig, body_trig_prev) = match body_provider {
                    Some(p) => {
                        let tn = Self::trig_names_for_c(self.module, p);
                        let tpn = Self::trig_prev_names_for_c(self.module, p);
                        (Some(tn), Some(tpn))
                    }
                    None => (None, None),
                };
                let bsig_expr = self.gen_signal_capped_c(
                    body,
                    m,
                    id,
                    "b",
                    &body_caps,
                    &[],
                    input_pats,
                    output_pats,
                    fused_fns,
                    body_trig.as_ref(),
                    body_trig_prev.as_ref(),
                )?;
                sigs.push(bsig_expr.clone());
                fields.push(format!("    bool n{id}_failed;"));
                fields.push(format!("    int n{id}_trigger_step;"));
                inits.push(format!(
                    "m->n{id}_failed = false; m->n{id}_trigger_step = -1;"
                ));
                if *bound >= 1 {
                    fields.push(format!("    bool n{id}_pending;"));
                    fields.push(format!("    long long n{id}_remaining;"));
                    inits.push(format!("m->n{id}_pending = false; m->n{id}_remaining = 0;"));
                }
                // Task 8D: trigger-snapshot fields - emitted only when this
                // node PROVIDES the snapshots (no enclosing persistent) and
                // the body actually references a trigger designator.
                let is_provider = trig_provider.is_none() && Self::sig_uses_trigger_c(body);
                let has_tp = Self::sig_uses_trigger_prev_c(body);
                let mut trig_store = String::new();
                if is_provider {
                    fields.push(format!("    state_t n{id}_trig_state;"));
                    inits.push(format!(
                        "m->n{id}_trig_state = STATE_{};",
                        self.module
                            .initial_state
                            .as_deref()
                            .unwrap_or("A")
                            .to_uppercase()
                    ));
                    for v in &self.module.vars {
                        let ty = c_type(&v.ty).unwrap_or_else(|_| "uint8_t".into());
                        fields.push(format!("    {ty} n{id}_trig_{};", c_ident(&v.name)));
                        inits.push(format!(
                            "m->n{id}_trig_{} = {};",
                            c_ident(&v.name),
                            default_c_val(self.module, &v.ty)
                        ));
                    }
                    fields.push(format!("    state_t n{id}_trig_prev_state;"));
                    inits.push(format!(
                        "m->n{id}_trig_prev_state = STATE_{};",
                        self.module
                            .initial_state
                            .as_deref()
                            .unwrap_or("A")
                            .to_uppercase()
                    ));
                    for v in &self.module.vars {
                        let ty = c_type(&v.ty).unwrap_or_else(|_| "uint8_t".into());
                        fields.push(format!("    {ty} n{id}_trig_prev_{};", c_ident(&v.name)));
                        inits.push(format!(
                            "m->n{id}_trig_prev_{} = {};",
                            c_ident(&v.name),
                            default_c_val(self.module, &v.ty)
                        ));
                    }
                    trig_store = format!(
                        "m->n{id}_trig_state = s->to_state; {} m->n{id}_trig_prev_state = s->prev_state; {}",
                        self.module.vars.iter().map(|v| format!("m->n{id}_trig_{} = s->vars.{};", c_ident(&v.name), c_ident(&v.name))).collect::<Vec<_>>().join(" "),
                        self.module.vars.iter().map(|v| format!("m->n{id}_trig_prev_{} = s->prev_vars.{};", c_ident(&v.name), c_ident(&v.name))).collect::<Vec<_>>().join(" ")
                    );
                }
                fields.push(format!("    bool n{id}_now;"));
                inits.push(format!("m->n{id}_now = false;"));
                let cond = Self::range_cond_c(range);
                if *bound == 0 {
                    // be[0]: the body must hold at the trigger sample itself.
                    // Task 8D: an instance triggered at sample 0 with a
                    // trigger_prev reference is VACUOUSLY SATISFIED.
                    push_block(
                        blocks,
                        format!(
                            "    if (!m->n{id}_failed && {cond} && ({tsig_expr})) {{\n        if (!(idx == 0 && {has_tp})) {{\n            {trig_store}\n            if (!({bsig_expr})) {{ m->n{id}_failed = true; m->n{id}_trigger_step = idx; }}\n        }}\n    }}\n    m->n{id}_now = m->n{id}_failed;"
                        ),
                    );
                } else {
                    // D-P3-3 pending model (the Rust backend renders).
                    // Task 8D: the snapshot lands before the first body check
                    // (store-before-body ordering), and a trigger_prev body
                    // triggered at sample 0 is born satisfied.
                    push_block(
                        blocks,
                        format!(
                            "    if (!m->n{id}_failed) {{\n        bool a = {cond} && ({tsig_expr});\n        if (!m->n{id}_pending && a) {{\n            if (!(idx == 0 && {has_tp})) {{\n                {trig_store}\n                m->n{id}_pending = true; m->n{id}_remaining = {bound}; m->n{id}_trigger_step = idx;\n            }}\n        }}\n        bool b = ({bsig_expr});\n        if (m->n{id}_pending) {{\n            if (b) {{ m->n{id}_pending = false; }}\n            else {{ m->n{id}_remaining -= 1; if (m->n{id}_remaining == 0) {{ m->n{id}_failed = true; }} }}\n        }}\n    }}\n    // Obligation failures are terminal: once confirmed, the node is\n    // failing at every later sample.\n    m->n{id}_now = m->n{id}_failed;"
                        ),
                    );
                }
            }
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                range,
            } => {
                // Task 8B: carried captures - the antecedent's fresh binds are
                // re-snapshotted on every sample it holds, so the consequent at
                // sample s reads sample s-1's values.
                let cap_names = self.trigger_captures_c(antecedent);
                for (n, ty, dflt, _e) in &cap_names {
                    fields.push(format!("    {ty} n{id}_cap_{n};"));
                    inits.push(format!("m->n{id}_cap_{n} = {dflt};"));
                }
                let stores: Vec<(String, String)> = cap_names
                    .iter()
                    .map(|(n, _, _, _)| (n.clone(), format!("m->n{id}_cap_{n}")))
                    .collect();
                // Task 8D: a delayed check under a persistent-always consequent
                // inherits its anchor for trigger references.
                let asig_expr = self.gen_signal_capped_c(
                    antecedent,
                    m,
                    id,
                    "a",
                    &[],
                    &stores,
                    input_pats,
                    output_pats,
                    fused_fns,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?;
                sigs.push(asig_expr.clone());
                let own_caps: Vec<(String, String, crate::lang::validator::ExprType)> = cap_names
                    .iter()
                    .map(|(n, _t, _d, e)| (n.clone(), format!("m->n{id}_cap_{n}"), e.clone()))
                    .collect();
                let cons_caps = Self::merge_caps_c(caps, &own_caps);
                let csig_expr = self.gen_signal_capped_c(
                    consequent,
                    m,
                    id,
                    "c",
                    &cons_caps,
                    &[],
                    input_pats,
                    output_pats,
                    fused_fns,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?;
                sigs.push(csig_expr.clone());
                fields.push(format!("    bool n{id}_failed;"));
                fields.push(format!("    int n{id}_trigger_step;"));
                fields.push(format!("    bool n{id}_prev_antecedent;"));
                fields.push(format!("    bool n{id}_now;"));
                inits.push(format!(
                    "m->n{id}_failed = false; m->n{id}_trigger_step = -1; m->n{id}_prev_antecedent = false; m->n{id}_now = false;"
                ));
                let cond = Self::range_cond_c(range);
                // Delayed check: the antecedent held at the PREVIOUS sample, so
                // the consequent must hold now. Failure is terminal; there is
                // no trigger sample to report (trigger_step stays -1).
                push_block(
                    blocks,
                    format!(
                        "    if (!m->n{id}_failed && {cond} && m->n{id}_prev_antecedent && !({csig_expr})) {{ m->n{id}_failed = true; }}\n    m->n{id}_prev_antecedent = ({asig_expr});\n    // DelayedCheck failures are terminal: once confirmed, the node is\n    // failing at every later sample.\n    m->n{id}_now = m->n{id}_failed;"
                    ),
                );
            }
            MonNode::And(children) | MonNode::Or(children) => {
                let mut child_ids: Vec<usize> = Vec::new();
                for c in children {
                    child_ids.push(*next_id);
                    // Task 8D: the flowing trigger context passes through
                    // unchanged (a sibling obligation keeps its own anchor).
                    self.render_node(
                        c,
                        next_id,
                        fields,
                        inits,
                        sigs,
                        blocks,
                        m,
                        input_pats,
                        output_pats,
                        fused_fns,
                        gate,
                        caps,
                        trig_provider,
                    )?;
                }
                fields.push(format!("    bool n{id}_failed;"));
                fields.push(format!("    int n{id}_trigger_step;"));
                fields.push(format!("    bool n{id}_now;"));
                inits.push(format!(
                    "m->n{id}_failed = false; m->n{id}_trigger_step = -1; m->n{id}_now = false;"
                ));
                // Per-sample composition over the children's CURRENT failure
                // status (a disjunction fails only while ALL children fail at
                // this sample; a conjunction while ANY child fails).
                let join = if matches!(node, MonNode::And(_)) {
                    " || "
                } else {
                    " && "
                };
                let any_all = child_ids
                    .iter()
                    .map(|c| format!("m->n{c}_now"))
                    .collect::<Vec<_>>()
                    .join(join);
                let mins: Vec<String> = child_ids
                    .iter()
                    .map(|c| {
                        format!(
                            "        if (m->n{c}_now && m->n{c}_trigger_step >= 0) {{ if (ts < 0 || m->n{c}_trigger_step < ts) ts = m->n{c}_trigger_step; }}"
                        )
                    })
                    .collect();
                push_block(
                    blocks,
                    format!(
                        "    m->n{id}_now = ({any_all});\n    if (m->n{id}_now && !m->n{id}_failed) {{\n        m->n{id}_failed = true;\n        int ts = -1;\n{mins}\n        m->n{id}_trigger_step = ts;\n    }}",
                        mins = mins.join("\n")
                    ),
                );
            }
            // Task 8B: `p -> always q` - persistent consequent. The trigger is
            // checked only while not yet activated (one-shot at top level via
            // the anchor range, reactive under an Always ancestor); on match,
            // the inner check runs at every later sample until it fails.
            MonNode::Persistent {
                trigger,
                inner,
                range,
            } => {
                // Task 8B: carried captures - the trigger's fresh binds are
                // snapshotted into per-node fields at activation.
                let cap_names = self.trigger_captures_c(trigger);
                for (n, ty, dflt, _e) in &cap_names {
                    fields.push(format!("    {ty} n{id}_cap_{n};"));
                    inits.push(format!("m->n{id}_cap_{n} = {dflt};"));
                }
                let stores: Vec<(String, String)> = cap_names
                    .iter()
                    .map(|(n, _, _, _)| (n.clone(), format!("m->n{id}_cap_{n}")))
                    .collect();
                // Task 8D: a nested persistent under an outer one inherits the
                // outer anchor for trigger references in its trigger signal.
                let tsig_expr = self.gen_signal_capped_c(
                    trigger,
                    m,
                    id,
                    "t",
                    &[],
                    &stores,
                    input_pats,
                    output_pats,
                    fused_fns,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?;
                sigs.push(tsig_expr.clone());
                // Task 8D: trigger-snapshot fields - emitted when the inner
                // subtree references a trigger designator (this node is then
                // the provider for the whole subtree).
                if Self::mon_uses_trigger_c(inner) {
                    fields.push(format!("    state_t n{id}_trig_state;"));
                    inits.push(format!(
                        "m->n{id}_trig_state = STATE_{};",
                        self.module
                            .initial_state
                            .as_deref()
                            .unwrap_or("A")
                            .to_uppercase()
                    ));
                    for v in &self.module.vars {
                        let ty = c_type(&v.ty).unwrap_or_else(|_| "uint8_t".into());
                        fields.push(format!("    {ty} n{id}_trig_{};", c_ident(&v.name)));
                        inits.push(format!(
                            "m->n{id}_trig_{} = {};",
                            c_ident(&v.name),
                            default_c_val(self.module, &v.ty)
                        ));
                    }
                    fields.push(format!("    state_t n{id}_trig_prev_state;"));
                    inits.push(format!(
                        "m->n{id}_trig_prev_state = STATE_{};",
                        self.module
                            .initial_state
                            .as_deref()
                            .unwrap_or("A")
                            .to_uppercase()
                    ));
                    for v in &self.module.vars {
                        let ty = c_type(&v.ty).unwrap_or_else(|_| "uint8_t".into());
                        fields.push(format!("    {ty} n{id}_trig_prev_{};", c_ident(&v.name)));
                        inits.push(format!(
                            "m->n{id}_trig_prev_{} = {};",
                            c_ident(&v.name),
                            default_c_val(self.module, &v.ty)
                        ));
                    }
                }
                fields.push(format!("    bool n{id}_activated;"));
                fields.push(format!("    bool n{id}_failed;"));
                fields.push(format!("    int n{id}_trigger_step;"));
                inits.push(format!(
                    "m->n{id}_activated = false; m->n{id}_failed = false; m->n{id}_trigger_step = -1;"
                ));
                fields.push(format!("    bool n{id}_now;"));
                inits.push(format!("m->n{id}_now = false;"));
                let cond = Self::range_cond_c(range);
                // Task 8D: the activation snapshot store + vacuity gate (an
                // activation at sample 0 with a trigger_prev reference in the
                // consequent is VACUOUSLY SATISFIED - it never activates).
                let has_tp = Self::mon_uses_trigger_prev_c(inner);
                let trig_store = if Self::mon_uses_trigger_c(inner) {
                    format!(
                        "m->n{id}_trig_state = s->to_state; {} m->n{id}_trig_prev_state = s->prev_state; {}",
                        self.module.vars.iter().map(|v| format!("m->n{id}_trig_{} = s->vars.{};", c_ident(&v.name), c_ident(&v.name))).collect::<Vec<_>>().join(" "),
                        self.module.vars.iter().map(|v| format!("m->n{id}_trig_prev_{} = s->prev_vars.{};", c_ident(&v.name), c_ident(&v.name))).collect::<Vec<_>>().join(" ")
                    )
                } else {
                    String::new()
                };
                // 1. Activation - runs before the inner's block so the inner
                //    steps at the trigger sample itself (reference parity).
                push_block(
                    blocks,
                    format!(
                        "    if (!m->n{id}_failed && !m->n{id}_activated && {cond} && ({tsig_expr})) {{\n        if (!(idx == 0 && {has_tp})) {{\n            {trig_store}\n            m->n{id}_activated = true; m->n{id}_trigger_step = idx;\n        }}\n    }}"
                    ),
                );
                // 2. Inner check, gated on activation (the reference steps the
                //    inner only once activated).
                let inner_gate = if gate.is_empty() {
                    format!("m->n{id}_activated")
                } else {
                    format!("{gate} && m->n{id}_activated")
                };
                let own_caps: Vec<(String, String, crate::lang::validator::ExprType)> = cap_names
                    .iter()
                    .map(|(n, _t, _d, e)| (n.clone(), format!("m->n{id}_cap_{n}"), e.clone()))
                    .collect();
                let inner_caps = Self::merge_caps_c(caps, &own_caps);
                let inner_id = *next_id;
                self.render_node(
                    inner,
                    next_id,
                    fields,
                    inits,
                    sigs,
                    blocks,
                    m,
                    input_pats,
                    output_pats,
                    fused_fns,
                    &inner_gate,
                    &inner_caps,
                    Some(id), // Task 8D: the inner subtree sees THIS node's snapshots
                )?;
                // 3. Failure: the inner's current-sample failure confirms it.
                push_block(
                    blocks,
                    format!(
                        "    if (!m->n{id}_failed && m->n{id}_activated && m->n{inner_id}_now) {{ m->n{id}_failed = true; }}\n    // Persistent failures are terminal (the inner check never recovers).\n    m->n{id}_now = m->n{id}_failed;"
                    ),
                );
            }
        }
        Ok(())
    }

    /// The `idx` condition for an anchor range ("true" when unbounded from 0).
    fn range_cond_c(range: &AnchorRange) -> String {
        if range.from == 0 && range.to.is_none() {
            return "true".into();
        }
        let mut c = format!("((long long)(idx) >= {})", range.from);
        if let Some(t) = range.to {
            c.push_str(&format!(" && ((long long)(idx) <= {})", t));
        }
        c
    }

    /// Render a per-sample signal expression against `s: const rfs_sample_t*`
    /// (monitor helpers named `mon_{m}_in_<i>` / `mon_{m}_out_<i>`).
    fn gen_signal_c(
        &self,
        sig: &SignalExpr,
        m: &str,
        input_pats: &[&EventPattern],
        output_pats: &[&OutputPattern],
    ) -> Result<String, String> {
        // Task 8D: no carried captures, no enclosing obligation.
        self.gen_signal_c_capped(sig, m, &[], input_pats, output_pats, None, None)
    }

    /// Task 8B: plain-path signal rendering with carried captures in scope.
    // Task 8D.4: the trig_names / trig_prev_maps push this over clippy's 7-arg
    // limit - they are a cohesive trigger-snapshot accessor pair, not splittable.
    #[allow(clippy::too_many_arguments)]
    fn gen_signal_c_capped(
        &self,
        sig: &SignalExpr,
        m: &str,
        caps: &[(String, String, crate::lang::validator::ExprType)],
        input_pats: &[&EventPattern],
        output_pats: &[&OutputPattern],
        trig_names: Option<&std::collections::HashMap<String, String>>,
        trig_prev_names: Option<&std::collections::HashMap<String, String>>,
    ) -> Result<String, String> {
        render_signal_expr_c(
            self.module,
            sig,
            &format!("mon_{m}"),
            input_pats,
            output_pats,
            caps,
            trig_names,
            trig_prev_names,
        )
    }

    /// Helper: does the sample input match this pattern? (`NULL` input -
    /// sample 0 - never matches.)
    fn input_is_sample_helper_c(
        &self,
        m: &str,
        idx: usize,
        pattern: &EventPattern,
    ) -> Option<String> {
        input_is_sample_helper_c(&format!("mon_{m}"), idx, pattern, &self.variants)
    }

    /// Helper: does the sample contain an output matching this pattern?
    fn output_has_sample_helper_c(
        &self,
        m: &str,
        idx: usize,
        pattern: &OutputPattern,
    ) -> Option<String> {
        output_has_sample_helper_c(&format!("mon_{m}"), idx, pattern, &self.variants)
    }

    /// Emit the `assume_monitors` aggregate (always present on `fsm_t`).
    /// Returns `(code, types, fns)`: the legacy single-file text (byte-
    /// identical to before the split), the pure-type part (header), and the
    /// static-function part (source).
    fn render_assume_monitors(&self) -> (String, String, String) {
        let fields: Vec<String> = self
            .assume_plans
            .iter()
            .map(|p| {
                let s = crate::codegen::ident::snake(&p.label);
                format!("mon_{s}_t mon_{s};")
            })
            .collect();
        let inits: Vec<String> = self
            .assume_plans
            .iter()
            .map(|p| {
                let s = crate::codegen::ident::snake(&p.label);
                format!("mon_{s}_new(&m->mon_{s});")
            })
            .collect();
        let steps: Vec<String> = self.assume_plans.iter().map(|p| {
            let s = crate::codegen::ident::snake(&p.label);
            format!(
                "    if (mon_{s}_step(&m->mon_{s}, s, idx) && !r) {{ for (int i = 0; i < n_active; i++) {{ if (strcmp(active_assumes[i], \"{}\") == 0) {{ r = \"{}\"; break; }} }} }}",
                p.label, p.label
            )
        }).collect();
        let types = format!(
            "/// Aggregate state of all assumption monitors (stepped online in `rfs_commit`).\ntypedef struct {{ {fields} }} assume_monitors_t;\n",
            fields = fields.join(" "),
        );
        let fns = format!(
            "static inline void assume_monitors_new(assume_monitors_t* m) {{ {inits} }}\n/// Step all assumption monitors on sample `idx`. Returns the label of a\n/// newly failed ACTIVE assumption (first in declaration order), or NULL.\nconst char* assume_monitors_step(assume_monitors_t* m, const rfs_sample_t* s, int idx, const char** active_assumes, int n_active) {{\n    const char* r = 0;\n{steps}\n    return r;\n}}\n",
            inits = inits.join(" "),
            steps = steps.join("\n"),
        );
        (format!("{types}{fns}"), types, fns)
    }

    /// Emit the `prop_monitors` aggregate (only when property monitors are on).
    /// Returns `(code, types, fns)` like [`Self::render_assume_monitors`].
    fn render_prop_monitors(&self) -> (String, String, String) {
        if self.prop_plans.is_empty() {
            let types = "typedef struct { int _unused; } prop_monitors_t;\n".to_string();
            let fns = "static inline void prop_monitors_new(prop_monitors_t* m) { (void)m; }\nint prop_monitors_step(prop_monitors_t* m, const rfs_sample_t* s, int idx, rfs_property_violation_t* out) { (void)m; (void)s; (void)idx; (void)out; return 0; }\n".to_string();
            return (format!("{types}{fns}"), types, fns);
        }
        let fields: Vec<String> = self
            .prop_plans
            .iter()
            .map(|p| {
                let s = crate::codegen::ident::snake(&p.label);
                format!("mon_{s}_t mon_{s};")
            })
            .collect();
        let inits: Vec<String> = self
            .prop_plans
            .iter()
            .map(|p| {
                let s = crate::codegen::ident::snake(&p.label);
                format!("mon_{s}_new(&m->mon_{s});")
            })
            .collect();
        let steps: Vec<String> = self.prop_plans.iter().map(|p| {
            let s = crate::codegen::ident::snake(&p.label);
            format!(
                "    if (mon_{s}_step(&m->mon_{s}, s, idx) && !found) {{ out->label = \"{}\"; out->step = idx; out->trigger_step = mon_{s}_trigger_step(&m->mon_{s}); found = 1; }}",
                p.label
            )
        }).collect();
        let types = format!(
            "/// Aggregate state of all property monitors (stepped online in `rfs_commit`).\ntypedef struct {{ {fields} }} prop_monitors_t;\n",
            fields = fields.join(" "),
        );
        let fns = format!(
            "static inline void prop_monitors_new(prop_monitors_t* m) {{ {inits} }}\n/// Step all property monitors on sample `idx`. Returns 1 and fills `out`\n/// with the first newly failed monitor's violation (declaration order).\nint prop_monitors_step(prop_monitors_t* m, const rfs_sample_t* s, int idx, rfs_property_violation_t* out) {{\n    int found = 0;\n{steps}\n    return found;\n}}\n",
            inits = inits.join(" "),
            steps = steps.join("\n"),
        );
        (format!("{types}{fns}"), types, fns)
    }
}

impl<'a> Gen<'a> {
    /// Emit the fsm struct, constructor, commit_step, and priority-ordered step.
    fn emit_fsm_impl(&mut self) -> Result<(), String> {
        let m = self.module;
        let init_state = m.initial_state.clone().unwrap_or_else(|| "__None__".into());

        let prop_fields = if self.has_prop() {
            let f = "prop_monitors_t prop_monitors;\n    char prop_label[64];\n    int prop_step;\n    int prop_trigger_step;";
            match self.prop_mode {
                PropertyMonitorMode::Gated => {
                    format!("\n#ifdef RFS_PROPERTY_MONITORS\n    {f}\n#endif\n")
                }
                _ => format!(" {f}"),
            }
        } else {
            String::new()
        };
        // The fsm struct is the main public type -> header (and code).
        self.emit(
            Piece::Header,
            &format!("typedef struct {{ state_t state; vars_t vars; rfs_trace_t trace; const char** active_assumes; int n_active_assumes; assume_monitors_t assume_monitors;{prop_fields} }} fsm_t;\n"),
        );
        // Everything else in this function is function bodies -> source.
        let mut body = String::new();

        // Initial vars literal.
        let init_vars = if m.vars.is_empty() {
            "(vars_t){0}".to_string()
        } else {
            let env = Env::for_module(m);
            let mut ctx = Ctx::default();
            for v in &m.vars {
                ctx.names
                    .insert(v.name.clone(), format!("vars.{}", c_ident(&v.name)));
            }
            // Build via a temporary struct initializer using the init expressions.
            let fields: Vec<String> = m
                .vars
                .iter()
                .map(|v| {
                    gen_expr_c(&v.init, &env, &ctx, m)
                        .map(|e| format!(".{} = {}", c_ident(&v.name), e))
                        .or(Ok(format!(".{} = 0", c_ident(&v.name))))
                })
                .collect::<Result<Vec<String>, String>>()?;
            format!("(vars_t){{ {} }}", fields.join(", "))
        };

        let prop_init = self.prop_emit(
            "    prop_monitors_new(&f->prop_monitors);\n\
             \n    f->prop_label[0] = 0; f->prop_step = -1; f->prop_trigger_step = -1;",
        );
        let prop_sample0 = self.prop_emit(
            "    rfs_property_violation_t pv;\n\
             \n    if (prop_monitors_step(&f->prop_monitors, &sample, 0, &pv)) {\n\
             \n        strcpy(f->prop_label, pv.label); f->prop_step = pv.step; f->prop_trigger_step = pv.trigger_step;\n\
             \n    }",
        );
        let _ = writeln!(
            body,
            "void fsm_new(fsm_t* f) {{\n    f->state = STATE_{};\n    f->vars = {};\n    f->trace.initial_state = f->state; f->trace.initial_vars = f->vars; f->trace.steps = 0; f->trace.len = 0; f->trace.cap = 0;\n    f->n_active_assumes = N_ASSUME_LABELS;\n    f->active_assumes = (const char**)calloc((size_t)f->n_active_assumes, sizeof(char*));\n    for (int i = 0; i < f->n_active_assumes; i++) f->active_assumes[i] = ASSUME_LABELS[i];\n    assume_monitors_new(&f->assume_monitors);{prop_init}\n    // Sample 0 (the initial configuration): step the monitors so countdowns\n    // and one-shot obligations start correctly. An assumption violated at\n    // sample 0 aborts, as with the previous post-hoc check.\n    rfs_sample_t sample = {{ 0, 0, 0, f->state, f->state, f->vars, f->state, f->vars }}; /* Task 8C: prev saturates to initial */\n    const char* al = assume_monitors_step(&f->assume_monitors, &sample, 0, f->active_assumes, f->n_active_assumes);\n    if (al) {{ fprintf(stderr, \"RFS assumption violated: %s\\n\", al); abort(); }}{prop_sample0}\n}}",
            c_ident(&init_state).to_uppercase(),
            init_vars
        );

        // Explicit lifecycle end (Phase 5 task 16 close-out fix): frees the two
        // per-fsm heap allocations (trace buffer + active_assumes array) so a
        // long-lived consumer - notably the libFuzzer target, which calls
        // fsm_new/fsm_step/fsm_free once per input - does not accumulate RSS
        // until libFuzzer's out-of-memory limit trips. Parity with Rust, where
        // the per-call Fsm is dropped at scope end. Short-lived consumers (the
        // unit-test and MC executables) may simply exit without calling it.
        let _ = writeln!(
            body,
            "void fsm_free(fsm_t* f) {{ free(f->trace.steps); f->trace.steps = 0; f->trace.len = 0; f->trace.cap = 0; free(f->active_assumes); f->active_assumes = 0; }}"
        );

        // rfs_commit: push the trace step, then step the online monitors -
        // assumption enforcement via the handler path and a sticky property
        // violation record (D-P3-4: post-hoc checks removed).
        let prop_check = self.prop_emit(
            "    rfs_property_violation_t pv;\n\
             \n    if (prop_monitors_step(&f->prop_monitors, &sample, idx, &pv) && f->prop_label[0] == 0) {\n\
             \n        strcpy(f->prop_label, pv.label); f->prop_step = pv.step; f->prop_trigger_step = pv.trigger_step;\n\
             \n        step_result_t r = rfs_make_result(RFS_PROPERTY_VIOLATION);\n\
             \n        strncpy(r.prop_label, pv.label, sizeof(r.prop_label) - 1); r.prop_label[sizeof(r.prop_label) - 1] = 0;\n\
             \n        r.prop_step = pv.step; r.prop_trigger_step = pv.trigger_step;\n\
             \n        return r;\n\
             \n    }",
        );
        let _ = writeln!(
            body,
            "step_result_t rfs_commit(fsm_t* f, const input_t* in, const output_t* outs, int n_out, state_t next_state, const vars_t* new_vars, rfs_assumption_handler handler, void* user) {{\n    trace_step_t s; s.input = *in; for (int i = 0; i < n_out && i < MAX_OUTPUTS; i++) s.outputs[i] = outs[i]; s.n_outputs = n_out; s.from = f->state; s.to = next_state; s.vars = *new_vars;\n    trace_push(&f->trace, &s);\n    int idx = f->trace.len;\n    rfs_sample_t sample = {{ in, outs, n_out, s.from, s.to, s.vars, s.from, f->vars }}; /* Task 8C: prev = pre-step (f->vars is still the old valuation here - it is updated to *new_vars below) */\n    const char* al = assume_monitors_step(&f->assume_monitors, &sample, idx, f->active_assumes, f->n_active_assumes);\n    if (al) {{\n        rfs_policy_t pol = handler(user, al);\n        if (pol == RFS_STOP) {{ step_result_t r = rfs_make_result(RFS_ASSUMPTION_VIOLATION); strncpy(r.assume_label, al, sizeof(r.assume_label) - 1); r.assume_label[sizeof(r.assume_label) - 1] = 0; return r; }}\n        if (pol == RFS_PANIC) {{ fprintf(stderr, \"RFS assumption violated: %s\\n\", al); abort(); }}\n    }}{prop_check}\n    f->state = next_state; f->vars = *new_vars;\n    step_result_t r = rfs_make_result(RFS_OK); for (int i = 0; i < n_out && i < MAX_OUTPUTS; i++) r.outputs[i] = outs[i]; r.n_outputs = n_out; return r;\n}}"
        );

        // step(): grouped by state, priority-ordered within a state (Phase 2).
        let _ = writeln!(
            body,
            "step_result_t fsm_step(fsm_t* f, input_t in, rfs_assumption_handler handler, void* user) {{\n    if (handler == 0) handler = rfs_panic_handler;"
        );

        let mut state_order: Vec<&str> = Vec::new();
        let mut by_state: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (idx, t) in m.transitions.iter().enumerate() {
            if !by_state.contains_key(t.state.as_str()) {
                state_order.push(t.state.as_str());
            }
            by_state.entry(t.state.as_str()).or_default().push(idx);
        }
        for state in &state_order {
            let mut idxs: Vec<usize> = by_state.get(state).unwrap().clone();
            idxs.sort_by_key(|&k| std::cmp::Reverse(m.transitions[k].priority.unwrap_or(0)));
            let _ = writeln!(
                body,
                "    if (f->state == STATE_{}) {{",
                c_ident(state).to_uppercase()
            );
            for idx in idxs {
                body.push_str(&self.transition_block_c(&m.transitions[idx])?);
            }
            let _ = writeln!(body, "    }}");
        }

        if let Some(oe) = &m.on_error {
            // on_error fallback (Phase 2): no state check, no bindings.
            let mut ctx = Ctx::default();
            for v in &m.vars {
                ctx.names
                    .insert(v.name.clone(), format!("f->vars.{}", c_ident(&v.name)));
            }
            let env = Env::for_module(m);
            let mut outs: Vec<String> = Vec::new();
            for o in &oe.emits {
                outs.push(self.output_expr_c(o, &env, &ctx)?);
            }
            let _ = writeln!(
                body,
                "    // on_error fallback: no transition matched the input"
            );
            let _ = writeln!(body, "    {{");
            let _ = writeln!(
                body,
                "        output_t outs[MAX_OUTPUTS] = {{0}}; int n_out = {};",
                outs.len()
            );
            for (i, o) in outs.iter().enumerate() {
                let _ = writeln!(body, "        outs[{}] = {};", i, o);
            }
            let _ = writeln!(
                body,
                "        return rfs_commit(f, &in, outs, n_out, STATE_{}, &f->vars, handler, user);",
                c_ident(&oe.next_state).to_uppercase()
            );
            let _ = writeln!(body, "    }}");
        } else {
            let _ = writeln!(
                body,
                "    {{ return rfs_make_result(RFS_UNEXPECTED_EVENT); }}"
            );
        }
        let _ = writeln!(body, "}}");
        // The bodies land in the legacy single file AND the source file.
        self.code.push_str(&body);
        self.source.push_str(&body);
        // Public API prototypes (header-only; not part of the legacy single
        // file, which defines the functions directly). Declared after all the
        // types they reference.
        self.header.push_str(
            "void fsm_new(fsm_t* f);\nvoid fsm_free(fsm_t* f);\nstep_result_t fsm_step(fsm_t* f, input_t in, rfs_assumption_handler handler, void* user);\n",
        );
        // Engine-facing API (Phase 14 task 3): the separately compiled model
        // checker and test runtimes link against the fsm object and call these,
        // so they are declared here (external definitions live in the source).
        // Emitted directly to the header - like the public prototypes above, not
        // part of the legacy single file, which defines them inline.
        self.header.push_str(
            "// Engine-facing API (used by the generated model checker / test runtimes).\n\
             vars_t trace_vars(const rfs_trace_t* t, int pos);\n\
             step_result_t rfs_commit(fsm_t* f, const input_t* in, const output_t* outs, int n_out, state_t next_state, const vars_t* new_vars, rfs_assumption_handler handler, void* user);\n\
             const char* assume_monitors_step(assume_monitors_t* m, const rfs_sample_t* s, int idx, const char** active_assumes, int n_active);\n",
        );
        // prop_monitors_step references the prop-gated types (prop_monitors_t,
        // rfs_property_violation_t), so it is emitted under the same guard as
        // the property-monitor machinery - absent in Off mode.
        self.header.push_str(&self.prop_emit(
            "int prop_monitors_step(prop_monitors_t* m, const rfs_sample_t* s, int idx, rfs_property_violation_t* out);\n",
        ));
        self.header.push_str(
            "extern const char* PROPERTY_LABELS[];\n\
             extern const int N_PROPERTY_LABELS;\n\
             extern const char* ASSUME_LABELS[];\n\
             extern const int N_ASSUME_LABELS;\n",
        );
        Ok(())
    }

    /// Render one transition as nested if-blocks: state (emitted by caller) ->
    /// pattern match (bindings become local variables) -> guard -> actions.
    fn transition_block_c(&self, t: &Transition) -> Result<String, String> {
        let m = self.module;
        let mut out = String::new();

        // Pattern: kind check + bindings as locals + field constraints.
        match &t.pattern.variant {
            None => {
                let variants: Vec<&VariantInfo> = self
                    .variants
                    .inputs
                    .iter()
                    .filter(|v| v.group == t.pattern.group)
                    .collect();
                if variants.is_empty() {
                    return Err(format!("unknown event group '{}'", t.pattern.group));
                }
                let arms: Vec<String> = variants
                    .iter()
                    .map(|v| format!("in.kind == INPUT_{}", v.unique_name.to_uppercase()))
                    .collect();
                let _ = writeln!(out, "        if ({}) {{", arms.join(" || "));
            }
            Some(PatternVariant::Unit { name }) => {
                let v = self
                    .variants
                    .input_variant(&t.pattern.group, name)
                    .ok_or_else(|| {
                        format!(
                            "unknown event variant '{}' in group '{}'",
                            name, t.pattern.group
                        )
                    })?;
                if !v.fields.is_empty() {
                    return Err("unit pattern on struct variant".into());
                }
                let _ = writeln!(
                    out,
                    "        if (in.kind == INPUT_{}) {{",
                    v.unique_name.to_uppercase()
                );
            }
            Some(PatternVariant::Struct { name, fields }) => {
                let v = self
                    .variants
                    .input_variant(&t.pattern.group, name)
                    .ok_or_else(|| {
                        format!(
                            "unknown event variant '{}' in group '{}'",
                            name, t.pattern.group
                        )
                    })?;
                if v.fields.len() != fields.len() {
                    return Err("pattern field count mismatch".into());
                }
                let pl = format!("in.payload.input_{}", v.unique_name.to_lowercase());
                let mut conds: Vec<String> =
                    vec![format!("in.kind == INPUT_{}", v.unique_name.to_uppercase())];
                for (i, pf) in fields.iter().enumerate() {
                    let fname = c_ident(&v.fields[i].0);
                    match &pf.pattern {
                        PatternExpr::Int { value } => conds.push(format!(
                            "{}.{} == {}",
                            pl,
                            fname,
                            int_c_literal(*value, None)
                        )),
                        PatternExpr::Bool { value } => conds.push(format!(
                            "{}.{} == {}",
                            pl,
                            fname,
                            if *value { "true" } else { "false" }
                        )),
                        PatternExpr::EnumVariant { path } => {
                            let base = c_ident(&path[0]);
                            let rest = path[1..]
                                .iter()
                                .map(|x| c_ident(x).to_uppercase())
                                .collect::<Vec<_>>()
                                .join("_");
                            conds.push(format!(
                                "{}.{} == {}_{}",
                                pl,
                                fname,
                                base.to_uppercase(),
                                rest
                            ));
                        }
                        _ => {}
                    }
                }
                let _ = writeln!(out, "        if ({}) {{", conds.join(" && "));
            }
        }

        // Bindings as local variables (in declared field order).
        let mut env = Env::for_module(m);
        let mut ctx = Ctx::default();
        for v in &m.vars {
            ctx.names
                .insert(v.name.clone(), format!("f->vars.{}", c_ident(&v.name)));
        }
        ctx.state_variants = m
            .enums
            .iter()
            .find(|e| e.name == "State")
            .map(|e| e.variants.iter().cloned().collect())
            .unwrap_or_default();
        ctx.names.insert("state".into(), "f->state".into());

        let mut bound_names: Vec<String> = Vec::new();
        if let Some(PatternVariant::Struct { name, fields, .. }) = &t.pattern.variant {
            let v = self
                .variants
                .input_variant(&t.pattern.group, name)
                .ok_or("pattern variant lookup")?;
            let pl = format!("in.payload.input_{}", v.unique_name.to_lowercase());
            // Reserved: identifiers this body uses unqualified inside the
            // binding scope (the commit call's `f` / `in` / `handler` /
            // `user`). A same-named binding would shadow them (see
            // c_binding_ident).
            let reserved: &[&str] = &["f", "in", "handler", "user"];
            let mut used_idents: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            for (i, pf) in fields.iter().enumerate() {
                if let PatternExpr::Bind { name } = &pf.pattern {
                    let fname = c_ident(&v.fields[i].0);
                    let ty = c_type(&v.fields[i].1).map_err(|e| e.to_string())?;
                    let ident = c_binding_ident(name, reserved, &mut used_idents);
                    let _ = writeln!(out, "            {} {} = {}.{};", ty, ident, pl, fname);
                    bound_names.push(ident.clone());
                    env.bindings.insert(
                        name.clone(),
                        crate::lang::validator::type_to_expr_type(&v.fields[i].1),
                    );
                    env.binding_idents.insert(name.clone(), ident);
                }
            }
        }
        for name in env.bindings.keys() {
            let ident = env
                .binding_idents
                .get(name)
                .cloned()
                .unwrap_or_else(|| c_ident(name));
            ctx.names.insert(name.clone(), ident);
        }

        // Pre-render every expression that may use the bindings, so a binding
        // that no guard/output/update references gets a `(void)` cast (the
        // local would otherwise trip gcc -Wall's unused-variable warning).
        let guard_str: Option<String> = t
            .guard
            .as_ref()
            .map(|g| gen_expr_c(g, &env, &ctx, m))
            .transpose()?;
        let outs: Vec<String> = t
            .emits
            .iter()
            .map(|o| self.output_expr_c(o, &env, &ctx))
            .collect::<Result<_, String>>()?;
        let assign_vals: Vec<String> = t
            .assignments
            .iter()
            .map(|a| gen_expr_c(&a.value, &env, &ctx, m))
            .collect::<Result<_, String>>()?;
        for n in &bound_names {
            let used = guard_str
                .as_deref()
                .map(|s| c_contains_ident(s, n))
                .unwrap_or(false)
                || outs.iter().any(|s| c_contains_ident(s, n))
                || assign_vals.iter().any(|s| c_contains_ident(s, n));
            if !used {
                let _ = writeln!(out, "            (void){n};");
            }
        }

        // Guard. `gen_expr_c` wraps a binary op in its own parens; dropping that
        // one redundant layer keeps a single-equality guard from rendering as
        // `if ((c == COLOR_GREEN))`, which clang -Wall flags (-Wparentheses-
        // equality) while gcc accepts.
        if let Some(gexpr) = &guard_str {
            let _ = writeln!(
                out,
                "            if ({}) {{",
                strip_redundant_outer_parens(gexpr)
            );
        }

        // Actions: outputs, next state, simultaneous var updates via temps.
        let _ = writeln!(
            out,
            "            output_t outs[MAX_OUTPUTS] = {{0}}; int n_out = {};",
            outs.len()
        );
        for (i, o) in outs.iter().enumerate() {
            let _ = writeln!(out, "            outs[{}] = {};", i, o);
        }

        if m.vars.is_empty() {
            let _ = writeln!(
                out,
                "            return rfs_commit(f, &in, outs, n_out, STATE_{}, &f->vars, handler, user);",
                c_ident(&t.next_state).to_uppercase()
            );
        } else {
            // Simultaneous update: start from current vars, evaluate all RHS
            // into temps (old values only), then assign.
            let _ = writeln!(out, "            vars_t tmp_vars = f->vars;");
            for (a, val) in t.assignments.iter().zip(assign_vals.iter()) {
                let ty = c_type(
                    &m.vars
                        .iter()
                        .find(|v| v.name == a.var)
                        .map(|v| &v.ty)
                        .unwrap_or(&Type::Bool),
                )
                .map_err(|e| e.to_string())?;
                let _ = writeln!(out, "            {} tmp_{} = {};", ty, c_ident(&a.var), val);
            }
            for a in &t.assignments {
                let _ = writeln!(
                    out,
                    "            tmp_vars.{} = tmp_{};",
                    c_ident(&a.var),
                    c_ident(&a.var)
                );
            }
            let _ = writeln!(
                out,
                "            return rfs_commit(f, &in, outs, n_out, STATE_{}, &tmp_vars, handler, user);",
                c_ident(&t.next_state).to_uppercase()
            );
        }

        if t.guard.is_some() {
            let _ = writeln!(out, "            }}");
        }
        let _ = writeln!(out, "        }}");
        Ok(out)
    }

    /// Render an output expression as a C initializer for `output_t`.
    fn output_expr_c(&self, o: &OutputExpr, env: &Env, ctx: &Ctx) -> Result<String, String> {
        let variant = match &o.variant {
            Some(v) => v.clone(),
            None => {
                let g = self
                    .module
                    .outputs
                    .iter()
                    .find(|g| g.name == o.group)
                    .ok_or("unknown output group")?;
                if g.variants.len() != 1 {
                    return Err("bare output ambiguous".into());
                }
                match &g.variants[0] {
                    ConstructorVariant::Unit { name } => name.clone(),
                    ConstructorVariant::Struct { name, .. } => name.clone(),
                }
            }
        };
        let v = self
            .variants
            .output_variant(&o.group, &variant)
            .ok_or("unknown output variant")?;
        if v.fields.is_empty() {
            return Ok(format!(
                "(output_t){{ .kind = OUTPUT_{} }}",
                v.unique_name.to_uppercase()
            ));
        }
        if v.fields.len() != o.args.len() {
            return Err(format!(
                "output {}({}) expects {} args, got {}",
                o.group,
                variant,
                v.fields.len(),
                o.args.len()
            ));
        }
        let pl = format!("payload.output_{}", v.unique_name.to_lowercase());
        let mut fields = vec![format!(".kind = OUTPUT_{}", v.unique_name.to_uppercase())];
        for (i, a) in o.args.iter().enumerate() {
            let val = gen_expr_c(a, env, ctx, self.module)?;
            fields.push(format!(".{}.{} = {}", pl, c_ident(&v.fields[i].0), val));
        }
        Ok(format!("(output_t){{ {} }}", fields.join(", ")))
    }
}

// ---------------------------------------------------------------------------
// Monitor-plan signal collection (shared by the C monitor rendering)
// ---------------------------------------------------------------------------

/// Collect distinct InputIs/OutputHas patterns from a plan tree, in first-
/// seen DFS order (used to number the per-monitor helper functions).
fn collect_signal_patterns<'p>(
    node: &'p MonNode,
    input_pats: &mut Vec<&'p EventPattern>,
    output_pats: &mut Vec<&'p OutputPattern>,
) {
    fn push<'p>(
        sig: &'p SignalExpr,
        input_pats: &mut Vec<&'p EventPattern>,
        output_pats: &mut Vec<&'p OutputPattern>,
    ) {
        let mut stack = vec![sig];
        while let Some(s) = stack.pop() {
            if let SignalExpr::Atom(SignalAtom::InputIs(p)) = s {
                if !input_pats.iter().any(|x| *x == p) {
                    input_pats.push(p);
                }
            } else if let SignalExpr::Atom(SignalAtom::OutputHas(p)) = s {
                if !output_pats.iter().any(|x| *x == p) {
                    output_pats.push(p);
                }
            }
            match s {
                SignalExpr::Not(inner) => stack.push(inner),
                SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                    stack.push(r);
                    stack.push(l);
                }
                _ => {}
            }
        }
    }
    match node {
        MonNode::DelayedCheck {
            antecedent,
            consequent,
            ..
        } => {
            push(antecedent, input_pats, output_pats);
            push(consequent, input_pats, output_pats);
        }
        MonNode::RangeCheck { expr, .. } => push(expr, input_pats, output_pats),
        MonNode::Obligation { trigger, body, .. } => {
            push(trigger, input_pats, output_pats);
            push(body, input_pats, output_pats);
        }
        MonNode::Persistent { trigger, inner, .. } => {
            push(trigger, input_pats, output_pats);
            collect_signal_patterns(inner, input_pats, output_pats);
        }
        MonNode::And(children) | MonNode::Or(children) => {
            for c in children {
                collect_signal_patterns(c, input_pats, output_pats);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Exact MC runtime support (Phase 4, D-P4-11)
// ---------------------------------------------------------------------------

/// Render the `mc_step_all` function used by the exact C MC runtime: for
/// `(state, input)`, the effects of EVERY enabled transition in firing order
/// (deterministic mode uses only the first effect; nondet mode explores all).
/// The on_error fallback is appended when no transition matched. Rendered from
/// the same IR with the same helpers as `fsm_step`, so both paths agree by
/// construction.
pub(crate) fn render_mc_step_all_c(module: &Module) -> Result<String, String> {
    let options = BackendOptions::default();
    let mut warnings = Vec::new();
    let gen = Gen::new(module, &options, PropertyMonitorMode::Off, &mut warnings)
        .map_err(|e| e.join("; "))?;
    gen.render_mc_step_all_body()
}

/// Collect the distinct input/output patterns of a signal in first-appearance
/// order (for helper emission + `gen_signal_c` index resolution).
pub(crate) fn collect_liv_signal_patterns<'a>(
    sig: &'a crate::codegen::monitor::SignalExpr,
) -> (
    Vec<&'a crate::lang::ir::EventPattern>,
    Vec<&'a crate::lang::ir::OutputPattern>,
) {
    let mut input_pats: Vec<&'a crate::lang::ir::EventPattern> = Vec::new();
    let mut output_pats: Vec<&'a crate::lang::ir::OutputPattern> = Vec::new();
    fn walk<'a>(
        sig: &'a crate::codegen::monitor::SignalExpr,
        input_pats: &mut Vec<&'a crate::lang::ir::EventPattern>,
        output_pats: &mut Vec<&'a crate::lang::ir::OutputPattern>,
    ) {
        match sig {
            crate::codegen::monitor::SignalExpr::Atom(
                crate::codegen::monitor::SignalAtom::InputIs(p),
            ) => {
                if !input_pats.contains(&p) {
                    input_pats.push(p);
                }
            }
            crate::codegen::monitor::SignalExpr::Atom(
                crate::codegen::monitor::SignalAtom::OutputHas(p),
            ) => {
                if !output_pats.contains(&p) {
                    output_pats.push(p);
                }
            }
            crate::codegen::monitor::SignalExpr::Not(inner) => walk(inner, input_pats, output_pats),
            crate::codegen::monitor::SignalExpr::And(l, r)
            | crate::codegen::monitor::SignalExpr::Or(l, r) => {
                walk(l, input_pats, output_pats);
                walk(r, input_pats, output_pats);
            }
            _ => {}
        }
    }
    walk(sig, &mut input_pats, &mut output_pats);
    (input_pats, output_pats)
}

/// Render a per-sample boolean evaluator for a temporal-operator-free formula
/// (Phase 4 task 7 liveness leaves; C mirror of rust_fsm's
/// `render_sample_formula_evaluator`). Emits unique input/output pattern
/// helpers plus `static int {name}(const rfs_sample_t* s)` returning 0/1.
pub(crate) fn render_liv_sample_evaluator_c(
    module: &Module,
    name: &str,
    formula: &Formula,
) -> Result<String, String> {
    let signal = crate::codegen::monitor::formula_to_signal(formula)
        .ok_or_else(|| "liveness subformula contains temporal operators".to_string())?;
    let options = BackendOptions::default();
    let mut warnings = Vec::new();
    let gen = Gen::new(module, &options, PropertyMonitorMode::Off, &mut warnings)
        .map_err(|e| e.join("; "))?;
    // Task 5B: a bind-bearing signal renders as ONE fused check function (the
    // captured locals are shared across the boolean structure); the per-pattern
    // helper path below cannot see the captures. A thin int wrapper keeps the
    // caller's `{name}(s)` contract.
    {
        if crate::codegen::monitor::needs_fused_rendering(&signal) {
            // Task 8D: liveness leaves sit outside obligation bodies.
            let fused = render_fused_check_c(
                module,
                &gen.variants,
                &signal,
                name,
                None,
                &[],
                &[],
                None,
                None,
            )?;
            return Ok(format!(
                "{fused}\nstatic int {name}(const rfs_sample_t* s) {{ return {name}_check(s); }}\n"
            ));
        }
    }
    let (input_pats, output_pats) = collect_liv_signal_patterns(&signal);
    let mut out = String::new();
    for (i, p) in input_pats.iter().enumerate() {
        out.push_str(
            &gen.input_is_sample_helper_c(name, i, p)
                .ok_or("unresolvable input pattern")?,
        );
    }
    for (i, p) in output_pats.iter().enumerate() {
        out.push_str(
            &gen.output_has_sample_helper_c(name, i, p)
                .ok_or("unresolvable output pattern")?,
        );
    }
    let expr = gen.gen_signal_c(&signal, name, &input_pats, &output_pats)?;
    out.push_str(&format!(
        "static int {name}(const rfs_sample_t* s) {{ return {expr}; }}\n"
    ));
    Ok(out)
}

impl<'a> Gen<'a> {
    /// Pattern condition for `mc_step_all` (mirrors the pattern part of
    /// `transition_block_c`; `in` is a local parameter there).
    fn mc_pattern_cond(&self, t: &Transition) -> Result<String, String> {
        match &t.pattern.variant {
            None => {
                let variants: Vec<&VariantInfo> = self
                    .variants
                    .inputs
                    .iter()
                    .filter(|v| v.group == t.pattern.group)
                    .collect();
                if variants.is_empty() {
                    return Err(format!("unknown event group '{}'", t.pattern.group));
                }
                let arms: Vec<String> = variants
                    .iter()
                    .map(|v| format!("in.kind == INPUT_{}", v.unique_name.to_uppercase()))
                    .collect();
                Ok(arms.join(" || "))
            }
            Some(PatternVariant::Unit { name }) => {
                let v = self
                    .variants
                    .input_variant(&t.pattern.group, name)
                    .ok_or_else(|| {
                        format!(
                            "unknown event variant '{}' in group '{}'",
                            name, t.pattern.group
                        )
                    })?;
                if !v.fields.is_empty() {
                    return Err("unit pattern on struct variant".into());
                }
                Ok(format!("in.kind == INPUT_{}", v.unique_name.to_uppercase()))
            }
            Some(PatternVariant::Struct { name, fields }) => {
                let v = self
                    .variants
                    .input_variant(&t.pattern.group, name)
                    .ok_or_else(|| {
                        format!(
                            "unknown event variant '{}' in group '{}'",
                            name, t.pattern.group
                        )
                    })?;
                if v.fields.len() != fields.len() {
                    return Err("pattern field count mismatch".into());
                }
                let pl = format!("in.payload.input_{}", v.unique_name.to_lowercase());
                let mut conds: Vec<String> =
                    vec![format!("in.kind == INPUT_{}", v.unique_name.to_uppercase())];
                for (i, pf) in fields.iter().enumerate() {
                    let fname = c_ident(&v.fields[i].0);
                    match &pf.pattern {
                        PatternExpr::Int { value } => conds.push(format!(
                            "{}.{} == {}",
                            pl,
                            fname,
                            int_c_literal(*value, None)
                        )),
                        PatternExpr::Bool { value } => conds.push(format!(
                            "{}.{} == {}",
                            pl,
                            fname,
                            if *value { "true" } else { "false" }
                        )),
                        PatternExpr::EnumVariant { path } => {
                            let base = c_ident(&path[0]);
                            let rest = path[1..]
                                .iter()
                                .map(|x| c_ident(x).to_uppercase())
                                .collect::<Vec<_>>()
                                .join("_");
                            conds.push(format!(
                                "{}.{} == {}_{}",
                                pl,
                                fname,
                                base.to_uppercase(),
                                rest
                            ));
                        }
                        _ => {}
                    }
                }
                Ok(conds.join(" && "))
            }
        }
    }

    /// Render the full `mc_step_all` C function (see [`render_mc_step_all_c`]).
    fn render_mc_step_all_body(&self) -> Result<String, String> {
        let m = self.module;
        let mut out = String::new();
        out.push_str(
            "typedef struct { state_t next_state; vars_t next_vars; output_t outputs[MAX_OUTPUTS]; int n_outputs; int transition_id; } mc_effect_t;\n",
        );
        // Contract: callers must zero-initialize the effects array
        // (`mc_effect_t effs[MC_MAX_EFFECTS] = {0};`). Only out[0..n) is written,
        // and gcc -O1+'s -Wmaybe-uninitialized cannot track writes through this
        // pointer, so it warns on reads of the unwritten tail unless the array
        // starts initialized (clang never warns; gcc -O0 does not either).
        out.push_str("// Callers must zero-initialize `out` (see the = {0} at each call site).\nstatic int mc_step_all(state_t state, const vars_t* vars, input_t in, mc_effect_t* out) {\n    int n = 0;\n");

        // Per-state firing order (identical to emit_fsm_impl).
        let mut state_order: Vec<&str> = Vec::new();
        let mut by_state: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (idx, t) in m.transitions.iter().enumerate() {
            if !by_state.contains_key(t.state.as_str()) {
                state_order.push(t.state.as_str());
            }
            by_state.entry(t.state.as_str()).or_default().push(idx);
        }
        for st in &state_order {
            let mut idxs: Vec<usize> = by_state.get(st).unwrap().clone();
            idxs.sort_by_key(|&k| std::cmp::Reverse(m.transitions[k].priority.unwrap_or(0)));
            out.push_str(&format!(
                "    if (state == STATE_{}) {{\n",
                c_ident(st).to_uppercase()
            ));
            for idx in idxs {
                let t = &m.transitions[idx];
                let cond = self.mc_pattern_cond(t)?;
                out.push_str(&format!("        if ({}) {{\n", cond));

                // Bindings as locals (same order/semantics as transition_block_c).
                let mut env = Env::for_module(m);
                let mut ctx = Ctx::default();
                for v in &m.vars {
                    ctx.names
                        .insert(v.name.clone(), format!("vars->{}", c_ident(&v.name)));
                }
                ctx.state_variants = m
                    .enums
                    .iter()
                    .find(|e| e.name == "State")
                    .map(|e| e.variants.iter().cloned().collect())
                    .unwrap_or_default();
                ctx.names.insert("state".into(), "state".into());
                let mut bound_names: Vec<String> = Vec::new();
                if let Some(PatternVariant::Struct { name, fields, .. }) = &t.pattern.variant {
                    let v = self
                        .variants
                        .input_variant(&t.pattern.group, name)
                        .ok_or("pattern variant lookup")?;
                    let pl = format!("in.payload.input_{}", v.unique_name.to_lowercase());
                    // Reserved: identifiers mc_step_all uses unqualified inside
                    // the binding scope - the guard's `state` / `vars`, and the
                    // effect body's array `out` + counter `n`. A same-named
                    // binding would shadow them (see c_binding_ident).
                    let reserved: &[&str] = &["state", "vars", "out", "n"];
                    let mut used_idents: std::collections::HashSet<String> =
                        std::collections::HashSet::new();
                    for (i, pf) in fields.iter().enumerate() {
                        if let PatternExpr::Bind { name } = &pf.pattern {
                            let fname = c_ident(&v.fields[i].0);
                            let ty = c_type(&v.fields[i].1).map_err(|e| e.to_string())?;
                            let ident = c_binding_ident(name, reserved, &mut used_idents);
                            out.push_str(&format!(
                                "            {} {} = {}.{};\n",
                                ty, ident, pl, fname
                            ));
                            bound_names.push(ident.clone());
                            env.bindings.insert(
                                name.clone(),
                                crate::lang::validator::type_to_expr_type(&v.fields[i].1),
                            );
                            env.binding_idents.insert(name.clone(), ident);
                        }
                    }
                }
                for name in env.bindings.keys() {
                    let ident = env
                        .binding_idents
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| c_ident(name));
                    ctx.names.insert(name.clone(), ident);
                }

                // Pre-render every expression that may use the bindings, so a
                // binding no guard/output/update references gets a `(void)`
                // cast (otherwise gcc -Wall warns about the unused local).
                let guard_str: Option<String> = t
                    .guard
                    .as_ref()
                    .map(|g| gen_expr_c(g, &env, &ctx, m))
                    .transpose()?;
                let outs: Vec<String> = t
                    .emits
                    .iter()
                    .map(|o| self.output_expr_c(o, &env, &ctx))
                    .collect::<Result<_, _>>()?;
                let assign_vals: Vec<String> = t
                    .assignments
                    .iter()
                    .map(|a| gen_expr_c(&a.value, &env, &ctx, m))
                    .collect::<Result<_, _>>()?;
                for n in &bound_names {
                    let used = guard_str
                        .as_deref()
                        .map(|s| c_contains_ident(s, n))
                        .unwrap_or(false)
                        || outs.iter().any(|s| c_contains_ident(s, n))
                        || assign_vals.iter().any(|s| c_contains_ident(s, n));
                    if !used {
                        out.push_str(&format!("            (void){n};\n"));
                    }
                }

                // Guard.
                // Same redundant-paren unwrap as the production guard above:
                // keep a single-equality guard from rendering as `if ((...))`.
                if let Some(gexpr) = &guard_str {
                    out.push_str(&format!(
                        "            if ({}) {{\n",
                        strip_redundant_outer_parens(gexpr)
                    ));
                }

                // Effect body (no commit: collect into `out[n]`).
                out.push_str("            {\n");
                out.push_str("                output_t outs[MAX_OUTPUTS];\n");
                out.push_str(&format!("                int n_out = {};\n", outs.len()));
                for (i, o) in outs.iter().enumerate() {
                    out.push_str(&format!("                outs[{}] = {};\n", i, o));
                }
                out.push_str(&format!(
                    "                state_t next_state = STATE_{};\n",
                    c_ident(&t.next_state).to_uppercase()
                ));
                if m.vars.is_empty() {
                    out.push_str("                vars_t new_vars = *vars;\n");
                } else {
                    out.push_str("                vars_t new_vars = *vars;\n");
                    for (a, val) in t.assignments.iter().zip(assign_vals.iter()) {
                        let ty = c_type(
                            m.vars
                                .iter()
                                .find(|v| v.name == a.var)
                                .map(|v| &v.ty)
                                .unwrap_or(&Type::Bool),
                        )
                        .map_err(|e| e.to_string())?;
                        out.push_str(&format!(
                            "                {} tmp_{} = {};\n",
                            ty,
                            c_ident(&a.var),
                            val
                        ));
                    }
                    for a in &t.assignments {
                        out.push_str(&format!(
                            "                new_vars.{} = tmp_{};\n",
                            c_ident(&a.var),
                            c_ident(&a.var)
                        ));
                    }
                }
                out.push_str("                out[n].next_state = next_state;\n");
                out.push_str("                out[n].next_vars = new_vars;\n");
                out.push_str(
                    "                for (int i = 0; i < n_out && i < MAX_OUTPUTS; i++) out[n].outputs[i] = outs[i];\n",
                );
                out.push_str("                out[n].n_outputs = n_out;\n");
                out.push_str(&format!(
                    "                out[n].transition_id = {};\n",
                    idx
                ));
                out.push_str("                n++;\n");
                out.push_str("            }\n");
                if t.guard.is_some() {
                    out.push_str("            }\n");
                }
                out.push_str("        }\n");
            }
            out.push_str("    }\n");
        }

        // on_error fallback: fires only when no transition matched the input.
        if let Some(oe) = &m.on_error {
            let env = Env::for_module(m);
            let mut ctx = Ctx::default();
            for v in &m.vars {
                ctx.names
                    .insert(v.name.clone(), format!("vars->{}", c_ident(&v.name)));
            }
            ctx.state_variants = m
                .enums
                .iter()
                .find(|e| e.name == "State")
                .map(|e| e.variants.iter().cloned().collect())
                .unwrap_or_default();
            ctx.names.insert("state".into(), "state".into());
            let outs: Vec<String> = oe
                .emits
                .iter()
                .map(|o| self.output_expr_c(o, &env, &ctx))
                .collect::<Result<_, _>>()?;
            out.push_str("    if (n == 0) {\n");
            out.push_str("        output_t outs[MAX_OUTPUTS];\n");
            out.push_str(&format!("        int n_out = {};\n", outs.len()));
            for (i, o) in outs.iter().enumerate() {
                out.push_str(&format!("        outs[{}] = {};\n", i, o));
            }
            out.push_str(&format!(
                "        out[n].next_state = STATE_{};\n",
                c_ident(&oe.next_state).to_uppercase()
            ));
            out.push_str("        out[n].next_vars = *vars;\n");
            out.push_str(
                "        for (int i = 0; i < n_out && i < MAX_OUTPUTS; i++) out[n].outputs[i] = outs[i];\n",
            );
            out.push_str("        out[n].n_outputs = n_out;\n");
            out.push_str("        out[n].transition_id = -1; // on_error fallback\n");
            out.push_str("        n++;\n");
            out.push_str("    }\n");
        }

        if m.transitions.is_empty() && m.on_error.is_none() {
            out.push_str("    (void)state; (void)vars; (void)in; (void)out;\n");
        }
        out.push_str("    return n;\n}\n");
        Ok(out)
    }
}

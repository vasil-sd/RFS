//! Semantic validation and expression typing for RFS IR.
//! Docs: dev:validator-overview, dev:validator-fatal-pass, dev:validator-typing, dev:validator-warnings, dev:deps-fn-validator, dev:algorithms-parser-validation, llm:validator

use crate::lang::fold::{const_fit, fold_const};
use crate::lang::ir::*;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub message: String,
}

impl ValidationError {
    fn new<T: Into<String>>(message: T) -> Self {
        Self {
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprType {
    Bool,
    Bit(u32),
    IntLit,
    Enum(String),
}

#[derive(Debug, Clone)]
pub struct Env {
    pub vars: HashMap<String, ExprType>,
    pub bindings: HashMap<String, ExprType>,
    /// RFS binding name -> the identifier actually emitted in the target
    /// language. Present only when codegen had to MANGLE a binding because
    /// it collided with an identifier used unqualified by the generated
    /// transition body (a shadowing bug class - see the backends' binding
    /// helpers). Empty means every binding is emitted under its plain name.
    pub binding_idents: HashMap<String, String>,
    pub state_variants: HashSet<String>,
    pub enums: HashMap<String, HashSet<String>>,
}

impl Env {
    pub fn for_module(module: &Module) -> Self {
        let mut vars = HashMap::new();
        for v in &module.vars {
            vars.insert(v.name.clone(), type_to_expr_type(&v.ty));
        }
        let mut state_variants = HashSet::new();
        let mut enums = HashMap::new();
        for e in &module.enums {
            let set: HashSet<String> = e.variants.iter().cloned().collect();
            if e.name == "State" {
                state_variants = set.clone();
            }
            enums.insert(e.name.clone(), set);
        }
        Self {
            vars,
            bindings: HashMap::new(),
            binding_idents: HashMap::new(),
            state_variants,
            enums,
        }
    }

    pub fn with_binding(mut self, name: String, ty: ExprType) -> Self {
        self.bindings.insert(name, ty);
        self
    }
}

pub fn type_to_expr_type(ty: &Type) -> ExprType {
    match ty {
        Type::Bool => ExprType::Bool,
        Type::Bit { width } => ExprType::Bit(*width),
        Type::Enum { name } => ExprType::Enum(name.clone()),
    }
}

pub fn validate_ir(ir: &Ir) -> Result<(), Vec<ValidationError>> {
    let mut errors = Vec::new();
    for module in &ir.modules {
        errors.extend(validate_module(module));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// v1.0 syntax version header format (Phase 6, D-P6-1): `X.Y` or `X.Y.Z`
/// with non-empty all-digit components - the regex `^\d+\.\d+(\.\d+)?$`
/// checked without a dependency.
pub fn is_valid_version_format(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    matches!(parts.len(), 2..=3)
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn validate_module(module: &Module) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    let env0 = Env::for_module(module);

    let state_variants: HashSet<String> = module
        .enums
        .iter()
        .find(|e| e.name == "State")
        .map(|e| e.variants.iter().cloned().collect())
        .unwrap_or_default();

    if state_variants.is_empty() {
        errors.push(ValidationError::new(format!(
            "module '{}' has no State enum variants",
            module.name
        )));
    }

    if let Some(init) = &module.initial_state {
        if !state_variants.contains(init) {
            errors.push(ValidationError::new(format!(
                "module '{}' initial state '{}' is not a State variant",
                module.name, init
            )));
        }
    } else if !module.transitions.is_empty() {
        errors.push(ValidationError::new(format!(
            "module '{}' has transitions but no initial state",
            module.name
        )));
    }

    // Terminal states (task 5D): a state declared `terminal` is one in which
    // traces may END normally - not a deadlock. Rules per the task-5C decision
    // table: each must name a State variant; a terminal state with any outgoing
    // transition is an error ("terminal" and "has successors" contradict); the
    // initial state declared terminal is an error (degenerate - every trace has
    // length 0). Multiple terminals are allowed.
    for t in &module.terminal_states {
        if !state_variants.contains(t) {
            errors.push(ValidationError::new(format!(
                "module '{}' terminal state '{}' is not a State variant",
                module.name, t
            )));
        }
        if module.transitions.iter().any(|tr| &tr.state == t) {
            errors.push(ValidationError::new(format!(
                "module '{}' terminal state '{}' has an outgoing transition - a terminal state must have no successors",
                module.name, t
            )));
        }
    }
    if let Some(init) = &module.initial_state {
        if module.terminal_states.contains(init) {
            errors.push(ValidationError::new(format!(
                "module '{}' initial state '{}' is declared terminal - a machine that is done before it starts is degenerate",
                module.name, init
            )));
        }
    }

    // Phase 6 v1.0 (D-P6-1): formalized syntax version header - when present
    // it must match X.Y or X.Y.Z. The parser accepts any quoted string (old
    // files still PARSE); this is a semantic error, consistent with the other
    // module-level checks. Specs without a header are legacy v0.x and remain
    // valid.
    if let Some(v) = &module.version {
        if !is_valid_version_format(v) {
            errors.push(ValidationError::new(format!(
                "module '{}' invalid version header '{}' (expected X.Y or X.Y.Z)",
                module.name, v
            )));
        }
    }

    for v in &module.vars {
        // Task 8C: value_at is a formula-language operator - rejected in
        // variable initializers (there is no "previous sample" at init).
        if expr_uses_value_at(&v.init) {
            errors.push(ValidationError::new(format!(
                "module '{}' var '{}' init: value_at is a formula-language operator and cannot be used in a variable initializer",
                module.name, v.name
            )));
            continue;
        }
        let mut warns = Vec::new();
        match type_expr(&v.init, &env0, &mut warns) {
            Err(e) => errors.push(ValidationError::new(format!(
                "module '{}' var '{}' init: {}",
                module.name, v.name, e
            ))),
            Ok(ty) => {
                // Rule 4 / requirement 5 (task 3L): a constant-expression init
                // must fit the var's declared width - both MC modes now reject
                // identically at validation (the task-3H divergence is gone).
                if matches!(ty, ExprType::IntLit) {
                    if let Type::Bit { width } = &v.ty {
                        match fold_const(&v.init) {
                            Ok(c) => {
                                if let Err(e) = const_fit(c, *width, &mut warns) {
                                    errors.push(ValidationError::new(format!(
                                        "module '{}' var '{}' init: {}",
                                        module.name, v.name, e
                                    )));
                                }
                            }
                            Err(e) => errors.push(ValidationError::new(format!(
                                "module '{}' var '{}' init: {}",
                                module.name, v.name, e
                            ))),
                        }
                    }
                }
            }
        }
    }

    for (idx, t) in module.transitions.iter().enumerate() {
        let label = format!("module '{}' transition #{}", module.name, idx);
        if !state_variants.contains(&t.state) {
            errors.push(ValidationError::new(format!(
                "{label}: state '{}' is not a State variant",
                t.state
            )));
        }
        if !state_variants.contains(&t.next_state) {
            errors.push(ValidationError::new(format!(
                "{label}: next state '{}' is not a State variant",
                t.next_state
            )));
        }

        let mut env = env0.clone();
        if let Err(e) = validate_event_pattern(&t.pattern, module, &mut env) {
            errors.push(ValidationError::new(format!("{label}: event pattern: {e}")));
        }

        if let Some(guard) = &t.guard {
            // Task 8C: value_at is a formula-language operator - rejected in
            // transition guards (a guard reads the current configuration only).
            if expr_uses_value_at(guard) {
                errors.push(ValidationError::new(format!(
                    "{label}: guard: value_at is a formula-language operator and cannot be used in a transition guard"
                )));
            } else if let Err(e) = type_expr(guard, &env, &mut Vec::new()) {
                errors.push(ValidationError::new(format!("{label}: guard: {e}")));
            } else if let Err(e) =
                type_expr(guard, &env, &mut Vec::new()).and_then(|ty| ty.must_bool("guard"))
            {
                errors.push(ValidationError::new(format!(
                    "{label}: guard must be bool: {e}"
                )));
            }
        }

        for a in &t.assignments {
            match env.vars.get(&a.var) {
                Some(_) => {}
                None => {
                    errors.push(ValidationError::new(format!(
                        "{label}: set unknown variable '{}'",
                        a.var
                    )));
                    continue;
                }
            }
            // Task 8C: value_at is a formula-language operator - rejected in
            // transition assignments (an assignment writes the current step).
            if expr_uses_value_at(&a.value) {
                errors.push(ValidationError::new(format!(
                    "{label}: set '{}': value_at is a formula-language operator and cannot be used in a transition assignment",
                    a.var
                )));
            }
            match type_expr(&a.value, &env, &mut Vec::new()) {
                Err(e) => {
                    errors.push(ValidationError::new(format!(
                        "{label}: set '{}': {e}",
                        a.var
                    )));
                }
                Ok(ty) => {
                    // Task 6A: the assignment value's type must equal the target
                    // variable's declared type - no implicit conversion (task 3L's
                    // principle, extended to set sites). A bare path value skips every
                    // binary-op typing site, so without this check a width mismatch
                    // validated and the engines disagreed (ref_mc/production stored
                    // unmasked values, generated MC masked, SMT-bounded panicked).
                    let vty = env.vars.get(&a.var).unwrap().clone();
                    match (&ty, &vty) {
                        (ExprType::Bit(n), ExprType::Bit(m)) if n == m => {}
                        (ExprType::Bit(n), ExprType::Bit(m)) => {
                            errors.push(ValidationError::new(format!(
                                "{label}: set '{}': width mismatch: value is bit<{n}>, variable is bit<{m}> - use an explicit cast: set {} = bit<{m}>(...)",
                                a.var, a.var
                            )));
                        }
                        (ExprType::Enum(x), ExprType::Enum(y)) if x == y => {}
                        (ExprType::Enum(x), ExprType::Enum(y)) => {
                            errors.push(ValidationError::new(format!(
                                "{label}: set '{}': enum mismatch: value is type '{x}', variable is type '{y}'",
                                a.var
                            )));
                        }
                        (ExprType::Bool, ExprType::Bool) => {}
                        (ExprType::IntLit, ExprType::Bit(n)) => {
                            // Rule 4 at set sites (task 3L enforced it at init/
                            // compare/arith/shift but not assignments): a constant
                            // must fit the width. The negative-constant WARNING is
                            // surfaced by module_warnings (validate_module discards
                            // local warns - the task-3L init-site precedent).
                            match fold_const(&a.value) {
                                Ok(c) => {
                                    if let Err(e) = const_fit(c, *n, &mut Vec::new()) {
                                        errors.push(ValidationError::new(format!(
                                            "{label}: set '{}': {e}",
                                            a.var
                                        )));
                                    }
                                }
                                Err(e) => errors.push(ValidationError::new(format!(
                                    "{label}: set '{}': {e}",
                                    a.var
                                ))),
                            }
                        }
                        _ => {
                            errors.push(ValidationError::new(format!(
                                "{label}: set '{}': type mismatch: value is {}, variable is {}",
                                a.var,
                                render_expr_type(&ty),
                                render_expr_type(&vty)
                            )));
                        }
                    }
                }
            }
        }

        for o in &t.emits {
            if let Err(e) = validate_output_expr(o, module, &env) {
                errors.push(ValidationError::new(format!("{label}: emit: {e}")));
            }
        }
    }

    // Phase 2: priority and ambiguity diagnostics (per state).
    let mut by_state: std::collections::BTreeMap<&str, Vec<&Transition>> =
        std::collections::BTreeMap::new();
    for t in &module.transitions {
        by_state.entry(&t.state).or_default().push(t);
    }
    for (state, ts) in &by_state {
        for i in 0..ts.len() {
            for j in (i + 1)..ts.len() {
                // Duplicate priorities are only a conflict when the two
                // transitions can match the same input (identical pattern);
                // numbers may be reused across different patterns.
                if ts[i].pattern == ts[j].pattern {
                    match (ts[i].priority, ts[j].priority) {
                        (Some(a), Some(b)) if a == b => {
                            errors.push(ValidationError::new(format!(
                                "module '{}' state '{}': duplicate priority {} for the same event pattern (transitions #{} and #{})",
                                module.name, state, a, ts[i].id, ts[j].id
                            )));
                        }
                        _ => {}
                    }
                }
                if ts[i].pattern == ts[j].pattern
                    && ts[i].priority.is_none()
                    && ts[j].priority.is_none()
                    && ts[i].guard == ts[j].guard
                {
                    // Identical pattern and identical guard (both absent or
                    // structurally equal): the second transition is shadowed.
                    errors.push(ValidationError::new(format!(
                        "module '{}' state '{}': duplicate transitions #{} and #{} - identical event pattern and guard; the second is unreachable",
                        module.name, state, ts[i].id, ts[j].id
                    )));
                }
            }
        }
    }

    // Phase 2: on_error block validation (no pattern bindings available).
    if let Some(oe) = &module.on_error {
        if !state_variants.contains(&oe.next_state) {
            errors.push(ValidationError::new(format!(
                "module '{}' on_error: next state '{}' is not a State variant",
                module.name, oe.next_state
            )));
        }
        for o in &oe.emits {
            if let Err(e) = validate_output_expr(o, module, &env0) {
                errors.push(ValidationError::new(format!(
                    "module '{}' on_error emit: {e}",
                    module.name
                )));
            }
        }
    }

    // Phase 3: duplicate prop/assume names would collide in generated monitor
    // struct names, so reject them early (D-P3-4).
    {
        let mut seen: HashSet<String> = HashSet::new();
        for p in module.properties.iter().chain(module.assumptions.iter()) {
            if !seen.insert(p.name.clone()) {
                errors.push(ValidationError::new(format!(
                    "module '{}' has duplicate property/assumption name '{}'",
                    module.name, p.name
                )));
            }
        }
    }

    for p in module.properties.iter().chain(module.assumptions.iter()) {
        if let Err(e) = type_formula(&p.formula, module, &env0, &mut Vec::new()) {
            errors.push(ValidationError::new(format!(
                "module '{}' property '{}': {}",
                module.name, p.name, e
            )));
        }
        if let Some(e) = bounded_always_error(&p.formula) {
            errors.push(ValidationError::new(format!(
                "module '{}' property '{}': {}",
                module.name, p.name, e
            )));
        }
    }

    errors
}

/// Phase 3 bound check (D-P3-2): `always[N]` requires N >= 1. Note that
/// `bounded_eventually[0]` stays legal and means "the body must hold at the
/// trigger sample itself".
fn bounded_always_error(f: &Formula) -> Option<String> {
    match f {
        Formula::BoundedAlways { bound, .. } if *bound < 1 => {
            Some("always[N] requires N >= 1".into())
        }
        Formula::Not { inner }
        | Formula::Next { inner }
        | Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::BoundedEventually { inner, .. }
        | Formula::Eventually { inner } => bounded_always_error(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right }
        | Formula::Until { left, right } => {
            bounded_always_error(left).or_else(|| bounded_always_error(right))
        }
        _ => None,
    }
}

fn pattern_variant_name(p: &PatternVariant) -> &str {
    match p {
        PatternVariant::Unit { name } => name,
        PatternVariant::Struct { name, .. } => name,
    }
}

/// Structural validation of an event/output PATTERN against a list of declared
/// constructor groups - group existence, V7 variant existence, field-count match,
/// unit/struct-shape match, and per-field literal fit (V8a). NO binding management:
/// a named field is treated purely as a pattern expression (`Bind` passes the fit
/// check unconditionally), so this serves BOTH the transition path (which adds binding
/// management on top) and the formula path (task 4B / P5 - formula patterns are
/// structurally validated like transitions but introduce no usable bindings, task 3F).
/// `kind` is "event" or "output" for the error messages.
fn validate_pattern_structure(
    groups: &[ConstructorGroup],
    kind: &str,
    group_name: &str,
    variant: &Option<PatternVariant>,
) -> Result<(), String> {
    let group = groups
        .iter()
        .find(|g| g.name == group_name)
        .ok_or_else(|| format!("unknown {} group '{}'", kind, group_name))?;

    let Some(variant) = variant else {
        return Ok(());
    };

    let vname = pattern_variant_name(variant).to_string();
    let decl = group
        .variants
        .iter()
        .find(|v| match v {
            ConstructorVariant::Unit { name } => name == &vname,
            ConstructorVariant::Struct { name, .. } => name == &vname,
        })
        .ok_or_else(|| {
            format!(
                "unknown {} variant '{}' in group '{}'",
                kind, vname, group.name
            )
        })?;

    match (decl, variant) {
        (ConstructorVariant::Unit { .. }, PatternVariant::Unit { .. }) => Ok(()),
        (
            ConstructorVariant::Struct { fields, .. },
            PatternVariant::Struct {
                fields: pfields, ..
            },
        ) => {
            if fields.len() != pfields.len() {
                return Err(format!(
                    "{} variant '{}' has {} fields, pattern has {}",
                    kind,
                    vname,
                    fields.len(),
                    pfields.len()
                ));
            }
            for (f, pf) in fields.iter().zip(pfields.iter()) {
                pattern_expr_compatible(&pf.pattern, &f.ty)
                    .map_err(|e| format!("field '{}': {}", f.name, e))?;
            }
            Ok(())
        }
        (ConstructorVariant::Unit { .. }, PatternVariant::Struct { .. }) => Err(format!(
            "{} variant '{}' is unit but pattern has fields",
            kind, vname
        )),
        (ConstructorVariant::Struct { .. }, PatternVariant::Unit { .. }) => Err(format!(
            "{} variant '{}' has fields but pattern is unit",
            kind, vname
        )),
    }
}

fn validate_event_pattern(
    pattern: &EventPattern,
    module: &Module,
    env: &mut Env,
) -> Result<(), String> {
    // Structural checks (group / variant / arity / unit-struct / fit) shared with
    // the formula path (task 4B / P5). Binding management follows.
    validate_pattern_structure(&module.events, "event", &pattern.group, &pattern.variant)?;

    // Transition-only: a named field binds a usable variable. The structural pass
    // just proved the group and variant exist, so re-locate the declared fields to
    // type each binding and reject duplicate names (the `unwrap`s are unreachable -
    // a missing group/variant would have failed the structural pass above).
    if let Some(PatternVariant::Struct {
        fields: pfields, ..
    }) = &pattern.variant
    {
        let vname = pattern_variant_name(
            pattern
                .variant
                .as_ref()
                .expect("matched a struct pattern above"),
        )
        .to_string();
        let group = module
            .events
            .iter()
            .find(|g| g.name == pattern.group)
            .expect("structural pass proved the group exists");
        let decl = group
            .variants
            .iter()
            .find(|v| match v {
                ConstructorVariant::Unit { name } => name == &vname,
                ConstructorVariant::Struct { name, .. } => name == &vname,
            })
            .expect("structural pass proved the variant exists");
        if let ConstructorVariant::Struct { fields, .. } = decl {
            let mut seen = HashSet::new();
            for (f, pf) in fields.iter().zip(pfields.iter()) {
                if let Some(name) = &pf.name {
                    if !seen.insert(name.clone()) {
                        return Err(format!("duplicate pattern binding '{}'", name));
                    }
                    env.bindings.insert(name.clone(), type_to_expr_type(&f.ty));
                }
            }
        }
    }
    Ok(())
}

fn pattern_expr_compatible(pe: &PatternExpr, ty: &Type) -> Result<(), String> {
    match (pe, ty) {
        (PatternExpr::Wildcard, _) => Ok(()),
        (PatternExpr::Bind { .. }, _) => Ok(()),
        (PatternExpr::Int { value }, Type::Bit { width }) => {
            let max = if *width >= 64 {
                u64::MAX
            } else {
                (1u64 << width) - 1
            };
            if *value > max {
                Err(format!("literal {} does not fit bit<{}>", value, width))
            } else {
                Ok(())
            }
        }
        (PatternExpr::Int { .. }, Type::Bool) => Err("integer literal cannot match bool".into()),
        (PatternExpr::Int { .. }, Type::Enum { .. }) => {
            Err("integer literal cannot match enum".into())
        }
        (PatternExpr::Bool { value: _ }, Type::Bool) => Ok(()),
        (PatternExpr::Bool { .. }, _) => Err("boolean literal cannot match non-bool".into()),
        (PatternExpr::EnumVariant { path }, Type::Enum { name }) => {
            if path.first().map(|s| s.as_str()) == Some(name.as_str()) && path.len() >= 2 {
                Ok(())
            } else {
                Err(format!(
                    "enum variant path {:?} does not match enum {}",
                    path, name
                ))
            }
        }
        (PatternExpr::EnumVariant { .. }, _) => {
            Err("enum variant pattern cannot match non-enum".into())
        }
    }
}

fn validate_output_expr(o: &OutputExpr, module: &Module, env: &Env) -> Result<(), String> {
    let group = module
        .outputs
        .iter()
        .find(|g| g.name == o.group)
        .ok_or_else(|| format!("unknown output group '{}'", o.group))?;

    let variant_name = match &o.variant {
        Some(v) => v.clone(),
        None => {
            if group.variants.len() == 1 {
                match &group.variants[0] {
                    ConstructorVariant::Unit { name } => name.clone(),
                    ConstructorVariant::Struct { name, .. } => name.clone(),
                }
            } else {
                return Err(format!(
                    "bare output '{}' is ambiguous; name a variant",
                    o.group
                ));
            }
        }
    };

    let decl = group
        .variants
        .iter()
        .find(|v| match v {
            ConstructorVariant::Unit { name } => name == &variant_name,
            ConstructorVariant::Struct { name, .. } => name == &variant_name,
        })
        .ok_or_else(|| {
            format!(
                "unknown output variant '{}' in group '{}'",
                variant_name, o.group
            )
        })?;

    let field_count = match decl {
        ConstructorVariant::Unit { .. } => 0,
        ConstructorVariant::Struct { fields, .. } => fields.len(),
    };
    if o.args.len() != field_count {
        return Err(format!(
            "output '{}' has {} args, variant expects {}",
            variant_name,
            o.args.len(),
            field_count
        ));
    }
    if let ConstructorVariant::Struct { fields, .. } = decl {
        for (arg, f) in o.args.iter().zip(fields.iter()) {
            // Task 8C: value_at is a formula-language operator - rejected in
            // emit arguments (an emit produces the current step's output).
            if expr_uses_value_at(arg) {
                return Err(format!(
                    "arg for '{}': value_at is a formula-language operator and cannot be used in an emit argument",
                    f.name
                ));
            }
            let ty = type_expr(arg, env, &mut Vec::new())
                .map_err(|e| format!("arg for '{}': {}", f.name, e))?;
            let expected = type_to_expr_type(&f.ty);
            ty.compatible_with(&expected)
                .map_err(|e| format!("arg for '{}': {}", f.name, e))?;
        }
    }
    Ok(())
}

/// Type an expression under the explicit no-implicit-conversion rules (task 3L).
/// `warns` collects rule-4 negative-constant conversion warnings (non-fatal);
/// fatal fit errors are returned as `Err`. A constant expression (`IntLit`) is
/// a FULL-PRECISION integer literal - it carries no width of its own and is
/// checked against a bit<N> context only where it meets one (rule 4).
pub fn type_expr(e: &Expr, env: &Env, warns: &mut Vec<String>) -> Result<ExprType, String> {
    match e {
        Expr::Int { .. } => Ok(ExprType::IntLit),
        Expr::Bool { .. } => Ok(ExprType::Bool),
        Expr::Path { path } => resolve_path(path, env),
        // Explicit conversion cast (task 3L): types as Bit(width); the operand
        // must be a bitvector - a constant expression is legal (the cast IS the
        // explicit conversion), bool/enum are rejected.
        Expr::Cast { width, expr } => {
            let ty = type_expr(expr, env, warns)?;
            match ty {
                ExprType::Bit(_) | ExprType::IntLit => Ok(ExprType::Bit(*width)),
                _ => Err("cast operand must be a bitvector".into()),
            }
        }
        // Task 8C: sample-designated evaluation. Types as its inner expression's
        // type (any expression type: bool, bit<N>, enum). No nested value_at -
        // every occurrence is a single-step reference (structural check).
        Expr::ValueAt { inner, .. } => {
            if expr_uses_value_at(inner) {
                return Err(
                    "nested value_at is not allowed - each value_at is a single-step reference"
                        .into(),
                );
            }
            type_expr(inner, env, warns)
        }
        Expr::Unary { op, expr } => {
            let ty = type_expr(expr, env, warns)?;
            match op {
                UnaryOp::Not => {
                    ty.must_bool("operand of !")?;
                    Ok(ExprType::Bool)
                }
                // A bare constant under ~ / - stays a full-precision constant
                // (no bit<8> default - task 3L rule 1).
                UnaryOp::BitNot | UnaryOp::Neg => match ty {
                    ExprType::Bit(w) => Ok(ExprType::Bit(w)),
                    ExprType::IntLit => Ok(ExprType::IntLit),
                    _ => Err(format!(
                        "{} requires bitvector",
                        if matches!(op, UnaryOp::Neg) {
                            "negation"
                        } else {
                            "bit_not"
                        }
                    )),
                },
            }
        }
        Expr::Binary { op, left, right } => {
            let l = type_expr(left, env, warns)?;
            let r = type_expr(right, env, warns)?;
            binary_type(*op, left, right, &l, &r, warns)
        }
    }
}

fn resolve_path(path: &[String], env: &Env) -> Result<ExprType, String> {
    if path.is_empty() {
        return Err("empty path".into());
    }
    if path.len() == 1 {
        let name = &path[0];
        if name == "state" {
            return Ok(ExprType::Enum("State".into()));
        }
        if let Some(ty) = env.bindings.get(name) {
            return Ok(ty.clone());
        }
        if let Some(ty) = env.vars.get(name) {
            return Ok(ty.clone());
        }
        if env.state_variants.contains(name) {
            return Ok(ExprType::Enum("State".into()));
        }
        return Err(format!("unknown identifier '{}'", name));
    }

    let enum_name = &path[0];
    let variant = path
        .get(1)
        .ok_or_else(|| "enum path too short".to_string())?;
    let variants = env
        .enums
        .get(enum_name)
        .ok_or_else(|| format!("unknown enum type '{}'", enum_name))?;
    if !variants.contains(variant) {
        return Err(format!(
            "unknown variant '{}' in enum '{}'",
            variant, enum_name
        ));
    }
    if path.len() > 2 {
        return Err(format!("unsupported path length {}", path.len()));
    }
    Ok(ExprType::Enum(enum_name.clone()))
}

/// Display form of an expression type for diagnostic messages (task 6A).
fn render_expr_type(ty: &ExprType) -> String {
    match ty {
        ExprType::Bool => "bool".to_string(),
        ExprType::Bit(n) => format!("bit<{n}>"),
        ExprType::IntLit => "integer literal (full precision)".to_string(),
        ExprType::Enum(name) => format!("enum '{name}'"),
    }
}

fn binary_type(
    op: BinOp,
    left: &Expr,
    right: &Expr,
    l: &ExprType,
    r: &ExprType,
    warns: &mut Vec<String>,
) -> Result<ExprType, String> {
    match op {
        BinOp::LogicAnd | BinOp::LogicOr => {
            l.must_bool("left operand")?;
            r.must_bool("right operand")?;
            Ok(ExprType::Bool)
        }
        BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            compare_types(left, right, l, r, warns)?;
            Ok(ExprType::Bool)
        }
        BinOp::Plus | BinOp::Minus | BinOp::Star | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
            // Bool &/| act as logical connectives (preserved from before 3L).
            if matches!(op, BinOp::BitAnd | BinOp::BitOr)
                && matches!(l, ExprType::Bool)
                && matches!(r, ExprType::Bool)
            {
                return Ok(ExprType::Bool);
            }
            arith_bit_type(left, right, l, r, warns)
        }
        BinOp::ShiftLeft | BinOp::ShiftRight => shift_type(left, right, l, r, warns),
    }
}

/// Arithmetic / bitwise (non-bool) operand typing: equal widths required;
/// a constant meeting a bit<N> operand goes through rule 4; two constants form
/// a full-precision constant (no width cap).
fn arith_bit_type(
    left: &Expr,
    right: &Expr,
    l: &ExprType,
    r: &ExprType,
    warns: &mut Vec<String>,
) -> Result<ExprType, String> {
    match (l, r) {
        (ExprType::Bit(a), ExprType::Bit(b)) => {
            if a != b {
                return Err(format!("bitwidth mismatch: bit<{}> vs bit<{}>", a, b));
            }
            Ok(ExprType::Bit(*a))
        }
        (ExprType::IntLit, ExprType::Bit(b)) => {
            const_fit(fold_const(left)?, *b, warns)?;
            Ok(ExprType::Bit(*b))
        }
        (ExprType::Bit(b), ExprType::IntLit) => {
            const_fit(fold_const(right)?, *b, warns)?;
            Ok(ExprType::Bit(*b))
        }
        (ExprType::IntLit, ExprType::IntLit) => Ok(ExprType::IntLit),
        _ => Err("bitwise/arithmetic operator requires bitvector operands".into()),
    }
}

/// Shift typing: the result takes the shifted VALUE's width; a constant value
/// shifted by a VARIABLE amount takes the shift amount's width (the refinement);
/// two constants form a full-precision constant. The right operand must be a
/// bitvector or integer literal.
fn shift_type(
    left: &Expr,
    _right: &Expr,
    l: &ExprType,
    r: &ExprType,
    warns: &mut Vec<String>,
) -> Result<ExprType, String> {
    if matches!(r, ExprType::Bool | ExprType::Enum(_)) {
        return Err("shift right operand must be bitvector or integer literal".into());
    }
    match (l, r) {
        (ExprType::Bit(a), _) => Ok(ExprType::Bit(*a)),
        (ExprType::IntLit, ExprType::Bit(b)) => {
            const_fit(fold_const(left)?, *b, warns)?;
            Ok(ExprType::Bit(*b))
        }
        (ExprType::IntLit, ExprType::IntLit) => Ok(ExprType::IntLit),
        _ => Err("shift left operand must be bitvector".into()),
    }
}

/// Comparison typing: equal types, or a constant meeting a bit<N> operand via
/// rule 4 (decision (d): "any operation" includes comparisons - truncating
/// `x == 300` to `x == 44` would silently change meaning). Two constants
/// compare at full precision.
fn compare_types(
    left: &Expr,
    right: &Expr,
    l: &ExprType,
    r: &ExprType,
    warns: &mut Vec<String>,
) -> Result<(), String> {
    match (l, r) {
        (a, b) if a == b => Ok(()),
        (ExprType::IntLit, ExprType::Bit(b)) => const_fit(fold_const(left)?, *b, warns),
        (ExprType::Bit(b), ExprType::IntLit) => const_fit(fold_const(right)?, *b, warns),
        (ExprType::IntLit, ExprType::Bool) | (ExprType::Bool, ExprType::IntLit) => {
            Err("integer literal cannot be used as bool".into())
        }
        (a, b) => Err(format!("type mismatch: {:?} vs {:?}", a, b)),
    }
}

impl ExprType {
    fn must_bool(&self, what: &str) -> Result<(), String> {
        match self {
            ExprType::Bool => Ok(()),
            other => Err(format!("{} must be bool, found {:?}", what, other)),
        }
    }

    /// Lenient type conformance for OUTPUT-PATTERN argument checking (the V8a/
    /// V8b pattern-matching surface, which task 3L deliberately leaves as-is):
    /// a literal adapts to the field's bitvector type; equal types match.
    fn compatible_with(&self, other: &ExprType) -> Result<(), String> {
        match (self, other) {
            (ExprType::IntLit, ExprType::Bit(_)) | (ExprType::Bit(_), ExprType::IntLit) => Ok(()),
            (a, b) if a == b => Ok(()),
            (ExprType::IntLit, ExprType::Bool) | (ExprType::Bool, ExprType::IntLit) => {
                Err("integer literal cannot be used as bool".into())
            }
            (a, b) => Err(format!("type mismatch: {:?} vs {:?}", a, b)),
        }
    }
}

pub fn is_safety_formula(f: &Formula) -> bool {
    match f {
        // Liveness obligations are not safety formulas (D-P4-8).
        Formula::BoundedEventually { .. } | Formula::Eventually { .. } | Formula::Until { .. } => {
            false
        }
        Formula::Not { inner }
        | Formula::Next { inner }
        | Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. } => is_safety_formula(inner),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right } => is_safety_formula(left) && is_safety_formula(right),
        Formula::InputIs { .. } | Formula::OutputHas { .. } | Formula::Expr { .. } => true,
    }
}

/// A formula-pattern binding established by an `input_is` atom (task 5B): the
/// bound name's type (for type-identity-by-name) and the group of the
/// establishing atom (for the degenerate same-name-different-group warning).
#[derive(Debug, Clone)]
struct BoundInfo {
    ty: ExprType,
    group: String,
    /// Task 8B: which atom kind established the binding. The degenerate
    /// same-name-different-group warning applies only to two `input_is` atoms
    /// (at most one input fires per sample, so their conjunction can never
    /// hold); an `output_has` capture never makes a cross-group conjunction
    /// unsatisfiable (a sample carries a vector of outputs).
    from_input: bool,
    /// Task 8B.6: true once the binding has crossed a temporal barrier - the
    /// use is at a DIFFERENT sample than the establishment (trigger-time
    /// capture), so a cross-group constraint there is the flagship correlation,
    /// not a same-sample degeneracy: the warning is suppressed.
    barriered: bool,
}

pub fn type_formula(
    f: &Formula,
    module: &Module,
    env: &Env,
    warns: &mut Vec<String>,
) -> Result<(), String> {
    // Task 5B + 8B: formula `input_is` / `output_has` patterns bind named fields
    // (evaluation-order dominance). The walk starts with no bindings in scope;
    // each dominating atom extends the set for the positions to its right. A
    // temporal body sees the bindings established OUTSIDE it (task 8B's outside-in
    // flow - the use references the trigger-time capture), but binds introduced
    // inside never escape it.
    let mut bound: HashMap<String, BoundInfo> = HashMap::new();
    // Task 8D: a top-level one-shot `bounded_eventually[N]` has a trigger sample
    // (sample 0) - its body is an obligation body. Every other top form has none.
    let trig = matches!(f, Formula::BoundedEventually { .. });
    type_formula_dom(f, module, env, &mut bound, warns, trig)
}

/// The evaluation-order-dominance walk (task 5B, extended to cross-sample uses by
/// task 8B). A bound name is in scope at a position iff every left-to-right
/// short-circuit path reaching it has already matched the binding atom. `bound`
/// carries the names established by atoms that dominate the current position; it
/// is extended as the walk proceeds left to right through `And`/`Implies`
/// antecedents, and reset across `Or` boundaries where a bind cannot reach.
/// Temporal nodes pass the outer bindings INTO their bodies (outside-in) but
/// discard any captures introduced inside (the inside-out barrier).
///
/// Task 8D: `trig` is true at positions where a TRIGGER SAMPLE is defined -
/// inside the body of a `bounded_eventually[N]` or `always` that is the direct
/// consequent of an implication (`A -> be[N](B)` / `A -> always(B)`, including
/// always-wrapped reactive forms), or inside a top-level one-shot BE (trigger =
/// sample 0). The flag is inherited by the obligation body's whole subtree;
/// everywhere else there is no trigger sample and `value_at(trigger, ...)` /
/// `value_at(trigger_prev, ...)` are rejected.
fn type_formula_dom(
    f: &Formula,
    module: &Module,
    env: &Env,
    bound: &mut HashMap<String, BoundInfo>,
    warns: &mut Vec<String>,
    trig: bool,
) -> Result<(), String> {
    match f {
        Formula::Expr { expr } => {
            // Task 8D: the obligation-scoping rule - a trigger reference outside
            // an obligation body has no referent (no antecedent anchors a
            // trigger sample there).
            if !trig && expr_uses_value_at_trigger(expr) {
                return Err(
                    "value_at(trigger, ...) / value_at(trigger_prev, ...) are only defined inside an obligation body - a bounded_eventually[N] or always consequent of an implication, or a top-level bounded_eventually (trigger sample 0); no trigger sample exists here".into(),
                );
            }
            // Type the expression with the currently-bound names populated so
            // `resolve_path` finds them (type identity is enforced at the bind /
            // constraint sites, not here).
            let mut env2 = env.clone();
            for (name, info) in bound.iter() {
                env2.bindings.insert(name.clone(), info.ty.clone());
            }
            let ty = type_expr(expr, &env2, warns)?;
            ty.must_bool("formula expression")?;
            Ok(())
        }
        Formula::InputIs { pattern } => check_pattern_group(pattern, module, bound, warns),
        Formula::OutputHas { pattern } => check_output_pattern_group(pattern, module, bound, warns),
        // `Not`: the body is reached only on the same paths as its parent, so the
        // outer bindings stay in scope inside; but a bind introduced INSIDE the
        // Not must not escape it (the parent's right side is reached when the Not
        // result is what it is, independent of any inner capture). Walk a clone.
        Formula::Not { inner } => {
            let mut inner_bound = bound.clone();
            type_formula_dom(inner, module, env, &mut inner_bound, warns, trig)
        }
        // `And`: left-to-right. The right side is evaluated only after the left
        // held, so every bind the left established dominates the right. Walk left
        // (extending `bound`), then right with the extended set. The trigger
        // context flows through unchanged.
        Formula::And { left, right } => {
            type_formula_dom(left, module, env, bound, warns, trig)?;
            type_formula_dom(right, module, env, bound, warns, trig)
        }
        // `Implies`: left-to-right as for And. Task 8D: when the consequent is
        // DIRECTLY a `bounded_eventually[N]` or `always`, its body is an
        // obligation body - the trigger sample is the antecedent's sample, so the
        // body walks with `trig = true`. Any other consequent shape keeps the
        // outer context (a BE buried under an And in the consequent is not "the
        // consequent" - strict reading of the scoping rule).
        Formula::Implies { left, right } => {
            type_formula_dom(left, module, env, bound, warns, trig)?;
            match &**right {
                Formula::BoundedEventually { inner, .. } | Formula::Always { inner } => {
                    type_formula_dom(inner, module, env, bound, warns, true)
                }
                other => type_formula_dom(other, module, env, bound, warns, trig),
            }
        }
        // `Or`: the right side is reached only when the left FAILED (short-circuit),
        // so a bind in the left never dominates the right. Walk each side with its
        // own copy of the OUTER bindings; neither side's captures leak to the other.
        Formula::Or { left, right } => {
            let mut l_bound = bound.clone();
            type_formula_dom(left, module, env, &mut l_bound, warns, trig)?;
            let mut r_bound = bound.clone();
            type_formula_dom(right, module, env, &mut r_bound, warns, trig)
        }
        // Temporal nodes (task 8B): the V1 co-evaluation gate is deleted - outer
        // bindings flow INTO the body (outside-in: a use inside references the
        // trigger-time capture established outside), but binds introduced INSIDE
        // never escape it (the parent's other side is reached independently of any
        // inner capture) - walk a clone, discard its extensions.
        Formula::Next { inner }
        | Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::Eventually { inner }
        | Formula::BoundedEventually { inner, .. } => {
            let mut inner_bound = bound.clone();
            // Task 8B.6: the body evaluates at a LATER sample than the
            // establishment - mark inherited bindings barriered so a cross-group
            // constraint inside is the flagship correlation, not a same-sample
            // degeneracy (the warning is suppressed for them).
            for info in inner_bound.values_mut() {
                info.barriered = true;
            }
            // Task 8D: the trigger context is inherited by the whole subtree of
            // an obligation body (a next/until/nested-temporal inside the body
            // still refers to the same trigger sample).
            type_formula_dom(inner, module, env, &mut inner_bound, warns, trig)
        }
        // `Until`: both operands sit under the temporal node and see the outer
        // bindings (outside-in), but neither operand's captures leak to the other
        // - each walks its own clone of the outer set. Both operands evaluate at
        // later samples than the establishment, so their inherited bindings are
        // barriered too (task 8B.6).
        Formula::Until { left, right } => {
            let mut l_bound = bound.clone();
            for info in l_bound.values_mut() {
                info.barriered = true;
            }
            type_formula_dom(left, module, env, &mut l_bound, warns, trig)?;
            let mut r_bound = bound.clone();
            for info in r_bound.values_mut() {
                info.barriered = true;
            }
            type_formula_dom(right, module, env, &mut r_bound, warns, trig)
        }
    }
}

/// Task 5B: an `input_is` pattern's named fields BIND (name not yet in scope) or
/// CONSTRAIN (name already bound - type identity by name). Structural validation
/// (task 4B / P5) runs first and is unchanged.
fn check_pattern_group(
    pattern: &EventPattern,
    module: &Module,
    bound: &mut HashMap<String, BoundInfo>,
    warns: &mut Vec<String>,
) -> Result<(), String> {
    validate_pattern_structure(&module.events, "event", &pattern.group, &pattern.variant)?;
    let Some(PatternVariant::Struct {
        fields: pfields, ..
    }) = &pattern.variant
    else {
        return Ok(()); // bare group / unit variant: no named fields
    };
    let vname = pattern_variant_name(pattern.variant.as_ref().expect("struct pattern")).to_string();
    let group = module
        .events
        .iter()
        .find(|g| g.name == pattern.group)
        .expect("structural pass proved the group exists");
    let decl = group
        .variants
        .iter()
        .find(|v| match v {
            ConstructorVariant::Unit { name } => name == &vname,
            ConstructorVariant::Struct { name, .. } => name == &vname,
        })
        .expect("structural pass proved the variant exists");
    let Some(fields) = (match decl {
        ConstructorVariant::Struct { fields, .. } => Some(fields),
        _ => None,
    }) else {
        return Ok(());
    };
    for (f, pf) in fields.iter().zip(pfields.iter()) {
        if let PatternExpr::Bind { name } = &pf.pattern {
            let fty = type_to_expr_type(&f.ty);
            match bound.get(name) {
                None => {
                    bound.insert(
                        name.clone(),
                        BoundInfo {
                            ty: fty,
                            group: pattern.group.clone(),
                            from_input: true,
                            barriered: false,
                        },
                    );
                }
                Some(existing) => {
                    if existing.ty != fty {
                        return Err(format!(
                            "bound name '{name}' has type {:?} from input_is group '{}', but this input_is field is {:?} - bound names require identical types (no implicit conversion)",
                            existing.ty, existing.group, fty
                        ));
                    }
                    // Task 8B: the degenerate warning extends to cross-group
                    // constraints generally - it fires exactly when TWO input_is
                    // atoms of different groups share a name AT THE SAME SAMPLE
                    // (at most one input fires per sample, so their conjunction
                    // can never hold). An output_has-established binding
                    // constrained here is the flagship correlation and stays
                    // satisfiable - no warning. A barriered binding (task 8B.6)
                    // is constrained at a LATER sample than it was established,
                    // so the two groups never co-occur - no warning either.
                    if existing.from_input && existing.group != pattern.group && !existing.barriered
                    {
                        warns.push(format!(
                            "bound name '{name}' is established by input_is group '{}' and constrained by a different group '{}' - at most one input fires per sample, so this conjunction can never hold",
                            existing.group, pattern.group
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Task 8B: an `output_has` pattern's named fields BIND when not yet in scope
/// (the first matching output in emission order establishes the value - the
/// atom's truth is unchanged by the capture) and CONSTRAIN when already bound
/// (type identity by name). Structural validation runs first.
fn check_output_pattern_group(
    pattern: &OutputPattern,
    module: &Module,
    bound: &mut HashMap<String, BoundInfo>,
    _warns: &mut Vec<String>,
) -> Result<(), String> {
    validate_pattern_structure(&module.outputs, "output", &pattern.group, &pattern.variant)?;
    let Some(PatternVariant::Struct {
        fields: pfields, ..
    }) = &pattern.variant
    else {
        return Ok(());
    };
    let vname = pattern_variant_name(pattern.variant.as_ref().expect("struct pattern")).to_string();
    let group = module
        .outputs
        .iter()
        .find(|g| g.name == pattern.group)
        .expect("structural pass proved the group exists");
    let decl = group
        .variants
        .iter()
        .find(|v| match v {
            ConstructorVariant::Unit { name } => name == &vname,
            ConstructorVariant::Struct { name, .. } => name == &vname,
        })
        .expect("structural pass proved the variant exists");
    let Some(fields) = (match decl {
        ConstructorVariant::Struct { fields, .. } => Some(fields),
        _ => None,
    }) else {
        return Ok(());
    };
    for (f, pf) in fields.iter().zip(pfields.iter()) {
        if let PatternExpr::Bind { name } = &pf.pattern {
            let fty = type_to_expr_type(&f.ty);
            match bound.get(name) {
                None => {
                    // Task 8B: a not-yet-bound name CAPTURES (first-match-in-
                    // emission-order; the decision record is in the task file's
                    // Changes in design decisions).
                    bound.insert(
                        name.clone(),
                        BoundInfo {
                            ty: fty,
                            group: pattern.group.clone(),
                            from_input: false,
                            barriered: false,
                        },
                    );
                }
                Some(existing) => {
                    if existing.ty != fty {
                        return Err(format!(
                            "output_has field '{name}' has type {:?} but bound name '{name}' is {:?} - bound names require identical types",
                            fty, existing.ty
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Phase 2 non-fatal diagnostics (warnings): unreachable states, dead events,
// unused variables, impossible guards. These never block code generation; the
// CLI and codegen surface them as warnings.
// ---------------------------------------------------------------------------

/// Collect all identifier segments referenced by an expression.
/// Task 5B: the names a formula DEPENDS on: expression path identifiers and
/// `output_has` pattern bind fields. `input_is` binds establish names - they
/// are not uses. Shared by the input-abstraction concreteness rules in both MC
/// engines (exact + SMT-bounded).
pub(crate) fn collect_formula_used_names(f: &Formula, out: &mut HashSet<String>) {
    match f {
        Formula::Expr { expr } => collect_names(expr, out),
        Formula::OutputHas { pattern } => {
            if let Some(PatternVariant::Struct { fields, .. }) = &pattern.variant {
                for pf in fields {
                    if let PatternExpr::Bind { name } = &pf.pattern {
                        out.insert(name.clone());
                    }
                }
            }
        }
        Formula::InputIs { .. } => {}
        Formula::Not { inner }
        | Formula::Next { inner }
        | Formula::Always { inner }
        | Formula::BoundedAlways { inner, .. }
        | Formula::Eventually { inner }
        | Formula::BoundedEventually { inner, .. } => collect_formula_used_names(inner, out),
        Formula::And { left, right }
        | Formula::Or { left, right }
        | Formula::Implies { left, right }
        | Formula::Until { left, right } => {
            collect_formula_used_names(left, out);
            collect_formula_used_names(right, out);
        }
    }
}

pub(crate) fn collect_names(e: &Expr, out: &mut HashSet<String>) {
    match e {
        Expr::Path { path } => {
            if path.len() == 1 {
                out.insert(path[0].clone());
            }
        }
        Expr::Unary { expr, .. } => collect_names(expr, out),
        Expr::Binary { left, right, .. } => {
            collect_names(left, out);
            collect_names(right, out);
        }
        // Task 8C: value_at's inner expression contributes its names (the
        // designator itself references no extra identifiers).
        Expr::ValueAt { inner, .. } => collect_names(inner, out),
        _ => {}
    }
}

/// Task 8C: true when the expression contains a `value_at` node anywhere in its
/// subtree. Used to enforce the formula-position restriction - `value_at` is a
/// formula-language operator ("sample" and "trigger sample" are formula-
/// evaluation concepts) and is rejected in transition guards, assignments,
/// emit arguments, and variable initializers.
pub(crate) fn expr_uses_value_at(e: &Expr) -> bool {
    match e {
        Expr::ValueAt { .. } => true,
        Expr::Unary { expr, .. } => expr_uses_value_at(expr),
        Expr::Binary { left, right, .. } => expr_uses_value_at(left) || expr_uses_value_at(right),
        Expr::Cast { expr, .. } => expr_uses_value_at(expr),
        _ => false,
    }
}

/// Task 8C: true when the expression contains a `value_at(prev, ...)` node
/// (the `now` designator is never vacuous, so it does not count). Used to flag
/// universal checks that must drop their sample-0 anchor.
pub(crate) fn expr_uses_value_at_prev(e: &Expr) -> bool {
    match e {
        Expr::ValueAt { time, inner } => {
            matches!(time, ValueAtTime::Prev) || expr_uses_value_at_prev(inner)
        }
        Expr::Unary { expr, .. } => expr_uses_value_at_prev(expr),
        Expr::Binary { left, right, .. } => {
            expr_uses_value_at_prev(left) || expr_uses_value_at_prev(right)
        }
        Expr::Cast { expr, .. } => expr_uses_value_at_prev(expr),
        _ => false,
    }
}

/// Task 8D: true when the expression contains a `value_at(trigger, ...)` or
/// `value_at(trigger_prev, ...)` node. Used to enforce the obligation-scoping
/// rule - these designators need a trigger sample, which exists only inside an
/// obligation body (a BE/always implication consequent or a top-level one-shot
/// BE).
pub(crate) fn expr_uses_value_at_trigger(e: &Expr) -> bool {
    match e {
        Expr::ValueAt { time, inner } => {
            matches!(time, ValueAtTime::Trigger | ValueAtTime::TriggerPrev)
                || expr_uses_value_at_trigger(inner)
        }
        Expr::Unary { expr, .. } => expr_uses_value_at_trigger(expr),
        Expr::Binary { left, right, .. } => {
            expr_uses_value_at_trigger(left) || expr_uses_value_at_trigger(right)
        }
        Expr::Cast { expr, .. } => expr_uses_value_at_trigger(expr),
        _ => false,
    }
}

/// Task 8D: true when the expression contains a `value_at(trigger_prev, ...)`
/// node (the `trigger` designator is well-defined at sample 0 - it reads the
/// initial configuration - so it does not count). Used to flag obligation
/// instances whose trigger-at-sample-0 case is vacuously satisfied.
/// Landed ahead of its consumers (task 8D.2's `has_trigger_prev` flags and
/// task 8D.3's vacuity gates) so those engine subtasks stay free of validator
/// edits - the allow goes with them when the first consumer lands.
#[allow(dead_code)]
pub(crate) fn expr_uses_value_at_trigger_prev(e: &Expr) -> bool {
    match e {
        Expr::ValueAt { time, inner } => {
            matches!(time, ValueAtTime::TriggerPrev) || expr_uses_value_at_trigger_prev(inner)
        }
        Expr::Unary { expr, .. } => expr_uses_value_at_trigger_prev(expr),
        Expr::Binary { left, right, .. } => {
            expr_uses_value_at_trigger_prev(left) || expr_uses_value_at_trigger_prev(right)
        }
        Expr::Cast { expr, .. } => expr_uses_value_at_trigger_prev(expr),
        _ => false,
    }
}

/// True when the guard is the literal `false`.
fn is_literal_false(e: &Expr) -> bool {
    matches!(e, Expr::Bool { value: false })
}

/// Find a variable bound to two different integer literals by equality atoms
/// joined at the top level with `&&` (syntactic impossibility detection).
fn contradictory_equalities(e: &Expr) -> Option<(String, u64, u64)> {
    let mut conjuncts = Vec::new();
    let mut stack = vec![e];
    while let Some(cur) = stack.pop() {
        match cur {
            Expr::Binary {
                op: BinOp::LogicAnd,
                left,
                right,
            } => {
                stack.push(&**left);
                stack.push(&**right);
            }
            other => conjuncts.push(other),
        }
    }
    let mut seen: HashMap<String, u64> = HashMap::new();
    for c in &conjuncts {
        let (var, value) = match c {
            Expr::Binary {
                op: BinOp::Eq,
                left,
                right,
            } => match (&**left, &**right) {
                (Expr::Path { path }, Expr::Int { value }) if path.len() == 1 => {
                    (path[0].clone(), *value)
                }
                (Expr::Int { value }, Expr::Path { path }) if path.len() == 1 => {
                    (path[0].clone(), *value)
                }
                _ => continue,
            },
            _ => continue,
        };
        if let Some(prev) = seen.get(&var) {
            if *prev != value {
                return Some((var, *prev, value));
            }
        } else {
            seen.insert(var, value);
        }
    }
    None
}

/// Non-fatal Phase 2 diagnostics for one module.
pub fn module_warnings(module: &Module) -> Vec<String> {
    let mut w: Vec<String> = Vec::new();

    // Rule 4 (task 3L): negative constants implicitly converted to unsigned
    // bit-vectors are a WARNING. Re-run typing over every expression with a real
    // collector (validate_module discards these - they are non-fatal).
    let env0 = Env::for_module(module);
    for v in &module.vars {
        // A constant-expression init is also fit-checked against the var's
        // declared width (rule 4) - validate_module does the same check but
        // discards its warnings; this is where the negative-constant warning
        // surfaces.
        if let Ok(ExprType::IntLit) = type_expr(&v.init, &env0, &mut w) {
            if let Type::Bit { width } = &v.ty {
                if let Ok(c) = fold_const(&v.init) {
                    let _ = const_fit(c, *width, &mut w);
                }
            }
        }
    }
    for t in &module.transitions {
        let mut env = env0.clone();
        let _ = validate_event_pattern(&t.pattern, module, &mut env);
        if let Some(guard) = &t.guard {
            let _ = type_expr(guard, &env, &mut w);
        }
        for a in &t.assignments {
            // Task 6A: a constant-expression assignment is also fit-checked against
            // the var's declared width (rule 4) - validate_module does the same check
            // but discards its warnings; this is where the negative-constant warning
            // surfaces (the task-3L init-site precedent).
            if let Ok(ExprType::IntLit) = type_expr(&a.value, &env, &mut w) {
                if let Some(vd) = module.vars.iter().find(|x| x.name == a.var) {
                    if let Type::Bit { width } = &vd.ty {
                        if let Ok(c) = fold_const(&a.value) {
                            let _ = const_fit(c, *width, &mut w);
                        }
                    }
                }
            }
        }
    }
    for p in module.properties.iter().chain(module.assumptions.iter()) {
        let _ = type_formula(&p.formula, module, &env0, &mut w);
    }

    // Unreachable states (guards ignored: reachability is over-approximated).
    if let Some(init) = &module.initial_state {
        let mut reachable: HashSet<&str> = HashSet::new();
        let mut stack = vec![init.as_str()];
        while let Some(s) = stack.pop() {
            if reachable.insert(s) {
                for t in module.transitions.iter().filter(|t| &t.state == s) {
                    if !reachable.contains(t.next_state.as_str()) {
                        stack.push(&t.next_state);
                    }
                }
            }
        }
        if let Some(se) = module.enums.iter().find(|e| e.name == "State") {
            for v in &se.variants {
                if !reachable.contains(v.as_str()) {
                    if module.terminal_states.iter().any(|t| t == v) {
                        // Unreachable declared terminal (task 5D): harmless but
                        // pointless - likely a typo or a forgotten path.
                        w.push(format!(
                            "module '{}': terminal state '{}' is unreachable from the initial state",
                            module.name, v
                        ));
                    } else {
                        w.push(format!(
                            "module '{}': state '{}' is unreachable from the initial state",
                            module.name, v
                        ));
                    }
                }
            }
        }
    }

    // Dead events: input constructors never referenced by any transition pattern.
    let mut used: HashSet<(String, String)> = HashSet::new();
    for t in &module.transitions {
        match &t.pattern.variant {
            None => {
                if let Some(g) = module.events.iter().find(|g| g.name == t.pattern.group) {
                    for v in &g.variants {
                        let vn = match v {
                            ConstructorVariant::Unit { name } => name.clone(),
                            ConstructorVariant::Struct { name, .. } => name.clone(),
                        };
                        used.insert((g.name.clone(), vn));
                    }
                }
            }
            Some(pv) => {
                used.insert((
                    t.pattern.group.clone(),
                    pattern_variant_name(pv).to_string(),
                ));
            }
        }
    }
    for g in &module.events {
        for v in &g.variants {
            let vn = match v {
                ConstructorVariant::Unit { name } => name.clone(),
                ConstructorVariant::Struct { name, .. } => name.clone(),
            };
            if !used.contains(&(g.name.clone(), vn.clone())) {
                w.push(format!(
                    "module '{}': event '{}' is never used in any transition pattern (dead event)",
                    module.name, vn
                ));
            }
        }
    }

    // Unused variables: never read (guards/emit args) and never assigned.
    let mut touched: HashSet<String> = HashSet::new();
    for t in &module.transitions {
        if let Some(g) = &t.guard {
            collect_names(g, &mut touched);
        }
        for o in &t.emits {
            for a in &o.args {
                collect_names(a, &mut touched);
            }
        }
        for a in &t.assignments {
            touched.insert(a.var.clone());
        }
    }
    if let Some(oe) = &module.on_error {
        for o in &oe.emits {
            for a in &o.args {
                collect_names(a, &mut touched);
            }
        }
    }
    for v in &module.vars {
        if !touched.contains(&v.name) {
            w.push(format!(
                "module '{}': variable '{}' is never read or written (unused)",
                module.name, v.name
            ));
        }
    }

    // Order-dependent transition pairs: same state + identical pattern, no
    // priorities on either, differing (or one missing) guard. First match wins
    // in source order; flag so the author can pin intent with priorities.
    let mut by_state: std::collections::BTreeMap<&str, Vec<&Transition>> =
        std::collections::BTreeMap::new();
    for t in &module.transitions {
        by_state.entry(&t.state).or_default().push(t);
    }
    for (state, ts) in &by_state {
        for i in 0..ts.len() {
            for j in (i + 1)..ts.len() {
                if ts[i].pattern == ts[j].pattern
                    && ts[i].priority.is_none()
                    && ts[j].priority.is_none()
                    && ts[i].guard != ts[j].guard
                {
                    w.push(format!(
                        "module '{}' state '{}': transitions #{} and #{} share an event pattern with different guards and no priorities; first match wins in source order (add distinct `priority N;` to pin the intent)",
                        module.name, state, ts[i].id, ts[j].id
                    ));
                }
            }
        }
    }

    // Impossible guards: literal false, or contradictory top-level equalities.
    for t in &module.transitions {
        if let Some(g) = &t.guard {
            if is_literal_false(g) {
                w.push(format!(
                    "module '{}': transition #{} has a guard that is always false (dead transition)",
                    module.name, t.id
                ));
            } else if let Some((var, a, b)) = contradictory_equalities(g) {
                w.push(format!(
                    "module '{}': transition #{} guard is impossible: '{}' is compared equal to both {} and {}",
                    module.name, t.id, var, a, b
                ));
            }
        }
    }

    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::parser::parse_source;

    fn module_from(source: &str) -> Module {
        let ir = parse_source(source).expect("test source should parse");
        assert_eq!(ir.modules.len(), 1, "expected exactly one module");
        ir.modules.into_iter().next().unwrap()
    }

    #[test]
    fn version_header_is_parsed_into_module() {
        let m = module_from("module m version \"1.2.3\" { enum State { A } initial A }");
        assert_eq!(m.version.as_deref(), Some("1.2.3"));
    }

    #[test]
    fn version_header_format_check() {
        // Valid formats are accepted (X.Y and X.Y.Z).
        for v in ["1.0", "1.2.3", "10.20.30"] {
            let m = module_from(&format!(
                "module m version \"{v}\" {{ enum State {{ A }} initial A }}"
            ));
            assert!(
                validate_module(&m).is_empty(),
                "{v} must validate: {:?}",
                validate_module(&m)
            );
        }
        // Absent header (legacy v0.x) is accepted.
        let m = module_from("module m { enum State { A } initial A }");
        assert!(validate_module(&m).is_empty());
        // Malformed formats are semantic errors with the pinned message.
        for v in ["1.x", "1", "1.2.3.4", "1..2"] {
            let m = module_from(&format!(
                "module m version \"{v}\" {{ enum State {{ A }} initial A }}"
            ));
            let errs = validate_module(&m);
            assert!(
                errs.iter().any(|e| e.message
                    == format!("module 'm' invalid version header '{v}' (expected X.Y or X.Y.Z)")),
                "{v} must be rejected with the pinned message: {errs:?}"
            );
        }
    }

    #[test]
    fn on_error_block_is_parsed_into_module() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O              transition A on E { next B; } on_error { next A; emit O; } }",
        );
        let oe = m.on_error.as_ref().expect("on_error parsed");
        assert_eq!(oe.next_state, "A");
        assert_eq!(oe.emits.len(), 1);
    }

    #[test]
    fn on_error_without_next_fails_parse() {
        let r = parse_source(
            "module m { enum State { A } initial A event E output O              on_error { emit O; } }",
        );
        assert!(r.is_err(), "on_error without next must not parse");
    }

    #[test]
    fn duplicate_priority_same_pattern_is_error() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E              transition A on E { next B; priority 5; }              transition A on E { next A; priority 5; } }",
        );
        let errors = validate_module(&m);
        assert!(errors
            .iter()
            .any(|e| e.message.contains("duplicate priority")));
    }

    #[test]
    fn duplicate_priority_different_patterns_is_allowed() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E event F              transition A on E { next B; priority 5; }              transition A on F { next A; priority 5; } }",
        );
        assert!(validate_module(&m).is_empty());
    }

    #[test]
    fn shadowed_duplicate_transition_is_error() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E              transition A on E { next B; } transition A on E { next A; } }",
        );
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("duplicate transitions")));
    }

    #[test]
    fn order_dependent_guard_pair_is_warning_only() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E var x: bit<8> init 0              transition A on E where x < 5 { next B; }              transition A on E where x >= 5 { next A; } }",
        );
        assert!(validate_module(&m).is_empty(), "no hard errors expected");
        let warnings = module_warnings(&m);
        assert!(warnings
            .iter()
            .any(|w| w.contains("share an event pattern")));
    }

    #[test]
    fn unreachable_state_is_warning() {
        let m = module_from(
            "module m { enum State { A, B, Isolated } initial A event E              transition A on E { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m)
            .iter()
            .any(|w| w.contains("'Isolated' is unreachable")));
    }

    // Task 5D: a terminal state with any outgoing transition is an error.
    #[test]
    fn terminal_with_outgoing_transition_is_error() {
        let m = module_from(
            "module m { enum State { A, T } initial A terminal T event E              transition A on E { next T; } transition T on E { next A; } }",
        );
        assert!(validate_module(&m).iter().any(|e| e
            .message
            .contains("terminal state 'T' has an outgoing transition")));
    }

    // Task 5D: the initial state declared terminal is an error (degenerate).
    #[test]
    fn initial_state_terminal_is_error() {
        let m = module_from(
            "module m { enum State { A, B } initial A terminal A event E              transition A on E { next B; } }",
        );
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("initial state 'A' is declared terminal")));
    }

    // Task 5D: multiple terminal states are allowed and validate clean.
    #[test]
    fn multiple_terminals_are_allowed() {
        let m = module_from(
            "module m { enum State { A, Done, Aborted } initial A terminal Done terminal Aborted event Ok event Bad              transition A on Ok { next Done; } transition A on Bad { next Aborted; } }",
        );
        assert!(validate_module(&m).is_empty());
    }

    // Task 5D: an unreachable declared terminal gets the specific terminal warning.
    #[test]
    fn unreachable_terminal_is_specific_warning() {
        let m = module_from(
            "module m { enum State { A, B, Ghost } initial A terminal Ghost event E              transition A on E { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m)
            .iter()
            .any(|w| w.contains("terminal state 'Ghost' is unreachable")));
    }

    // Task 5D: a legal terminal spec (reachable terminals, no outgoing edges)
    // validates clean with no warnings.
    #[test]
    fn legal_terminal_spec_validates_clean() {
        let m = module_from(
            "module m { enum State { A, T } initial A terminal T event E              transition A on E { next T; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(!module_warnings(&m).iter().any(|w| w.contains("terminal")));
    }

    #[test]
    fn dead_event_is_warning() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E event Ghost              transition A on E { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m)
            .iter()
            .any(|w| w.contains("'Ghost' is never used")));
    }

    #[test]
    fn unused_var_is_warning() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E var lonely: bit<8> init 0              transition A on E { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m)
            .iter()
            .any(|w| w.contains("'lonely' is never read or written")));
    }

    #[test]
    fn literal_false_guard_is_warning() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E              transition A on E where false { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m)
            .iter()
            .any(|w| w.contains("always false")));
    }

    #[test]
    fn contradictory_equalities_guard_is_warning() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E var x: bit<8> init 0              transition A on E where x == 1 && x == 2 { next B; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(module_warnings(&m).iter().any(|w| w.contains("impossible")));
    }

    #[test]
    fn on_error_unknown_state_is_error() {
        let m = module_from(
            "module m { enum State { A, B } initial A event E              transition A on E { next B; } on_error { next Nowhere; } }",
        );
        // `Nowhere` is not a State variant: the parser accepts identifiers and
        // validation must reject them.
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("on_error")));
    }

    #[test]
    fn bounded_always_zero_bound_is_error() {
        let m = module_from(
            "module m { enum State { A } initial A prop p : always[0] (state == A) ; }",
        );
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("always[N] requires N >= 1")));
    }

    #[test]
    fn bounded_always_zero_bound_nested_is_error() {
        // Parenthesized left operand kept for readability; since the task 23
        // grammar fix bare `state == A && always[0] (...)` parses identically.
        let m = module_from(
            "module m { enum State { A } initial A prop p : always ((state == A) && always[0] (state == A)) ; }",
        );
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("always[N] requires N >= 1")));
    }

    #[test]
    fn bounded_eventually_zero_bound_is_allowed() {
        let m = module_from(
            "module m { enum State { A } initial A event E prop p : always (input_is(E) -> bounded_eventually[0] (state == A)) ; }",
        );
        assert!(validate_module(&m).is_empty());
    }

    #[test]
    fn duplicate_property_name_rejected_at_parse() {
        // Pre-existing parser guard (build_module): duplicate prop names never
        // reach validation.
        let r = parse_source(
            "module m { enum State { A } initial A prop p1 : always (state == A) ; prop p1 : always (state == A) ; }",
        );
        assert!(r.is_err(), "duplicate prop name must not parse");
    }

    #[test]
    fn duplicate_property_and_assume_name_rejected_at_parse() {
        let r = parse_source(
            "module m { enum State { A } initial A event E prop p1 : always (state == A) ; assume p1 : always (input_is(E) -> state == A) ; }",
        );
        assert!(r.is_err(), "cross-list duplicate name must not parse");
    }

    #[test]
    fn validator_rejects_duplicate_names_in_ir() {
        // The validator guard also covers IR loaded from JSON, which bypasses
        // the parser pass.
        let mut m =
            module_from("module m { enum State { A } initial A prop p1 : always (state == A) ; }");
        m.properties.push(m.properties[0].clone());
        assert!(validate_module(&m)
            .iter()
            .any(|e| e.message.contains("duplicate property/assumption name")));
    }

    // -- Task 5: liveness operator typing (D-P4-8) ----------------------------

    fn liveness_module(formula: &str) -> Module {
        module_from(&format!(
            "module m {{ enum State {{ A }} initial A event E \
             var flag: bool init false var x: bit<8> init 0 prop p : {} ; }}",
            formula
        ))
    }

    #[test]
    fn liveness_operands_must_be_boolean_accepted() {
        for formula in [
            "eventually (flag)",
            "eventually (flag || x == 1)",
            "flag until x == 0",
            "!flag until x == 1",
            "(flag && x == 2) until flag",
        ] {
            let m = liveness_module(formula);
            assert!(
                validate_module(&m).is_empty(),
                "'{}' must validate: {:?}",
                formula,
                validate_module(&m)
            );
        }
    }

    #[test]
    fn liveness_operands_must_be_boolean_rejected() {
        // Non-boolean operand to `eventually`.
        let m = liveness_module("eventually (x)");
        assert!(
            validate_module(&m)
                .iter()
                .any(|e| e.message.contains("must be bool")),
            "'eventually (x)' must be rejected with a bool diagnostic"
        );
        // Non-boolean left / right operand of `until`.
        for formula in ["x until flag", "flag until x"] {
            let m = liveness_module(formula);
            assert!(
                validate_module(&m)
                    .iter()
                    .any(|e| e.message.contains("must be bool")),
                "'{}' must be rejected with a bool diagnostic",
                formula
            );
        }
    }

    #[test]
    fn bounded_always_check_reaches_into_liveness_operands() {
        // The always[N] >= 1 bound check recurses through liveness operators.
        for formula in [
            "eventually (always[0] (flag))",
            "flag until always[0] (flag)",
        ] {
            let m = liveness_module(formula);
            assert!(
                validate_module(&m)
                    .iter()
                    .any(|e| e.message.contains("always[N] requires N >= 1")),
                "'{}' must carry the always[N] bound error",
                formula
            );
        }
    }

    #[test]
    fn liveness_operators_are_not_safety_formulas() {
        let m = liveness_module("eventually (flag)");
        assert!(!is_safety_formula(&m.properties[0].formula));
        let m = liveness_module("flag until x == 0");
        assert!(!is_safety_formula(&m.properties[0].formula));
    }

    // ------------------------------------------------------------------
    // Task 3I: pins for the V17 lift (task 3F) - named fields in formula
    // input_is patterns are labeled wildcards that constrain nothing.
    // ------------------------------------------------------------------

    #[test]
    fn formula_input_is_named_fields_validate() {
        // The lift: a named field in a formula input_is pattern validates -
        // the bound name constrains nothing (both MC backends render Bind as
        // a no-constraint match), closing the input/output asymmetry.
        let m = module_from(
            "module m { enum State { A, B } initial A event Recv(Ack(x: bit<8>)) \
             prop p : always (input_is(Recv(Ack(x))) -> state == A) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "named-field formula input_is must validate: {:?}",
            validate_module(&m)
        );
    }

    #[test]
    fn transition_pattern_field_typing_still_fires() {
        // The V17 lift is NARROW: TRANSITION patterns keep full field typing
        // (V8a) - an out-of-range literal there is still an error.
        let m = module_from(
            "module m { enum State { A, B } initial A event Recv(Ack(x: bit<8>)) \
             transition A on Recv(Ack(300)) { next B; } \
             transition B on Recv(Ack(_)) { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("literal 300 does not fit bit<8>")),
            "transition-pattern V8a must still fire: {errs:?}"
        );
    }

    #[test]
    fn formula_pattern_structural_checks_present() {
        // Task 4B / P5 (flips the old absent-by-design pin): formula patterns are now
        // structurally validated EXACTLY like transitions - an unknown group, an arity
        // mismatch, or an out-of-range literal inside a formula input_is is REJECTED up
        // front instead of silently never matching. Each shape carries the transition-
        // side message.
        let cases = [
            (
                "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Nope(Q(_))) -> state == A) ; }",
                "unknown event group 'Nope'",
            ),
            (
                "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Recv(Ack(x, y))) -> state == A) ; }",
                "event variant 'Ack' has 1 fields, pattern has 2",
            ),
            (
                "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Recv(Ack(300))) -> state == A) ; }",
                "literal 300 does not fit bit<8>",
            ),
        ];
        for (src, want) in cases {
            let m = module_from(src);
            let errs = validate_module(&m);
            assert!(
                errs.iter().any(|e| e.message.contains(want)),
                "formula pattern must be rejected with '{want}': {src} -> {errs:?}"
            );
        }
    }

    #[test]
    fn formula_group_underscore_trap_rejected_like_transition() {
        // The Group(_) trap: `_` in VARIANT position is a unit-variant name, not a
        // wildcard. With no `_` variant declared, a formula pattern naming it is rejected
        // with the exact transition-side V7 text (task 4B closes the trap by rejection,
        // not by P2's reinterpretation of `_` as any-variant).
        let m = module_from(
            "module m { enum State { A } initial A event Wake(W(src: bit<8>)) \
             prop p : always (input_is(Wake(_)) -> state == A) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("unknown event variant '_' in group 'Wake'")),
            "formula Group(_) must be rejected like a transition: {errs:?}"
        );
        // The output_has analog carries the output-side message.
        let m = module_from(
            "module m { enum State { A } initial A event E output O(W(v: bit<8>)) \
             prop p : always (output_has(O(_)) -> state == A) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("unknown output variant '_' in group 'O'")),
            "formula output Group(_) must be rejected like a transition: {errs:?}"
        );
    }

    #[test]
    fn formula_declared_underscore_variant_still_accepted() {
        // A unit variant CAN be declared literally named `_` (event E(_) -> Input::E__);
        // P5 applies the ordinary V7 check, so a formula pattern naming that REAL variant
        // still validates - no special-casing of `_`.
        let m = module_from(
            "module m { enum State { A } initial A event E(_) \
             prop p : always (input_is(E(_)) -> state == A) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "a declared `_` variant must be matchable in a formula: {:?}",
            validate_module(&m)
        );
    }

    #[test]
    fn formula_pattern_valid_shapes_still_validate() {
        // No over-rejection: every structurally-valid formula pattern still validates -
        // bare group, a real unit variant, `_` wildcard fields, named (labeled-wildcard)
        // binds, a fitting integer literal, and a valid Enum::Variant path.
        let ok = [
            "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Recv) -> state == A) ; }",
            "module m { enum State { A } initial A event Recv(Syn) prop p : always (input_is(Recv(Syn)) -> state == A) ; }",
            "module m { enum State { A } initial A event Recv(Ack(x: bit<8>, y: bool)) prop p : always (input_is(Recv(Ack(_, _))) -> state == A) ; }",
            "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Recv(Ack(n))) -> state == A) ; }",
            "module m { enum State { A } initial A event Recv(Ack(x: bit<8>)) prop p : always (input_is(Recv(Ack(5))) -> state == A) ; }",
            "module m { enum State { A } initial A enum Color { Red, Green } event Go(C(c: Color)) prop p : always (input_is(Go(C(Color::Red))) -> state == A) ; }",
        ];
        for src in ok {
            let m = module_from(src);
            assert!(
                validate_module(&m).is_empty(),
                "valid formula pattern must still validate: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    // ------------------------------------------------------------------
    // Task 5B: evaluation-order-dominance binding of named formula fields.
    // ------------------------------------------------------------------

    #[test]
    fn task5b_valid_dominance_forms_validate() {
        // Every valid dominance form from the decision record validates:
        // the flagship same-step correlation, an And chain with a guard conjunct
        // between bind and use, a guards-first implication, multiple binds each
        // scoping over the conjuncts to its right, a negated conjunction, and a
        // temporal operator that dominates both bind and use.
        let ok = [
            // flagship: input captures x, output must match with the same x.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O(W(x: bit<8>)) prop p : always (input_is(E(V(x))) && output_has(O(W(x)))) ; }",
            // And chain: ((bind && guard) && use) - reaching the use requires the bind.
            "module m { enum State { A, B } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) && state == A && x == 5) ; }",
            // guards-first implication: consequent evaluated only if the antecedent held.
            "module m { enum State { A, B } initial A event E(V(x: bit<8>)) prop p : always ((state == A && input_is(E(V(x)))) -> x == 5) ; }",
            // multiple binds: y captured by conjunct 2, used in conjunct 3.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) event F(W(y: bit<8>)) prop p : always (input_is(E(V(x))) && input_is(F(W(y))) && x == y) ; }",
            // negated conjunction: the inner use is reached only if the bind matched.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (!(input_is(E(V(x))) && x == 5)) ; }",
            // temporal dominates both bind and use - same-sample inside the body.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) && x == 5) ; }",
        ];
        for src in ok {
            let m = module_from(src);
            assert!(
                validate_module(&m).is_empty(),
                "valid dominance form must validate: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    #[test]
    fn task5b_use_before_bind_is_rejected() {
        // The use is reached before the bind (left-to-right): x is not yet in scope.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (x == 5 && input_is(E(V(x)))) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("unknown identifier 'x'")),
            "use-before-bind must be rejected: {errs:?}"
        );
    }

    #[test]
    fn task5b_bind_or_use_is_rejected() {
        // The right side of an Or is reached only when the bind FAILED, so the bind
        // never dominates the use.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) || x == 5) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("unknown identifier 'x'")),
            "bind || use must be rejected: {errs:?}"
        );
    }

    // ------------------------------------------------------------------
    // Task 8B: cross-sample binding (V2) - the V1 co-evaluation gate is
    // deleted; outside-in temporal uses validate, the inside-out barrier
    // still rejects, and output_has captures.
    // ------------------------------------------------------------------

    #[test]
    fn task8b_outside_in_temporal_uses_validate() {
        // The forms 5B's gate rejected now validate: a use of a bind under a
        // temporal node whose establishing atom is OUTSIDE that node references
        // the trigger-time capture.
        let ok = [
            // persistent always-consequent (the flagship V2 shape).
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : input_is(E(V(x))) -> always (x == 5) ; }",
            // next body using the outer bind.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) -> next (x == 5)) ; }",
            // bounded_eventually body correlating two payloads across samples
            // (the task file's motivating example, always-wrapped).
            "module m { enum State { A } initial A event E(Payload(x: bit<8>, y: bit<8>)) event F(Payload2(y: bit<8>, x: bit<8>)) prop p : always (input_is(E(Payload(x, y))) -> bounded_eventually[5](input_is(F(Payload2(y, x))))) ; }",
            // per-trigger capture under always.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) -> bounded_eventually[3](x == 5)) ; }",
            // nested temporals: x crosses two barriers outside-in.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : input_is(E(V(x))) -> always (bounded_eventually[3](x == 5)) ; }",
            // until body sees the outer bind.
            "module m { enum State { A, B } initial A event E(V(x: bit<8>)) prop p : input_is(E(V(x))) -> (state == A until x == 5) ; }",
        ];
        for src in ok {
            let m = module_from(src);
            assert!(
                validate_module(&m).is_empty(),
                "outside-in temporal use must validate: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    #[test]
    fn task8b_inside_out_escape_still_rejected() {
        // A bind introduced INSIDE a temporal body never escapes it - the outer
        // use references a capture that does not exist before the body runs.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : bounded_eventually[5](input_is(E(V(x))) && x == 5) -> x == 7 ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("unknown identifier 'x'")),
            "inside-out escape must be rejected: {errs:?}"
        );
        // Likewise under always.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(V(x))) && x == 5) -> x == 7 ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("unknown identifier 'x'")),
            "inside-out escape under always must be rejected: {errs:?}"
        );
    }

    #[test]
    fn task8b_output_has_capture_accepted() {
        // An unbound name in an output_has pattern now CAPTURES (first-match-in-
        // emission-order) - 5B's constrain-only error is gone.
        let m = module_from(
            "module m { enum State { A } initial A output O(W(x: bit<8>)) prop p : always (output_has(O(W(x)))) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "output_has capture must validate: {:?}",
            validate_module(&m)
        );
        // Output capture feeding a cross-sample use: every request output is
        // answered with the same id within 5 steps.
        let m = module_from(
            "module m { enum State { A } initial A output Req(Id(id: bit<8>)) output Resp(Id(id: bit<8>)) prop p : always (output_has(Req(Id(id))) -> bounded_eventually[5](output_has(Resp(Id(id))))) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "output-capture correlation must validate: {:?}",
            validate_module(&m)
        );
    }

    #[test]
    fn task8b_cross_sample_type_identity_enforced() {
        // The task file's rejected shape: Payload(bit<4>, bit<8>) vs
        // Payload2(bit<8>, bit<4>) with pattern Payload2(y, x) - y bound bit<4>
        // used at a bit<8> field, x bound bit<8> used at a bit<4> field.
        let m = module_from(
            "module m { enum State { A } initial A event E(Payload(a: bit<4>, b: bit<8>)) event F(Payload2(c: bit<8>, d: bit<4>)) prop p : always (input_is(E(Payload(y, x))) -> bounded_eventually[5](input_is(F(Payload2(y, x))))) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("bound names require identical types")),
            "cross-sample type mismatch must be rejected: {errs:?}"
        );
        // The matching-width twin validates.
        let m = module_from(
            "module m { enum State { A } initial A event E(Payload(a: bit<8>, b: bit<4>)) event F(Payload2(c: bit<8>, d: bit<4>)) prop p : always (input_is(E(Payload(x, y))) -> bounded_eventually[5](input_is(F(Payload2(x, y))))) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "matching-width cross-sample correlation must validate: {:?}",
            validate_module(&m)
        );
    }

    #[test]
    fn task8b_degenerate_warning_only_for_input_is_pairs() {
        // Two input_is atoms of different groups sharing a name still warn
        // (at most one input fires per sample). The warning surfaces through
        // module_warnings (validate_module discards non-fatal warns).
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) event F(W(x: bit<8>)) prop p : always (input_is(E(V(x))) && input_is(F(W(x)))) ; }",
        );
        let warns = module_warnings(&m);
        assert!(
            warns.iter().any(|w| w.contains("can never hold")),
            "input_is pair of different groups must warn: {warns:?}"
        );
        // An output_has-established binding constrained by an input_is (or vice
        // versa) is satisfiable - NO warning.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O(W(x: bit<8>)) prop p : always (output_has(O(W(x))) && input_is(E(V(x)))) ; }",
        );
        assert!(
            validate_module(&m).is_empty()
                && !module_warnings(&m)
                    .iter()
                    .any(|w| w.contains("can never hold")),
            "output-capture + input-constraint must not carry the degenerate warning: {:?} / {:?}",
            validate_module(&m),
            module_warnings(&m)
        );
    }

    #[test]
    fn task5b_output_has_bound_name_constrains() {
        // A bound name in an output_has pattern constrains (type identity by name) -
        // the flagship correlation validates.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O(W(x: bit<8>)) prop p : always (input_is(E(V(x))) && output_has(O(W(x)))) ; }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "output_has constraint on a bound name must validate: {:?}",
            validate_module(&m)
        );
    }

    #[test]
    fn task5b_type_identity_by_name_is_enforced() {
        // A pattern-position constraint with a DIFFERENT type than the bind is an
        // error (no implicit width adaptation).
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) event F(W(x: bit<4>)) prop p : always (input_is(E(V(x))) && input_is(F(W(x)))) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("bound names require identical types")),
            "cross-width constraint must be a type-identity error: {errs:?}"
        );
        // An expression use of a bound name at a different width is likewise an
        // error (the task-3L no-implicit-conversion rule applies to binds).
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) var y: bit<4> init 0 prop p : always (input_is(E(V(x))) && y == x) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            !errs.is_empty(),
            "cross-width expression use of a bind must be rejected: {errs:?}"
        );
    }

    #[test]
    fn task5b_degenerate_same_name_different_group_is_a_warning() {
        // The same name bound by one input_is and constrained by another input_is of a
        // DIFFERENT group with matching types is a WARNING (the conjunction can never
        // hold - at most one input fires per sample), not an error.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) event F(W(x: bit<8>)) prop p : always (input_is(E(V(x))) && input_is(F(W(x)))) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.is_empty(),
            "degenerate same-name conjunction must be a warning, not an error: {errs:?}"
        );
    }

    #[test]
    fn task5b_structural_validation_still_holds() {
        // 4B's structural validation is intact: a bind must still name a real field -
        // an unknown variant in a binding input_is is rejected with the transition-side
        // message, and a fitting literal / wildcard still validate.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) prop p : always (input_is(E(Q(x))) && x == 5) ; }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("unknown event variant 'Q' in group 'E'")),
            "a bind must name a real field: {errs:?}"
        );
    }

    // ------------------------------------------------------------------
    // Task 3L: rule 4 constant conversion, the cast operator, shift refinement.
    // ------------------------------------------------------------------

    #[test]
    fn rule4_positive_out_of_range_is_an_error_naming_the_cast() {
        let m = module_from(
            "module m { enum State { A } initial A event E output O var x: bit<8> init 0 \
             transition A on E { next A; set x = x + 300; emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'x': constant 300 does not fit in bit<8>; use an explicit cast, e.g. bit<8>(...)"),
            "pinned rule-4 error expected: {errs:?}"
        );
    }

    #[test]
    fn rule4_masked_constant_folds_positive_and_validates() {
        // (300 & 255) folds to the positive constant 44, which fits bit<8> -
        // no diagnostic (a mask is just a bitwise op under rule 1).
        let m = module_from(
            "module m { enum State { A } initial A event E output O var x: bit<8> init 0 \
             transition A on E { next A; set x = x + (300 & 255); emit O; } }",
        );
        assert!(validate_module(&m).is_empty());
    }

    #[test]
    fn rule4_negative_fitting_is_a_warning_not_an_error() {
        let m = module_from(
            "module m { enum State { A } initial A event E output O var a: bit<4> init -5 \
             transition A on E { next A; set a = a + 1; emit O; } }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "fitting negative must validate"
        );
        let warns = module_warnings(&m);
        assert!(
            warns.iter().any(|w| w
                == "implicit conversion of negative constant to unsigned bit-vector: -5 becomes 11 (two's complement in bit<4>)"),
            "pinned rule-4 warning expected: {warns:?}"
        );
    }

    #[test]
    fn rule4_negative_not_fitting_is_an_error() {
        let m = module_from(
            "module m { enum State { A } initial A event E output O var a: bit<3> init -5 \
             transition A on E { next A; set a = a + 1; emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' var 'a' init: constant -5 does not fit in bit<3> (its two's-complement form needs 4 bits); use an explicit cast, e.g. bit<3>(...)"),
            "pinned rule-4 negative error expected: {errs:?}"
        );
    }

    #[test]
    fn rule4_explicit_cast_suppresses_all_diagnostics() {
        // Cast of a constant expression is LEGAL and the only explicitness
        // mechanism: no error, no warning.
        for src in [
            "module m { enum State { A } initial A event E output O var a: bit<4> init bit<4>(-5) transition A on E { next A; set a = a + 1; emit O; } }",
            "module m { enum State { A } initial A event E output O var b: bit<3> init bit<3>(1 - 6) transition A on E { next A; set b = b + 1; emit O; } }",
            "module m { enum State { A } initial A event E output O var x: bit<8> init 0 transition A on E { next A; set x = x + bit<8>(300); emit O; } }",
        ] {
            let m = module_from(src);
            assert!(validate_module(&m).is_empty(), "cast must validate: {src}");
            assert!(
                !module_warnings(&m)
                    .iter()
                    .any(|w| w.contains("implicit conversion")),
                "cast must suppress the warning: {src}"
            );
        }
    }

    #[test]
    fn rule4_masked_negative_folds_positive_no_warning() {
        // (-5) & 15 folds to the positive constant 11 - converts under rule 8
        // with no diagnostic (no syntactic mask detection needed).
        let m = module_from(
            "module m { enum State { A } initial A event E output O var a: bit<4> init (-5) & 15 \
             transition A on E { next A; set a = a + 1; emit O; } }",
        );
        assert!(validate_module(&m).is_empty());
        assert!(!module_warnings(&m)
            .iter()
            .any(|w| w.contains("implicit conversion")));
    }

    #[test]
    fn rule4_comparison_with_out_of_range_constant_is_an_error() {
        // "Any operation" includes comparisons (user decision d): truncating
        // `x == 300` to `x == 44` would silently change meaning.
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O var x: bit<8> init 0 \
             transition A on E where x == 300 { next B; emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e
                .message
                .contains("constant 300 does not fit in bit<8>; use an explicit cast")),
            "comparison must apply rule 4: {errs:?}"
        );
    }

    // ------------------------------------------------------------------
    // Task 6A: assignment width-check (the set-site gap found by task 6).
    // ------------------------------------------------------------------

    #[test]
    fn set_width_mismatch_binding_is_an_error_naming_the_cast() {
        // The task-6 repro: a bit<3> pattern binding assigned to a bit<2> var.
        let m = module_from(
            "module m { enum State { A, B } initial A event E(V(x: bit<3>)) output O \
             var y: bit<2> init 0 \
             transition A on E(V(x)) { next B; set y = x; emit O; } \
             transition B on E(V(x)) { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'y': width mismatch: value is bit<3>, variable is bit<2> - use an explicit cast: set y = bit<2>(...)"),
            "pinned 6A binding error expected: {errs:?}"
        );
    }

    #[test]
    fn set_width_mismatch_plain_var_is_an_error() {
        // The gap class is not binding-specific: plain var-to-var mismatch too.
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O \
             var a: bit<3> init 0 var b: bit<2> init 0 \
             transition A on E { next B; set a = 7; set b = a; emit O; } \
             transition B on E { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'b': width mismatch: value is bit<3>, variable is bit<2> - use an explicit cast: set b = bit<2>(...)"),
            "pinned 6A var error expected: {errs:?}"
        );
    }

    #[test]
    fn set_out_of_range_constant_is_a_rule4_error() {
        // Rule 4 at set sites (task 3L enforced it everywhere else): `set y = 5`
        // on a bit<2> var is an error naming the cast escape.
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O \
             var y: bit<2> init 0 \
             transition A on E { next B; set y = 5; emit O; } \
             transition B on E { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'y': constant 5 does not fit in bit<2>; use an explicit cast, e.g. bit<2>(...)"),
            "pinned 6A rule-4 set error expected: {errs:?}"
        );
    }

    #[test]
    fn set_negative_fitting_constant_is_a_warning_not_an_error() {
        // -1 fits bit<3> in two's complement (becomes 7): WARNING, not an error,
        // surfaced by module_warnings (the task-3L init-site precedent).
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O \
             var y: bit<3> init 0 \
             transition A on E { next B; set y = -1; emit O; } \
             transition B on E { next A; } }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "fitting negative must validate"
        );
        let warns = module_warnings(&m);
        assert!(
            warns.iter().any(|w| w
                == "implicit conversion of negative constant to unsigned bit-vector: -1 becomes 7 (two's complement in bit<3>)"),
            "pinned 6A set warning expected: {warns:?}"
        );
    }

    #[test]
    fn set_negative_not_fitting_constant_is_an_error() {
        // -3 does not fit bit<2> (its two's-complement form needs 3 bits).
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O \
             var y: bit<2> init 0 \
             transition A on E { next B; set y = -3; emit O; } \
             transition B on E { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'y': constant -3 does not fit in bit<2> (its two's-complement form needs 3 bits); use an explicit cast, e.g. bit<2>(...)"),
            "pinned 6A negative error expected: {errs:?}"
        );
    }

    #[test]
    fn set_explicit_cast_assignment_validates_and_suppresses() {
        // The cast is the only explicitness mechanism: a width-changing assignment
        // spelled with bit<N>(...) validates with no error and no warning.
        for src in [
            "module m { enum State { A, B } initial A event E(V(x: bit<3>)) output O var y: bit<2> init 0 transition A on E(V(x)) { next B; set y = bit<2>(x); emit O; } transition B on E(V(x)) { next A; } }",
            "module m { enum State { A, B } initial A event E output O var y: bit<2> init 0 transition A on E { next B; set y = bit<2>(5); emit O; } transition B on E { next A; } }",
            "module m { enum State { A, B } initial A event E output O var y: bit<3> init 0 transition A on E { next B; set y = bit<3>(-1); emit O; } transition B on E { next A; } }",
        ] {
            let m = module_from(src);
            assert!(validate_module(&m).is_empty(), "cast must validate: {src}");
            assert!(
                !module_warnings(&m)
                    .iter()
                    .any(|w| w.contains("implicit conversion")),
                "cast must suppress the warning: {src}"
            );
        }
    }

    #[test]
    fn set_equal_width_assignments_still_validate() {
        // No over-rejection: equal-width path / binding / enum / bool assignments
        // and fitting constants all still validate.
        let m = module_from(
            "module m { enum Mode { Run, Stop } enum State { A, B, C } initial A \
             event E(V(x: bit<2>)) output O \
             var a: bit<2> init 0 var b: bool init false var md: Mode init Mode::Run \
             transition A on E(V(x)) { next B; set a = x; set b = true; set md = Mode::Stop; emit O; } \
             transition B on E(V(x)) { next C; set a = 3; emit O; } \
             transition C on E(V(x)) { next A; } }",
        );
        assert!(validate_module(&m).is_empty(), "equal-width must validate");
    }

    #[test]
    fn set_cross_enum_assignment_is_an_error() {
        // Cross-enum assignment is the same gap class (untyped today): rejected.
        let m = module_from(
            "module m { enum Mode { Run, Stop } enum Other { X, Y } enum State { A, B } initial A \
             event E output O var md: Mode init Mode::Run var od: Other init Other::X \
             transition A on E { next B; set md = od; emit O; } \
             transition B on E { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'md': enum mismatch: value is type 'Other', variable is type 'Mode'"),
            "pinned 6A cross-enum error expected: {errs:?}"
        );
    }

    #[test]
    fn set_bool_vs_bit_assignment_is_an_error() {
        // Bool and bit<1> are distinct types (task 3L's explicit typing): a
        // bit<1> value assigned to a bool var is rejected, not coerced.
        let m = module_from(
            "module m { enum State { A, B } initial A event E output O \
             var b: bool init false var x: bit<1> init 0 \
             transition A on E { next B; set b = x; emit O; } \
             transition B on E { next A; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' transition #0: set 'b': type mismatch: value is bit<1>, variable is bool"),
            "pinned 6A bool-vs-bit error expected: {errs:?}"
        );
    }

    #[test]
    fn cast_operand_must_be_a_bitvector() {
        for (src, frag) in [
            (
                "module m { enum State { A } initial A event E output O var x: bit<8> init 0 transition A on E { next A; set x = bit<4>(true); emit O; } }",
                "cast operand must be a bitvector",
            ),
            (
                "module m { enum Mode { Run, Stop } enum State { A } initial A event E output O var m: Mode init Mode::Run transition A on E { next A; set m = Mode::Stop; emit O; } prop p : always (bit<4>(Mode::Run) == 0) ; }",
                "cast operand must be a bitvector",
            ),
        ] {
            let m = module_from(src);
            let errs = validate_module(&m);
            assert!(
                errs.iter().any(|e| e.message.contains(frag)),
                "expected '{frag}': {errs:?}"
            );
        }
    }

    #[test]
    fn two_bare_literals_form_a_full_precision_constant() {
        // 200 * 200 == 40000 type-checks and holds - impossible under the old
        // "two bare literals form bit<8>" rule (which would give 16).
        let m = module_from(
            "module m { enum State { A } initial A event E output O \
             prop p : 200 * 200 == 40000 ; transition A on E { next A; emit O; } }",
        );
        assert!(validate_module(&m).is_empty());
    }

    #[test]
    fn constant_expression_overflow_is_an_error() {
        // (2^64 - 1)^2 exceeds i128::MAX - the fold must error, never wrap.
        let m = module_from(
            "module m { enum State { A } initial A event E output O var x: bit<8> init 0 \
             transition A on E { next A; set x = x + (18446744073709551615 * 18446744073709551615); emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("constant expression overflows")),
            "overflow must be an error, never a silent wrap: {errs:?}"
        );
    }

    #[test]
    fn shift_refinement_constant_value_variable_amount_takes_amount_width() {
        // `1 << k` with k: bit<3> types as bit<3> (was bit<8> before 3L), so it
        // validates against a bit<3> var - the old rule would have rejected it.
        let m = module_from(
            "module m { enum State { A } initial A event E output O var x: bit<3> init 0 var k: bit<3> init 0 \
             transition A on E { next A; set x = 1 << k; emit O; } }",
        );
        assert!(
            validate_module(&m).is_empty(),
            "shift refinement must type as the amount's width"
        );
        // And a constant value shifted by a constant stays a full-precision
        // constant (no width at all).
        let m = module_from(
            "module m { enum State { A } initial A event E output O \
             prop p : 1 << 4 == 16 ; transition A on E { next A; emit O; } }",
        );
        assert!(validate_module(&m).is_empty());
    }

    #[test]
    fn bitwise_two_complement_pins_validate() {
        // Rule 1: bitwise ops on negative constants use the unsigned
        // two's-complement representation (full precision).
        for prop in ["2 + -3 == -1", "2 + ((-1) & 1) == 3", "2 + (-4) & 3 == 2"] {
            let m = module_from(&format!(
                "module m {{ enum State {{ A }} initial A event E output O prop p : {prop} ; transition A on E {{ next A; emit O; }} }}"
            ));
            assert!(validate_module(&m).is_empty(), "'{prop}' must validate");
        }
    }

    // ------------------------------------------------------------------
    // Task 8C: value_at(time, expr) - now/prev designators.
    // ------------------------------------------------------------------

    #[test]
    fn task8c_value_at_now_prev_validate_and_type_as_inner() {
        // value_at(prev, e) / value_at(now, e) validate in formula position and
        // type as the inner expression's type (bool, bit<N>, enum all legal).
        let ok = [
            // prev of a variable compared to a payload (the C1 shape).
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var last: bit<8> init 0 prop p : always (output_has(O) -> input_is(E(V(x))) && x > value_at(prev, last)) ; transition A on E(V(x)) where x > last { next A; set last = x; emit O; } }",
            // now is a symmetry no-op - types as the inner.
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : always (value_at(now, c) == 0) ; transition A on E { next A; emit O; } }",
            // prev of an arithmetic expression (compound inner).
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : always (value_at(prev, c + 1) == c) ; transition A on E { next A; set c = c + 1; emit O; } }",
            // prev of a state comparison (enum-typed inner).
            "module m { enum State { A, B } initial A event E output O prop p : always (value_at(prev, state == A)) ; transition A on E { next B; emit O; } transition B on E { next A; emit O; } }",
        ];
        for src in ok {
            let m = module_from(src);
            assert!(
                validate_module(&m).is_empty(),
                "value_at form must validate: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    #[test]
    fn task8c_nested_value_at_is_rejected() {
        // No nested value_at - every occurrence is a single-step reference.
        let m = module_from(
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : always (value_at(prev, value_at(prev, c)) == 0) ; transition A on E { next A; emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' property 'p': nested value_at is not allowed - each value_at is a single-step reference"),
            "nested value_at must be rejected with the pinned diagnostic: {errs:?}"
        );
    }

    // ------------------------------------------------------------------
    // Task 8D: value_at(trigger / trigger_prev, expr) - obligation scoping.
    // ------------------------------------------------------------------

    const TRIG_SCOPING_ERR: &str = "value_at(trigger, ...) / value_at(trigger_prev, ...) are only defined inside an obligation body - a bounded_eventually[N] or always consequent of an implication, or a top-level bounded_eventually (trigger sample 0); no trigger sample exists here";

    #[test]
    fn task8d_trigger_designators_parse() {
        // The 8C "does not parse yet" pin is retired: both designators are
        // keywords now. Legality is the validator's job (the scoping rule).
        for t in ["trigger", "trigger_prev"] {
            let src = format!(
                "module m {{ enum State {{ A }} initial A event E output O var c: bit<8> init 0 prop p : bounded_eventually[3](value_at({t}, c) == 0) ; transition A on E {{ next A; emit O; }} }}"
            );
            assert!(
                parse_source(&src).is_ok(),
                "value_at({t}, ...) must parse (task 8D): {src}"
            );
        }
    }

    #[test]
    fn task8d_trigger_valid_in_obligation_bodies() {
        // Every shape where a trigger sample is defined validates - both
        // designators, in BE consequents (plain and always-wrapped reactive),
        // persistent always consequents, and the top-level one-shot BE. A
        // trigger expression types as its inner's type (the comparisons below
        // pin that: x/c are bit<8>, state is the enum).
        let ok = [
            // A -> be[N](B): the implication consequent BE body.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> bounded_eventually[3](x == value_at(trigger, c))) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
            // trigger_prev in the same shape.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> bounded_eventually[3](value_at(trigger_prev, c) == value_at(trigger, c))) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
            // A -> always(B): the persistent always consequent.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> always(c == value_at(trigger, c))) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
            // Top-level one-shot BE: trigger = sample 0.
            "module m { enum State { A } initial A event E output O var c: bit<8> init 5 prop p : bounded_eventually[3](c == value_at(trigger, c)) ; transition A on E { next A; emit O; } }",
            // Nested under a next inside the obligation body (the trigger
            // context is inherited by the whole subtree).
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> bounded_eventually[3](next(c == value_at(trigger, c)))) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
        ];
        for src in ok {
            let m = module_from(src);
            assert!(
                validate_module(&m).is_empty(),
                "obligation-body trigger form must validate: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    #[test]
    fn task8d_trigger_rejected_outside_obligation_bodies() {
        // Every shape with NO trigger sample is rejected with the pinned
        // diagnostic: bare top level, under a plain always without an
        // implication, inside until operands, under a top-level next, and a BE
        // buried under another constructor in the consequent (strict reading -
        // the consequent must BE the temporal node, not merely contain one).
        let bad = [
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : value_at(trigger, c) == 0 ; transition A on E { next A; emit O; } }",
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : always (value_at(trigger_prev, c) == 0) ; transition A on E { next A; emit O; } }",
            "module m { enum State { A, B } initial A event E output O var c: bit<8> init 0 prop p : (value_at(trigger, c) == 0) until (state == B) ; transition A on E { next B; emit O; } }",
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 prop p : next (value_at(trigger, c) == 0) ; transition A on E { next A; emit O; } }",
            // BE buried under an And in the consequent: the consequent is the
            // And, not the BE - no trigger sample for the buried body.
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> (bounded_eventually[3](x == value_at(trigger, c)) && output_has(O))) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
        ];
        for src in bad {
            let m = module_from(src);
            assert!(
                validate_module(&m)
                    .iter()
                    .any(|e| e.message.ends_with(TRIG_SCOPING_ERR)),
                "non-obligation trigger form must be rejected with the scoping diagnostic: {src} -> {:?}",
                validate_module(&m)
            );
        }
    }

    #[test]
    fn task8d_nested_value_at_trigger_is_rejected() {
        // The 8C no-nesting check covers all four designators - re-pinned for
        // trigger inside an obligation body.
        let m = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) output O var c: bit<8> init 0 prop p : always (input_is(E(V(x))) -> bounded_eventually[3](value_at(trigger, value_at(prev, c)) == x)) ; transition A on E(V(x)) { next A; set c = x; emit O; } }",
        );
        let errs = validate_module(&m);
        assert!(
            errs.iter().any(|e| e.message
                == "module 'm' property 'p': nested value_at is not allowed - each value_at is a single-step reference"),
            "nested value_at(trigger, ...) must be rejected with the pinned diagnostic: {errs:?}"
        );
    }

    #[test]
    fn task8c_value_at_rejected_outside_formula_position() {
        // value_at is a formula-language operator - rejected in guards,
        // assignments, initializers, and emit arguments.
        let guard = module_from(
            "module m { enum State { A } initial A event E(V(x: bit<8>)) var c: bit<8> init 0 transition A on E(V(x)) where x > value_at(prev, c) { next A; } }",
        );
        assert!(
            validate_module(&guard).iter().any(|e| e.message
                == "module 'm' transition #0: guard: value_at is a formula-language operator and cannot be used in a transition guard"),
            "value_at in a guard must be rejected: {:?}",
            validate_module(&guard)
        );
        let set = module_from(
            "module m { enum State { A } initial A event E output O var c: bit<8> init 0 transition A on E { next A; set c = value_at(prev, c); emit O; } }",
        );
        assert!(
            validate_module(&set).iter().any(|e| e.message
                == "module 'm' transition #0: set 'c': value_at is a formula-language operator and cannot be used in a transition assignment"),
            "value_at in an assignment must be rejected: {:?}",
            validate_module(&set)
        );
        let init = module_from(
            "module m { enum State { A } initial A event E output O var c: bit<8> init value_at(prev, 0) transition A on E { next A; emit O; } }",
        );
        assert!(
            validate_module(&init).iter().any(|e| e.message
                == "module 'm' var 'c' init: value_at is a formula-language operator and cannot be used in a variable initializer"),
            "value_at in an initializer must be rejected: {:?}",
            validate_module(&init)
        );
    }
}

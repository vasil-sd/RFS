//! IR types and their hand-written JSON (de)serialization.
//!
//! Phase 5 task 2 removed the external JSON stack from the toolchain: every
//! type below is serialized/deserialized by explicit `to_json`/`from_json`
//! code built on
//! [`crate::json::json_rw`]. The wire format is a PINNED CONTRACT, byte-identical
//! to what the pre-migration (external-crate) format produced:
//!
//! - Structs: keys in DECLARATION order. `Option` fields serialize as
//!   `null` when absent, EXCEPT `Module.version` and `Module.on_error`, which
//!   are omitted entirely when `None` (both optional on read).
//! - Internally-tagged enums (`Type`, `ConstructorVariant`, `PatternVariant`,
//!   `PatternExpr`, `Formula`, `Expr`): the `"kind"` key comes FIRST with the
//!   snake_case variant name, followed by the variant's fields in declaration
//!   order.
//! - Unit variants of `UnaryOp`/`BinOp`: bare JSON strings (`"not"`, ...).
//! - Integers: unsigned IR fields (`u32`/`u64`/`usize`) render as non-negative
//!   JSON numbers; `to_json` fails (rather than clamping) when a `u64` value
//!   exceeds `i64::MAX`, since the value model is 64-bit signed. `from_json`
//!   rejects negative integers for those fields.
//!
//! Golden tests in `tests/frontend_test.rs` pin the rendered text; the
//! round-trip property (parse rfs -> to_json -> from_json == original IR) is
//! tested over all valid examples there as well.
//! Docs: dev:ir-json-rw-overview, dev:ir-model, dev:ir-wire-format, dev:algorithms-ir-codegen, llm:ir-json-rw

use crate::json::json_rw::Json;

/// The IR schema version written by this toolchain (`to_json`). v1 since
/// Phase 6 (v1.0, D-P6-2). READ POLICY: `from_json` accepts the current
/// version and ALL previous minor versions (0..=IR_VERSION), so documents
/// written by older toolchains keep loading; higher versions are rejected
/// with a pinned error (forward compatibility belongs to newer toolchains).
/// Breaking schema changes must bump this constant and update the round-trip
/// tests (DESIGN.md D10 evolution rule; docs/user/MIGRATION.md policy).
pub const IR_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Ir {
    pub ir_version: u32,
    pub modules: Vec<Module>,
}

impl Ir {
    pub fn new() -> Self {
        Self {
            ir_version: IR_VERSION,
            modules: Vec::new(),
        }
    }
}

impl Default for Ir {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module {
    pub name: String,
    /// Optional spec version header (`module Name version "1.0" {`).
    pub version: Option<String>,
    /// Optional `on_error` fallback executed when no transition matches.
    pub on_error: Option<OnError>,
    pub enums: Vec<EnumDecl>,
    pub initial_state: Option<String>,
    /// States in which traces may END normally (not a deadlock). Additive -
    /// absent in old documents, parsed as empty (no IR_VERSION bump).
    pub terminal_states: Vec<String>,
    pub events: Vec<ConstructorGroup>,
    pub outputs: Vec<ConstructorGroup>,
    pub vars: Vec<VarDecl>,
    pub transitions: Vec<Transition>,
    pub properties: Vec<Property>,
    pub assumptions: Vec<Property>,
}

/// Fallback behavior for unexpected inputs (no matching transition).
/// Executed in any state; has no pattern bindings.
#[derive(Debug, Clone, PartialEq)]
pub struct OnError {
    pub next_state: String,
    pub emits: Vec<OutputExpr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Bool,
    Bit { width: u32 },
    Enum { name: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstructorGroup {
    pub name: String,
    pub variants: Vec<ConstructorVariant>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstructorVariant {
    Unit {
        name: String,
    },
    Struct {
        name: String,
        fields: Vec<FieldDecl>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct VarDecl {
    pub name: String,
    pub ty: Type,
    pub init: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub id: usize,
    pub state: String,
    pub pattern: EventPattern,
    pub guard: Option<Expr>,
    pub next_state: String,
    pub emits: Vec<OutputExpr>,
    pub assignments: Vec<Assignment>,
    pub priority: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventPattern {
    pub group: String,
    pub variant: Option<PatternVariant>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputPattern {
    pub group: String,
    pub variant: Option<PatternVariant>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternVariant {
    Unit {
        name: String,
    },
    Struct {
        name: String,
        fields: Vec<PatternField>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatternField {
    pub name: Option<String>,
    pub pattern: PatternExpr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternExpr {
    Wildcard,
    Bind { name: String },
    Int { value: u64 },
    Bool { value: bool },
    EnumVariant { path: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputExpr {
    pub group: String,
    pub variant: Option<String>,
    pub args: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    pub var: String,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub name: String,
    pub formula: Formula,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Formula {
    InputIs {
        pattern: EventPattern,
    },
    OutputHas {
        pattern: OutputPattern,
    },
    Expr {
        expr: Expr,
    },
    Not {
        inner: Box<Formula>,
    },
    And {
        left: Box<Formula>,
        right: Box<Formula>,
    },
    Or {
        left: Box<Formula>,
        right: Box<Formula>,
    },
    Implies {
        left: Box<Formula>,
        right: Box<Formula>,
    },
    Next {
        inner: Box<Formula>,
    },
    Always {
        inner: Box<Formula>,
    },
    /// `always[N] (inner)`: the body must hold at every sample 0..N-1.
    /// Additive Phase 3 variant (no IR_VERSION bump; D-P3-1).
    BoundedAlways {
        bound: u64,
        inner: Box<Formula>,
    },
    BoundedEventually {
        bound: u64,
        inner: Box<Formula>,
    },
    /// `eventually (inner)`: liveness obligation - the body must hold at some
    /// future sample (D-P4-8; engine semantics land in task 6). Additive
    /// Phase 4 variant (no IR_VERSION bump).
    Eventually {
        inner: Box<Formula>,
    },
    /// `left until right`: WEAK until (D-P4-8) - left must hold at every
    /// sample before the first sample where right holds; if right never
    /// holds, the obligation is vacuously satisfied. Strong until is
    /// expressible as `p until q && eventually q`. Additive Phase 4 variant
    /// (no IR_VERSION bump).
    Until {
        left: Box<Formula>,
        right: Box<Formula>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int {
        value: u64,
    },
    Bool {
        value: bool,
    },
    Path {
        path: Vec<String>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// Explicit conversion (task 3L): zero-extension or high-bit truncation to
    /// `width` bits. The operand must be a bitvector (a constant expression is
    /// legal - the cast IS the explicit conversion). Additive variant: old IR
    /// documents never contain it, so `IR_VERSION` stays 1.
    Cast {
        width: u32,
        expr: Box<Expr>,
    },
    /// Task 8C: sample-designated evaluation - `expr` evaluated at the
    /// configuration designated by `time` instead of the current sample's
    /// post-step valuation. A formula-language operator (legal only in
    /// property/assumption bodies, never in transition guards/assignments).
    /// All four designators land now; the parser accepts only `now`/`prev`
    /// until task 8D adds `trigger`/`trigger_prev`. Additive variant: old IR
    /// documents never contain it, so `IR_VERSION` stays 1.
    ValueAt {
        time: ValueAtTime,
        inner: Box<Expr>,
    },
}

/// Task 8C: the time designator of [`Expr::ValueAt`]. `Now` is a symmetry
/// no-op (identical to the bare expression); `Prev` is the previous sample's
/// post-step valuation (= the current sample's pre-step valuation); `Trigger`
/// / `TriggerPrev` are the enclosing obligation's trigger sample (and the
/// sample before it) - implemented by task 8D.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueAtTime {
    Now,
    Prev,
    Trigger,
    TriggerPrev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    BitNot,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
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

// ---------------------------------------------------------------------------
// JSON (de)serialization - hand-written, no external crates (Phase 5 task 2)
// ---------------------------------------------------------------------------

/// Serialization/deserialization of one IR type to/from [`Json`].
trait IrJson {
    fn to_json(&self) -> Result<Json, String>;
    fn from_json(v: &Json, path: &str) -> Result<Self, String>
    where
        Self: Sized;
}

/// A short human-readable name of a JSON value's type (for error messages).
fn json_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "null",
        Json::Bool(_) => "bool",
        Json::Int(_) => "integer",
        Json::Str(_) => "string",
        Json::Arr(_) => "array",
        Json::Obj(_) => "object",
    }
}

fn type_err(v: &Json, path: &str, expected: &str) -> String {
    format!("expected {expected} at {path}, got {}", json_type_name(v))
}

/// Look up a required object field with a good error.
fn field<'a>(v: &'a Json, path: &str, key: &str) -> Result<&'a Json, String> {
    match v {
        Json::Obj(pairs) => pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, val)| val)
            .ok_or_else(|| format!("missing field '{key}' at {path}")),
        other => Err(type_err(other, path, "object")),
    }
}

fn str_field(v: &Json, path: &str, key: &str) -> Result<String, String> {
    let f = field(v, path, key)?;
    match f {
        Json::Str(s) => Ok(s.clone()),
        other => Err(type_err(other, &format!("{path}.{key}"), "string")),
    }
}

fn opt_str_field(v: &Json, path: &str, key: &str) -> Result<Option<String>, String> {
    let f = field(v, path, key)?;
    match f {
        Json::Null => Ok(None),
        Json::Str(s) => Ok(Some(s.clone())),
        other => Err(type_err(other, &format!("{path}.{key}"), "string or null")),
    }
}

fn arr_field<'a>(v: &'a Json, path: &str, key: &str) -> Result<&'a [Json], String> {
    let f = field(v, path, key)?;
    match f {
        Json::Arr(items) => Ok(items),
        other => Err(type_err(other, &format!("{path}.{key}"), "array")),
    }
}

/// A non-negative integer field (u32/u64/usize IR values).
fn uint_field(v: &Json, path: &str, key: &str) -> Result<u64, String> {
    let f = field(v, path, key)?;
    match f {
        Json::Int(n) if *n >= 0 => Ok(*n as u64),
        Json::Int(_) => Err(format!(
            "expected non-negative integer at {path}.{key}, got negative"
        )),
        other => Err(type_err(other, &format!("{path}.{key}"), "integer")),
    }
}

fn bool_field(v: &Json, path: &str, key: &str) -> Result<bool, String> {
    let f = field(v, path, key)?;
    match f {
        Json::Bool(b) => Ok(*b),
        other => Err(type_err(other, &format!("{path}.{key}"), "bool")),
    }
}

fn opt_uint32_field(v: &Json, path: &str, key: &str) -> Result<Option<u32>, String> {
    let f = field(v, path, key)?;
    match f {
        Json::Null => Ok(None),
        Json::Int(n) if *n >= 0 && *n <= u32::MAX as i64 => Ok(Some(*n as u32)),
        _ => Err(format!(
            "expected integer in 0..=4294967295 or null at {path}.{key}"
        )),
    }
}

fn str_list(items: &[Json], path: &str) -> Result<Vec<String>, String> {
    items
        .iter()
        .enumerate()
        .map(|(i, x)| match x {
            Json::Str(s) => Ok(s.clone()),
            other => Err(type_err(other, &format!("{path}[{i}]"), "string")),
        })
        .collect()
}

/// The `"kind"` discriminator of an internally-tagged enum object.
fn kind<'a>(v: &'a Json, path: &str) -> Result<&'a str, String> {
    let k = field(v, path, "kind")?;
    match k {
        Json::Str(s) => Ok(s.as_str()),
        other => Err(type_err(other, &format!("{path}.kind"), "string")),
    }
}

fn unknown_kind(what: &str, got: &str, path: &str, allowed: &[&str]) -> String {
    format!(
        "unknown {what} kind '{got}' at {path} (expected one of: {})",
        allowed.join(", ")
    )
}

/// Render a u64 IR value as a JSON integer; the value model is i64, so values
/// above i64::MAX are rejected instead of clamped (see module docs).
fn uint_json(value: u64, path: &str) -> Result<Json, String> {
    if value > i64::MAX as u64 {
        return Err(format!(
            "value {value} at {path} exceeds the i64 JSON range; RFS IR integers \
             are limited to 9223372036854775807 in JSON form"
        ));
    }
    Ok(Json::Int(value as i64))
}

impl IrJson for Ir {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("ir_version".into(), Json::int(self.ir_version as i64)),
            (
                "modules".into(),
                Json::arr(
                    self.modules
                        .iter()
                        .map(|m| m.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        let ir_version = uint_field(v, path, "ir_version")?;
        // Read policy (D-P6-2): current + all previous minor versions load.
        if ir_version > IR_VERSION as u64 {
            return Err(format!(
                "unsupported IR version {ir_version} at {path}.ir_version \
                 (this toolchain reads 0..={IR_VERSION})"
            ));
        }
        Ok(Ir {
            ir_version: ir_version as u32,
            modules: arr_field(v, path, "modules")?
                .iter()
                .enumerate()
                .map(|(i, m)| Module::from_json(m, &format!("{path}.modules[{i}]")))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl IrJson for Module {
    fn to_json(&self) -> Result<Json, String> {
        let mut pairs = vec![("name".into(), Json::Str(self.name.clone()))];
        // Omitted (not null) when None - the two optional fields that the
        // pre-migration external-crate format skipped on serialization.
        if let Some(version) = &self.version {
            pairs.push(("version".into(), Json::Str(version.clone())));
        }
        if let Some(on_error) = &self.on_error {
            pairs.push(("on_error".into(), on_error.to_json()?));
        }
        // terminal_states is an additive optional key (task 5D): OMITTED when
        // empty so specs without terminal states serialize byte-identically to
        // before (the whole-file IR JSON hash - stamped into every artifact's
        // line-1 header - is unchanged). Old documents without the key parse as
        // an empty vec in from_json.
        if !self.terminal_states.is_empty() {
            pairs.push((
                "terminal_states".into(),
                Json::arr(
                    self.terminal_states
                        .iter()
                        .cloned()
                        .map(Json::Str)
                        .collect(),
                ),
            ));
        }
        pairs.extend([
            (
                "enums".into(),
                Json::arr(
                    self.enums
                        .iter()
                        .map(|e| e.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "initial_state".into(),
                match &self.initial_state {
                    Some(s) => Json::Str(s.clone()),
                    None => Json::Null,
                },
            ),
            (
                "events".into(),
                Json::arr(
                    self.events
                        .iter()
                        .map(|g| g.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "outputs".into(),
                Json::arr(
                    self.outputs
                        .iter()
                        .map(|g| g.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "vars".into(),
                Json::arr(
                    self.vars
                        .iter()
                        .map(|d| d.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "transitions".into(),
                Json::arr(
                    self.transitions
                        .iter()
                        .map(|t| t.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "properties".into(),
                Json::arr(
                    self.properties
                        .iter()
                        .map(|p| p.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "assumptions".into(),
                Json::arr(
                    self.assumptions
                        .iter()
                        .map(|p| p.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
        ]);
        Ok(Json::Obj(pairs))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        // version / on_error are optional keys (absent when None).
        let version = match v.get("version") {
            None => None,
            Some(Json::Str(s)) => Some(s.clone()),
            Some(other) => return Err(type_err(other, &format!("{path}.version"), "string")),
        };
        let on_error = match v.get("on_error") {
            None => None,
            Some(x) => Some(OnError::from_json(x, &format!("{path}.on_error"))?),
        };
        // terminal_states is an additive optional key: absent in old documents
        // (parsed as empty), present as a string array otherwise.
        let terminal_states = match v.get("terminal_states") {
            None => Vec::new(),
            Some(Json::Arr(items)) => items
                .iter()
                .enumerate()
                .map(|(i, x)| match x {
                    Json::Str(s) => Ok(s.clone()),
                    other => Err(type_err(
                        other,
                        &format!("{path}.terminal_states[{i}]"),
                        "string",
                    )),
                })
                .collect::<Result<_, _>>()?,
            Some(other) => {
                return Err(type_err(other, &format!("{path}.terminal_states"), "array"))
            }
        };
        Ok(Module {
            name: str_field(v, path, "name")?,
            version,
            on_error,
            enums: arr_field(v, path, "enums")?
                .iter()
                .enumerate()
                .map(|(i, e)| EnumDecl::from_json(e, &format!("{path}.enums[{i}]")))
                .collect::<Result<_, _>>()?,
            initial_state: opt_str_field(v, path, "initial_state")?,
            terminal_states,
            events: arr_field(v, path, "events")?
                .iter()
                .enumerate()
                .map(|(i, g)| ConstructorGroup::from_json(g, &format!("{path}.events[{i}]")))
                .collect::<Result<_, _>>()?,
            outputs: arr_field(v, path, "outputs")?
                .iter()
                .enumerate()
                .map(|(i, g)| ConstructorGroup::from_json(g, &format!("{path}.outputs[{i}]")))
                .collect::<Result<_, _>>()?,
            vars: arr_field(v, path, "vars")?
                .iter()
                .enumerate()
                .map(|(i, d)| VarDecl::from_json(d, &format!("{path}.vars[{i}]")))
                .collect::<Result<_, _>>()?,
            transitions: arr_field(v, path, "transitions")?
                .iter()
                .enumerate()
                .map(|(i, t)| Transition::from_json(t, &format!("{path}.transitions[{i}]")))
                .collect::<Result<_, _>>()?,
            properties: arr_field(v, path, "properties")?
                .iter()
                .enumerate()
                .map(|(i, p)| Property::from_json(p, &format!("{path}.properties[{i}]")))
                .collect::<Result<_, _>>()?,
            assumptions: arr_field(v, path, "assumptions")?
                .iter()
                .enumerate()
                .map(|(i, p)| Property::from_json(p, &format!("{path}.assumptions[{i}]")))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl IrJson for OnError {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("next_state".into(), Json::Str(self.next_state.clone())),
            (
                "emits".into(),
                Json::arr(
                    self.emits
                        .iter()
                        .map(|e| e.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(OnError {
            next_state: str_field(v, path, "next_state")?,
            emits: arr_field(v, path, "emits")?
                .iter()
                .enumerate()
                .map(|(i, e)| OutputExpr::from_json(e, &format!("{path}.emits[{i}]")))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl IrJson for EnumDecl {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("name".into(), Json::Str(self.name.clone())),
            (
                "variants".into(),
                Json::arr(self.variants.iter().map(|s| Json::Str(s.clone())).collect()),
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(EnumDecl {
            name: str_field(v, path, "name")?,
            variants: str_list(arr_field(v, path, "variants")?, &format!("{path}.variants"))?,
        })
    }
}

impl IrJson for Type {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            Type::Bool => Json::obj(vec![("kind".into(), Json::Str("bool".into()))]),
            Type::Bit { width } => Json::obj(vec![
                ("kind".into(), Json::Str("bit".into())),
                ("width".into(), Json::int(*width as i64)),
            ]),
            Type::Enum { name } => Json::obj(vec![
                ("kind".into(), Json::Str("enum".into())),
                ("name".into(), Json::Str(name.clone())),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match kind(v, path)? {
            "bool" => Ok(Type::Bool),
            "bit" => Ok(Type::Bit {
                width: uint_field(v, path, "width")? as u32,
            }),
            "enum" => Ok(Type::Enum {
                name: str_field(v, path, "name")?,
            }),
            got => Err(unknown_kind("Type", got, path, &["bool", "bit", "enum"])),
        }
    }
}

impl IrJson for FieldDecl {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("name".into(), Json::Str(self.name.clone())),
            ("ty".into(), self.ty.to_json()?),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(FieldDecl {
            name: str_field(v, path, "name")?,
            ty: Type::from_json(field(v, path, "ty")?, &format!("{path}.ty"))?,
        })
    }
}

impl IrJson for ConstructorGroup {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("name".into(), Json::Str(self.name.clone())),
            (
                "variants".into(),
                Json::arr(
                    self.variants
                        .iter()
                        .map(|c| c.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(ConstructorGroup {
            name: str_field(v, path, "name")?,
            variants: arr_field(v, path, "variants")?
                .iter()
                .enumerate()
                .map(|(i, c)| ConstructorVariant::from_json(c, &format!("{path}.variants[{i}]")))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl IrJson for ConstructorVariant {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            ConstructorVariant::Unit { name } => Json::obj(vec![
                ("kind".into(), Json::Str("unit".into())),
                ("name".into(), Json::Str(name.clone())),
            ]),
            ConstructorVariant::Struct { name, fields } => Json::obj(vec![
                ("kind".into(), Json::Str("struct".into())),
                ("name".into(), Json::Str(name.clone())),
                (
                    "fields".into(),
                    Json::arr(
                        fields
                            .iter()
                            .map(|f| f.to_json())
                            .collect::<Result<_, _>>()?,
                    ),
                ),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match kind(v, path)? {
            "unit" => Ok(ConstructorVariant::Unit {
                name: str_field(v, path, "name")?,
            }),
            "struct" => Ok(ConstructorVariant::Struct {
                name: str_field(v, path, "name")?,
                fields: arr_field(v, path, "fields")?
                    .iter()
                    .enumerate()
                    .map(|(i, f)| FieldDecl::from_json(f, &format!("{path}.fields[{i}]")))
                    .collect::<Result<_, _>>()?,
            }),
            got => Err(unknown_kind(
                "ConstructorVariant",
                got,
                path,
                &["unit", "struct"],
            )),
        }
    }
}

impl IrJson for VarDecl {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("name".into(), Json::Str(self.name.clone())),
            ("ty".into(), self.ty.to_json()?),
            ("init".into(), self.init.to_json()?),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(VarDecl {
            name: str_field(v, path, "name")?,
            ty: Type::from_json(field(v, path, "ty")?, &format!("{path}.ty"))?,
            init: Expr::from_json(field(v, path, "init")?, &format!("{path}.init"))?,
        })
    }
}

impl IrJson for Transition {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("id".into(), uint_json(self.id as u64, "id")?),
            ("state".into(), Json::Str(self.state.clone())),
            ("pattern".into(), self.pattern.to_json()?),
            (
                "guard".into(),
                match &self.guard {
                    Some(g) => g.to_json()?,
                    None => Json::Null,
                },
            ),
            ("next_state".into(), Json::Str(self.next_state.clone())),
            (
                "emits".into(),
                Json::arr(
                    self.emits
                        .iter()
                        .map(|e| e.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "assignments".into(),
                Json::arr(
                    self.assignments
                        .iter()
                        .map(|a| a.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
            (
                "priority".into(),
                match self.priority {
                    Some(p) => Json::int(p as i64),
                    None => Json::Null,
                },
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        let guard = match field(v, path, "guard")? {
            Json::Null => None,
            g => Some(Expr::from_json(g, &format!("{path}.guard"))?),
        };
        Ok(Transition {
            id: uint_field(v, path, "id")? as usize,
            state: str_field(v, path, "state")?,
            pattern: EventPattern::from_json(
                field(v, path, "pattern")?,
                &format!("{path}.pattern"),
            )?,
            guard,
            next_state: str_field(v, path, "next_state")?,
            emits: arr_field(v, path, "emits")?
                .iter()
                .enumerate()
                .map(|(i, e)| OutputExpr::from_json(e, &format!("{path}.emits[{i}]")))
                .collect::<Result<_, _>>()?,
            assignments: arr_field(v, path, "assignments")?
                .iter()
                .enumerate()
                .map(|(i, a)| Assignment::from_json(a, &format!("{path}.assignments[{i}]")))
                .collect::<Result<_, _>>()?,
            priority: opt_uint32_field(v, path, "priority")?,
        })
    }
}

impl IrJson for EventPattern {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("group".into(), Json::Str(self.group.clone())),
            (
                "variant".into(),
                match &self.variant {
                    Some(v) => v.to_json()?,
                    None => Json::Null,
                },
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        let variant = match field(v, path, "variant")? {
            Json::Null => None,
            x => Some(PatternVariant::from_json(x, &format!("{path}.variant"))?),
        };
        Ok(EventPattern {
            group: str_field(v, path, "group")?,
            variant,
        })
    }
}

impl IrJson for OutputPattern {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("group".into(), Json::Str(self.group.clone())),
            (
                "variant".into(),
                match &self.variant {
                    Some(v) => v.to_json()?,
                    None => Json::Null,
                },
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        let variant = match field(v, path, "variant")? {
            Json::Null => None,
            x => Some(PatternVariant::from_json(x, &format!("{path}.variant"))?),
        };
        Ok(OutputPattern {
            group: str_field(v, path, "group")?,
            variant,
        })
    }
}

impl IrJson for PatternVariant {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            PatternVariant::Unit { name } => Json::obj(vec![
                ("kind".into(), Json::Str("unit".into())),
                ("name".into(), Json::Str(name.clone())),
            ]),
            PatternVariant::Struct { name, fields } => Json::obj(vec![
                ("kind".into(), Json::Str("struct".into())),
                ("name".into(), Json::Str(name.clone())),
                (
                    "fields".into(),
                    Json::arr(
                        fields
                            .iter()
                            .map(|f| f.to_json())
                            .collect::<Result<_, _>>()?,
                    ),
                ),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match kind(v, path)? {
            "unit" => Ok(PatternVariant::Unit {
                name: str_field(v, path, "name")?,
            }),
            "struct" => Ok(PatternVariant::Struct {
                name: str_field(v, path, "name")?,
                fields: arr_field(v, path, "fields")?
                    .iter()
                    .enumerate()
                    .map(|(i, f)| PatternField::from_json(f, &format!("{path}.fields[{i}]")))
                    .collect::<Result<_, _>>()?,
            }),
            got => Err(unknown_kind(
                "PatternVariant",
                got,
                path,
                &["unit", "struct"],
            )),
        }
    }
}

impl IrJson for PatternField {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            (
                "name".into(),
                match &self.name {
                    Some(n) => Json::Str(n.clone()),
                    None => Json::Null,
                },
            ),
            ("pattern".into(), self.pattern.to_json()?),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(PatternField {
            name: opt_str_field(v, path, "name")?,
            pattern: PatternExpr::from_json(
                field(v, path, "pattern")?,
                &format!("{path}.pattern"),
            )?,
        })
    }
}

impl IrJson for PatternExpr {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            PatternExpr::Wildcard => Json::obj(vec![("kind".into(), Json::Str("wildcard".into()))]),
            PatternExpr::Bind { name } => Json::obj(vec![
                ("kind".into(), Json::Str("bind".into())),
                ("name".into(), Json::Str(name.clone())),
            ]),
            PatternExpr::Int { value } => Json::obj(vec![
                ("kind".into(), Json::Str("int".into())),
                ("value".into(), uint_json(*value, "value")?),
            ]),
            PatternExpr::Bool { value } => Json::obj(vec![
                ("kind".into(), Json::Str("bool".into())),
                ("value".into(), Json::bool(*value)),
            ]),
            PatternExpr::EnumVariant { path: p } => Json::obj(vec![
                ("kind".into(), Json::Str("enum_variant".into())),
                (
                    "path".into(),
                    Json::arr(p.iter().map(|s| Json::Str(s.clone())).collect()),
                ),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match kind(v, path)? {
            "wildcard" => Ok(PatternExpr::Wildcard),
            "bind" => Ok(PatternExpr::Bind {
                name: str_field(v, path, "name")?,
            }),
            "int" => Ok(PatternExpr::Int {
                value: uint_field(v, path, "value")?,
            }),
            "bool" => Ok(PatternExpr::Bool {
                value: bool_field(v, path, "value")?,
            }),
            "enum_variant" => Ok(PatternExpr::EnumVariant {
                path: str_list(arr_field(v, path, "path")?, &format!("{path}.path"))?,
            }),
            got => Err(unknown_kind(
                "PatternExpr",
                got,
                path,
                &["wildcard", "bind", "int", "bool", "enum_variant"],
            )),
        }
    }
}

impl IrJson for OutputExpr {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("group".into(), Json::Str(self.group.clone())),
            (
                "variant".into(),
                match &self.variant {
                    Some(v) => Json::Str(v.clone()),
                    None => Json::Null,
                },
            ),
            (
                "args".into(),
                Json::arr(
                    self.args
                        .iter()
                        .map(|e| e.to_json())
                        .collect::<Result<_, _>>()?,
                ),
            ),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(OutputExpr {
            group: str_field(v, path, "group")?,
            variant: opt_str_field(v, path, "variant")?,
            args: arr_field(v, path, "args")?
                .iter()
                .enumerate()
                .map(|(i, e)| Expr::from_json(e, &format!("{path}.args[{i}]")))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl IrJson for Assignment {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("var".into(), Json::Str(self.var.clone())),
            ("value".into(), self.value.to_json()?),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(Assignment {
            var: str_field(v, path, "var")?,
            value: Expr::from_json(field(v, path, "value")?, &format!("{path}.value"))?,
        })
    }
}

impl IrJson for Property {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::obj(vec![
            ("name".into(), Json::Str(self.name.clone())),
            ("formula".into(), self.formula.to_json()?),
        ]))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        Ok(Property {
            name: str_field(v, path, "name")?,
            formula: Formula::from_json(field(v, path, "formula")?, &format!("{path}.formula"))?,
        })
    }
}

impl IrJson for Formula {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            Formula::InputIs { pattern } => Json::obj(vec![
                ("kind".into(), Json::Str("input_is".into())),
                ("pattern".into(), pattern.to_json()?),
            ]),
            Formula::OutputHas { pattern } => Json::obj(vec![
                ("kind".into(), Json::Str("output_has".into())),
                ("pattern".into(), pattern.to_json()?),
            ]),
            Formula::Expr { expr } => Json::obj(vec![
                ("kind".into(), Json::Str("expr".into())),
                ("expr".into(), expr.to_json()?),
            ]),
            Formula::Not { inner } => Json::obj(vec![
                ("kind".into(), Json::Str("not".into())),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::And { left, right } => Json::obj(vec![
                ("kind".into(), Json::Str("and".into())),
                ("left".into(), left.to_json()?),
                ("right".into(), right.to_json()?),
            ]),
            Formula::Or { left, right } => Json::obj(vec![
                ("kind".into(), Json::Str("or".into())),
                ("left".into(), left.to_json()?),
                ("right".into(), right.to_json()?),
            ]),
            Formula::Implies { left, right } => Json::obj(vec![
                ("kind".into(), Json::Str("implies".into())),
                ("left".into(), left.to_json()?),
                ("right".into(), right.to_json()?),
            ]),
            Formula::Next { inner } => Json::obj(vec![
                ("kind".into(), Json::Str("next".into())),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::Always { inner } => Json::obj(vec![
                ("kind".into(), Json::Str("always".into())),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::BoundedAlways { bound, inner } => Json::obj(vec![
                ("kind".into(), Json::Str("bounded_always".into())),
                ("bound".into(), uint_json(*bound, "bound")?),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::BoundedEventually { bound, inner } => Json::obj(vec![
                ("kind".into(), Json::Str("bounded_eventually".into())),
                ("bound".into(), uint_json(*bound, "bound")?),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::Eventually { inner } => Json::obj(vec![
                ("kind".into(), Json::Str("eventually".into())),
                ("inner".into(), inner.to_json()?),
            ]),
            Formula::Until { left, right } => Json::obj(vec![
                ("kind".into(), Json::Str("until".into())),
                ("left".into(), left.to_json()?),
                ("right".into(), right.to_json()?),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        let inner = |p: &str| -> Result<Formula, String> {
            Formula::from_json(field(v, p, "inner")?, &format!("{p}.inner"))
        };
        let pair = |p: &str| -> Result<(Formula, Formula), String> {
            Ok((
                Formula::from_json(field(v, p, "left")?, &format!("{p}.left"))?,
                Formula::from_json(field(v, p, "right")?, &format!("{p}.right"))?,
            ))
        };
        match kind(v, path)? {
            "input_is" => Ok(Formula::InputIs {
                pattern: EventPattern::from_json(
                    field(v, path, "pattern")?,
                    &format!("{path}.pattern"),
                )?,
            }),
            "output_has" => Ok(Formula::OutputHas {
                pattern: OutputPattern::from_json(
                    field(v, path, "pattern")?,
                    &format!("{path}.pattern"),
                )?,
            }),
            "expr" => Ok(Formula::Expr {
                expr: Expr::from_json(field(v, path, "expr")?, &format!("{path}.expr"))?,
            }),
            "not" => Ok(Formula::Not {
                inner: Box::new(inner(path)?),
            }),
            "and" => {
                let (left, right) = pair(path)?;
                Ok(Formula::And {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
            "or" => {
                let (left, right) = pair(path)?;
                Ok(Formula::Or {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
            "implies" => {
                let (left, right) = pair(path)?;
                Ok(Formula::Implies {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
            "next" => Ok(Formula::Next {
                inner: Box::new(inner(path)?),
            }),
            "always" => Ok(Formula::Always {
                inner: Box::new(inner(path)?),
            }),
            "bounded_always" => Ok(Formula::BoundedAlways {
                bound: uint_field(v, path, "bound")?,
                inner: Box::new(inner(path)?),
            }),
            "bounded_eventually" => Ok(Formula::BoundedEventually {
                bound: uint_field(v, path, "bound")?,
                inner: Box::new(inner(path)?),
            }),
            "eventually" => Ok(Formula::Eventually {
                inner: Box::new(inner(path)?),
            }),
            "until" => {
                let (left, right) = pair(path)?;
                Ok(Formula::Until {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
            got => Err(unknown_kind(
                "Formula",
                got,
                path,
                &[
                    "input_is",
                    "output_has",
                    "expr",
                    "not",
                    "and",
                    "or",
                    "implies",
                    "next",
                    "always",
                    "bounded_always",
                    "bounded_eventually",
                    "eventually",
                    "until",
                ],
            )),
        }
    }
}

impl IrJson for Expr {
    fn to_json(&self) -> Result<Json, String> {
        Ok(match self {
            Expr::Int { value } => Json::obj(vec![
                ("kind".into(), Json::Str("int".into())),
                ("value".into(), uint_json(*value, "value")?),
            ]),
            Expr::Bool { value } => Json::obj(vec![
                ("kind".into(), Json::Str("bool".into())),
                ("value".into(), Json::bool(*value)),
            ]),
            Expr::Path { path: p } => Json::obj(vec![
                ("kind".into(), Json::Str("path".into())),
                (
                    "path".into(),
                    Json::arr(p.iter().map(|s| Json::Str(s.clone())).collect()),
                ),
            ]),
            Expr::Unary { op, expr } => Json::obj(vec![
                ("kind".into(), Json::Str("unary".into())),
                ("op".into(), op.to_json()?),
                ("expr".into(), expr.to_json()?),
            ]),
            Expr::Binary { op, left, right } => Json::obj(vec![
                ("kind".into(), Json::Str("binary".into())),
                ("op".into(), op.to_json()?),
                ("left".into(), left.to_json()?),
                ("right".into(), right.to_json()?),
            ]),
            Expr::Cast { width, expr } => Json::obj(vec![
                ("kind".into(), Json::Str("cast".into())),
                ("width".into(), uint_json(*width as u64, "width")?),
                ("expr".into(), expr.to_json()?),
            ]),
            Expr::ValueAt { time, inner } => Json::obj(vec![
                ("kind".into(), Json::Str("value_at".into())),
                ("time".into(), time.to_json()?),
                ("expr".into(), inner.to_json()?),
            ]),
        })
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match kind(v, path)? {
            "int" => Ok(Expr::Int {
                value: uint_field(v, path, "value")?,
            }),
            "bool" => Ok(Expr::Bool {
                value: bool_field(v, path, "value")?,
            }),
            "path" => Ok(Expr::Path {
                path: str_list(arr_field(v, path, "path")?, &format!("{path}.path"))?,
            }),
            "unary" => Ok(Expr::Unary {
                op: UnaryOp::from_json(field(v, path, "op")?, &format!("{path}.op"))?,
                expr: Box::new(Expr::from_json(
                    field(v, path, "expr")?,
                    &format!("{path}.expr"),
                )?),
            }),
            "binary" => Ok(Expr::Binary {
                op: BinOp::from_json(field(v, path, "op")?, &format!("{path}.op"))?,
                left: Box::new(Expr::from_json(
                    field(v, path, "left")?,
                    &format!("{path}.left"),
                )?),
                right: Box::new(Expr::from_json(
                    field(v, path, "right")?,
                    &format!("{path}.right"),
                )?),
            }),
            "cast" => Ok(Expr::Cast {
                width: uint_field(v, path, "width")? as u32,
                expr: Box::new(Expr::from_json(
                    field(v, path, "expr")?,
                    &format!("{path}.expr"),
                )?),
            }),
            "value_at" => Ok(Expr::ValueAt {
                time: ValueAtTime::from_json(field(v, path, "time")?, &format!("{path}.time"))?,
                inner: Box::new(Expr::from_json(
                    field(v, path, "expr")?,
                    &format!("{path}.expr"),
                )?),
            }),
            got => Err(unknown_kind(
                "Expr",
                got,
                path,
                &["int", "bool", "path", "unary", "binary", "cast", "value_at"],
            )),
        }
    }
}

impl IrJson for UnaryOp {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::Str(match self {
            UnaryOp::Not => "not".into(),
            UnaryOp::BitNot => "bit_not".into(),
            UnaryOp::Neg => "neg".into(),
        }))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match v.as_str() {
            Some("not") => Ok(UnaryOp::Not),
            Some("bit_not") => Ok(UnaryOp::BitNot),
            Some("neg") => Ok(UnaryOp::Neg),
            Some(got) => Err(format!(
                "unknown UnaryOp '{got}' at {path} (expected one of: not, bit_not, neg)"
            )),
            None => Err(type_err(v, path, "string")),
        }
    }
}

impl IrJson for ValueAtTime {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::Str(match self {
            ValueAtTime::Now => "now".into(),
            ValueAtTime::Prev => "prev".into(),
            ValueAtTime::Trigger => "trigger".into(),
            ValueAtTime::TriggerPrev => "trigger_prev".into(),
        }))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match v.as_str() {
            Some("now") => Ok(ValueAtTime::Now),
            Some("prev") => Ok(ValueAtTime::Prev),
            Some("trigger") => Ok(ValueAtTime::Trigger),
            Some("trigger_prev") => Ok(ValueAtTime::TriggerPrev),
            Some(got) => Err(format!(
                "unknown ValueAtTime '{got}' at {path} (expected one of: now, prev, trigger, trigger_prev)"
            )),
            None => Err(type_err(v, path, "string")),
        }
    }
}

impl IrJson for BinOp {
    fn to_json(&self) -> Result<Json, String> {
        Ok(Json::Str(match self {
            BinOp::Plus => "plus".into(),
            BinOp::Minus => "minus".into(),
            BinOp::Star => "star".into(),
            BinOp::ShiftLeft => "shift_left".into(),
            BinOp::ShiftRight => "shift_right".into(),
            BinOp::Eq => "eq".into(),
            BinOp::NotEq => "not_eq".into(),
            BinOp::Lt => "lt".into(),
            BinOp::Le => "le".into(),
            BinOp::Gt => "gt".into(),
            BinOp::Ge => "ge".into(),
            BinOp::BitOr => "bit_or".into(),
            BinOp::BitXor => "bit_xor".into(),
            BinOp::BitAnd => "bit_and".into(),
            BinOp::LogicOr => "logic_or".into(),
            BinOp::LogicAnd => "logic_and".into(),
        }))
    }

    fn from_json(v: &Json, path: &str) -> Result<Self, String> {
        match v.as_str() {
            Some("plus") => Ok(BinOp::Plus),
            Some("minus") => Ok(BinOp::Minus),
            Some("star") => Ok(BinOp::Star),
            Some("shift_left") => Ok(BinOp::ShiftLeft),
            Some("shift_right") => Ok(BinOp::ShiftRight),
            Some("eq") => Ok(BinOp::Eq),
            Some("not_eq") => Ok(BinOp::NotEq),
            Some("lt") => Ok(BinOp::Lt),
            Some("le") => Ok(BinOp::Le),
            Some("gt") => Ok(BinOp::Gt),
            Some("ge") => Ok(BinOp::Ge),
            Some("bit_or") => Ok(BinOp::BitOr),
            Some("bit_xor") => Ok(BinOp::BitXor),
            Some("bit_and") => Ok(BinOp::BitAnd),
            Some("logic_or") => Ok(BinOp::LogicOr),
            Some("logic_and") => Ok(BinOp::LogicAnd),
            Some(got) => Err(format!(
                "unknown BinOp '{got}' at {path} (expected one of: plus, minus, star, \
                 shift_left, shift_right, eq, not_eq, lt, le, gt, ge, bit_or, bit_xor, \
                 bit_and, logic_or, logic_and)"
            )),
            None => Err(type_err(v, path, "string")),
        }
    }
}

// ---------------------------------------------------------------------------
// Public convenience API (used by frontend / printer / tests)
// ---------------------------------------------------------------------------

impl Ir {
    /// Serialize the whole IR document to a [`Json`] value.
    pub fn to_json(&self) -> Result<Json, String> {
        IrJson::to_json(self)
    }

    /// Deserialize an IR document from a parsed [`Json`] value.
    pub fn from_json(v: &Json) -> Result<Ir, String> {
        IrJson::from_json(v, "$")
    }
}

// ---------------------------------------------------------------------------
// Boolean simplification (Phase 15 task 2a)
// ---------------------------------------------------------------------------

/// Bottom-up boolean simplification of an IR expression: folds tautological
/// and contradictory forms so rendered C never contains e.g.
/// `(s != B) || (s == B)` (clang `-Wtautological-overlap-compare`:
/// "overlapping comparisons always evaluate to true") or
/// `(s == C) && (s == A)` ("non-overlapping comparisons always evaluate to
/// false"). Every rewrite is a boolean equivalence, so transition enablement,
/// monitor evaluation and MC results are unchanged. Both backends apply it at
/// their expression-render entry (`gen_expr_c` / `gen_expr`), which keeps the
/// rendered guards of the two backends in parity. Non-boolean expressions pass
/// through structurally untouched (their children are still simplified, but no
/// folding rule fires on a non-logical node).
pub fn simplify_expr(e: &Expr) -> Expr {
    match e {
        Expr::Binary { op, left, right } => {
            let l = Box::new(simplify_expr(left));
            let r = Box::new(simplify_expr(right));
            match op {
                BinOp::LogicOr => {
                    if is_bool_const(&l, true) || is_bool_const(&r, true) {
                        return Expr::Bool { value: true };
                    }
                    if is_complement(&l, &r) {
                        return Expr::Bool { value: true };
                    }
                    // De Morgan dual of is_disjoint_eq: `s != F || s != C`
                    // (distinct constants) is a tautology - no value can equal
                    // both constants, so it differs from at least one of them.
                    if is_exhaustive_neq(&l, &r) {
                        return Expr::Bool { value: true };
                    }
                    if is_bool_const(&l, false) {
                        return *r;
                    }
                    if is_bool_const(&r, false) {
                        return *l;
                    }
                    Expr::Binary {
                        op: *op,
                        left: l,
                        right: r,
                    }
                }
                BinOp::LogicAnd => {
                    if is_bool_const(&l, false) || is_bool_const(&r, false) {
                        return Expr::Bool { value: false };
                    }
                    if is_complement(&l, &r) || is_disjoint_eq(&l, &r) {
                        return Expr::Bool { value: false };
                    }
                    if is_bool_const(&l, true) {
                        return *r;
                    }
                    if is_bool_const(&r, true) {
                        return *l;
                    }
                    Expr::Binary {
                        op: *op,
                        left: l,
                        right: r,
                    }
                }
                _ => Expr::Binary {
                    op: *op,
                    left: l,
                    right: r,
                },
            }
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr,
        } => {
            let inner = simplify_expr(expr);
            if let Expr::Bool { value } = &inner {
                return Expr::Bool { value: !value };
            }
            Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(inner),
            }
        }
        Expr::Unary { op, expr } => Expr::Unary {
            op: *op,
            expr: Box::new(simplify_expr(expr)),
        },

        Expr::Path { path } => Expr::Path { path: path.clone() },
        Expr::Int { value } => Expr::Int { value: *value },
        Expr::Bool { value } => Expr::Bool { value: *value },
        // Cast is a passthrough: simplify the operand, keep the width (task 3L).
        Expr::Cast { width, expr } => Expr::Cast {
            width: *width,
            expr: Box::new(simplify_expr(expr)),
        },
        // Task 8C: value_at is a passthrough - simplify the inner expression,
        // keep the time designator. (Nesting is rejected by the validator, so
        // the inner never contains another ValueAt in validated specs.)
        Expr::ValueAt { time, inner } => Expr::ValueAt {
            time: *time,
            inner: Box::new(simplify_expr(inner)),
        },
    }
}

fn is_bool_const(e: &Expr, v: bool) -> bool {
    matches!(e, Expr::Bool { value } if *value == v)
}

/// Whether `b` is the direct structural negation of `a`: `Eq` <-> `NotEq`
/// (the comparison is symmetric - BOTH operand orders count, so
/// `B == state` negates `state != B`), `!x` <-> `x`. Anything else has no
/// direct negation at this level.
fn is_negation(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (
            Expr::Binary {
                op: BinOp::Eq,
                left: l1,
                right: r1,
            },
            Expr::Binary {
                op: BinOp::NotEq,
                left: l2,
                right: r2,
            },
        )
        | (
            Expr::Binary {
                op: BinOp::NotEq,
                left: l1,
                right: r1,
            },
            Expr::Binary {
                op: BinOp::Eq,
                left: l2,
                right: r2,
            },
        ) => (l1 == l2 && r1 == r2) || (l1 == r2 && r1 == l2),
        (
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            },
            inner,
        ) => **expr == *inner,
        (
            outer,
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            },
        ) => *outer == **expr,
        _ => false,
    }
}

fn is_complement(a: &Expr, b: &Expr) -> bool {
    is_negation(a, b) || is_negation(b, a)
}

/// An `Eq` with one side a [`Path`] and the other a constant-like reference -
/// either another single-element variant [`Path`] (e.g. `state == B`) or an
/// [`Int`] literal (e.g. `v0 == 3`) - in either operand order. Returns the
/// (path, constant) pair.
fn eq_path_const(e: &Expr) -> Option<(&Vec<String>, &Expr)> {
    match e {
        Expr::Binary {
            op: BinOp::Eq,
            left,
            right,
        } => {
            if let Expr::Path { path } = left.as_ref() {
                if is_const_like(right) {
                    return Some((path, right));
                }
            }
            if let Expr::Path { path } = right.as_ref() {
                if is_const_like(left) {
                    return Some((path, left));
                }
            }
            None
        }
        _ => None,
    }
}

fn is_const_like(e: &Expr) -> bool {
    matches!(e, Expr::Int { .. }) || matches!(e, Expr::Path { path } if path.len() == 1)
}

/// Two equalities of the SAME path against DIFFERENT constant-like references
/// can never both hold (`state == C && state == A`, `v0 == 3 && v0 == 5`) -
/// clang rejects the rendered form with "non-overlapping comparisons always
/// evaluate to false". Mixed constant kinds (Path vs Int) are not folded: the
/// typing that would make them comparable is not visible at this level.
fn is_disjoint_eq(a: &Expr, b: &Expr) -> bool {
    match (eq_path_const(a), eq_path_const(b)) {
        (Some((p1, c1)), Some((p2, c2))) => p1 == p2 && c1 != c2,
        _ => false,
    }
}

/// A `NotEq` with one side a [`Path`] and the other a constant-like reference,
/// in either operand order (the mirror image of `eq_path_const`).
fn neq_path_const(e: &Expr) -> Option<(&Vec<String>, &Expr)> {
    match e {
        Expr::Binary {
            op: BinOp::NotEq,
            left,
            right,
        } => {
            if let Expr::Path { path } = left.as_ref() {
                if is_const_like(right) {
                    return Some((path, right));
                }
            }
            if let Expr::Path { path } = right.as_ref() {
                if is_const_like(left) {
                    return Some((path, left));
                }
            }
            None
        }
        _ => None,
    }
}

/// Two inequalities of the SAME path against DIFFERENT constant-like references
/// always hold together (`state != F || state != C`): no value can equal both
/// constants, so it differs from at least one. Clang rejects the rendered form
/// with "overlapping comparisons always evaluate to true". Mixed constant kinds
/// are not folded (same rationale as `is_disjoint_eq`).
fn is_exhaustive_neq(a: &Expr, b: &Expr) -> bool {
    match (neq_path_const(a), neq_path_const(b)) {
        (Some((p1, c1)), Some((p2, c2))) => p1 == p2 && c1 != c2,
        _ => false,
    }
}

#[cfg(test)]
mod simplify_tests {
    use super::*;

    fn path(s: &str) -> Expr {
        Expr::Path {
            path: vec![s.to_string()],
        }
    }
    fn eq(l: Expr, r: Expr) -> Expr {
        Expr::Binary {
            op: BinOp::Eq,
            left: Box::new(l),
            right: Box::new(r),
        }
    }
    fn neq(l: Expr, r: Expr) -> Expr {
        Expr::Binary {
            op: BinOp::NotEq,
            left: Box::new(l),
            right: Box::new(r),
        }
    }
    fn lor(l: Expr, r: Expr) -> Expr {
        Expr::Binary {
            op: BinOp::LogicOr,
            left: Box::new(l),
            right: Box::new(r),
        }
    }
    fn land(l: Expr, r: Expr) -> Expr {
        Expr::Binary {
            op: BinOp::LogicAnd,
            left: Box::new(l),
            right: Box::new(r),
        }
    }
    fn b(v: bool) -> Expr {
        Expr::Bool { value: v }
    }

    #[test]
    fn or_of_complements_folds_to_true() {
        // The specgen shape that triggered clang: state != B || state == B.
        let e = lor(neq(path("state"), path("B")), eq(path("state"), path("B")));
        assert_eq!(simplify_expr(&e), b(true));
        // Operand order inside the comparison is irrelevant (Eq is symmetric).
        let e = lor(eq(path("B"), path("state")), neq(path("state"), path("B")));
        assert_eq!(simplify_expr(&e), b(true));
    }

    #[test]
    fn and_of_complements_folds_to_false() {
        let e = land(neq(path("state"), path("B")), eq(path("state"), path("B")));
        assert_eq!(simplify_expr(&e), b(false));
    }

    #[test]
    fn disjoint_equalities_fold_to_false() {
        // state == C && state == A (the 900016 warning shape).
        let e = land(eq(path("state"), path("C")), eq(path("state"), path("A")));
        assert_eq!(simplify_expr(&e), b(false));
        // Integer variant: v0 == 3 && v0 == 5.
        let i = |v: u64| Expr::Int { value: v };
        let e = land(eq(path("v0"), i(3)), eq(path("v0"), i(5)));
        assert_eq!(simplify_expr(&e), b(false));
        // Same constant on both sides is NOT disjoint - stays as-is.
        let e = land(eq(path("state"), path("A")), eq(path("state"), path("A")));
        assert_eq!(simplify_expr(&e), e);
    }

    #[test]
    fn constants_absorb() {
        assert_eq!(simplify_expr(&lor(b(true), path("x"))), b(true));
        assert_eq!(simplify_expr(&lor(path("x"), b(false))), path("x"));
        assert_eq!(simplify_expr(&land(b(false), path("x"))), b(false));
        assert_eq!(simplify_expr(&land(b(true), path("x"))), path("x"));
    }

    #[test]
    fn nested_tautology_folds_bottom_up() {
        // (state != B || state == B) || state != C  ->  true.
        let inner = lor(neq(path("state"), path("B")), eq(path("state"), path("B")));
        let e = lor(inner, neq(path("state"), path("C")));
        assert_eq!(simplify_expr(&e), b(true));
    }

    #[test]
    fn not_of_constant_folds() {
        assert_eq!(
            simplify_expr(&Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(b(true))
            }),
            b(false)
        );
    }

    #[test]
    fn non_boolean_expressions_pass_through() {
        let plus = Expr::Binary {
            op: BinOp::Plus,
            left: Box::new(Expr::Int { value: 1 }),
            right: Box::new(path("v0")),
        };
        assert_eq!(simplify_expr(&plus), plus);
    }

    #[test]
    fn exhaustive_inequalities_fold_to_true() {
        // state != F || state != C (distinct constants) - the 900008/900016/
        // 900020 warning shape: no value equals both constants.
        let e = lor(neq(path("state"), path("F")), neq(path("state"), path("C")));
        assert_eq!(simplify_expr(&e), b(true));
        // Same constant on both sides is NOT exhaustive - stays as-is
        // (state could be B, making both disjuncts false).
        let e = lor(neq(path("state"), path("B")), neq(path("state"), path("B")));
        assert_eq!(simplify_expr(&e), e);
    }

    #[test]
    fn satisfiable_conjunction_stays() {
        // state != B && state != C is satisfiable (state could be A).
        let e = land(neq(path("state"), path("B")), neq(path("state"), path("C")));
        assert_eq!(simplify_expr(&e), e);
    }
}

// Task 5D: the additive terminal_states field - JSON round-trip (present) and
// absent-key tolerance (old documents parse as an empty vec, no version bump).
#[cfg(test)]
mod terminal_states_json_tests {
    use super::*;
    use crate::parse_source;

    #[test]
    fn terminal_states_round_trip_present() {
        let ir = parse_source(
            "module m { enum State { A, T } initial A terminal T event Go \
             transition A on Go { next T; } }",
        )
        .expect("parse");
        let json = ir.to_json().expect("to_json");
        // The key is present and carries the declared terminals.
        match &json {
            Json::Obj(pairs) => {
                let modules = pairs
                    .iter()
                    .find(|(k, _)| k == "modules")
                    .map(|(_, v)| v)
                    .expect("modules key");
                let Json::Arr(ms) = modules else {
                    panic!("modules array")
                };
                let Json::Obj(mpairs) = &ms[0] else {
                    panic!("module object")
                };
                let ts = mpairs
                    .iter()
                    .find(|(k, _)| k == "terminal_states")
                    .map(|(_, v)| v)
                    .expect("terminal_states key present");
                let Json::Arr(names) = ts else {
                    panic!("terminal_states array")
                };
                assert_eq!(names.len(), 1);
                assert!(matches!(&names[0], Json::Str(s) if s == "T"));
            }
            other => panic!("expected object, got {:?}", other),
        }
        // Round-trips back to an identical IR.
        let back = Ir::from_json(&json).expect("from_json");
        assert_eq!(back.modules[0].terminal_states, vec!["T".to_string()]);
    }

    #[test]
    fn terminal_states_absent_key_parses_empty() {
        // An old document WITHOUT the terminal_states key parses as an empty
        // vec (the additive-field contract - no IR_VERSION bump required).
        let ir = parse_source(
            "module m { enum State { A, T } initial A terminal T event Go \
             transition A on Go { next T; } }",
        )
        .expect("parse");
        let mut json = ir.to_json().expect("to_json");
        // Strip the terminal_states key from the module object.
        let Json::Obj(pairs) = &mut json else {
            panic!("object")
        };
        let modules_val = pairs
            .iter_mut()
            .find(|(k, _)| k == "modules")
            .map(|(_, v)| v)
            .expect("modules key");
        let Json::Arr(ms) = modules_val else {
            panic!("modules array")
        };
        if let Some(Json::Obj(mpairs)) = ms.first_mut() {
            mpairs.retain(|(k, _)| k != "terminal_states");
        }
        let back = Ir::from_json(&json).expect("from_json without key");
        assert!(back.modules[0].terminal_states.is_empty());
    }
}

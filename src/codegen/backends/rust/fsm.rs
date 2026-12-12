//! Rust backend: production FSM source generation.
//!
//! Generates the standalone Rust source for one RFS module: type declarations
//! (enums, `Vars`, `Input`, `Output`), the trace/sample runtime, online
//! property and assumption monitors (rendered from the shared `MonitorPlan`
//! of `crate::codegen::monitor` - identical semantics to the C backend), and the
//! `Fsm` implementation with its transition blocks. See `backends/RUST.md`
//! for the generated-code anatomy and design decisions.
//! Docs: dev:backend-rust-overview, dev:backend-rust-fsm, llm:backend-rust

use crate::codegen::backends::rust::{
    bit_rust_type, mask_expr, representative_input_expr, rust_type,
};
use crate::codegen::fsm::{self, FsmVariants, VariantInfo};
use crate::codegen::ident::{rust_binding_ident, rust_ident, snake};
use crate::codegen::monitor::{
    self, bind_used_elsewhere, collect_establishing, needs_fused_rendering, AnchorRange, MonNode,
    MonitorPlan, SignalAtom, SignalExpr,
};
use crate::codegen::{AssumptionSelection, BackendOptions, CodegenOutput, PropertyMonitorMode};
use crate::lang::fold::{fold_const, is_const_expr};
use crate::lang::ir::*;
use crate::lang::validator::{self, Env, ExprType};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// Entry point for the `production` command: production FSM code without
/// tests. Property monitors are emitted only with `--with-property-monitors`
/// (D-P3-6), gated behind `#[cfg(debug_assertions)]`.
pub fn generate_production(
    module: &Module,
    options: &BackendOptions,
) -> Result<CodegenOutput, Vec<String>> {
    let mode = if options.with_property_monitors {
        PropertyMonitorMode::Gated
    } else {
        PropertyMonitorMode::Off
    };
    generate_core(module, options, false, mode)
}

/// Core generator shared by all three commands: validates the module, then
/// emits the Rust FSM source. When `with_tests` is set, a unit-test module
/// is appended (see `crate::codegen::backends::rust_test`). `prop_mode` selects the
/// property-monitor activation (D-P3-6): production maps the CLI flag to
/// Off/Gated; test and mc always pass Always.
/// Phase 14 task 5 (D14-5): the rendered fsm parts, kept separate so each
/// consumer assembles what it needs. `generate_core` fuses them in emission
/// order (byte-identical to the pre-task output - the aggregate-crate and
/// standalone-production contract); the CLI test/mc commands use the bare
/// reference (header + core, NO inner attrs) via include!, supplying their own
/// prelude (include! cannot bring `#![...]` into an including crate).
pub(crate) struct FsmParts {
    /// The v1.0 line-1 artifact header comment.
    pub header_line: String,
    /// The inner-attribute prelude (`#![no_std]`/`#![allow(...)]`/alloc imports).
    pub inner_prelude: String,
    /// The fsm-core items (NO line-1, NO inner attributes).
    pub code: String,
    /// The `#[cfg(test)] mod tests { ... }` section (empty unless with_tests).
    pub test_section: String,
}

pub(crate) fn render_fsm_parts(
    module: &Module,
    options: &BackendOptions,
    with_tests: bool,
    prop_mode: PropertyMonitorMode,
) -> Result<(FsmParts, Vec<String>), Vec<String>> {
    let errors = validator::validate_module(module);
    if !errors.is_empty() {
        return Err(errors.into_iter().map(|e| e.message).collect());
    }
    let mut warnings = Vec::new();
    let gen = Gen::new(module, options, &mut warnings, with_tests, prop_mode)?;
    Ok((
        FsmParts {
            header_line: gen.header_line,
            inner_prelude: gen.inner_prelude,
            code: gen.code,
            test_section: gen.test_section,
        },
        warnings,
    ))
}

pub(crate) fn generate_core(
    module: &Module,
    options: &BackendOptions,
    with_tests: bool,
    prop_mode: PropertyMonitorMode,
) -> Result<CodegenOutput, Vec<String>> {
    let (p, warnings) = render_fsm_parts(module, options, with_tests, prop_mode)?;
    // Fused in emission order - byte-identical to the pre-task output.
    Ok(CodegenOutput {
        fsm_code: Some(format!(
            "{}{}{}{}",
            p.header_line, p.inner_prelude, p.code, p.test_section
        )),
        warnings,
        ..Default::default()
    })
}

/// Phase 14 task 5 (D14-5): the CLI `test` artifact. Returns the referenced
/// fsm file in the fsm-code slot (co-emitted / taken by the write loop) and the
/// test section prefixed with its own prelude + `include!("<fsm file>");` in the
/// test-code slot. The include! inlines the bare fsm items at the crate root
/// exactly as if they were written there, so the test section needs zero body
/// changes (its `#[cfg(test)] mod tests { use super::*; ... }` resolves to the
/// inlined items).
pub(crate) fn generate_test_reference(
    module: &Module,
    options: &BackendOptions,
) -> Result<CodegenOutput, Vec<String>> {
    // with_tests=true so the test section is rendered; property monitors are
    // always on for the test artifact (D-P3-6).
    let (p, warnings) = render_fsm_parts(module, options, true, PropertyMonitorMode::Always)?;
    let fsm_file_name = options
        .fsm_source_name
        .clone()
        .unwrap_or_else(|| "rfs_fsm.rs".into());
    // The referenced fsm file is BARE (line-1 header + core items, NO inner
    // attributes) - include! cannot bring `#![...]` into the including crate.
    // The test artifact supplies its own prelude, then includes the bare file.
    let bare_fsm = format!("{}{}", p.header_line, p.code);
    let test_code = format!(
        "{}{}include!(\"{}\");\n{}",
        p.header_line, p.inner_prelude, fsm_file_name, p.test_section
    );
    Ok(CodegenOutput {
        fsm_code: Some(bare_fsm),
        test_code: Some(test_code),
        warnings,
        ..Default::default()
    })
}

struct Gen<'a> {
    module: &'a Module,
    options: &'a BackendOptions,
    /// The v1.0 line-1 artifact header comment (D-P6-3).
    header_line: String,
    /// The inner-attribute prelude (`#![no_std]` when no_std, the
    /// `#![allow(...)]`, and the alloc imports when no_std). Phase 14 task 5:
    /// kept SEPARATE from the core items because `include!` cannot bring inner
    /// attributes into an including crate - the bare reference file omits them
    /// and the includer (mc/test) supplies its own copy.
    inner_prelude: String,
    /// The fsm-core items (enums, vars, input/output, renderers, trace/handlers,
    /// monitors, the Fsm impl) - NO line-1, NO inner attributes. Phase 14 task
    /// 5: kept separate from the test section so the CLI `test` artifact can
    /// reference it via include! while `generate_core` still returns them fused.
    code: String,
    /// The `#[cfg(test)] mod tests { ... }` section (empty unless with_tests).
    test_section: String,
    variants: FsmVariants,
    prop_mode: PropertyMonitorMode,
    /// Compiled assumption monitors (selected via `--assumes`), in declaration order.
    assume_plans: Vec<MonitorPlan>,
    /// Compiled property monitors, in declaration order.
    prop_plans: Vec<MonitorPlan>,
    active_assumes: Vec<String>,
    property_names: Vec<String>,
    /// Whether any transition (or the on_error block) emits an output payload,
    /// i.e. whether the generated body contains the `vec![...]` macro. The
    /// no_std header imports the macro only in that case, so the file stays
    /// warning-free without widening the `#![allow(...)]` list.
    uses_vec_macro: bool,
}

impl<'a> Gen<'a> {
    fn new(
        module: &'a Module,
        options: &'a BackendOptions,
        warnings: &mut Vec<String>,
        with_tests: bool,
        prop_mode: PropertyMonitorMode,
    ) -> Result<Self, Vec<String>> {
        let mut g = Self {
            module,
            options,
            header_line: String::new(),
            inner_prelude: String::new(),
            code: String::new(),
            test_section: String::new(),
            variants: fsm::build_variants(module),
            prop_mode,
            assume_plans: vec![],
            prop_plans: vec![],
            active_assumes: vec![],
            property_names: vec![],
            uses_vec_macro: module.transitions.iter().any(|t| !t.emits.is_empty())
                || module
                    .on_error
                    .as_ref()
                    .is_some_and(|oe| !oe.emits.is_empty()),
        };
        g.compile_monitors(warnings);
        g.emit_prelude();
        g.emit_enums();
        g.emit_terminal_helper();
        g.emit_vars();
        g.emit_input_output();
        g.emit_renderers();
        g.emit_trace_and_handlers();
        g.emit_monitors().map_err(|e| vec![e])?;
        g.emit_fsm_impl().map_err(|e| vec![e])?;
        if g.options.with_protocol_fsm {
            g.emit_protocol_fsm_impl();
        }
        if with_tests {
            // Phase 14 task 5: the test section is rendered into its OWN string
            // (not appended to `code`) so `generate_core` can fuse them and the
            // CLI `test` path can reference the fsm core via include!.
            let tests = crate::codegen::backends::rust::test::emit_test_module(
                g.module,
                &g.variants,
                g.options.steps,
            )?;
            g.test_section = tests;
        }
        Ok(g)
    }

    /// The opt-in `ProtocolFsm` impl (Phase 5 task 11, `--with-protocol-fsm`):
    /// links this artifact to the `rfs-adapters` crate - the one documented
    /// opt-in that connects generated code to an external crate. The inherent
    /// `Fsm` methods are called explicitly so the trait impl forwards instead
    /// of recursing (inherent methods shadow trait methods in path syntax).
    fn emit_protocol_fsm_impl(&mut self) {
        self.code.push_str(
            r#"
// ProtocolFsm adapter surface (opt-in via --with-protocol-fsm, Phase 5
// task 11): this is the one documented opt-in that links a generated
// artifact to an external crate (rfs-adapters).
use rfs_adapters::ProtocolFsm;

impl ProtocolFsm for Fsm {
    type Input = Input;
    type Output = Output;
    type Error = StepError;

    fn new() -> Self { Fsm::new() }
    fn step(&mut self, input: Self::Input) -> Result<Vec<Self::Output>, Self::Error> {
        Fsm::step(self, input)
    }
}
"#,
        );
    }

    /// Whether property-monitor machinery is emitted at all (D-P3-6).
    fn has_prop(&self) -> bool {
        self.prop_mode != PropertyMonitorMode::Off
    }

    /// The `#[cfg(...)]` prefix for gated property-monitor items ("" when the
    /// monitors are unconditional or absent).
    fn prop_cfg(&self) -> &'static str {
        match self.prop_mode {
            PropertyMonitorMode::Gated => "#[cfg(debug_assertions)] ",
            _ => "",
        }
    }

    fn input_variant(&self, group: &str, variant: &str) -> Option<&VariantInfo> {
        self.variants.input_variant(group, variant)
    }
    fn output_variant(&self, group: &str, variant: &str) -> Option<&VariantInfo> {
        self.variants.output_variant(group, variant)
    }

    fn emit_prelude(&mut self) {
        // Line 1 is the v1.0 unified artifact header (Phase 6, D-P6-3):
        // toolchain version + spec hash (SHA-256 of the canonical IR JSON of
        // the whole input file, first 16 hex chars) + module name - identical
        // text in both backends so artifacts are recognizable and drift is
        // detectable. Phase 14 task 5: written to its OWN field (not `code`) so
        // the bare reference file can carry the header without the inner attrs.
        let _ = writeln!(
            self.header_line,
            "// Generated by RFS v{} | spec sha256:{} | module {}",
            env!("CARGO_PKG_VERSION"),
            self.options.spec_hash,
            self.module.name
        );
        // The inner-attribute prelude goes to its OWN field: `include!` cannot
        // bring `#![...]` into an including crate, so the bare reference file
        // omits it and the includer (mc/test) supplies its own copy.
        if self.options.no_std {
            // no_std production codegen (Phase 5 task 9): core + alloc only.
            // The body below is BYTE-IDENTICAL to the std variant - only this
            // header changes. alloc provides Vec/String/ToString; panic! comes
            // from core, so the error paths need no modification. `use
            // alloc::vec;` (the vec! macro, exported at the alloc crate root)
            // is emitted only when some transition emits outputs.
            let _ = writeln!(self.inner_prelude, "#![no_std]");
        }
        let _ = writeln!(self.inner_prelude, "#![allow(dead_code, unused_variables, unused_mut, unused_parens, irrefutable_let_patterns, non_camel_case_types, clippy::all)]");
        if self.options.no_std {
            let _ = writeln!(self.inner_prelude, "extern crate alloc;");
            let _ = writeln!(
                self.inner_prelude,
                "use alloc::string::{{String, ToString}};"
            );
            let _ = writeln!(self.inner_prelude, "use alloc::vec::Vec;");
            // The report renderers (rfs_render_*) always use format!.
            let _ = writeln!(self.inner_prelude, "use alloc::format;");
            if self.uses_vec_macro {
                let _ = writeln!(self.inner_prelude, "use alloc::vec;");
            }
        }
    }
    fn emit_enums(&mut self) {
        for e in &self.module.enums {
            let name = rust_ident(&e.name);
            let _ = writeln!(self.code, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
            let _ = writeln!(self.code, "pub enum {} {{", name);
            for v in &e.variants {
                let _ = writeln!(self.code, "    {},", rust_ident(v));
            }
            let _ = writeln!(self.code, "}}");
        }
    }
    /// Terminal-state helper (task 5D): emitted ONLY when the module declares
    /// terminal states, so specs without them generate byte-identical artifacts.
    fn emit_terminal_helper(&mut self) {
        if self.module.terminal_states.is_empty() {
            return;
        }
        let arms: Vec<String> = self
            .module
            .terminal_states
            .iter()
            .map(|v| format!("State::{}", rust_ident(v)))
            .collect();
        self.code.push_str(&format!(
            "/// Terminal states (task 5D): traces may end here normally, not a deadlock.\npub fn is_terminal_state(s: &State) -> bool {{\n    matches!(s, {})\n}}\n",
            arms.join(" | ")
        ));
    }
    fn emit_vars(&mut self) {
        let _ = writeln!(self.code, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
        if self.module.vars.is_empty() {
            let _ = writeln!(self.code, "pub struct Vars;");
        } else {
            let _ = writeln!(self.code, "pub struct Vars {{");
            for v in &self.module.vars {
                let _ = writeln!(
                    self.code,
                    "    pub {}: {},",
                    rust_ident(&v.name),
                    rust_type(&v.ty)
                );
            }
            let _ = writeln!(self.code, "}}");
        }
    }
    fn emit_input_output(&mut self) {
        for (name, variants) in [
            ("Input", &self.variants.inputs),
            ("Output", &self.variants.outputs),
        ] {
            let _ = writeln!(self.code, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]");
            if variants.is_empty() {
                let _ = writeln!(self.code, "pub enum {} {{}}", name);
            } else {
                let _ = writeln!(self.code, "pub enum {} {{", name);
                for v in variants {
                    if v.fields.is_empty() {
                        let _ = writeln!(self.code, "    {},", rust_ident(&v.unique_name));
                    } else {
                        let fs: Vec<String> = v
                            .fields
                            .iter()
                            .map(|(f, ty)| format!("{}: {}", rust_ident(f), rust_type(ty)))
                            .collect();
                        let _ = writeln!(
                            self.code,
                            "    {} {{ {} }},",
                            rust_ident(&v.unique_name),
                            fs.join(", ")
                        );
                    }
                }
                let _ = writeln!(self.code, "}}");
            }
        }
    }

    /// Report value renderers - byte-identical to ref_mc's text/JSON value
    /// forms (enum -> `Name::Variant`; Vars -> `Vars { f: v, ... }` / `Vars`;
    /// Input/Output -> `Input::V [payload]`). Used by the exact-mode report
    /// printers and JSON renderers of the generated Rust artifacts.
    fn emit_renderers(&mut self) {
        // Declaration order - deterministic artifact bytes.
        let list = enum_renderer_names(self.module);
        let enum_fn: std::collections::HashMap<String, String> = list.iter().cloned().collect();
        for (e, fn_name) in &list {
            let name = rust_ident(e);
            self.code.push_str(&format!(
                "fn {fn_name}(v: &{name}) -> String {{ format!(\"{name}::{{v:?}}\") }}\n"
            ));
        }
        for (tname, list) in [
            ("Input", &self.variants.inputs),
            ("Output", &self.variants.outputs),
        ] {
            let fn_name = if tname == "Input" {
                "rfs_render_input"
            } else {
                "rfs_render_output"
            };
            if list.is_empty() {
                self.code.push_str(&format!(
                    "fn {fn_name}(v: &{tname}) -> String {{ match *v {{}} }}\n"
                ));
                continue;
            }
            let arms: Vec<String> = list
                .iter()
                .map(|vi| {
                    let ident = rust_ident(&vi.unique_name);
                    if vi.fields.is_empty() {
                        format!("{tname}::{ident} => \"{tname}::{ident}\".to_string(),")
                    } else {
                        let bindings: Vec<String> =
                            vi.fields.iter().map(|(f, _)| rust_ident(f)).collect();
                        let slots: Vec<String> = vi
                            .fields
                            .iter()
                            .map(|(f, _)| format!("{}: {{}}", rust_ident(f)))
                            .collect();
                        let args: Vec<String> = vi
                            .fields
                            .iter()
                            .map(|(f, ty)| renderer_arg_rust(ty, &rust_ident(f), &enum_fn))
                            .collect();
                        format!(
                            "{tname}::{ident} {{ {} }} => format!(\"{tname}::{ident} {{{{ {} }}}}\", {}),",
                            bindings.join(", "),
                            slots.join(", "),
                            args.join(", ")
                        )
                    }
                })
                .collect();
            self.code.push_str(&format!(
                "fn {fn_name}(v: &{tname}) -> String {{ match *v {{\n{}\n}} }}\n",
                arms.join("\n")
            ));
        }
        if self.module.vars.is_empty() {
            self.code.push_str(
                "fn rfs_render_vars(v: &Vars) -> String { let _ = v; \"Vars\".to_string() }\n",
            );
        } else {
            let slots: Vec<String> = self
                .module
                .vars
                .iter()
                .map(|v| format!("{}: {{}}", rust_ident(&v.name)))
                .collect();
            let args: Vec<String> = self
                .module
                .vars
                .iter()
                .map(|v| renderer_arg_rust(&v.ty, &format!("v.{}", rust_ident(&v.name)), &enum_fn))
                .collect();
            self.code.push_str(&format!(
                "fn rfs_render_vars(v: &Vars) -> String {{ format!(\"Vars {{{{ {} }}}}\", {}) }}\n",
                slots.join(", "),
                args.join(", ")
            ));
        }
    }

    fn emit_trace_and_handlers(&mut self) {
        let pv_variant = if self.has_prop() {
            format!(
                ", {}PropertyViolation {{ label: String, step: usize }}",
                self.prop_cfg()
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            self.code,
            r#"#[derive(Debug, Clone)]
pub struct TraceStep {{ pub input: Input, pub outputs: Vec<Output>, pub from_state: State, pub to_state: State, pub vars: Vars }}
#[derive(Debug, Clone)]
pub struct Trace {{ pub initial_state: State, pub initial_vars: Vars, pub steps: Vec<TraceStep> }}
/// One sample of the trace - the unit the online monitors evaluate. Values
/// are post-step; sample 0 is the initial configuration (no input/outputs,
/// so `input_is`/`output_has` are false there).
#[derive(Debug, Clone)]
pub struct Sample {{ pub input: Option<Input>, pub outputs: Vec<Output>, pub from_state: State, pub to_state: State, pub vars: Vars, pub prev_state: State, pub prev_vars: Vars }}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssumptionPolicy {{ Continue, Stop, Panic }}
pub trait AssumptionHandler {{ fn on_violation(&mut self, label: &str) -> AssumptionPolicy; }}
pub struct PanicAssumptionHandler;
impl AssumptionHandler for PanicAssumptionHandler {{ fn on_violation(&mut self, label: &str) -> AssumptionPolicy {{ panic!("RFS assumption violated: {{}}", label); }} }}
pub struct StopAssumptionHandler;
impl AssumptionHandler for StopAssumptionHandler {{ fn on_violation(&mut self, _label: &str) -> AssumptionPolicy {{ AssumptionPolicy::Stop }} }}
pub struct ContinueAssumptionHandler;
impl AssumptionHandler for ContinueAssumptionHandler {{ fn on_violation(&mut self, _label: &str) -> AssumptionPolicy {{ AssumptionPolicy::Continue }} }}
#[derive(Debug, Clone, PartialEq)]
pub enum StepError {{ UnexpectedEvent, AssumptionViolation {{ label: String }}{pv_variant} }}
"#
        );
    }

    // ------------------------------------------------------------------
    // Online monitors (Phase 3): rendered from the shared MonitorPlan
    // (`crate::codegen::monitor`) with identical semantics to the C backend.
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
            let selected = matches!(&self.options.assumptions, AssumptionSelection::All)
                || matches!(&self.options.assumptions, AssumptionSelection::Labels(l) if l.iter().any(|x| x == &a.name));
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
        // Per-label monitor structs (assumptions first, then properties;
        // declaration order within each group). Property monitors are gated
        // with the aggregate in Gated mode so release builds carry nothing.
        for plan in &self.assume_plans {
            self.code.push_str(&self.render_monitor(plan, "")?);
        }
        let prop_struct_cfg = match self.prop_mode {
            PropertyMonitorMode::Gated => "#[cfg(debug_assertions)]\n",
            _ => "",
        };
        for plan in &self.prop_plans {
            self.code
                .push_str(&self.render_monitor(plan, prop_struct_cfg)?);
        }
        if self.has_prop() {
            let cfg = self.prop_cfg();
            let _ = writeln!(
                self.code,
                "{cfg}/// A property violation confirmed by the online monitors. `step` is the\n{cfg}/// sample where the failure was confirmed; `trigger_step` is the sample that\n{cfg}/// started the failing obligation (None for plain per-sample checks).\n{cfg}#[derive(Debug, Clone)]\n{cfg}pub struct PropertyViolation {{ pub label: String, pub step: usize, pub trigger_step: Option<usize> }}"
            );
            self.emit_prop_monitors();
        }
        self.emit_assume_monitors();
        // Label constants (kept for MC/test runtimes and user code; D-P3-4).
        let props: Vec<&str> = self.property_names.iter().map(|s| s.as_str()).collect();
        let assumes: Vec<&str> = self.active_assumes.iter().map(|s| s.as_str()).collect();
        let _ = writeln!(
            self.code,
            "pub const PROPERTY_LABELS: &[&str] = &{:?};",
            props
        );
        let _ = writeln!(
            self.code,
            "pub const ASSUME_LABELS: &[&str] = &{:?};",
            assumes
        );
        if let Some(v) = &self.module.version {
            let _ = writeln!(
                self.code,
                "/// Spec version header from the RFS module declaration.\npub const SPEC_VERSION: &str = \"{v}\";"
            );
        }
        let inputs: Vec<String> = self
            .variants
            .inputs
            .iter()
            .map(|v| representative_input_expr(v, self.module))
            .collect();
        if inputs.is_empty() {
            let _ = writeln!(self.code, "pub const ALL_INPUTS: &[Input] = &[];");
        } else {
            let _ = writeln!(
                self.code,
                "pub const ALL_INPUTS: &[Input] = &[{}];",
                inputs.join(", ")
            );
        }
        Ok(())
    }

    /// Render one monitor struct from a compiled plan. Nodes are numbered in
    /// DFS pre-order over the plan tree; the step body evaluates them in
    /// post-order (children before parents), mirroring the reference
    /// interpreter in `crate::codegen::monitor`.
    fn render_monitor(&self, plan: &MonitorPlan, cfg: &str) -> Result<String, String> {
        let m = snake(&plan.label);
        let mut fields: Vec<String> = Vec::new();
        let mut inits: Vec<String> = Vec::new();
        let mut sigs: Vec<String> = Vec::new();
        let mut blocks: Vec<String> = Vec::new();
        let mut next_id = 0usize;
        let mut cap_fns: Vec<String> = Vec::new();
        self.render_node(
            &plan.root,
            &mut next_id,
            &mut fields,
            &mut inits,
            &mut sigs,
            &mut blocks,
            "",
            &[],
            &mut cap_fns,
            None, // Task 8D: no enclosing persistent at the top level
        )?;

        let kind = if plan.is_assumption {
            "assumption"
        } else {
            "property"
        };
        let sig_fns: Vec<String> = sigs
            .iter()
            .enumerate()
            // Task 8B: sig functions are METHODS - a carried-capture body reads
            // the monitor's capture fields through `self`.
            .map(|(i, e)| format!("    fn sig_{}(&self, s: &Sample) -> bool {{ {} }}", i, e))
            .collect();
        Ok(format!(
            "{cfg}/// Online monitor for {kind} '{label}' (compiled from the RFS formula).\n{cfg}#[derive(Debug, Clone)]\n{cfg}pub struct Mon_{m} {{\n{fields}\n}}\n{cfg}impl Mon_{m} {{\n{sigs}\n{capfns}\n    pub fn new() -> Self {{ Self {{ {inits} }} }}\n    /// Step the monitor on sample `idx`. Returns true when the failure is\n    /// newly confirmed at this sample.\n    pub fn step(&mut self, s: &Sample, idx: usize) -> bool {{\n        let before = self.n0_failed;\n{blocks}\n        self.n0_failed && !before\n    }}\n    /// The sample that started the currently failing obligation (None for\n    /// plain per-sample check failures).\n    pub fn trigger_step(&self) -> Option<usize> {{ (self.n0_trigger_step >= 0).then(|| self.n0_trigger_step as usize) }}\n}}\n",
            label = plan.label,
            fields = fields.iter().map(|f| format!("    {f}")).collect::<Vec<_>>().join(",\n"),
            inits = inits.join(", "),
            sigs = sig_fns.join("\n"),
            capfns = cap_fns.join("\n"),
            blocks = blocks.join("\n"),
        ))
    }

    fn render_node(
        &self,
        node: &MonNode,
        next_id: &mut usize,
        fields: &mut Vec<String>,
        inits: &mut Vec<String>,
        sigs: &mut Vec<String>,
        blocks: &mut Vec<String>,
        gate: &str,
        caps: &[(String, String, ExprType)],
        cap_fns: &mut Vec<String>,
        trig_provider: Option<usize>,
    ) -> Result<(), String> {
        let id = *next_id;
        *next_id += 1;
        // Task 8D: the flowing trigger-snapshot accessors - an enclosing
        // persistent's fields when present (a nested obligation inherits its
        // anchor, exactly as the SMT rendering threads the anchor variable).
        let (flowing_trig, flowing_trig_prev) = match trig_provider {
            Some(p) => {
                let (tn, tpn) = Self::trig_names_for(self.module, p);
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
                b.push(format!("        if {gate} {{\n{text}\n        }}"));
            }
        };
        match node {
            MonNode::RangeCheck {
                expr,
                range,
                has_prev,
            } => {
                let sig = sigs.len();
                // Task 8D: a check under a persistent-always consequent sees
                // the activation's trigger snapshots.
                sigs.push(self.gen_signal_capped(
                    expr,
                    caps,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?);
                fields.push(format!("n{id}_failed: bool"));
                fields.push(format!("n{id}_trigger_step: i32"));
                fields.push(format!("n{id}_now: bool"));
                inits.push(format!("n{id}_failed: false"));
                inits.push(format!("n{id}_trigger_step: -1"));
                inits.push(format!("n{id}_now: false"));
                let mut cond = Self::range_cond(range);
                // Task 8C: a prev-bearing universal check is vacuous at sample 0
                // (no previous sample) - exclude it from the check range.
                if *has_prev {
                    cond = format!("({cond}) && idx as u64 >= 1");
                }
                // Per-sample check: `now` is recomputed every sample (the
                // child may recover); `failed` is sticky for reporting.
                push_block(
                    blocks,
                    format!(
                        "        self.n{id}_now = {cond} && !self.sig_{sig}(s);\n        if self.n{id}_now {{ self.n{id}_failed = true; }}"
                    ),
                );
            }
            MonNode::Obligation {
                bound,
                trigger,
                body,
                range,
            } => {
                let tsig = sigs.len();
                // Task 8D: the trigger signal may reference an enclosing
                // persistent's trigger (a nested obligation under an always
                // consequent) - render it with the flowing snapshots.
                sigs.push(self.gen_signal_capped(
                    trigger,
                    &[],
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?);
                // Task 8B: the body resolves bound names to THIS node's capture
                // fields (which shadow any outer carried names of the same name).
                let own_caps: Vec<(String, String, ExprType)> =
                    Self::trigger_captures(self.module, trigger)
                        .iter()
                        .map(|(n, _t, _d, e)| {
                            (
                                n.clone(),
                                format!("self.n{id}_cap_{}", rust_ident(n)),
                                e.clone(),
                            )
                        })
                        .collect();
                let body_caps = Self::merge_caps(caps, &own_caps);
                // Task 8D: the body's trigger references resolve to the
                // ENCLOSING persistent's snapshot when present (the SMT
                // rendering threads the same anchor through an always body),
                // else to THIS node's own snapshot fields.
                let body_provider = trig_provider.or((Self::sig_uses_trigger(body)).then_some(id));
                let (body_trig, body_trig_prev) = match body_provider {
                    Some(p) => {
                        let (tn, tpn) = Self::trig_names_for(self.module, p);
                        (Some(tn), Some(tpn))
                    }
                    None => (None, None),
                };
                let bsig = sigs.len();
                sigs.push(self.gen_signal_capped(
                    body,
                    &body_caps,
                    body_trig.as_ref(),
                    body_trig_prev.as_ref(),
                )?);
                fields.push(format!("n{id}_failed: bool"));
                fields.push(format!("n{id}_trigger_step: i32"));
                inits.push(format!("n{id}_failed: false"));
                inits.push(format!("n{id}_trigger_step: -1"));
                if *bound >= 1 {
                    fields.push(format!("n{id}_pending: bool"));
                    fields.push(format!("n{id}_remaining: u64"));
                    inits.push(format!("n{id}_pending: false"));
                    inits.push(format!("n{id}_remaining: 0"));
                }
                // Task 8B: carried captures - the trigger's fresh binds are
                // snapshotted into per-node fields at the trigger transition.
                let cap_names = Self::trigger_captures(self.module, trigger);
                for (n, ty, dflt, _ety) in &cap_names {
                    fields.push(format!("n{id}_cap_{}: {}", rust_ident(n), ty));
                    inits.push(format!("n{id}_cap_{}: {}", rust_ident(n), dflt));
                }
                if !cap_names.is_empty() {
                    let prefix = format!("n{id}_cap_");
                    cap_fns.push(format!(
                        "    /// Task 8B: snapshot the trigger's fresh captures (obligation n{id}).\n    fn cap_{tsig}(&mut self, s: &Sample) {{\n        {};\n    }}",
                        render_signal_fused(self.module, &self.variants, trigger, &[], Some(&prefix), flowing_trig.as_ref(), flowing_trig_prev.as_ref())?
                    ));
                }
                let store = if cap_names.is_empty() {
                    String::new()
                } else {
                    format!("self.cap_{tsig}(s); ")
                };
                // Task 8D: trigger-sample snapshot fields - emitted only when
                // THIS node is the effective provider (no enclosing persistent
                // supplies them). The body's value_at(trigger, ...) /
                // value_at(trigger_prev, ...) resolve against these.
                let is_provider = trig_provider.is_none() && Self::sig_uses_trigger(body);
                let mut trig_store = String::new();
                if is_provider {
                    // The snapshot fields' neutral defaults are never read (a
                    // trigger reference only evaluates after a real snapshot
                    // has landed) - they exist to type-check `new()`.
                    let state_default = self
                        .module
                        .enums
                        .iter()
                        .find(|e| e.name == "State")
                        .and_then(|e| e.variants.first())
                        .map(|v| format!("State::{}", rust_ident(v)))
                        .unwrap_or_else(|| "State::A".into());
                    fields.push(format!("n{id}_trig_state: State"));
                    inits.push(format!("n{id}_trig_state: {state_default}"));
                    for v in &self.module.vars {
                        fields.push(format!(
                            "n{id}_trig_{}: {}",
                            rust_ident(&v.name),
                            rust_type(&v.ty)
                        ));
                        inits.push(format!(
                            "n{id}_trig_{}: {}",
                            rust_ident(&v.name),
                            default_val_expr(self.module, Some(&v.ty))
                        ));
                    }
                    fields.push(format!("n{id}_trig_prev_state: State"));
                    inits.push(format!("n{id}_trig_prev_state: {state_default}"));
                    for v in &self.module.vars {
                        fields.push(format!(
                            "n{id}_trig_prev_{}: {}",
                            rust_ident(&v.name),
                            rust_type(&v.ty)
                        ));
                        inits.push(format!(
                            "n{id}_trig_prev_{}: {}",
                            rust_ident(&v.name),
                            default_val_expr(self.module, Some(&v.ty))
                        ));
                    }
                    trig_store = format!(
                        "self.n{id}_trig_state = s.to_state; {} self.n{id}_trig_prev_state = s.prev_state; {} ",
                        self.module.vars.iter().map(|v| format!("self.n{id}_trig_{} = s.vars.{};", rust_ident(&v.name), rust_ident(&v.name))).collect::<Vec<_>>().join(" "),
                        self.module.vars.iter().map(|v| format!("self.n{id}_trig_prev_{} = s.prev_vars.{};", rust_ident(&v.name), rust_ident(&v.name))).collect::<Vec<_>>().join(" ")
                    );
                }
                // Task 8D vacuity: an instance triggered at sample 0 whose body
                // references trigger_prev has no pre-trigger sample - it is
                // born satisfied (never starts a countdown / same-sample check).
                let has_tp = Self::sig_uses_trigger_prev(body);
                fields.push(format!("n{id}_now: bool"));
                inits.push(format!("n{id}_now: false"));
                let cond = Self::range_cond(range);
                if *bound == 0 {
                    // be[0]: the body must hold at the trigger sample itself.
                    // The snapshot lands before the body check so a body that
                    // references the trigger's binds sees THIS sample's values.
                    // Task 8D: a provider additionally snapshots its trigger
                    // configuration (gated on idx != 0 when the body uses
                    // trigger_prev - an instance triggered at sample 0 is
                    // vacuously satisfied). Non-providers render byte-identical
                    // to pre-8D.
                    let inner = if is_provider && has_tp {
                        format!("if idx != 0 {{\n                {trig_store}{store}if !self.sig_{bsig}(s) {{ self.n{id}_failed = true; self.n{id}_trigger_step = idx as i32; }}\n            }}")
                    } else if is_provider {
                        format!("{trig_store}{store}if !self.sig_{bsig}(s) {{ self.n{id}_failed = true; self.n{id}_trigger_step = idx as i32; }}")
                    } else {
                        format!("{store}if !self.sig_{bsig}(s) {{ self.n{id}_failed = true; self.n{id}_trigger_step = idx as i32; }}")
                    };
                    push_block(
                        blocks,
                        format!(
                            "        if !self.n{id}_failed && {cond} && self.sig_{tsig}(s) {{ {inner} }}\n        self.n{id}_now = self.n{id}_failed;"
                        ),
                    );
                } else {
                    // D-P3-3 pending model (the algorithm backends render).
                    // Task 8D: a provider snapshots its trigger configuration
                    // at the trigger transition (gated on idx != 0 when the
                    // body uses trigger_prev); non-providers render
                    // byte-identical to pre-8D.
                    let start_block = if is_provider && has_tp {
                        format!("if !self.n{id}_pending && a {{\n                if idx != 0 {{\n                    {trig_store}{store}self.n{id}_pending = true; self.n{id}_remaining = {bound}; self.n{id}_trigger_step = idx as i32;\n                }}\n            }}")
                    } else if is_provider {
                        format!("if !self.n{id}_pending && a {{ {trig_store}{store}self.n{id}_pending = true; self.n{id}_remaining = {bound}; self.n{id}_trigger_step = idx as i32; }}")
                    } else {
                        format!("if !self.n{id}_pending && a {{ {store}self.n{id}_pending = true; self.n{id}_remaining = {bound}; self.n{id}_trigger_step = idx as i32; }}")
                    };
                    push_block(
                        blocks,
                        format!(
                            "        if !self.n{id}_failed {{\n            let a = {cond} && self.sig_{tsig}(s);\n            {start_block}\n            let b = self.sig_{bsig}(s);\n            if self.n{id}_pending {{\n                if b {{ self.n{id}_pending = false; }}\n                else {{ self.n{id}_remaining -= 1; if self.n{id}_remaining == 0 {{ self.n{id}_failed = true; }} }}\n            }}\n        }}\n        // Obligation failures are terminal: once confirmed, the node is\n        // failing at every later sample.\n        self.n{id}_now = self.n{id}_failed;"
                        ),
                    );
                }
            }
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                range,
            } => {
                // Task 8D: a delayed check under a persistent-always consequent
                // inherits its anchor for trigger references.
                let asig = sigs.len();
                sigs.push(self.gen_signal_capped(
                    antecedent,
                    &[],
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?);
                // Task 8B: the consequent resolves bound names to THIS node's
                // capture fields (which shadow any outer carried names).
                let own_caps: Vec<(String, String, ExprType)> =
                    Self::trigger_captures(self.module, antecedent)
                        .iter()
                        .map(|(n, _t, _d, e)| {
                            (
                                n.clone(),
                                format!("self.n{id}_cap_{}", rust_ident(n)),
                                e.clone(),
                            )
                        })
                        .collect();
                let cons_caps = Self::merge_caps(caps, &own_caps);
                let csig = sigs.len();
                sigs.push(self.gen_signal_capped(
                    consequent,
                    &cons_caps,
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?);
                fields.push(format!("n{id}_failed: bool"));
                fields.push(format!("n{id}_trigger_step: i32"));
                fields.push(format!("n{id}_prev_antecedent: bool"));
                inits.push(format!("n{id}_failed: false"));
                inits.push(format!("n{id}_trigger_step: -1"));
                inits.push(format!("n{id}_prev_antecedent: false"));
                // Task 8B: carried captures - the antecedent's fresh binds are
                // re-snapshotted on every sample it holds, so the consequent at
                // sample s reads sample s-1's values.
                let cap_names = Self::trigger_captures(self.module, antecedent);
                for (n, ty, dflt, _ety) in &cap_names {
                    fields.push(format!("n{id}_cap_{}: {}", rust_ident(n), ty));
                    inits.push(format!("n{id}_cap_{}: {}", rust_ident(n), dflt));
                }
                if !cap_names.is_empty() {
                    let prefix = format!("n{id}_cap_");
                    cap_fns.push(format!(
                        "    /// Task 8B: snapshot the antecedent's fresh captures (delayed check n{id}).\n    fn cap_{asig}(&mut self, s: &Sample) {{\n        {};\n    }}",
                        render_signal_fused(self.module, &self.variants, antecedent, &[], Some(&prefix), flowing_trig.as_ref(), flowing_trig_prev.as_ref())?
                    ));
                }
                let store = if cap_names.is_empty() {
                    String::new()
                } else {
                    format!("if a {{ self.cap_{asig}(s); }}\n        ")
                };
                fields.push(format!("n{id}_now: bool"));
                inits.push(format!("n{id}_now: false"));
                let cond = Self::range_cond(range);
                // Delayed check: the antecedent held at the PREVIOUS sample, so
                // the consequent must hold now. Failure is terminal; there is
                // no trigger sample to report (trigger_step stays -1). The
                // consequent check runs BEFORE the snapshot update so it reads
                // the previous sample's captures.
                push_block(
                    blocks,
                    format!(
                        "        if !self.n{id}_failed && {cond} && self.n{id}_prev_antecedent && !self.sig_{csig}(s) {{ self.n{id}_failed = true; }}\n        let a = self.sig_{asig}(s);\n        {store}self.n{id}_prev_antecedent = a;\n        // DelayedCheck failures are terminal: once confirmed, the node is\n        // failing at every later sample.\n        self.n{id}_now = self.n{id}_failed;"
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
                        gate,
                        caps,
                        cap_fns,
                        trig_provider,
                    )?;
                }
                fields.push(format!("n{id}_failed: bool"));
                fields.push(format!("n{id}_trigger_step: i32"));
                fields.push(format!("n{id}_now: bool"));
                inits.push(format!("n{id}_failed: false"));
                inits.push(format!("n{id}_trigger_step: -1"));
                inits.push(format!("n{id}_now: false"));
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
                    .map(|c| format!("self.n{c}_now"))
                    .collect::<Vec<_>>()
                    .join(join);
                let mins: Vec<String> = child_ids
                    .iter()
                    .map(|c| {
                        format!(
                            "            if self.n{c}_now && self.n{c}_trigger_step >= 0 {{ ts = ts.min(self.n{c}_trigger_step); }}"
                        )
                    })
                    .collect();
                push_block(
                    blocks,
                    format!(
                        "        self.n{id}_now = ({any_all});\n        if self.n{id}_now && !self.n{id}_failed {{\n            self.n{id}_failed = true;\n            let mut ts = i32::MAX;\n{mins}\n            self.n{id}_trigger_step = if ts == i32::MAX {{ -1 }} else {{ ts }};\n        }}",
                        mins = mins.join("\n")
                    ),
                );
            }
            // Task 8B: `p -> always q` - persistent consequent. The trigger is
            // checked only while not yet activated (one-shot at top level via
            // the anchor range, reactive under an Always ancestor); on match,
            // the trigger's fresh captures are snapshotted and the inner check
            // runs at every later sample until it fails.
            MonNode::Persistent {
                trigger,
                inner,
                range,
            } => {
                // Task 8D: a nested persistent under an outer one inherits the
                // outer anchor for trigger references in its trigger signal.
                let tsig = sigs.len();
                sigs.push(self.gen_signal_capped(
                    trigger,
                    &[],
                    flowing_trig.as_ref(),
                    flowing_trig_prev.as_ref(),
                )?);
                fields.push(format!("n{id}_activated: bool"));
                fields.push(format!("n{id}_failed: bool"));
                fields.push(format!("n{id}_trigger_step: i32"));
                inits.push(format!("n{id}_activated: false"));
                inits.push(format!("n{id}_failed: false"));
                inits.push(format!("n{id}_trigger_step: -1"));
                let cap_names = Self::trigger_captures(self.module, trigger);
                for (n, ty, dflt, _ety) in &cap_names {
                    fields.push(format!("n{id}_cap_{}: {}", rust_ident(n), ty));
                    inits.push(format!("n{id}_cap_{}: {}", rust_ident(n), dflt));
                }
                if !cap_names.is_empty() {
                    let prefix = format!("n{id}_cap_");
                    cap_fns.push(format!(
                        "    /// Task 8B: snapshot the trigger's fresh captures (persistent n{id}).\n    fn cap_{tsig}(&mut self, s: &Sample) {{\n        {};\n    }}",
                        render_signal_fused(self.module, &self.variants, trigger, &[], Some(&prefix), flowing_trig.as_ref(), flowing_trig_prev.as_ref())?
                    ));
                }
                let store = if cap_names.is_empty() {
                    String::new()
                } else {
                    format!("self.cap_{tsig}(s); ")
                };
                // Task 8D: activation-sample snapshot fields - emitted when the
                // inner subtree references a trigger designator AND no enclosing
                // persistent supplies them (a nested persistent inherits the
                // outer anchor). value_at(trigger, ...) anywhere in the inner
                // resolves against these.
                let is_provider = trig_provider.is_none() && Self::mon_uses_trigger(inner);
                let mut trig_store = String::new();
                if is_provider {
                    let state_default = self
                        .module
                        .enums
                        .iter()
                        .find(|e| e.name == "State")
                        .and_then(|e| e.variants.first())
                        .map(|v| format!("State::{}", rust_ident(v)))
                        .unwrap_or_else(|| "State::A".into());
                    fields.push(format!("n{id}_trig_state: State"));
                    inits.push(format!("n{id}_trig_state: {state_default}"));
                    for v in &self.module.vars {
                        fields.push(format!(
                            "n{id}_trig_{}: {}",
                            rust_ident(&v.name),
                            rust_type(&v.ty)
                        ));
                        inits.push(format!(
                            "n{id}_trig_{}: {}",
                            rust_ident(&v.name),
                            default_val_expr(self.module, Some(&v.ty))
                        ));
                    }
                    fields.push(format!("n{id}_trig_prev_state: State"));
                    inits.push(format!("n{id}_trig_prev_state: {state_default}"));
                    for v in &self.module.vars {
                        fields.push(format!(
                            "n{id}_trig_prev_{}: {}",
                            rust_ident(&v.name),
                            rust_type(&v.ty)
                        ));
                        inits.push(format!(
                            "n{id}_trig_prev_{}: {}",
                            rust_ident(&v.name),
                            default_val_expr(self.module, Some(&v.ty))
                        ));
                    }
                    trig_store = format!(
                        "self.n{id}_trig_state = s.to_state; {} self.n{id}_trig_prev_state = s.prev_state; {} ",
                        self.module.vars.iter().map(|v| format!("self.n{id}_trig_{} = s.vars.{};", rust_ident(&v.name), rust_ident(&v.name))).collect::<Vec<_>>().join(" "),
                        self.module.vars.iter().map(|v| format!("self.n{id}_trig_prev_{} = s.prev_vars.{};", rust_ident(&v.name), rust_ident(&v.name))).collect::<Vec<_>>().join(" ")
                    );
                }
                // Task 8D vacuity: an activation at sample 0 with a
                // trigger_prev reference anywhere in the consequent is born
                // satisfied (never activates). The gate nests INSIDE the
                // activation block (mirroring the C mirror): splicing
                // `if idx != 0 {` into the condition position would emit
                // `if EXPR if idx != 0 {`, which does not parse. The
                // no-trigger_prev branch renders byte-identical to before.
                let has_tp = Self::mon_uses_trigger_prev(inner);
                fields.push(format!("n{id}_now: bool"));
                inits.push(format!("n{id}_now: false"));
                let cond = Self::range_cond(range);
                // 1. Activation - runs before the inner's block so the inner
                //    steps at the trigger sample itself (reference parity).
                let act_text = if has_tp {
                    format!("        if !self.n{id}_failed && !self.n{id}_activated && {cond} && self.sig_{tsig}(s) {{\n            if idx != 0 {{\n                {trig_store}{store}self.n{id}_activated = true; self.n{id}_trigger_step = idx as i32;\n            }}\n        }}")
                } else {
                    format!("        if !self.n{id}_failed && !self.n{id}_activated && {cond} && self.sig_{tsig}(s) {{\n            {trig_store}{store}self.n{id}_activated = true; self.n{id}_trigger_step = idx as i32;\n        }}")
                };
                push_block(blocks, act_text);
                // 2. Inner check, gated on activation (the reference steps the
                //    inner only once activated); bound names resolve to this
                //    node's carried-capture fields.
                let own_caps: Vec<(String, String, ExprType)> = cap_names
                    .iter()
                    .map(|(n, _ty, _dflt, ety)| {
                        (
                            n.clone(),
                            format!("self.n{id}_cap_{}", rust_ident(n)),
                            ety.clone(),
                        )
                    })
                    .collect();
                // Outer carried names stay visible inside the inner check unless
                // shadowed by this node's own captures.
                let inner_caps = Self::merge_caps(caps, &own_caps);
                let inner_gate = if gate.is_empty() {
                    format!("self.n{id}_activated")
                } else {
                    format!("{gate} && self.n{id}_activated")
                };
                let inner_id = *next_id;
                self.render_node(
                    inner,
                    next_id,
                    fields,
                    inits,
                    sigs,
                    blocks,
                    &inner_gate,
                    &inner_caps,
                    cap_fns,
                    // Task 8D: the inner subtree resolves trigger references
                    // against THIS persistent's snapshot when it is the
                    // effective provider (else the flowing outer anchor).
                    if is_provider { Some(id) } else { trig_provider },
                )?;
                // 3. Failure: the inner's current-sample failure confirms it.
                push_block(
                    blocks,
                    format!(
                        "        if !self.n{id}_failed && self.n{id}_activated && self.n{inner_id}_now {{ self.n{id}_failed = true; }}\n        // Persistent failures are terminal (the inner check never recovers).\n        self.n{id}_now = self.n{id}_failed;"
                    ),
                );
            }
        }
        Ok(())
    }

    /// The `idx` condition for an anchor range ("true" when unbounded from 0).
    fn range_cond(range: &AnchorRange) -> String {
        if range.from == 0 && range.to.is_none() {
            return "true".into();
        }
        let mut c = format!("idx as u64 >= {}", range.from);
        if let Some(t) = range.to {
            c.push_str(&format!(" && idx as u64 <= {}", t));
        }
        c
    }

    /// Render a per-sample signal expression against `s: &Sample` (no carried
    /// captures, no enclosing obligation - invariants and assumption atoms).
    fn gen_signal(&self, sig: &SignalExpr) -> Result<String, String> {
        self.gen_signal_capped(sig, &[], None, None)
    }

    /// Task 8B: render a signal with carried captures in scope - bound names
    /// resolve to the monitor's capture-field expressions instead of being
    /// freshly captured from the current sample.
    fn gen_signal_capped(
        &self,
        sig: &SignalExpr,
        caps: &[(String, String, ExprType)],
        trig_names: Option<&HashMap<String, String>>,
        trig_prev_names: Option<&HashMap<String, String>>,
    ) -> Result<String, String> {
        // Task 8B: a signal that CONSTRAINTS a carried bind (the bind is not
        // otherwise referenced, so the 5B used-filter would miss it) must also
        // take the fused path - the plain renderer would drop the constraint.
        let cap_names: std::collections::HashSet<&str> =
            caps.iter().map(|(n, _, _)| n.as_str()).collect();
        let needs_caps_fusion = !cap_names.is_empty() && {
            let mut establishing = Vec::new();
            collect_establishing(sig, &mut establishing);
            establishing
                .iter()
                .any(|(_, _, binds)| binds.iter().any(|(n, _)| cap_names.contains(n.as_str())))
        };
        // Any non-empty `caps` takes the fused path: a bare expression body
        // (`x == 5`) has no pattern atoms at all, so the establishing-based
        // checks above would miss it and the plain renderer would not know x.
        if needs_fused_rendering(sig) || needs_caps_fusion || !caps.is_empty() {
            render_signal_fused(
                self.module,
                &self.variants,
                sig,
                caps,
                None,
                trig_names,
                trig_prev_names,
            )
        } else {
            render_signal_expr(
                self.module,
                &self.variants,
                sig,
                trig_names,
                trig_prev_names,
            )
        }
    }

    /// Task 8B: the trigger signal's fresh bind names with their Rust field
    /// type and neutral default - one carried-capture field per name.
    fn trigger_captures(
        module: &Module,
        sig: &SignalExpr,
    ) -> Vec<(String, String, String, ExprType)> {
        let mut establishing = Vec::new();
        collect_establishing(sig, &mut establishing);
        if establishing.is_empty() {
            return Vec::new();
        }
        // Every established bind gets a carried-capture field: the body signal
        // (a SEPARATE rendering) is where the use lives, so this signal's own
        // used-filter would drop exactly the names the body needs. An unused
        // field is harmless (struct fields do not trip unused warnings).
        let mut out: Vec<(String, String, String, ExprType)> = Vec::new();
        for (_g, _v, binds) in &establishing {
            for (n, _) in binds {
                if out.iter().any(|(x, _, _, _)| x == n) {
                    continue;
                }
                let ety = lookup_bind_type(module, &establishing, n).unwrap_or(ExprType::IntLit);
                let ty = Self::bind_rust_type(&ety);
                let dflt = Self::bind_default_expr(module, &ety);
                out.push((n.clone(), ty, dflt, ety));
            }
        }
        out
    }

    // Task 8D: true when a signal contains a `value_at(trigger, ...)` or
    // `value_at(trigger_prev, ...)` anywhere.
    fn sig_uses_trigger(sig: &SignalExpr) -> bool {
        match sig {
            SignalExpr::Atom(SignalAtom::VarExpr(e)) => validator::expr_uses_value_at_trigger(e),
            SignalExpr::Not(i) => Self::sig_uses_trigger(i),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                Self::sig_uses_trigger(l) || Self::sig_uses_trigger(r)
            }
            SignalExpr::Atom(_) => false,
        }
    }

    /// Task 8D: true when a signal contains a `value_at(trigger_prev, ...)`
    /// (the trigger designator alone is well-defined at sample 0 - it does not
    /// count for the vacuity gate).
    fn sig_uses_trigger_prev(sig: &SignalExpr) -> bool {
        match sig {
            SignalExpr::Atom(SignalAtom::VarExpr(e)) => {
                validator::expr_uses_value_at_trigger_prev(e)
            }
            SignalExpr::Not(i) => Self::sig_uses_trigger_prev(i),
            SignalExpr::And(l, r) | SignalExpr::Or(l, r) => {
                Self::sig_uses_trigger_prev(l) || Self::sig_uses_trigger_prev(r)
            }
            SignalExpr::Atom(_) => false,
        }
    }

    /// Task 8D: true when any signal in a monitor subtree references
    /// `value_at(trigger_prev, ...)` - the vacuity gate for a Persistent's
    /// activation at sample 0.
    fn mon_uses_trigger_prev(node: &MonNode) -> bool {
        match node {
            MonNode::RangeCheck { expr, .. } => Self::sig_uses_trigger_prev(expr),
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                ..
            } => Self::sig_uses_trigger_prev(antecedent) || Self::sig_uses_trigger_prev(consequent),
            MonNode::Obligation { trigger, body, .. } => {
                Self::sig_uses_trigger_prev(trigger) || Self::sig_uses_trigger_prev(body)
            }
            MonNode::Persistent { trigger, inner, .. } => {
                Self::sig_uses_trigger_prev(trigger) || Self::mon_uses_trigger_prev(inner)
            }
            MonNode::And(children) | MonNode::Or(children) => {
                children.iter().any(Self::mon_uses_trigger_prev)
            }
        }
    }

    /// Task 8D: true when any signal in a monitor subtree references a trigger
    /// designator - decides whether a Persistent emits snapshot fields.
    fn mon_uses_trigger(node: &MonNode) -> bool {
        match node {
            MonNode::RangeCheck { expr, .. } => Self::sig_uses_trigger(expr),
            MonNode::DelayedCheck {
                antecedent,
                consequent,
                ..
            } => Self::sig_uses_trigger(antecedent) || Self::sig_uses_trigger(consequent),
            MonNode::Obligation { trigger, body, .. } => {
                Self::sig_uses_trigger(trigger) || Self::sig_uses_trigger(body)
            }
            MonNode::Persistent { trigger, inner, .. } => {
                Self::sig_uses_trigger(trigger) || Self::mon_uses_trigger(inner)
            }
            MonNode::And(children) | MonNode::Or(children) => {
                children.iter().any(Self::mon_uses_trigger)
            }
        }
    }

    /// Task 8D: the trigger-snapshot accessor maps for the provider node -
    /// variable paths and `state` resolve to the provider's snapshot fields.
    fn trig_names_for(
        module: &Module,
        provider_id: usize,
    ) -> (HashMap<String, String>, HashMap<String, String>) {
        let mut tn = HashMap::new();
        tn.insert("state".into(), format!("self.n{provider_id}_trig_state"));
        for v in &module.vars {
            tn.insert(
                v.name.clone(),
                format!("self.n{provider_id}_trig_{}", rust_ident(&v.name)),
            );
        }
        let mut tpn = HashMap::new();
        tpn.insert(
            "state".into(),
            format!("self.n{provider_id}_trig_prev_state"),
        );
        for v in &module.vars {
            tpn.insert(
                v.name.clone(),
                format!("self.n{provider_id}_trig_prev_{}", rust_ident(&v.name)),
            );
        }
        (tn, tpn)
    }

    /// Task 8B: merge carried-capture mappings - `inner` (this node's trigger
    /// captures) shadows `outer` (an enclosing temporal node's captures) on a
    /// name collision.
    fn merge_caps(
        outer: &[(String, String, ExprType)],
        inner: &[(String, String, ExprType)],
    ) -> Vec<(String, String, ExprType)> {
        let mut out: Vec<(String, String, ExprType)> = outer.to_vec();
        for c in inner {
            if let Some(slot) = out.iter_mut().find(|(n, _, _)| n == &c.0) {
                *slot = c.clone();
            } else {
                out.push(c.clone());
            }
        }
        out
    }

    /// Rust type for a bound name's expression type.
    fn bind_rust_type(ty: &ExprType) -> String {
        match ty {
            ExprType::Bool => "bool".into(),
            ExprType::Bit(w) => bit_rust_type(*w).into(),
            // A bind always takes its type from a declared field (never an
            // IntLit); the fallback width matches the validator's default.
            ExprType::IntLit => bit_rust_type(8).into(),
            ExprType::Enum(n) => rust_ident(n),
        }
    }

    /// Neutral default for a carried-capture field (only read after a real
    /// snapshot has landed - the initial value exists to type-check `new()`).
    fn bind_default_expr(module: &Module, ty: &ExprType) -> String {
        match ty {
            ExprType::Bool => "false".into(),
            ExprType::Bit(w) => format!("0{}", bit_rust_type(*w)),
            ExprType::IntLit => format!("0{}", bit_rust_type(8)),
            ExprType::Enum(n) => module
                .enums
                .iter()
                .find(|e| e.name.as_str() == n.as_str())
                .and_then(|e| e.variants.first())
                .map(|v| format!("{}::{}", rust_ident(n), rust_ident(v)))
                .unwrap_or_else(|| "0u8".into()),
        }
    }

    /// Emit the `AssumeMonitors` aggregate (always present, even when empty).
    fn emit_assume_monitors(&mut self) {
        let fields: Vec<String> = self
            .assume_plans
            .iter()
            .map(|p| format!("pub mon_{}: Mon_{}", snake(&p.label), snake(&p.label)))
            .collect();
        let inits: Vec<String> = self
            .assume_plans
            .iter()
            .map(|p| {
                let s = snake(&p.label);
                format!("mon_{s}: Mon_{s}::new()")
            })
            .collect();
        let steps: Vec<String> = self.assume_plans.iter().map(|p| {
            let s = snake(&p.label);
            format!(
                "        if self.mon_{s}.step(s, idx) && r.is_none() && active_assumes.iter().any(|a| a == \"{}\") {{ r = Some(\"{}\"); }}",
                p.label, p.label
            )
        }).collect();
        let _ = writeln!(
            self.code,
            "/// Aggregate state of all assumption monitors (stepped online in `commit_step`)."
        );
        let _ = writeln!(self.code, "#[derive(Debug, Clone)]");
        let _ = writeln!(
            self.code,
            "pub struct AssumeMonitors {{ {} }}",
            fields.join(", ")
        );
        let _ = writeln!(self.code, "impl AssumeMonitors {{");
        let _ = writeln!(
            self.code,
            "    pub fn new() -> Self {{ Self {{ {} }} }}",
            inits.join(", ")
        );
        let _ = writeln!(
            self.code,
            "    /// Step all assumption monitors on sample `idx`. Returns the label of a"
        );
        let _ = writeln!(
            self.code,
            "    /// newly failed ACTIVE assumption (first in declaration order), if any."
        );
        let _ = writeln!(self.code, "    pub fn step(&mut self, s: &Sample, idx: usize, active_assumes: &[String]) -> Option<&'static str> {{");
        let _ = writeln!(self.code, "        let mut r: Option<&'static str> = None;");
        for line in steps {
            let _ = writeln!(self.code, "{}", line);
        }
        let _ = writeln!(self.code, "        r");
        let _ = writeln!(self.code, "    }}");
        let _ = writeln!(self.code, "}}");
    }

    /// Emit the `PropMonitors` aggregate (only when property monitors are on).
    fn emit_prop_monitors(&mut self) {
        let cfg = match self.prop_mode {
            PropertyMonitorMode::Gated => "#[cfg(debug_assertions)]\n",
            _ => "",
        };
        let fields: Vec<String> = self
            .prop_plans
            .iter()
            .map(|p| format!("pub mon_{}: Mon_{}", snake(&p.label), snake(&p.label)))
            .collect();
        let inits: Vec<String> = self
            .prop_plans
            .iter()
            .map(|p| {
                let s = snake(&p.label);
                format!("mon_{s}: Mon_{s}::new()")
            })
            .collect();
        let steps: Vec<String> = self.prop_plans.iter().map(|p| {
            let s = snake(&p.label);
            format!(
                "        if self.mon_{s}.step(s, idx) && r.is_none() {{ r = Some(PropertyViolation {{ label: \"{}\".into(), step: idx, trigger_step: self.mon_{s}.trigger_step() }}); }}",
                p.label
            )
        }).collect();
        let _ = writeln!(
            self.code,
            "{cfg}/// Aggregate state of all property monitors (stepped online in `commit_step`)."
        );
        let _ = writeln!(self.code, "{cfg}#[derive(Debug, Clone)]");
        let _ = writeln!(
            self.code,
            "{cfg}pub struct PropMonitors {{ {} }}",
            fields.join(", ")
        );
        let _ = writeln!(self.code, "{cfg}impl PropMonitors {{");
        let _ = writeln!(
            self.code,
            "    pub fn new() -> Self {{ Self {{ {} }} }}",
            inits.join(", ")
        );
        let _ = writeln!(
            self.code,
            "    /// Step all property monitors on sample `idx`. Returns the first newly"
        );
        let _ = writeln!(
            self.code,
            "    /// failed monitor's violation (declaration order), if any."
        );
        let _ = writeln!(
            self.code,
            "    pub fn step(&mut self, s: &Sample, idx: usize) -> Option<PropertyViolation> {{"
        );
        let _ = writeln!(
            self.code,
            "        let mut r: Option<PropertyViolation> = None;"
        );
        for line in steps {
            let _ = writeln!(self.code, "{}", line);
        }
        let _ = writeln!(self.code, "        r");
        let _ = writeln!(self.code, "    }}");
        let _ = writeln!(self.code, "}}");
    }

    fn initial_vars_expr(&self) -> Result<String, String> {
        if self.module.vars.is_empty() {
            return Ok("Vars".into());
        }
        let env = Env::for_module(self.module);
        let mut ctx = ExprCtx::new(self.module);
        ctx.names.insert("state".into(), "State::__Init__".into()); // not used in valid init
        let mut fields = Vec::new();
        for v in &self.module.vars {
            ctx.names
                .insert(v.name.clone(), format!("self.vars.{}", rust_ident(&v.name)));
            let expr = gen_expr(&v.init, &env, &ctx)?;
            fields.push(format!("{}: {}", rust_ident(&v.name), expr));
        }
        Ok(format!("Vars {{ {} }}", fields.join(", ")))
    }

    fn emit_fsm_impl(&mut self) -> Result<(), String> {
        let init_state = self
            .module
            .initial_state
            .clone()
            .unwrap_or_else(|| "__None__".into());
        let init_vars = self.initial_vars_expr().unwrap_or_else(|_| "Vars".into());
        let cfg = self.prop_cfg();
        let prop_fields = if self.has_prop() {
            format!(
                "\n    {cfg}pub prop_monitors: PropMonitors,\n    {cfg}pub property_violation: Option<PropertyViolation>"
            )
        } else {
            String::new()
        };
        let prop_init = if self.has_prop() {
            format!(" {cfg}prop_monitors: PropMonitors::new(), {cfg}property_violation: None")
        } else {
            String::new()
        };
        let prop_init_check = if self.has_prop() {
            format!(
                "{cfg}if let Some(pv) = fsm.prop_monitors.step(&sample, 0) {{\n            fsm.property_violation = Some(pv);\n        }}"
            )
        } else {
            String::new()
        };
        let prop_check = if self.has_prop() {
            format!(
                "{cfg}if let Some(pv) = self.prop_monitors.step(&sample, idx) {{\n            if self.property_violation.is_none() {{\n                self.property_violation = Some(pv.clone());\n                return Err(StepError::PropertyViolation {{ label: pv.label.clone(), step: pv.step }});\n            }}\n        }}"
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            self.code,
            r#"#[derive(Debug, Clone)]
pub struct Fsm {{
    pub state: State,
    pub vars: Vars,
    pub trace: Trace,
    pub active_assumes: Vec<String>,
    pub assume_monitors: AssumeMonitors,{prop_fields}
}}
impl Fsm {{
    pub fn new() -> Self {{
        let state = State::{};
        let vars = {};
        let trace = Trace {{ initial_state: state, initial_vars: vars, steps: Vec::new() }};
        let active_assumes = ASSUME_LABELS.iter().map(|s| s.to_string()).collect();
        let mut fsm = Self {{ state, vars, trace, active_assumes, assume_monitors: AssumeMonitors::new(),{prop_init} }};
        // Sample 0 (the initial configuration): step the monitors so countdowns
        // and one-shot obligations start correctly. An assumption violated at
        // sample 0 panics, as with the previous post-hoc check.
        // Task 8C: at sample 0 there is no previous sample - prev saturates to
        // the initial config (prev-bearing universal checks skip sample 0 via
        // their idx>=1 guard, so this value is never read there).
        let sample = Sample {{ input: None, outputs: Vec::new(), from_state: fsm.state, to_state: fsm.state, vars: fsm.vars.clone(), prev_state: fsm.state, prev_vars: fsm.vars.clone() }};
        if let Some(label) = fsm.assume_monitors.step(&sample, 0, &fsm.active_assumes) {{
            panic!("RFS assumption violated: {{}}", label);
        }}
{prop_init_check}
        fsm
    }}
    pub fn step(&mut self, input: Input) -> Result<Vec<Output>, StepError> {{
        let mut handler = PanicAssumptionHandler;
        self.step_with_handler(input, &mut handler)
    }}
    pub fn step_with_handler<H: AssumptionHandler>(&mut self, input: Input, handler: &mut H) -> Result<Vec<Output>, StepError> {{
"#,
            rust_ident(&init_state),
            init_vars
        );
        // Phase 2: transitions are grouped by state (first-appearance order);
        // within a state they are checked in descending effective priority
        // (`priority N;`, default 0). Cross-state order is irrelevant because
        // only the active state can match.
        let mut state_order: Vec<&str> = Vec::new();
        let mut by_state: std::collections::HashMap<&str, Vec<usize>> =
            std::collections::HashMap::new();
        for (idx, t) in self.module.transitions.iter().enumerate() {
            if !by_state.contains_key(t.state.as_str()) {
                state_order.push(t.state.as_str());
            }
            by_state.entry(t.state.as_str()).or_default().push(idx);
        }
        for state in &state_order {
            let mut idxs: Vec<usize> = by_state.get(state).unwrap().clone();
            idxs.sort_by_key(|&k| {
                std::cmp::Reverse(self.module.transitions[k].priority.unwrap_or(0))
            });
            for idx in idxs {
                let t = &self.module.transitions[idx];
                let block = self
                    .transition_block(t, idx)
                    .map_err(|e| format!("transition #{}: {}", idx, e))?;
                self.code.push_str(&block);
            }
        }
        if self.module.on_error.is_some() {
            self.code.push_str(&self.on_error_block()?);
        } else {
            let _ = writeln!(self.code, "        Err(StepError::UnexpectedEvent)\n    }}");
        }
        let _ = writeln!(
            self.code,
            r#"    fn commit_step<H: AssumptionHandler>(&mut self, input: Input, outputs: Vec<Output>, next_state: State, new_vars: Vars, handler: &mut H) -> Result<Vec<Output>, StepError> {{
        let step = TraceStep {{ input, outputs: outputs.clone(), from_state: self.state, to_state: next_state, vars: new_vars }};
        // Task 8C: the previous sample's valuation is the CURRENT (pre-step)
        // state/vars - what value_at(prev, ...) reads.
        // Task 8C: prev = the pre-step state/vars (self before this step).
        let sample = Sample {{ input: Some(step.input.clone()), outputs: step.outputs.clone(), from_state: step.from_state, to_state: step.to_state, vars: step.vars.clone(), prev_state: self.state, prev_vars: self.vars.clone() }};
        self.trace.steps.push(step);
        let idx = self.trace.steps.len();
        if let Some(label) = self.assume_monitors.step(&sample, idx, &self.active_assumes) {{
            match handler.on_violation(label) {{
                AssumptionPolicy::Continue => {{}},
                AssumptionPolicy::Stop => return Err(StepError::AssumptionViolation {{ label: label.to_string() }}),
                AssumptionPolicy::Panic => panic!("RFS assumption violated: {{}}", label),
            }}
        }}
{prop_check}
        self.state = sample.to_state;
        self.vars = sample.vars;
        Ok(outputs)
    }}
}}"#
        );
        // group match helpers
        for group in &self.module.events {
            let variants: Vec<&VariantInfo> = self
                .variants
                .inputs
                .iter()
                .filter(|v| v.group == group.name)
                .collect();
            if variants.len() <= 1 {
                continue;
            }
            let matches: Vec<String> = variants
                .iter()
                .map(|v| {
                    if v.fields.is_empty() {
                        format!("Input::{}", rust_ident(&v.unique_name))
                    } else {
                        format!("Input::{} {{ .. }}", rust_ident(&v.unique_name))
                    }
                })
                .collect();
            let _ = writeln!(self.code, "impl Fsm {{ pub fn input_matches_group_{}(&self, input: Input) -> bool {{ matches!(input, {}) }} }}", snake(&group.name), matches.join(" | "));
        }
        Ok(())
    }

    fn transition_block(&self, t: &Transition, _idx: usize) -> Result<String, String> {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "        if self.state == State::{} {{",
            rust_ident(&t.state)
        );
        // Reserved: identifiers this body uses unqualified inside the pattern
        // scope (the commit call's `input` / `handler`).
        let (pattern_code, env) = self.pattern_block_open(t, &["input", "handler"])?;
        out.push_str(&pattern_code);

        let mut ctx = ExprCtx::new(self.module);
        ctx.names.insert("state".into(), "self.state".into());
        for v in &self.module.vars {
            ctx.names
                .insert(v.name.clone(), format!("self.vars.{}", rust_ident(&v.name)));
        }
        for name in env.bindings.keys() {
            let ident = env
                .binding_idents
                .get(name)
                .cloned()
                .unwrap_or_else(|| rust_ident(name));
            ctx.names.insert(name.clone(), ident);
        }

        let mut guards: Vec<String> = Vec::new();
        if let Some(g) = &t.guard {
            guards.push(gen_expr(g, &env, &ctx)?);
        }
        let guard_cond = if guards.is_empty() {
            "true".into()
        } else {
            format!("({})", guards.join(" && "))
        };
        let _ = writeln!(out, "            if {} {{", guard_cond);

        let mut outputs: Vec<String> = Vec::new();
        for o in &t.emits {
            outputs.push(self.output_expr(o, &env, &ctx)?);
        }
        let outputs_expr: String = if outputs.is_empty() {
            "Vec::new()".into()
        } else {
            format!("vec![{}]", outputs.join(", "))
        };

        let _ = writeln!(out, "                let outputs = {};", outputs_expr);
        let _ = writeln!(
            out,
            "                let next_state = State::{};",
            rust_ident(&t.next_state)
        );
        if self.module.vars.is_empty() {
            let _ = writeln!(out, "                let new_vars = Vars;");
        } else {
            let _ = writeln!(out, "                let new_vars = {{");
            for a in &t.assignments {
                let _ = writeln!(
                    out,
                    "                    let tmp_{} = {};",
                    snake(&a.var),
                    gen_expr(&a.value, &env, &ctx)?
                );
            }
            let _ = writeln!(out, "                    let mut new_vars = self.vars;");
            for a in &t.assignments {
                let _ = writeln!(
                    out,
                    "                    new_vars.{} = tmp_{};",
                    rust_ident(&a.var),
                    snake(&a.var)
                );
            }
            let _ = writeln!(out, "                    new_vars");
            let _ = writeln!(out, "                }};");
        }
        let _ = writeln!(out, "                return self.commit_step(input, outputs, next_state, new_vars, handler);");
        let _ = writeln!(out, "            }}");
        out.push_str(&self.pattern_block_close(t)?);
        let _ = writeln!(out, "        }}");
        Ok(out)
    }

    /// Phase 2: fallback block executed when no transition matched the input
    /// (the module declared an `on_error` block). No state check and no
    /// pattern bindings; variable values are carried over unchanged.
    fn on_error_block(&self) -> Result<String, String> {
        let oe = self.module.on_error.as_ref().ok_or("no on_error block")?;
        let mut out = String::new();
        let env = Env::for_module(self.module);
        let mut ctx = ExprCtx::new(self.module);
        ctx.names.insert("state".into(), "self.state".into());
        for v in &self.module.vars {
            ctx.names
                .insert(v.name.clone(), format!("self.vars.{}", rust_ident(&v.name)));
        }
        let mut outputs: Vec<String> = Vec::new();
        for o in &oe.emits {
            outputs.push(self.output_expr(o, &env, &ctx)?);
        }
        let outputs_expr: String = if outputs.is_empty() {
            "Vec::new()".into()
        } else {
            format!("vec![{}]", outputs.join(", "))
        };
        let _ = writeln!(
            out,
            "        // on_error fallback: no transition matched the input"
        );
        let _ = writeln!(out, "        {{");
        let _ = writeln!(out, "            let outputs = {};", outputs_expr);
        let _ = writeln!(
            out,
            "            let next_state = State::{};",
            rust_ident(&oe.next_state)
        );
        let _ = writeln!(out, "            let new_vars = self.vars.clone();");
        let _ = writeln!(
            out,
            "            return self.commit_step(input, outputs, next_state, new_vars, handler);"
        );
        let _ = writeln!(out, "        }}\n    }}");
        Ok(out)
    }

    /// `reserved`: identifiers the CALLER's generated transition body uses
    /// unqualified inside the pattern scope (they would be shadowed by a
    /// same-named binding - see `rust_binding_ident`). The caller passes its
    /// own set: the fsm impl uses `{input, handler}`, mc_step_all uses
    /// `{out, state, vars}`.
    fn pattern_block_open(
        &self,
        t: &Transition,
        reserved: &[&str],
    ) -> Result<(String, Env), String> {
        let mut code = String::new();
        let mut env = Env::for_module(self.module);
        let mut used_idents: HashSet<String> = HashSet::new();
        match &t.pattern.variant {
            None => {
                let group = self
                    .module
                    .events
                    .iter()
                    .find(|g| g.name == t.pattern.group)
                    .ok_or("unknown event group")?;
                if group.variants.len() <= 1 {
                    let v = self
                        .variants
                        .inputs
                        .iter()
                        .find(|v| v.group == t.pattern.group)
                        .ok_or("no input variant")?;
                    if v.fields.is_empty() {
                        let _ = writeln!(
                            code,
                            "            if let Input::{} = input {{",
                            rust_ident(&v.unique_name)
                        );
                    } else {
                        let binds: Vec<String> =
                            (0..v.fields.len()).map(|i| format!("_f{}", i)).collect();
                        let pat_fields: Vec<String> = v
                            .fields
                            .iter()
                            .zip(binds.iter())
                            .map(|((df, _), b)| {
                                let field = rust_ident(df);
                                if field == *b {
                                    field
                                } else {
                                    format!("{}: {}", field, b)
                                }
                            })
                            .collect();
                        let _ = writeln!(
                            code,
                            "            if let Input::{} {{ {} }} = input {{",
                            rust_ident(&v.unique_name),
                            pat_fields.join(", ")
                        );
                    }
                } else {
                    let _ = writeln!(
                        code,
                        "            if self.input_matches_group_{}(input) {{",
                        snake(&t.pattern.group)
                    );
                }
            }
            Some(PatternVariant::Unit { name }) => {
                let v = self
                    .input_variant(&t.pattern.group, name)
                    .ok_or("unknown unit variant")?;
                if !v.fields.is_empty() {
                    return Err("unit pattern for struct".into());
                }
                let _ = writeln!(
                    code,
                    "            if let Input::{} = input {{",
                    rust_ident(&v.unique_name)
                );
            }
            Some(PatternVariant::Struct { name, fields }) => {
                let v = self
                    .input_variant(&t.pattern.group, name)
                    .ok_or("unknown struct variant")?;
                if v.fields.len() != fields.len() {
                    return Err("field count mismatch".into());
                }
                let mut binds = Vec::new();
                for (i, pf) in fields.iter().enumerate() {
                    let b = match &pf.name {
                        Some(n) => rust_binding_ident(n, reserved, &mut used_idents),
                        None => format!("_f{}", i),
                    };
                    binds.push(b.clone());
                    if let PatternExpr::Bind { name } = &pf.pattern {
                        env.bindings
                            .insert(name.clone(), validator::type_to_expr_type(&v.fields[i].1));
                        // Record the emitted identifier so the caller can map
                        // RFS name -> mangled ident in its expression context.
                        env.binding_idents.insert(name.clone(), b);
                    }
                }
                let pat_fields: Vec<String> = v
                    .fields
                    .iter()
                    .zip(binds.iter())
                    .map(|((df, _), b)| {
                        let field = rust_ident(df);
                        if field == *b {
                            field
                        } else {
                            format!("{}: {}", field, b)
                        }
                    })
                    .collect();
                let _ = writeln!(
                    code,
                    "            if let Input::{} {{ {} }} = input {{",
                    rust_ident(&v.unique_name),
                    pat_fields.join(", ")
                );
                let mut literal_guards: Vec<String> = Vec::new();
                for ((pf, b), (_, _ty)) in fields.iter().zip(binds.iter()).zip(v.fields.iter()) {
                    match &pf.pattern {
                        PatternExpr::Int { value } => {
                            literal_guards.push(format!("{} == {}", b, value))
                        }
                        PatternExpr::Bool { value } => {
                            literal_guards.push(format!("{} == {}", b, value))
                        }
                        PatternExpr::EnumVariant { path } => literal_guards.push(format!(
                            "{} == {}",
                            b,
                            path.iter()
                                .map(|x| rust_ident(x))
                                .collect::<Vec<_>>()
                                .join("::")
                        )),
                        _ => {}
                    }
                }
                if !literal_guards.is_empty() {
                    let _ = writeln!(
                        code,
                        "                if {} {{",
                        literal_guards.join(" && ")
                    );
                }
            }
        }
        Ok((code, env))
    }

    fn pattern_block_close(&self, t: &Transition) -> Result<String, String> {
        let mut code = String::new();
        if let Some(PatternVariant::Struct { fields, .. }) = &t.pattern.variant {
            let has_literal = fields.iter().any(|pf| {
                !matches!(
                    &pf.pattern,
                    PatternExpr::Wildcard | PatternExpr::Bind { .. }
                )
            });
            if has_literal {
                code.push_str("                }\n");
            }
        }
        code.push_str("            }\n");
        Ok(code)
    }

    fn output_expr(&self, o: &OutputExpr, env: &Env, ctx: &ExprCtx) -> Result<String, String> {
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
            .output_variant(&o.group, &variant)
            .ok_or("unknown output variant")?;
        if v.fields.is_empty() {
            return Ok(format!("Output::{}", rust_ident(&v.unique_name)));
        }
        if v.fields.len() != o.args.len() {
            return Err("output arg count mismatch".into());
        }
        let mut fields = Vec::new();
        for ((fname, fty), arg) in v.fields.iter().zip(o.args.iter()) {
            let mut ctx2 = ctx.clone();
            ctx2.expected = Some(validator::type_to_expr_type(fty));
            fields.push(format!(
                "{}: {}",
                rust_ident(fname),
                gen_expr(arg, env, &ctx2)?
            ));
        }
        Ok(format!(
            "Output::{} {{ {} }}",
            rust_ident(&v.unique_name),
            fields.join(", ")
        ))
    }
}

/// Expression context for per-sample signals: `state` is the post-step state
/// and variables read from the sample.
fn signal_expr_ctx(module: &Module) -> ExprCtx {
    let mut ctx = ExprCtx::new(module);
    ctx.names.insert("state".into(), "s.to_state".into());
    for v in &module.vars {
        ctx.names
            .insert(v.name.clone(), format!("s.vars.{}", rust_ident(&v.name)));
    }
    // Task 8C: the previous-sample accessors for value_at(prev, ...) - the
    // generated Sample carries prev_vars / prev_state (None at sample 0).
    let mut prev_names = HashMap::new();
    prev_names.insert("state".into(), "s.prev_state".into());
    for v in &module.vars {
        prev_names.insert(
            v.name.clone(),
            format!("s.prev_vars.{}", rust_ident(&v.name)),
        );
    }
    ctx.prev_names = Some(prev_names);
    ctx
}

/// Render a per-sample signal expression as Rust code against `s: &Sample`
/// (shared by the monitor rendering and the invariant re-checks of the test
/// module - see `crate::codegen::backends::rust_test`).
pub(crate) fn render_signal_expr(
    module: &Module,
    variants: &FsmVariants,
    sig: &SignalExpr,
    trig_names: Option<&HashMap<String, String>>,
    trig_prev_names: Option<&HashMap<String, String>>,
) -> Result<String, String> {
    // Task 5B: a signal with USED bind-bearing input_is atoms renders as ONE
    // fused construct (captured locals shared across the boolean structure);
    // a bind-free or all-binds-unused signal takes the plain path below
    // (byte-identical to before).
    if needs_fused_rendering(sig) {
        // The plain path has no carried captures (task 8B): empty `caps`, no store.
        return render_signal_fused(
            module,
            variants,
            sig,
            &[],
            None,
            trig_names,
            trig_prev_names,
        );
    }
    match sig {
        SignalExpr::Atom(SignalAtom::True) => Ok("true".into()),
        SignalExpr::Atom(SignalAtom::VarExpr(expr)) => {
            let env = Env::for_module(module);
            let mut ctx = signal_expr_ctx(module);
            ctx.expected = Some(ExprType::Bool);
            // Task 8D: trigger-designated expressions resolve against the
            // obligation's snapshot fields (the provider is fixed at codegen
            // time - the sig method reads them through `self` at run time).
            ctx.trig_names = trig_names.cloned();
            ctx.trig_prev_names = trig_prev_names.cloned();
            gen_expr(expr, &env, &ctx)
        }
        SignalExpr::Atom(SignalAtom::InputIs(p)) => {
            Ok(input_is_sample_expr(variants, p).ok_or("unresolvable input pattern")?)
        }
        SignalExpr::Atom(SignalAtom::OutputHas(p)) => {
            Ok(output_has_sample_expr(variants, p).ok_or("unresolvable output pattern")?)
        }
        SignalExpr::Not(inner) => Ok(format!(
            "!({})",
            render_signal_expr(module, variants, inner, trig_names, trig_prev_names)?
        )),
        SignalExpr::And(l, r) => Ok(format!(
            "({}) && ({})",
            render_signal_expr(module, variants, l, trig_names, trig_prev_names)?,
            render_signal_expr(module, variants, r, trig_names, trig_prev_names)?
        )),
        SignalExpr::Or(l, r) => Ok(format!(
            "({}) || ({})",
            render_signal_expr(module, variants, l, trig_names, trig_prev_names)?,
            render_signal_expr(module, variants, r, trig_names, trig_prev_names)?
        )),
    }
}

/// Task 5B/8B: render a bind-bearing signal as ONE fused construct. `caps` maps
/// already-captured names to expressions yielding their values (the monitor's
/// carried-capture state fields - task 8B); empty for same-sample signals
/// (task 5B). Names not in `caps` are freshly captured from the current sample:
/// input binds via one match per establishing atom over `s.input`, output binds
/// via one find_map per establishing atom over the emission-ordered outputs
/// vector (first match captures - the recorded determinism rule). Atoms whose
/// binds are all carried render as pure constraints (no preamble, no flag).
/// `store_prefix` (task 8B): when set, each establishing atom's fresh captures
/// are also stored into the monitor's carried-capture fields
/// (`self.{prefix}{name}`), gated on that atom's matched flag - the snapshot
/// at trigger time.
fn render_signal_fused(
    module: &Module,
    variants: &FsmVariants,
    sig: &SignalExpr,
    caps: &[(String, String, ExprType)],
    store_prefix: Option<&str>,
    trig_names: Option<&HashMap<String, String>>,
    trig_prev_names: Option<&HashMap<String, String>>,
) -> Result<String, String> {
    let mut establishing = Vec::new();
    collect_establishing(sig, &mut establishing);
    if establishing.is_empty() && caps.is_empty() {
        return render_signal_expr(module, variants, sig, trig_names, trig_prev_names);
    }
    let caps_set: HashSet<&str> = caps.iter().map(|(n, _, _)| n.as_str()).collect();
    // Distinct bind names in collection order -> one local each.
    let mut locals_order: Vec<String> = Vec::new();
    for (_g, _v, binds) in &establishing {
        for (name, _pos) in binds {
            if !locals_order.contains(name) {
                locals_order.push(name.clone());
            }
        }
    }
    // Task 8B: the FIRST establishing atom that names a bind is its provider;
    // later atoms naming the same bind are constraints against the captured
    // value (a re-capture would shadow the provider's value - e.g. the 5B echo
    // property, where output_has constrains the input_is capture). A name
    // carried in `caps` is provided by NO atom of this signal (the sentinel
    // index matches none) - every atom naming it is a constraint.
    let mut first_provider: HashMap<String, usize> = HashMap::new();
    for (n, _e, _t) in caps {
        first_provider.entry(n.clone()).or_insert(usize::MAX);
    }
    for (i, (_g, _v, binds)) in establishing.iter().enumerate() {
        for (name, _pos) in binds {
            first_provider.entry(name.clone()).or_insert(i);
        }
    }
    // Capture only the bound names referenced OUTSIDE their own establishing
    // position - a pure capture nothing else reads would be a dead store.
    // Task 8B: a name carried in `caps` is needed even when unreferenced (it
    // is constrained by a pattern against the carried value). With a snapshot
    // store (`store_prefix` set), EVERY established name is stored - the store
    // is its use, since the body that reads it lives in another signal.
    let mut locals_order: Vec<String> = locals_order
        .into_iter()
        .filter(|n| {
            if caps_set.contains(n.as_str()) || store_prefix.is_some() {
                return true;
            }
            bind_used_elsewhere(sig, n, first_provider.get(n).copied().unwrap_or(usize::MAX))
        })
        .collect();
    // Task 8B: carried names referenced by a bare expression body (no pattern
    // atoms in this signal) still need their alias local.
    for (n, _e, _t) in caps {
        if !locals_order.contains(n) && bind_used_elsewhere(sig, n, usize::MAX) {
            locals_order.push(n.clone());
        }
    }
    // Per-atom classification: an atom ESTABLISHES fresh captures iff it is the
    // first provider of a used bind not already carried in `caps`; otherwise it
    // is a constraint and renders without preamble or flag.
    let mut preamble: Vec<String> = Vec::new();
    for (n, e, _t) in caps {
        if locals_order.contains(n) {
            preamble.push(format!("let __b_{} = {};", rust_ident(n), e));
        }
    }
    let mut atom_flags: HashMap<usize, String> = HashMap::new();
    let mut stores: Vec<String> = Vec::new();
    for (i, (g, v, binds)) in establishing.iter().enumerate() {
        let fresh: Vec<&(String, usize)> = binds
            .iter()
            .filter(|(n, _)| {
                locals_order.contains(n)
                    && !caps_set.contains(n.as_str())
                    && first_provider.get(n) == Some(&i)
            })
            .collect();
        if fresh.is_empty() {
            continue; // carried constraint - no preamble, no flag
        }
        let flag = format!("__m{}", atom_flags.len());
        atom_flags.insert(i, flag.clone());
        let is_input = module.events.iter().any(|gr| gr.name == *g);
        let vi = if is_input {
            variants.input_variant(g, v)
        } else {
            variants.output_variant(g, v)
        }
        .ok_or_else(|| {
            format!(
                "unresolvable {} variant {}.{}",
                if is_input { "input" } else { "output" },
                g,
                v
            )
        })?;
        let field_binds: Vec<String> = vi.fields.iter().map(|(f, _)| rust_ident(f)).collect();
        // Guards: carried binds of THIS atom must equal their aliases (the
        // capture came from an earlier sample's input/output).
        let mut guards: Vec<String> = Vec::new();
        for (name, pos) in binds {
            if caps_set.contains(name.as_str()) && locals_order.contains(name) {
                // The match binds by reference (match ergonomics on `as_ref()` /
                // `iter()`), so deref to compare against the owned local.
                guards.push(format!(
                    "*{} == __b_{}",
                    field_binds[*pos],
                    rust_ident(name)
                ));
            }
        }
        let fresh_locals: Vec<String> = fresh
            .iter()
            .map(|(n, _)| format!("__b_{}", rust_ident(n)))
            .collect();
        // Task 8B: snapshot the fresh captures into carried-capture fields,
        // gated on this atom's matched flag (a non-match must not clobber a
        // previous trigger's snapshot with defaults).
        if let Some(prefix) = store_prefix {
            let stmts: Vec<String> = fresh
                .iter()
                .map(|(n, _)| {
                    format!(
                        "self.{}{} = __b_{} .clone();",
                        prefix,
                        rust_ident(n),
                        rust_ident(n)
                    )
                })
                .collect();
            stores.push(format!("if {flag} {{ {} }}", stmts.join(" ")));
        }
        let tuple_vals: Vec<String> = fresh
            .iter()
            .map(|(_, pos)| format!("{} .clone()", field_binds[*pos]))
            .collect();
        let defaults: Vec<String> = fresh
            .iter()
            .map(|(_, pos)| default_val_expr(module, vi.fields.get(*pos).map(|f| &f.1)))
            .collect();
        let guard_str = if guards.is_empty() {
            String::new()
        } else {
            format!(" if {}", guards.join(" && "))
        };
        if is_input {
            preamble.push(format!(
                "let ({}, {}) = match s.input.as_ref() {{\n    Some(Input::{} {{ {} }}){} => ({}, true),\n    _ => ({}, false),\n}};",
                fresh_locals.join(", "),
                flag,
                rust_ident(&vi.unique_name),
                field_binds.join(", "),
                guard_str,
                tuple_vals.join(", "),
                defaults.join(", ")
            ));
        } else {
            preamble.push(format!(
                "let ({}, {}) = s.outputs.iter().find_map(|o| match o {{\n    Output::{} {{ {} }}{} => Some(({}, true)),\n    _ => None,\n}}).unwrap_or(({}, false));",
                fresh_locals.join(", "),
                flag,
                rust_ident(&vi.unique_name),
                field_binds.join(", "),
                guard_str,
                tuple_vals.join(", "),
                defaults.join(", ")
            ));
        }
    }
    preamble.extend(stores);
    // The bound names' types - gen_expr re-types every expression through
    // validator::type_expr, so the typing Env must carry them.
    let mut bind_types: HashMap<String, ExprType> = HashMap::new();
    for name in &locals_order {
        if let Some(ty) = lookup_bind_type(module, &establishing, name) {
            bind_types.insert(name.clone(), ty);
        }
    }
    // Task 8B: carried names not established in THIS signal (bare expression
    // bodies) take their type from the caps tuple.
    for (n, _e, t) in caps {
        bind_types.entry(n.clone()).or_insert_with(|| t.clone());
    }
    // Render the boolean structure with the fused context.
    let mut ctx = FusedCtx {
        bind_locals: locals_order
            .iter()
            .zip(
                locals_order
                    .iter()
                    .map(|n| format!("__b_{}", rust_ident(n))),
            )
            .map(|(n, l)| (n.clone(), l))
            .collect(),
        bind_types,
        est_idx: 0,
        flag_names: atom_flags,
        trig_names: trig_names.cloned(),
        trig_prev_names: trig_prev_names.cloned(),
    };
    let body = render_fused_node(module, variants, sig, &mut ctx)?;
    Ok(format!("{{\n{}\n{body}\n}}", preamble.join("\n")))
}

/// The establishing field's type for a bound name (first provider in the
/// collection order); the validator already proved it exists.
fn lookup_bind_type(
    module: &Module,
    establishing: &[(String, String, Vec<(String, usize)>)],
    name: &str,
) -> Option<ExprType> {
    for (g, v, binds) in establishing {
        let pos = match binds.iter().find(|(n, _)| n == name) {
            Some((_, p)) => *p,
            None => continue,
        };
        let is_input = module.events.iter().any(|gr| gr.name == *g);
        let groups: &[crate::lang::ir::ConstructorGroup] = if is_input {
            &module.events
        } else {
            &module.outputs
        };
        let dfields = groups.iter().find(|gr| gr.name == *g).and_then(|group| {
            group.variants.iter().find_map(|cv| {
                if let ConstructorVariant::Struct { name: vn, fields } = cv {
                    (vn == v).then(|| fields.clone())
                } else {
                    None
                }
            })
        })?;
        if let Some(f) = dfields.get(pos) {
            return Some(validator::type_to_expr_type(&f.ty));
        }
    }
    None
}

/// A field's neutral default for a fused-capture preamble (only read when the
/// providing variant did NOT match, so the value is never actually used - it
/// exists to type-check the tuple). Must be a well-typed value of the field's
/// Rust type: a typed zero for bit<N>, `false` for bool, the enum's first
/// variant for an enum field.
fn default_val_expr(module: &Module, ty: Option<&Type>) -> String {
    match ty {
        Some(Type::Bool) => "false".to_string(),
        Some(Type::Bit { width }) => format!("0{}", bit_rust_type(*width)),
        Some(Type::Enum { name }) => {
            // The enum's first declared variant (a valid constructor of the type).
            module
                .enums
                .iter()
                .find(|e| e.name.as_str() == name.as_str())
                .and_then(|e| e.variants.first())
                .map(|v| format!("{}::{}", rust_ident(name), rust_ident(v)))
                .unwrap_or_else(|| "0u8".to_string())
        }
        None => "0u8".to_string(),
    }
}

/// The fused-rendering context: bound name -> local, the bound names' types
/// (injected into the typing Env so gen_expr's validator::type_expr pass
/// resolves them - mirrors the C side's env.bindings population), and a running
/// atom index so each establishing `input_is` renders its own matched flag
/// (tree order must match [`collect_establishing`]).
struct FusedCtx {
    bind_locals: HashMap<String, String>,
    bind_types: HashMap<String, ExprType>,
    /// Running ESTABLISHING-atom index (bind-bearing InputIs AND OutputHas
    /// atoms - tree order must match [`collect_establishing`]).
    est_idx: usize,
    /// Task 8B: establishing-atom index -> matched flag. Constraint atoms
    /// (their bind is provided by an earlier atom, or carried from another
    /// sample) have no entry and render as field-equality matches.
    flag_names: HashMap<usize, String>,
    /// Task 8D: the obligation's trigger-snapshot accessors (None outside an
    /// obligation body) - `value_at(trigger, ...)` / `value_at(trigger_prev, ...)`
    /// resolve variable paths against them.
    trig_names: Option<HashMap<String, String>>,
    trig_prev_names: Option<HashMap<String, String>>,
}

/// Render one node of a bind-bearing signal with the fused context in scope.
fn render_fused_node(
    module: &Module,
    variants: &FsmVariants,
    sig: &SignalExpr,
    ctx: &mut FusedCtx,
) -> Result<String, String> {
    match sig {
        SignalExpr::Atom(SignalAtom::True) => Ok("true".into()),
        SignalExpr::Atom(SignalAtom::VarExpr(expr)) => {
            // Render the expression with bound names mapped to their locals.
            let mut env = Env::for_module(module);
            for (name, ty) in &ctx.bind_types {
                env.bindings.insert(name.clone(), ty.clone());
            }
            let mut fctx = signal_expr_ctx(module);
            fctx.expected = Some(ExprType::Bool);
            // Task 8D: trigger-designated expressions resolve against the
            // obligation's snapshot fields.
            fctx.trig_names = ctx.trig_names.clone();
            fctx.trig_prev_names = ctx.trig_prev_names.clone();
            // Inject the bound locals as if they were module vars of the right type
            // so gen_expr resolves them; the values are the captured locals.
            let rendered = gen_fused_expr(expr, &env, &fctx, &ctx.bind_locals)?;
            Ok(rendered)
        }
        SignalExpr::Atom(SignalAtom::InputIs(p)) => {
            let has_binds = matches!(&p.variant, Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })));
            if !has_binds {
                return input_is_sample_expr(variants, p)
                    .ok_or_else(|| "unresolvable input pattern".to_string());
            }
            // Bind-bearing: occupies an establishing slot (tree order must
            // match [`collect_establishing`]).
            let idx = ctx.est_idx;
            ctx.est_idx += 1;
            match ctx.flag_names.get(&idx) {
                // Establishing atom: its matched flag AND literal constraints on
                // the freshly captured locals.
                Some(flag) => {
                    let mut conjs = vec![flag.clone()];
                    if let Some(PatternVariant::Struct { fields, .. }) = &p.variant {
                        for pf in fields {
                            match &pf.pattern {
                                PatternExpr::Int { value } => {
                                    if let Some(name) = &pf.name {
                                        let local = &ctx.bind_locals[name];
                                        conjs.push(format!("{local} == {value}"));
                                    }
                                }
                                PatternExpr::Bool { value } => {
                                    if let Some(name) = &pf.name {
                                        let local = &ctx.bind_locals[name];
                                        conjs.push(format!("{local} == {value}"));
                                    }
                                }
                                PatternExpr::EnumVariant { path } => {
                                    if let Some(name) = &pf.name {
                                        let local = &ctx.bind_locals[name];
                                        let e = path
                                            .iter()
                                            .map(|x| rust_ident(x))
                                            .collect::<Vec<_>>()
                                            .join("::");
                                        conjs.push(format!("{local} == {e}"));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Ok(conjs.join(" && "))
                }
                // Carried-constraint atom (task 8B): every bind resolves to a
                // captured value - render the variant match with field equalities.
                None => input_is_constraint_expr(variants, p, &ctx.bind_locals),
            }
        }
        SignalExpr::Atom(SignalAtom::OutputHas(p)) => {
            // A constraint bind renders as a field-equality against the captured
            // local; a bind-less output_has renders plainly.
            let has_bind = matches!(&p.variant, Some(PatternVariant::Struct { fields, .. }) if fields.iter().any(|f| matches!(f.pattern, PatternExpr::Bind { .. })));
            if !has_bind {
                return output_has_sample_expr(variants, p)
                    .ok_or_else(|| "unresolvable output pattern".to_string());
            }
            // Task 8B: an ESTABLISHING output atom (first provider of its
            // binds) renders as its matched flag - the preamble's find_map
            // already performed the first-match-in-emission-order capture.
            let idx = ctx.est_idx;
            ctx.est_idx += 1;
            if let Some(flag) = ctx.flag_names.get(&idx) {
                return Ok(format!("({flag})"));
            }
            let inner = render_output_has_fused(variants, p, &ctx.bind_locals)?;
            Ok(format!("s.outputs.iter().any(|o| {{ {} }})", inner))
        }
        SignalExpr::Not(i) => Ok(format!(
            "!({})",
            render_fused_node(module, variants, i, ctx)?
        )),
        SignalExpr::And(l, r) => Ok(format!(
            "({}) && ({})",
            render_fused_node(module, variants, l, ctx)?,
            render_fused_node(module, variants, r, ctx)?
        )),
        SignalExpr::Or(l, r) => Ok(format!(
            "({}) || ({})",
            render_fused_node(module, variants, l, ctx)?,
            render_fused_node(module, variants, r, ctx)?
        )),
    }
}

/// Render an output_has pattern's body with bound-name constraints as field
/// equalities against the captured locals (task 5B).
fn render_output_has_fused(
    variants: &FsmVariants,
    pattern: &OutputPattern,
    bind_locals: &HashMap<String, String>,
) -> Result<String, String> {
    let Some(PatternVariant::Struct { name, fields }) = &pattern.variant else {
        // Bare group / unit: fall back to the plain renderer's inner form.
        return Ok(match &pattern.variant {
            None => {
                let gv: Vec<&VariantInfo> = variants
                    .outputs
                    .iter()
                    .filter(|v| v.group == pattern.group)
                    .collect();
                if gv.is_empty() {
                    return Err("unresolvable output group".into());
                }
                let arms: Vec<String> = gv
                    .iter()
                    .map(|v| {
                        if v.fields.is_empty() {
                            format!("Output::{}", rust_ident(&v.unique_name))
                        } else {
                            format!("Output::{} {{ .. }}", rust_ident(&v.unique_name))
                        }
                    })
                    .collect();
                format!("matches!(o, {})", arms.join(" | "))
            }
            Some(PatternVariant::Unit { name }) => {
                let v = variants
                    .output_variant(&pattern.group, name)
                    .ok_or("unresolvable output variant")?;
                format!("matches!(o, Output::{})", rust_ident(&v.unique_name))
            }
            _ => unreachable!(),
        });
    };
    let v = variants
        .output_variant(&pattern.group, name)
        .ok_or("unresolvable output variant")?;
    if v.fields.len() != fields.len() {
        return Err("output pattern arity mismatch".into());
    }
    let binds: Vec<String> = v.fields.iter().map(|(f, _)| rust_ident(f)).collect();
    let guards: Vec<String> = fields
        .iter()
        .enumerate()
        .filter_map(|(i, pf)| {
            let b = &binds[i];
            match &pf.pattern {
                PatternExpr::Int { value } => Some(format!("*{b} == {value}")),
                PatternExpr::Bool { value } => Some(format!("*{b} == {value}")),
                PatternExpr::EnumVariant { path } => Some(format!(
                    "*{b} == {}",
                    path.iter()
                        .map(|x| rust_ident(x))
                        .collect::<Vec<_>>()
                        .join("::")
                )),
                // Task 5B: a bound-name constraint - the field equals the captured local.
                PatternExpr::Bind { name } => bind_locals
                    .get(name)
                    .map(|local| format!("*{b} == {local}")),
                // Task 8B: a pure capture with no other reference has no
                // local - it constrains nothing (wildcard).
                _ => None,
            }
        })
        .collect();
    let guard = if guards.is_empty() {
        "true".to_string()
    } else {
        guards.join(" && ")
    };
    Ok(format!(
        "match o {{ Output::{} {{ {} }} => {}, _ => false }}",
        rust_ident(&v.unique_name),
        binds.join(", "),
        guard
    ))
}

/// Render an expression for the fused context: bound names resolve to their
/// captured locals; everything else renders as in [`gen_expr`].
fn gen_fused_expr(
    e: &Expr,
    env: &Env,
    ctx: &ExprCtx,
    bind_locals: &HashMap<String, String>,
) -> Result<String, String> {
    // Bound names resolve to their captured locals at EVERY path position -
    // including nested under operators (`x < 0`, `x + y`), not just as a bare
    // top-level path. Injecting them into the ctx's name table lets gen_expr
    // do the whole render (mirrors the C side's ctx_for_locals).
    if bind_locals.is_empty() {
        return gen_expr(e, env, ctx);
    }
    let mut fctx = ctx.clone();
    for (name, local) in bind_locals {
        fctx.names.insert(name.clone(), local.clone());
    }
    gen_expr(e, env, &fctx)
}

/// Task 8B: render a carried-constraint `input_is` atom - every bind resolves
/// to a value captured in an earlier sample, so the atom is a pure constraint:
/// match the current input against the variant and require each bound field to
/// equal its captured local (literals guard as in the plain renderer).
fn input_is_constraint_expr(
    variants: &FsmVariants,
    pattern: &EventPattern,
    bind_locals: &HashMap<String, String>,
) -> Result<String, String> {
    let Some(PatternVariant::Struct { name, fields }) = &pattern.variant else {
        // No binds possible - the plain renderer covers it.
        return input_is_sample_expr(variants, pattern)
            .ok_or_else(|| "unresolvable input pattern".to_string());
    };
    let v = variants
        .input_variant(&pattern.group, name)
        .ok_or_else(|| "unresolvable input variant".to_string())?;
    if v.fields.len() != fields.len() {
        return Err("input pattern arity mismatch".to_string());
    }
    let conjs: Vec<String> = fields
        .iter()
        .enumerate()
        .map(|(i, pf)| {
            let f = rust_ident(&v.fields[i].0);
            match &pf.pattern {
                PatternExpr::Bind { name } => match bind_locals.get(name) {
                    Some(local) => Ok(format!("*{} == {}", f, local)),
                    // Task 8B: a pure capture with no other reference has no
                    // local - it constrains nothing (wildcard).
                    None => Ok("true".to_string()),
                },
                PatternExpr::Int { value } => Ok(format!("*{} == {}", f, value)),
                PatternExpr::Bool { value } => Ok(format!("*{} == {}", f, value)),
                PatternExpr::EnumVariant { path } => Ok(format!(
                    "*{} == {}",
                    f,
                    path.iter()
                        .map(|x| rust_ident(x))
                        .collect::<Vec<_>>()
                        .join("::")
                )),
                PatternExpr::Wildcard => Ok("true".to_string()),
            }
        })
        .collect::<Result<Vec<String>, String>>()?;
    Ok(format!(
        "match s.input.as_ref() {{ Some(Input::{} {{ {} }}) => {}, _ => false }}",
        rust_ident(&v.unique_name),
        v.fields
            .iter()
            .map(|(f, _)| rust_ident(f))
            .collect::<Vec<_>>()
            .join(", "),
        conjs.join(" && ")
    ))
}

fn input_is_sample_expr(variants: &FsmVariants, pattern: &EventPattern) -> Option<String> {
    match &pattern.variant {
        None => {
            let group_variants: Vec<&VariantInfo> = variants
                .inputs
                .iter()
                .filter(|v| v.group == pattern.group)
                .collect();
            if group_variants.is_empty() {
                return None;
            }
            let arms: Vec<String> = group_variants
                .iter()
                .map(|v| {
                    if v.fields.is_empty() {
                        format!("Input::{}", rust_ident(&v.unique_name))
                    } else {
                        format!("Input::{} {{ .. }}", rust_ident(&v.unique_name))
                    }
                })
                .collect();
            let arms = arms
                .iter()
                .map(|a| format!("Some({})", a))
                .collect::<Vec<_>>()
                .join(" | ");
            Some(format!("matches!(s.input.as_ref(), {})", arms))
        }
        Some(PatternVariant::Unit { name }) => {
            let v = variants.input_variant(&pattern.group, name)?;
            if !v.fields.is_empty() {
                return None;
            }
            Some(format!(
                "matches!(s.input.as_ref(), Some(Input::{name}))",
                name = rust_ident(&v.unique_name)
            ))
        }
        Some(PatternVariant::Struct { name, fields }) => {
            let v = variants.input_variant(&pattern.group, name)?;
            if v.fields.len() != fields.len() {
                return None;
            }
            // Bind each variant field by its real name and guard on the
            // pattern constraints (a `matches!` + external guard would not
            // compile: pattern bindings do not escape the match).
            let binds: Vec<String> = v.fields.iter().map(|(f, _)| rust_ident(f)).collect();
            let guards: Vec<String> = fields
                .iter()
                .enumerate()
                .filter_map(|(i, pf)| {
                    let b = &binds[i];
                    match &pf.pattern {
                        PatternExpr::Int { value } => Some(format!("*{} == {}", b, value)),
                        PatternExpr::Bool { value } => Some(format!("*{} == {}", b, value)),
                        PatternExpr::EnumVariant { path } => Some(format!(
                            "*{} == {}",
                            b,
                            path.iter()
                                .map(|x| rust_ident(x))
                                .collect::<Vec<_>>()
                                .join("::")
                        )),
                        _ => None,
                    }
                })
                .collect();
            let guard = if guards.is_empty() {
                "true".to_string()
            } else {
                guards.join(" && ")
            };
            Some(format!(
                "match s.input.as_ref() {{ Some(Input::{} {{ {} }}) => {}, _ => false }}",
                rust_ident(&v.unique_name),
                binds.join(", "),
                guard
            ))
        }
    }
}

fn output_has_sample_expr(variants: &FsmVariants, pattern: &OutputPattern) -> Option<String> {
    let inner = match &pattern.variant {
        None => {
            let group_variants: Vec<&VariantInfo> = variants
                .outputs
                .iter()
                .filter(|v| v.group == pattern.group)
                .collect();
            if group_variants.is_empty() {
                return None;
            }
            let arms: Vec<String> = group_variants
                .iter()
                .map(|v| {
                    if v.fields.is_empty() {
                        format!("Output::{}", rust_ident(&v.unique_name))
                    } else {
                        format!("Output::{} {{ .. }}", rust_ident(&v.unique_name))
                    }
                })
                .collect();
            format!("matches!(o, {})", arms.join(" | "))
        }
        Some(PatternVariant::Unit { name }) => {
            let v = variants.output_variant(&pattern.group, name)?;
            if !v.fields.is_empty() {
                return None;
            }
            format!("matches!(o, Output::{})", rust_ident(&v.unique_name))
        }
        Some(PatternVariant::Struct { name, .. }) => {
            let v = variants.output_variant(&pattern.group, name)?;
            format!(
                "matches!(o, Output::{} {{ .. }})",
                rust_ident(&v.unique_name)
            )
        }
    };
    Some(format!("s.outputs.iter().any(|o| {{ {} }})", inner))
}

struct ExprCtx {
    names: HashMap<String, String>,
    state_variants: HashSet<String>,
    expected: Option<ExprType>,
    /// Task 8C: when rendering inside `value_at(prev, ...)`, variable paths and
    /// `state` resolve against the PREVIOUS sample's valuation carried by the
    /// generated Sample (`s.prev_vars.{name}` / `s.prev_state`) instead of the
    /// current one. `None` outside a prev-designated expression.
    prev_names: Option<HashMap<String, String>>,
    /// Task 8D: when rendering inside `value_at(trigger, ...)`, variable paths
    /// and `state` resolve against the enclosing obligation's TRIGGER-SAMPLE
    /// snapshot fields (`self.n{id}_trig_{name}` / `self.n{id}_trig_state`).
    /// `None` outside a trigger-designated expression.
    trig_names: Option<HashMap<String, String>>,
    /// Task 8D: the pre-trigger snapshot accessors for
    /// `value_at(trigger_prev, ...)` (`self.n{id}_trig_prev_{name}`).
    trig_prev_names: Option<HashMap<String, String>>,
}
impl Clone for ExprCtx {
    fn clone(&self) -> Self {
        Self {
            names: self.names.clone(),
            state_variants: self.state_variants.clone(),
            expected: self.expected.clone(),
            prev_names: self.prev_names.clone(),
            trig_names: self.trig_names.clone(),
            trig_prev_names: self.trig_prev_names.clone(),
        }
    }
}
impl ExprCtx {
    fn new(module: &Module) -> Self {
        let state_variants = module
            .enums
            .iter()
            .find(|e| e.name == "State")
            .map(|e| e.variants.iter().cloned().collect())
            .unwrap_or_default();
        Self {
            names: HashMap::new(),
            state_variants,
            expected: None,
            prev_names: None,
            trig_names: None,
            trig_prev_names: None,
        }
    }
}

fn gen_expr(e: &Expr, env: &Env, ctx: &ExprCtx) -> Result<String, String> {
    // Phase 15 task 2a: the same shared boolean fold as the C backend's
    // gen_expr_c entry - keeps both backends' rendered guards in parity.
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
    match e {
        // Explicit conversion cast (task 3L): zero-extension or high-bit
        // truncation to `width` bits - the `& mask(width)` handles both.
        Expr::Cast { width, expr } => {
            let inner = gen_expr(expr, env, ctx)?;
            Ok(format!(
                "{{ let x = {}; ((x as u128) & {}) as {} }}",
                inner,
                mask_expr(*width),
                bit_rust_type(*width)
            ))
        }
        // Task 8C: sample-designated evaluation. `now` is the bare expression;
        // `prev` renders the inner against the previous sample's valuation
        // (the generated Sample carries prev_vars / prev_state).
        Expr::ValueAt { time, inner } => match time {
            ValueAtTime::Now => gen_expr(inner, env, ctx),
            ValueAtTime::Prev => {
                let mut pctx = ctx.clone();
                pctx.names = ctx
                    .prev_names
                    .clone()
                    .ok_or("value_at(prev) rendered without prev accessors")?;
                gen_expr(inner, env, &pctx)
            }
            // Task 8D: `trigger` renders the inner against the enclosing
            // obligation's trigger-sample snapshot fields; `trigger_prev`
            // against the pre-trigger snapshot. Binds resolve as usual (they
            // are trigger-step captures already - the SMT rendering references
            // the anchor step's field vars identically).
            ValueAtTime::Trigger => {
                let mut tctx = ctx.clone();
                tctx.names = ctx
                    .trig_names
                    .clone()
                    .ok_or("value_at(trigger) rendered without trigger accessors")?;
                gen_expr(inner, env, &tctx)
            }
            ValueAtTime::TriggerPrev => {
                let mut pctx = ctx.clone();
                pctx.names = ctx
                    .trig_prev_names
                    .clone()
                    .ok_or("value_at(trigger_prev) rendered without trigger accessors")?;
                gen_expr(inner, env, &pctx)
            }
        },
        Expr::Int { value } => Ok(value.to_string()),
        Expr::Bool { value } => Ok(value.to_string()),
        Expr::Path { path } => {
            if path.len() == 1 {
                let name = &path[0];
                if let Some(expr) = ctx.names.get(name) {
                    return Ok(expr.clone());
                }
                if ctx.state_variants.contains(name) {
                    return Ok(format!("State::{}", rust_ident(name)));
                }
                Err(format!("unknown identifier {}", name))
            } else {
                Ok(path
                    .iter()
                    .map(|x| rust_ident(x))
                    .collect::<Vec<_>>()
                    .join("::"))
            }
        }
        Expr::Unary { op, expr } => {
            let inner = gen_expr(expr, env, ctx)?;
            match op {
                UnaryOp::Not => Ok(format!("!({})", inner)),
                UnaryOp::BitNot => {
                    let w = width_from_type(&ty, ctx.expected.as_ref())?;
                    Ok(format!(
                        "{{ let x = {}; ((! (x as u128)) & {}) as {} }}",
                        inner,
                        mask_expr(w),
                        bit_rust_type(w)
                    ))
                }
                UnaryOp::Neg => {
                    let w = width_from_type(&ty, ctx.expected.as_ref())?;
                    Ok(format!(
                        "{{ let x = {}; ((0u128.wrapping_sub(x as u128)) & {}) as {} }}",
                        inner,
                        mask_expr(w),
                        bit_rust_type(w)
                    ))
                }
            }
        }
        Expr::Binary { op, left, right } => {
            let lty = validator::type_expr(left, env, &mut Vec::new())?;
            let _rty = validator::type_expr(right, env, &mut Vec::new())?;
            let l = gen_expr(left, env, ctx)?;
            let r = gen_expr(right, env, ctx)?;
            match op {
                BinOp::LogicAnd => Ok(format!("({} && {})", l, r)),
                BinOp::LogicOr => Ok(format!("({} || {})", l, r)),
                BinOp::Eq => Ok(format!("({} == {})", l, r)),
                BinOp::NotEq => Ok(format!("({} != {})", l, r)),
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let cmp = match op {
                        BinOp::Lt => "<",
                        BinOp::Le => "<=",
                        BinOp::Gt => ">",
                        _ => ">=",
                    };
                    Ok(format!("(({} as u128) {} ({} as u128))", l, cmp, r))
                }
                BinOp::Plus | BinOp::Minus | BinOp::Star => {
                    let w = width_from_type(&ty, ctx.expected.as_ref())?;
                    let m = match op {
                        BinOp::Plus => "wrapping_add",
                        BinOp::Minus => "wrapping_sub",
                        _ => "wrapping_mul",
                    };
                    Ok(format!(
                        "{{ let a = {}; let b = {}; (((a as u128).{}(b as u128)) & {}) as {} }}",
                        l,
                        r,
                        m,
                        mask_expr(w),
                        bit_rust_type(w)
                    ))
                }
                BinOp::ShiftLeft | BinOp::ShiftRight => {
                    let w = width_from_type(&lty, ctx.expected.as_ref())?;
                    let sh = if matches!(op, BinOp::ShiftLeft) {
                        "<<"
                    } else {
                        ">>"
                    };
                    Ok(format!("{{ let a = {}; let b = {}; (if (b as u32) >= {} {{ 0u128 }} else {{ ((a as u128) {} (b as u32)) & {} }}) as {} }}", l, r, w, sh, mask_expr(w), bit_rust_type(w)))
                }
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                    if matches!(ty, ExprType::Bool) {
                        let opstr = match op {
                            BinOp::BitAnd => "&",
                            BinOp::BitOr => "|",
                            _ => "^",
                        };
                        return Ok(format!("({} {} {})", l, opstr, r));
                    }
                    let w = width_from_type(&ty, ctx.expected.as_ref())?;
                    let opstr = match op {
                        BinOp::BitAnd => "&",
                        BinOp::BitOr => "|",
                        _ => "^",
                    };
                    Ok(format!(
                        "{{ let a = {}; let b = {}; (((a as u128) {} (b as u128)) & {}) as {} }}",
                        l,
                        r,
                        opstr,
                        mask_expr(w),
                        bit_rust_type(w)
                    ))
                }
            }
        }
    }
}

fn width_from_type(ty: &ExprType, expected: Option<&ExprType>) -> Result<u32, String> {
    if let Some(ExprType::Bit(w)) = expected {
        return Ok(*w);
    }
    match ty {
        ExprType::Bit(w) => Ok(*w),
        ExprType::IntLit => Ok(8),
        _ => Err("expected bitvector".into()),
    }
}

/// Render the `mc_step_all` function used by the exact MC runtime (Phase 4,
/// D-P4-11): for `(state, input)`, the effects of EVERY enabled transition in
/// firing order (deterministic mode uses only the first effect; nondet mode
/// explores all). The on_error fallback is appended when no transition
/// matched. Rendered from the same IR with the same helpers as `Fsm::step`,
/// so both paths agree by construction.
pub(crate) fn render_mc_step_all(module: &Module) -> Result<String, String> {
    let options = BackendOptions::default();
    let variants = fsm::build_variants(module);
    let gen = Gen {
        module,
        options: &options,
        header_line: String::new(),
        inner_prelude: String::new(),
        code: String::new(),
        test_section: String::new(),
        variants,
        prop_mode: PropertyMonitorMode::Off,
        assume_plans: vec![],
        prop_plans: vec![],
        active_assumes: vec![],
        property_names: vec![],
        uses_vec_macro: false, // expression-only helpers: prelude/outputs never rendered
    };

    let mut out = String::new();
    // Group-match helpers for multi-variant groups referenced by group-level
    // patterns (the core renders these as `self.input_matches_group_*`
    // methods; here they are free functions).
    let mut groups_needed: HashSet<String> = HashSet::new();
    for t in &module.transitions {
        if t.pattern.variant.is_none() {
            let g = module
                .events
                .iter()
                .find(|g| g.name == t.pattern.group)
                .ok_or("unknown event group")?;
            if g.variants.len() > 1 {
                groups_needed.insert(g.name.clone());
            }
        }
    }
    for gname in &groups_needed {
        let arms: Vec<String> = gen
            .variants
            .inputs
            .iter()
            .filter(|v| v.group == *gname)
            .map(|v| {
                if v.fields.is_empty() {
                    format!("Input::{}", rust_ident(&v.unique_name))
                } else {
                    format!("Input::{} {{ .. }}", rust_ident(&v.unique_name))
                }
            })
            .collect();
        out.push_str(&format!(
            "fn mc_input_matches_group_{}(input: Input) -> bool {{ matches!(input, {}) }}\n",
            snake(gname),
            arms.join(" | ")
        ));
    }

    out.push_str(
        "#[derive(Debug, Clone)]\npub struct McEffect { pub next_state: State, pub next_vars: Vars, pub outputs: Vec<Output>, pub transition_id: usize }\n",
    );
    out.push_str("pub fn mc_step_all(state: State, vars: &Vars, input: Input) -> Vec<McEffect> {\n    let mut out = Vec::new();\n");

    // Per-state firing order (identical to emit_fsm_impl).
    let mut state_order: Vec<&str> = Vec::new();
    let mut by_state: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, t) in module.transitions.iter().enumerate() {
        if !by_state.contains_key(t.state.as_str()) {
            state_order.push(t.state.as_str());
        }
        by_state.entry(t.state.as_str()).or_default().push(idx);
    }
    for st in &state_order {
        let mut idxs: Vec<usize> = by_state.get(st).unwrap().clone();
        idxs.sort_by_key(|&k| std::cmp::Reverse(module.transitions[k].priority.unwrap_or(0)));
        for idx in idxs {
            let t = &module.transitions[idx];
            out.push_str(&format!(
                "    if state == State::{} {{\n",
                rust_ident(&t.state)
            ));
            // Reserved: identifiers mc_step_all uses unqualified inside the
            // pattern scope (the effect vector `out`; the guard's `state` /
            // `vars`).
            let (pattern_code, env) = gen.pattern_block_open(t, &["out", "state", "vars"])?;
            let pattern_code =
                pattern_code.replace("self.input_matches_group_", "mc_input_matches_group_");
            out.push_str(&pattern_code);

            let mut ctx = ExprCtx::new(module);
            ctx.names.insert("state".into(), "state".into());
            for v in &module.vars {
                ctx.names
                    .insert(v.name.clone(), format!("vars.{}", rust_ident(&v.name)));
            }
            for name in env.bindings.keys() {
                let ident = env
                    .binding_idents
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| rust_ident(name));
                ctx.names.insert(name.clone(), ident);
            }
            let guard_cond = match &t.guard {
                Some(g) => format!("({})", gen_expr(g, &env, &ctx)?),
                None => "true".into(),
            };
            out.push_str(&format!("    if {} {{\n", guard_cond));

            let outputs: Vec<String> = t
                .emits
                .iter()
                .map(|o| gen.output_expr(o, &env, &ctx))
                .collect::<Result<_, _>>()?;
            let outputs_expr = if outputs.is_empty() {
                "Vec::new()".into()
            } else {
                format!("vec![{}]", outputs.join(", "))
            };
            out.push_str(&format!("        let outputs = {};\n", outputs_expr));
            out.push_str(&format!(
                "        let next_state = State::{};\n",
                rust_ident(&t.next_state)
            ));

            if module.vars.is_empty() {
                out.push_str("        let new_vars = Vars;\n");
            } else {
                out.push_str("        let new_vars = {\n");
                for a in &t.assignments {
                    out.push_str(&format!(
                        "            let tmp_{} = {};\n",
                        snake(&a.var),
                        gen_expr(&a.value, &env, &ctx)?
                    ));
                }
                out.push_str("            let mut new_vars = vars.clone();\n");
                for a in &t.assignments {
                    out.push_str(&format!(
                        "            new_vars.{} = tmp_{};\n",
                        rust_ident(&a.var),
                        snake(&a.var)
                    ));
                }
                out.push_str("            new_vars\n        };\n");
            }
            out.push_str(&format!(
                "        out.push(McEffect {{ next_state, next_vars: new_vars, outputs, transition_id: {} }});\n",
                idx
            ));
            out.push_str("    }\n");
            out.push_str(&gen.pattern_block_close(t)?);
            out.push_str("}\n");
        }
    }

    // on_error fallback: fires only when no transition matched the input.
    if let Some(oe) = &module.on_error {
        let env = Env::for_module(module);
        let mut ctx = ExprCtx::new(module);
        ctx.names.insert("state".into(), "state".into());
        for v in &module.vars {
            ctx.names
                .insert(v.name.clone(), format!("vars.{}", rust_ident(&v.name)));
        }
        let outputs: Vec<String> = oe
            .emits
            .iter()
            .map(|o| gen.output_expr(o, &env, &ctx))
            .collect::<Result<_, _>>()?;
        let outputs_expr = if outputs.is_empty() {
            "Vec::new()".into()
        } else {
            format!("vec![{}]", outputs.join(", "))
        };
        out.push_str(&format!(
            "    if out.is_empty() {{\n        let outputs = {};\n        out.push(McEffect {{ next_state: State::{}, next_vars: vars.clone(), outputs, transition_id: usize::MAX }});\n    }}\n",
            outputs_expr,
            rust_ident(&oe.next_state)
        ));
    }
    out.push_str("    out\n}\n");
    Ok(out)
}

/// Render a per-sample evaluator for a boolean-over-atoms formula (Phase 4
/// task 6, liveness engine): `fn <name>(s: &Sample) -> bool { <expr> }` using
/// the SAME signal rendering as monitors (`state` = post-step state, vars from
/// the sample, `input_is`/`output_has` pattern matches), so obligation bodies
/// and safety leaves agree with monitor semantics by construction.
pub(crate) fn render_sample_formula_evaluator(
    module: &Module,
    name: &str,
    formula: &Formula,
) -> Result<String, String> {
    let signal = crate::codegen::monitor::formula_to_signal(formula)
        .ok_or_else(|| "liveness subformula contains temporal operators".to_string())?;
    let options = BackendOptions::default();
    let variants = fsm::build_variants(module);
    let gen = Gen {
        module,
        options: &options,
        header_line: String::new(),
        inner_prelude: String::new(),
        code: String::new(),
        test_section: String::new(),
        variants,
        prop_mode: PropertyMonitorMode::Off,
        assume_plans: vec![],
        prop_plans: vec![],
        active_assumes: vec![],
        property_names: vec![],
        uses_vec_macro: false, // expression-only helpers: prelude/outputs never rendered
    };
    let expr = gen.gen_signal(&signal)?;
    Ok(format!(
        "pub fn {}(s: &Sample) -> bool {{ {} }}\n",
        name, expr
    ))
}

/// Map every module enum to its report-renderer function name, in declaration
/// order. `State` is a language-reserved type name and gets the fixed name the
/// static report template references; other enums get indexed names. Both the
/// Rust emitter (rust_fsm) and the JSON renderer (rust_mc) must use this same
/// map, so it lives here.
pub(crate) fn enum_renderer_names(module: &Module) -> Vec<(String, String)> {
    module
        .enums
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let fn_name = if e.name == "State" {
                "rfs_render_state".to_string()
            } else {
                format!("rfs_render_e{i}")
            };
            (e.name.clone(), fn_name)
        })
        .collect()
}

/// Format-argument expression rendering `expr` of type `ty` in ref_mc's value
/// form: bool/bit print directly; enums go through their renderer.
fn renderer_arg_rust(
    ty: &crate::lang::ir::Type,
    expr: &str,
    enum_fn: &std::collections::HashMap<String, String>,
) -> String {
    use crate::lang::ir::Type;
    match ty {
        Type::Bool | Type::Bit { .. } => expr.to_string(),
        Type::Enum { name } => format!("{}(&{})", enum_fn[name], expr),
    }
}

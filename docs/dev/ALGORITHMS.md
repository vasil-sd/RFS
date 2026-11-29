# RFS Algorithms

Main-algorithm write-ups at three levels of detail - L1 abstract high-level
view, L2 key data structures and invariants, L3 optional implementation
details (important ones emphasized) - every level linked to the implementing
code. External references are collected in [REFERENCES.md](REFERENCES.md) and linked from
the relevant sections.

<a id="dev:algorithms-parser-validation"></a>
## Parser construction + validation passes

The frontend turns spec text into a validated IR in two stages: a
hand-written recursive-descent parser built on nom 8 combinators
(`src/lang/parser.rs`) followed by whole-module semantic validation and
expression typing (`src/lang/validator.rs`). The EBNF grammar the parser
implements is mirrored as data in `src/cli/info_format/ebnf_grammar.rs::GRAMMAR_RULES`
(61 rules, same names and order as [DESIGN.md](../../DESIGN.md) section 6) and pinned to
the parser by sync tests. Pipeline entry:
`src/cli/commands/validate.rs::validate_one_with_warnings`.

### L1 - Abstract view

**Parse.** One pass over a comment-stripped copy of the source: the
entry rule parses zero or more modules; each module is a sequence of
nine declaration kinds (enum, initial, event, output, var, transition,
prop, assume, on_error) assembled into an `Ir` document. There is no
separate lexer - tokens are recognized inline by the grammar functions,
and structural duplicates (a second `initial`, repeated names) are
rejected during assembly. The parse must consume the whole input;
otherwise a "trailing input" error is reported at the first unconsumed
byte.

**Validate.** For each module, one pass collects ALL fatal errors -
name resolution against the module's own declarations, expression
typing in a per-module environment, pattern/constructor conformance,
priority-conflict detection, formula typing and bound rules - never
fail-fast. A second, independent pass computes non-fatal warnings
(unreachable states, dead events, unused variables, order-dependent
guard pairs, impossible guards). Errors block code generation;
warnings never do.

```mermaid
flowchart TD
    SRC[".rfs source text"] --> STRIP["strip comments - offsets preserved"]
    STRIP --> PARSE["one pass: zero or more modules, each a sequence of nine declaration kinds, assembled into the Ir document"]
    PARSE --> TRAIL{whole input consumed?}
    TRAIL -->|no| PERR["parse error at the first unconsumed byte"]
    TRAIL -->|yes| VAL["validate each module: collect ALL fatal errors - never fail-fast"]
    VAL --> HASERR{any fatal errors?}
    HASERR -->|yes| BLOCK["errors block codegen - all of them reported"]
    HASERR -->|no| WARN["independent warning pass - non-fatal diagnostics only"]
    WARN --> DONE["validated IR to codegen - warnings never block"]
```

Code: `src/lang/parser.rs::parse_source`, `src/lang/validator.rs::validate_ir`,
`src/lang/validator.rs::module_warnings`,
`src/cli/commands/validate.rs::validate_one_with_warnings`

### L2 - Key data structures and invariants

**Grammar-as-functions.** Every EBNF rule is a Rust function returning
`IResult<&str, T>`; the entry is `rfs_source = many0(module)`. The
machine-readable mirror of the same grammar is
`src/cli/info_format/ebnf_grammar.rs::GRAMMAR_RULES`; sync tests enforce that the
[DESIGN.md](../../DESIGN.md) section 6 fence and the parser's keyword list agree with it.

**LL(1)-style decision points.** Every choice in the grammar is decided
by a single lookahead token: the nine `module_item` alternatives each
start with a distinct keyword; `type_parser` (bool / bit<N> / enum
name), `pattern_field` (_ / int literal / true / false / identifier)
and `primary_formula` (temporal keywords / "(" / expression
fallthrough) likewise. Multi-character operators are disambiguated by
inspecting the byte after a one-character match (see L3).

**Two error classes.** `syntax_err` produces nom's backtrackable
`Err::Error` (an enclosing `alt` tries the next alternative);
`semantic_err` produces non-backtrackable `Err::Failure` (a definitive
rejection - duplicate names, a missing required action - that must not
be re-attributed to another alternative). Invariant: anything about the
structure of an already-recognized construct is a semantic error.

**Offset preservation.** `strip_comments` replaces comment bytes with
spaces instead of deleting them, so byte offsets in the cleaned text
equal those in the original file; every parse error carries a point
span that maps 1:1 to user coordinates (`src/lang/error.rs::ParseError`).

**IR assembly inside the parse.** `build_module` assigns sequential
transition IDs and enforces module-level uniqueness (enum/var names,
one initial state, one on_error block, prop/assume names shared across
both lists); `merge_group` merges repeated `event Name(...)` /
`output Name(...)` declarations into single constructor groups.

**Validation environment.** `Env` holds per-module name resolution:
`vars` (declared variables to types), `bindings` (pattern-binding
names to types, populated by the validator while walking each
transition's event pattern so guards can reference them),
`binding_idents` (codegen mangle map: RFS binding name to the
identifier actually emitted when a binding collides with an
unqualified identifier in the generated body), `state_variants`, and
`enums` (name to variant set). Built once per module by
`Env::for_module`; the validator extends `bindings` in place per
transition, codegen fills `binding_idents`.

**Expression type lattice.** `ExprType = Bool | Bit(width) | IntLit |
Enum(name)`. `IntLit` is a FULL-PRECISION integer constant (task 3L rule 1 -
no width of its own; folded at i128 precision by `src/lang/fold.rs`, two
constants stay a full-precision constant); the compatibility rules live in
`compatible_with` / `bit_op_type` / `const_fit`.

**Fatal invariants (errors).** State enum non-empty; initial state is a
State variant (and required when transitions exist); version header, if
present, matches X.Y or X.Y.Z; every transition's state and next_state
are State variants; event patterns conform to their declared
constructor (variant exists, field counts equal, per-field literal
compatibility, no duplicate bindings); guards type-check and are Bool;
`set` targets exist and values type-check; emit arguments match the
output constructor's arity and types; on_error's next state is a State
variant and its emits check out without pattern bindings; prop/assume
names unique across both lists; every formula type-checks as boolean;
`always[N]` has N >= 1 (nested occurrences included).

**Non-fatal diagnostics (warnings).** Unreachable states (DFS from the
initial state over transitions, guards ignored - an over-approximation);
dead events (constructor never referenced by any pattern); unused
variables (never read or written); order-dependent pairs (same state +
pattern, no priorities, different guards - first match wins in source
order); impossible guards (literal false, or a variable equal to two
different integer literals under top-level `&&`).

Code: `src/lang/parser.rs::rfs_source`, `src/lang/parser.rs::module_item`,
`src/lang/parser.rs::semantic_err`, `src/lang/parser.rs::strip_comments`,
`src/lang/parser.rs::build_module`, `src/lang/parser.rs::merge_group`,
`src/lang/validator.rs::Env`, `src/lang/validator.rs::ExprType`,
`src/lang/validator.rs::validate_module`,
`src/lang/validator.rs::module_warnings`,
`src/cli/info_format/ebnf_grammar.rs::GRAMMAR_RULES`, `src/lang/error.rs::ParseError`

### L3 - Implementation details (important ones emphasized)

**Parser.**

1. **The formula fallthrough is deliberately truncated (the most
   important parser subtlety).** A bare operand in a formula position
   is parsed by `non_boolean_expr` - the equality level of the
   expression grammar, NOT the full `expr`. Using `logic_or` /
   `logic_and` there would mis-consume identifier-looking formula atoms
   as variable paths: in `state == S && output_has(O)` the old
   fallthrough absorbed `output_has` as an `Expr::Path` and left `(O)`
   as trailing input. Formula-level `&&` / `||` are handled by
   `and_formula` / `or_formula`, each operand parsed independently via
   `primary_formula`, so `output_has(...)` reaches its keyword branch.
   Pinned by the mixed-conjunction/disjunction tests in
   `src/lang/parser.rs`.
2. **Precedence climbing.** Expression levels, loosest to tightest:
   logic_or > logic_and > equality > relational > bitwise_or >
   bitwise_xor > bitwise_and > shift > additive > multiplicative >
   unary (`!` `~` `-`) > primary; each binary level left-folds in a
   loop (left-associative). Formula levels: or_formula > impl_formula
   (`->`, right-associative) > and_formula > until_formula (left-
   associative) > neg_operand (`!` chains bind TIGHTER than `until` -
   standard PSL/CTL convention, so `!a until b` is `(!a) until b`) >
   primary_formula.
3. **Multi-character operator guards.** After matching a one-character
   tag, the next byte decides whether a longer operator owned by
   another level was actually present: `<` followed by `<` stops
   relational (it is `<<`), `-` followed by `>` stops additive (it is
   `->`), `|` / `&` followed by themselves stop bitwise_or /
   bitwise_and (they are `||` / `&&`).
4. **Dedicated `eventually` diagnostic.** `eventually` without a
   parenthesized body can never parse and would otherwise surface as
   "trailing input"; after any failure, `find_eventually_missing_paren`
   scans for a whole-word `eventually` whose next non-whitespace byte is
   not `(` (skipping string literals, so version headers are safe) and
   reports the exact position.
5. **Keywords.** `keyword` and `soft_keyword` are implemented
   identically (parse an identifier, compare); the naming marks words
   that double as identifiers in other positions (`next`, `always`,
   `eventually`, `input_is`, `output_has`, `until`, `true`, `false`).
   `KEYWORDS` (28 words) is the single source of truth for reserved
   words; the test `keyword_list_matches_parser_sites` pins it against
   the parser's call sites in both directions.
6. **Loop-based list parsing.** Repeated-element constructs
   (`enum_variants`, `field_list`, `pattern_field_list`, `expr_list`,
   `action_block`) parse in a loop until the closing token with
   optional comma separators, detecting duplicates inline as semantic
   errors.
7. **Numeric literals.** `int_lit` is `many1(digit)` parsed to u64
   (overflow -> semantic error); `bit<N>` widths go through
   `u32::try_from` for the same reason.

**Validator.**

1. **All-errors collection.** `validate_ir` / `validate_module`
   accumulate every error in a Vec instead of failing fast - one run
   reports the whole problem set, and the CLI surfaces them all.
2. **Deliberately loose assignment typing.** `set x = e` checks that x
   exists and that e type-checks, but does NOT check e's type against
   x's declared type; variable initializers are checked the same way
   (the initializer literal may adapt to the var type). Width
   adaptation is the design: integer literals conform to the target
   width.
3. **Pattern validation populates the environment.**
   `validate_event_pattern` walks the pattern fields left-to-right and
   inserts each named field into `env.bindings`, so the guard (checked
   afterwards) can reference bindings; duplicate binding names are
   rejected. Formula patterns (`input_is` / `output_has`) bind too (task 5B):
   a named `input_is` field introduces its payload value into the formula
   body's scope under evaluation-order dominance; `output_has` fields
   constrain already-bound names.
4. **Priority/ambiguity ladder** (per state, pairwise over transitions):
   identical pattern + equal explicit priorities -> error; identical
   pattern + both without priority + structurally equal guards -> error
   (the second transition is unreachable); identical pattern + both
   without priority + different guards -> warning only (order-dependent;
   suggests pinning with `priority N;`). Priority numbers may be reused
   across different patterns.
5. **Impossible-guard detection is syntactic.** Literal false, or a
   variable bound to two different integer literals by equality atoms
   joined at the top level with `&&` (`contradictory_equalities`) - no
   evaluation, no SAT.
6. **Safety classification for the MC engine.** `is_safety_formula`:
   any occurrence of Eventually / BoundedEventually / Until makes the
   formula liveness; everything else is safety (D-P4-8).
7. **Semantic errors carry no span.** The validator reports messages
   only (structured JSON uses line/col 0); point spans exist for parse
   errors, where the position is known.

Code: `src/lang/parser.rs::non_boolean_expr`, `src/lang/parser.rs::logic_or`,
`src/lang/parser.rs::relational`, `src/lang/parser.rs::until_formula`,
`src/lang/parser.rs::neg_operand`,
`src/lang/parser.rs::find_eventually_missing_paren`,
`src/lang/parser.rs::keyword`, `src/lang/parser.rs::KEYWORDS`,
`src/lang/parser.rs::int_lit`, `src/lang/validator.rs::validate_module`,
`src/lang/validator.rs::validate_event_pattern`,
`src/lang/validator.rs::check_pattern_group`,
`src/lang/validator.rs::contradictory_equalities`,
`src/lang/validator.rs::is_safety_formula`

Refs: [parsing theory, automata, compiler construction](REFERENCES.md#parsing-automata-compiler-construction)

<a id="dev:algorithms-ir-codegen"></a>
## IR normalization + codegen pipeline

The IR is the single normalized form of a spec: every downstream stage
(codegen, model checking, diagrams, info) consumes a validated `Ir`
document and there is no intermediate on-disk representation between
stages. Normalization means a versioned document with a PINNED wire
format (hand-rolled JSON), a deterministic canonical rendering, and a
spec hash stamped into every generated artifact. Code generation is a
language-agnostic core (`src/codegen/mod.rs`) plus shared planning modules,
rendered by per-language backends registered in a static plugin table.

### L1 - Abstract view

**IR normalization.** The parser (section above) produces an `Ir`
document; `.json` input loads straight into the same type via
`from_json`. The document carries `IR_VERSION`; its wire format is a
pinned byte-level contract (declaration-order keys, internally-tagged
enums with a leading "kind" key), rendered deterministically by the
hand-rolled JSON writer. The canonical rendering of the WHOLE file is
the input to the spec hash - first 16 hex chars of SHA-256
(`spec_hash16`) - which every generated artifact carries in its line-1
header so users can detect spec/toolchain drift in checked-in code.

**Codegen pipeline.** A `Backend` plugin value (name, command
descriptors, one function pointer per command kind) is registered in
the static table `BACKENDS`; the three command kinds are production FSM
source, unit tests, and model checker. The standard dispatch stamps the
spec hash into a shared options bag and generates for the FIRST module
of the file. Language-agnostic planning modules decide WHAT to emit -
FSM variant flattening + representative values (`src/codegen/fsm.rs`),
the static unit-test plan (`src/codegen/test_plan.rs`), model-checker run
concepts and report formats (`src/codegen/mc_concepts.rs`) - and backends render
that data into target syntax. Parity principle: one plan, rendered
identically in Rust and C.

```mermaid
flowchart TD
    IN[".rfs source or .json IR input"] --> IR["validated Ir document - the single normalized form: versioned, pinned wire format, no intermediate on-disk stage"]
    IR --> HASH["canonical whole-file rendering -> spec hash - first 16 hex of SHA-256"]
    HASH --> DISPATCH["standard dispatch: stamp the hash into a shared options bag, generate for the FIRST module of the file"]
    DISPATCH --> KIND{command kind?}
    KIND -->|production FSM source| P1["plan: variant flattening + representative values"]
    KIND -->|unit tests| P2["plan: static unit-test plan - data, never code"]
    KIND -->|model checker| P3["plan: run concepts + report formats"]
    P1 --> RENDER{backend from the static plugin table?}
    P2 --> RENDER
    P3 --> RENDER
    RENDER -->|Rust| RUST["render the plan into Rust source"]
    RENDER -->|C| C["render the plan into C source"]
    RUST --> OUT["artifact with the spec hash in its line-1 header - one plan, rendered identically in both backends"]
    C --> OUT
```

Code: `src/lang/ir.rs::Ir`, `src/lang/ir.rs::IR_VERSION`,
`src/utils/hash.rs::spec_hash16`, `src/codegen/mod.rs::Backend`,
`src/codegen/mod.rs::BACKENDS`, `src/codegen/mod.rs::CodegenCommandKind`

### L2 - Key data structures and invariants

**Versioned document.** `Ir { ir_version, modules }`; the read policy
(D-P6-2) accepts the current version and ALL previous minor versions
(0..=IR_VERSION), rejects higher versions with a pinned error - forward
compatibility belongs to newer toolchains. Breaking schema changes bump
`IR_VERSION`; additive optional fields do not (D10 evolution rule).

**Module as codegen unit.** `Module` holds name, optional version
header, optional on_error fallback, enums, initial state, event/output
constructor groups, vars, transitions (sequential IDs), properties and
assumptions. The CLI generates for the first module; multi-module files
share the file's spec hash.

**Pinned wire format.** Structs serialize keys in DECLARATION order;
`Option` fields render as `null` EXCEPT `Module.version` /
`Module.on_error`, which are omitted when absent (both optional on
read); internally-tagged enums put "kind" FIRST with the snake_case
variant name; unit op variants are bare strings. Integers: unsigned IR
fields render as non-negative JSON numbers, `to_json` FAILS (rather
than clamps) above i64::MAX because the value model is 64-bit signed,
and `from_json` rejects negatives for those fields.

**JSON value model.** `Json` objects are ORDERED key/value vectors -
serialization order is exactly declaration order and the reader rejects
duplicate keys; integers only (no float variant); strict reader (no
trailing garbage, no leading zeros, nesting depth capped at
`MAX_DEPTH`). The same writer is embedded VERBATIM in the generated MC
engines, so toolchain and generated JSON behavior are identical by
construction.

**Spec hash.** `spec_hash16` = first 16 hex chars of hand-rolled
SHA-256 (FIPS 180-4) over the canonical IR JSON text of the whole file;
stable across runs and platforms, sensitive to any spec change.

**Backend plugin + registry.** `Backend` is static data: name,
description, per-command help descriptors, and one function pointer per
command kind (`generate_production` / `generate_unit_tests` /
`generate_model_checker`). `BACKENDS` currently holds the C and Rust
backends; adding a target language means adding a module under
`crate::backends` and appending to the table.

**Shared options bag.** `BackendOptions` carries everything a command
may need: assumption selection, test-run length, no_std, property-
monitor mode, MC mode + limits (max states, nondet, timeout, threads,
SMT bound), counterexample format, protocol-FSM opt-in, and the stamped
spec hash. Backends ignore fields that do not apply to a command.

**Shared planning invariants.** Variant flattening assigns collision-
free names (single-variant group keeps the bare name, otherwise
group_variant, duplicates get numeric suffixes); representative values
are bool -> false, bit<N> -> 0, enum -> first declared variant; the
translatable safety subset is `always(phi)` with phi liveness-free. The
test planner is STATIC: it emits data (cases, expected outcomes,
labels), never code, and records documented fallbacks in notes where a
case cannot be decided statically. MC concepts are shared by all
backends (generated engines embed copies kept in sync): per-step phase
order (forced assumption violation -> unexpected injection -> allowed
random input), the exact-mode status taxonomy (PassComplete / Fail /
UnknownStateLimit with exit codes 0/1/2 and a parity-pinned summary
line), and the counterexample report whose key ORDERING is part of the
byte-parity contract.

Code: `src/lang/ir.rs::Module`, `src/json/json_rw.rs::Json`,
`src/json/json_rw.rs::parse`, `src/utils/hash.rs::sha256_hex`,
`src/codegen/mod.rs::BackendOptions`,
`src/codegen/fsm.rs::build_variants`,
`src/codegen/fsm.rs::representative_values`,
`src/codegen/test_plan.rs::TestPlan`, `src/codegen/mc_concepts.rs::ExactStatus`,
`src/codegen/mc_concepts.rs::McJsonReport`

### L3 - Implementation details (important ones emphasized)

**IR normalization.**

1. **Hand-rolled JSON: four contractual properties (the most important
   IR decision).** No external crate can provide: (a) key-ordering
   guarantee - objects are ordered vectors, so the exact key sequence is
   part of the wire contract and golden tests pin it byte-for-byte;
   (b) always byte-identical text output - rendering depends only on the
   value, never on platform or a dependency update; (c) zero external
   dependencies - consistent with self-contained generated artifacts,
   and the module is embedded verbatim in generated MC engines;
   (d) stable wire format under our control - a dependency upgrade can
   never reshape output or break inputs. Scope limits are documented:
   integers only, strict reader.
2. **Version read policy.** `from_json` accepts 0..=IR_VERSION and
   rejects higher versions with a pinned message; the parser always
   writes the current version. Additive variants and optional fields
   land WITHOUT a version bump (D10 evolution rule): within one version
   the schema only grows, and a document carrying a kind an older reader
   does not know fails with a pinned unknown-kind error rather than a
   version error.
3. **u64 value model.** Unsigned IR fields (u32/u64/usize) render as
   non-negative JSON numbers; `to_json` fails above i64::MAX instead of
   clamping, and `from_json` rejects negatives for those fields - the
   value model is 64-bit signed end to end.
4. **Hand-rolled SHA-256.** FIPS 180-4 implemented without dependencies
   (consistent with the dependency-light stance); NIST test vectors are
   pinned, including the 56-byte padding boundary and a multi-block
   message; `spec_hash16` is a prefix of `sha256_hex`, so it is
   deterministic and content-sensitive by construction.

**Codegen pipeline.**

1. **Parity principle (the most important codegen invariant).** The
   planning modules emit DATA, never code: one test plan / variant table
   / MC concept set is rendered by each backend into its own syntax, and
   cross-backend parity tests enforce byte-identical semantics for the
   same input. Identifier mangling, type mapping, and expression
   lowering stay in the backends.
2. **Static guard evaluation mirrors the backend lowering exactly.**
   The test planner evaluates guards with concrete values using the SAME
   rules as generated code: simultaneous assignment updates (all values
   computed from pre-step variables, like the temporary-next-variable
   lowering), u128-wide bit masks, and width resolution identical to the
   validator's typing. Where a case cannot be decided statically,
   `TestPlan.notes` records the documented fallback instead of guessing.
3. **Deterministic LCG everywhere.** The random-trace test uses an LCG
   with the SAME constants and top-53-bit double mapping as the fuzz
   wire format (fixed seed 12345), precomputed at plan time and
   byte-pinned - so the unit-test random trace and the fuzz input stream
   are mutually reproducible.
4. **Spec-hash stamping.** `CodegenCommandKind::run` renders the
   canonical IR JSON once per invocation, stamps `options.spec_hash`,
   and every artifact (both backends, all commands + fuzz skeletons)
   carries it in line 1; the hash is empty only when a library caller
   renders via `run_module` without stamping.
5. **JSON report key order is contractual.** The exact-mode JSON
   counterexample document has a fixed key sequence (top level: status,
   metrics, [reason, label, step], statistics, [counterexample];
   ce_steps LAST as the trace-length quality metric); both backends'
   generated engines embed a minimal copy of the shared writer and must
   produce byte-identical output - EXCEPT `peak_rss_kb`, which is
   informational (self-reported VmHWM/getrusage) and normalized to 0 in
   cross-backend comparisons, exactly like wall-clock times.
6. **Pinned cross-path error strings.** `--no-std` on a non-production
   command and `--with-protocol-fsm` on the mc command are rejected with
   ONE exact text at both the CLI parser and the backend entry points,
   so tests pin one string for every path; C accepts `--no-std` as a
   documented no-op (plain C is already dependency-free).

Code: `src/lang/ir.rs::to_json`, `src/lang/ir.rs::from_json`,
`src/json/json_rw.rs::MAX_DEPTH`, `src/codegen/mod.rs::run`,
`src/utils/rng.rs::Rng`, `src/codegen/test_plan.rs::RANDOM_TRACE_SEED`,
`src/codegen/mc_concepts.rs::exact_summary_line`,
`src/codegen/mc_concepts.rs::CounterexampleFormat`

Refs: [parsing theory, automata, compiler construction](REFERENCES.md#parsing-automata-compiler-construction)

<a id="dev:algorithms-mc-engine"></a>
## MC engine - exact / liveness / SMT paths

The model-checking subsystem has three engines over one codegen-time plan:
the generated EXACT engine (Rust and C binaries rendered from `McPlan`),
an INDEPENDENT reference checker (`src/mc/ref_mc.rs`, ground truth for
differential testing and the `rfs mc-ref` command), and an optional SMT
BOUNDED path (z3 k-step unrolling). All three report through the shared
status taxonomy and report formats of `src/codegen/mc_concepts.rs` (section above),
so their outputs are directly comparable - byte-for-byte where
deterministic.

### L1 - Abstract view

**Exact.** Breadth-first search over reachable configurations from the
initial configuration, where a configuration is (state, variable values,
monitor persistent states). Transition firing is deterministic first-
match in effective-priority order; every enabled input is tried at every
configuration - seedless exhaustive search, not random. Safety violations
are detected online by monitors while stepping successors; deadlock is a
configuration with no successor at all; liveness properties are checked
AFTER the BFS on the completed graph.

**Liveness.** Properties containing `eventually` / `until` are decomposed
into obligations plus a boolean skeleton, then checked by SCC analysis of
a product graph (position x automaton state); a violation yields a lasso
witness (prefix + one cycle iteration).

**SMT bounded.** k-step unrolling over z3 bitvectors: first-match firing
is encoded as prefix-OR constraints, properties are asserted per live
step. The alive[] liveness gate weakens temporal shifts at trace death (a
`next` body is never checked against a frozen successor - task 3A); an on_error
block routes unmatched inputs through the fallback in the next-state ITE,
keeping the path alive (task 3C); each selected assumption is asserted as a
per-step base constraint (successor pruning, task 3C); enum values encode as
declaration-order indices (task 3D). Sound FAIL within the bound; PASS is
always incomplete ("pass-within-bound"); solver-inconclusive is a distinct
unknown status.

**Reference MC.** A deliberate reimplementation with different data
structures and algorithms (structured configuration keys instead of bit-
packing, its own evaluator / monitor compiler / input enumeration /
SCC), sharing ONLY the report data types and formatting helpers - so it
can confirm or refute the generated engines' verdicts independently.

```mermaid
flowchart TD
    SPEC["validated module + assumption selection"] --> PLAN["McPlan::compute - pure function of module + selection: input abstraction, configuration encoding, traversal spec"]
    PLAN --> WHICH{engine?}
    WHICH -->|SMT bounded| SMT["k-step unrolling over z3 bitvectors: first-match as prefix-OR, properties asserted per live step, alive-gated temporal shifts, on_error fallback, per-step assumption constraints, enum index encoding"]
    SMT --> SMTR{solver verdict?}
    SMTR -->|SAT| BFAIL["sound FAIL within bound k"]
    SMTR -->|UNSAT| BPASS["pass-within-bound - always incomplete"]
    SMTR -->|inconclusive| BUNK["status unknown"]
    WHICH -->|exact - generated engine| BFS["level-synchronous BFS from the initial configuration: config = state + vars + monitor persistent states, deterministic first-match firing, monitors step online"]
    WHICH -->|reference MC - independent reimplementation of the same flow| BFS
    BFS --> OUTCOME{outcome?}
    OUTCOME -->|safety violation| FAIL["FAIL with counterexample - search terminates"]
    OUTCOME -->|no successor at all| DEAD["DEADLOCK"]
    OUTCOME -->|frontier exhausted| LIVQ{liveness properties present?}
    LIVQ -->|yes| SCC["decompose into obligations + boolean skeleton; SCC on the product graph - position x automaton state"]
    LIVQ -->|no| PASS["PASS"]
    SCC --> LVQ{a reachable cycle falsifies the skeleton?}
    LVQ -->|yes| LFAIL["liveness FAIL with lasso witness"]
    LVQ -->|no| PASS
```

Code: `src/mc/plan.rs::McPlan`, `src/mc/ref_mc.rs::run`,
`src/mc/smt_plan.rs::build_smt_spec`, `src/codegen/mc_concepts.rs::ExactStatus`

### L2 - Key data structures and invariants

**The shared plan (D-P4-1).** `McPlan::compute` is a PURE function of the
validated module + assumption selection - no environment reads, no
randomness - computed once in the tool and embedded as constants/tables
in both generated binaries, so the Rust and C engines are identical by
construction. It has three parts:
- **Input abstraction (D-P4-3).** Per event variant, per field: CONCRETE
  (enumerate the full canonical domain) iff the field is referenced by any
  transition guard, output payload expression, variable update expression,
  or property/assumption formula (`input_is` field values count); otherwise
  ABSTRACTED to a single representative value. Value order is canonical:
  bool false < true, bit<N> ascending, enum in declaration order.
- **Configuration encoding (D-P4-2).** config = (state index, packed
  variables, monitor transition states), bit-packed little-endian into
  `total_bytes` - the buffer BOTH engines hash for the visited set, so
  they must pack identically. Only monitor nodes with persistent state
  appear; the sticky failed/trigger flags are deliberately excluded
  (invariant on all live configurations - a safety failure terminates the
  search before enqueue).
- **Traversal spec (D-P4-2).** Canonical input order (events in
  declaration order, fields in declaration order, values ascending) and
  per-state firing order = effective priority (`priority N` descending,
  declaration order for ties) - the same order det mode uses for first-
  match and nondet mode uses to enumerate successors.

**Exact-engine invariants ([SEMANTICS.md](../SEMANTICS.md)).** Level-synchronous BFS with
visited-at-enqueue; a safety failure terminates the search with a
counterexample before enqueue; unexpected inputs terminate that path
(counted as terminations, never successors); assumption-violating
successors are PRUNED and never reported as property violations
(assumptions step first at every sample); deadlock = no successor at all;
liveness is checked only when no safety failure / deadlock was found; a
liveness witness inside a truncated subgraph is SOUND (all its edges are
real).

**Liveness decomposition invariants (D-P4-9).** An obligation is
`eventually p` or `p until q` whose operands are BOOLEAN over atomic
propositions (no temporal operators inside); the skeleton is the top-
level boolean structure with obligations replaced by indices. Uncheckable
shapes (deeper nesting, non-boolean operands, temporal safety parts)
yield codegen diagnostics - never parse errors.

**SMT spec invariants (D-P4-12).** `build_smt_spec` renders a backend-
neutral encoding (`Se`/`Sb`/`Sf` over resolved indices) from the module +
the SAME `McPlan` (reusing its input abstraction): transitions in firing
order (same as exact first-match), concrete fields become free z3
variables per unrolled step, abstracted fields are substituted as their
representative literals. v1 scope is rejected at codegen with shared
errors: no assumptions, no on_error; top-level `always(phi)` /
`eventually(phi)` only with phi boolean over state/vars; bit<N>/bool vars
only; concrete payload fields N <= 64.

**Report invariants.** All paths report through the shared status
taxonomy (exit codes 0/1/2) and the parity-pinned summary line; SMT adds
mode=smt-bounded with statuses pass-within-bound / fail / unknown.

Code: `src/mc/plan.rs::InputAbstraction`,
`src/mc/plan.rs::ConfigEncoding`, `src/mc/plan.rs::TraversalSpec`,
`src/mc/plan.rs::LivenessDecomposition`,
`src/mc/plan.rs::boolean_over_atoms`, `src/mc/ref_mc.rs::RefResult`,
`src/mc/smt_plan.rs::SmtSpec`, `src/codegen/mc_concepts.rs::exact_summary_line`

### L3 - Implementation details (important ones emphasized)

**Exact + reference.**

1. **Independence by construction (the most important reference-MC
   design decision).** `ref_mc` reimplements everything: structured
   configuration-key tuples instead of bit-packing, its own expression
   evaluator and its own online monitor compiler (same documented
   semantics as `src/codegen/monitor.rs`, different code), its own representative-
   input rule (SEMANTICS 9.3, not imported from `src/mc/plan.rs`), and
   iterative Tarjan SCC instead of the generated engine's BFS + stay-edge
   subgraph + Kosaraju construction. It imports only std, the IR types,
   and the shared report data types / formatting helpers - enforced by
   the independence-import-audit test.
2. **Level-synchronous BFS with fine-grained deadline.** Frontier /
   next-frontier iteration; the wall-clock check runs PER CONFIGURATION
   (one level can exceed the budget on its own); the state cap yields
   UnknownStateLimit; parent / depth / adjacency are recorded for EVERY
   success (including edges to already-visited nodes) so the graph is
   complete for liveness analysis.
3. **Monitor stepping order at every sample.** Assumptions FIRST (a
   pruned successor is never reported as a property violation), then
   properties; sample 0 is stepped before the BFS starts (assumption
   violated at the initial configuration -> clean error; property
   violated -> FAIL with the empty trace).
4. **Liveness via product-graph SCC.** A position graph (position 0 =
   initial sample, one position per explored edge - edge-based labeling),
   a mixed-radix automaton state (radix 2 for safety/eventually leaves,
   radix 3 for until leaves), product reachability BFS over (position,
   state) pairs, iterative Tarjan SCC, on-cycle pairs = non-trivial SCC
   members + self-loop singletons; the falsifying limit vector is searched
   in ascending state order - a liveness property is violated iff some
   reachable cycle's limit falsifies the skeleton.
5. **Deadlock carries monitor state.** The result records the persistent
   monitor projection of the deadlocked terminal configuration, because
   the "no surviving successor" judgment depends on assumption-pruning
   state that is not printed in the report - an external verifier needs it
   to re-derive the deadlock verdict.
6. **Counterexample verification.** `verify_counterexample` replays a
   generated engine's JSON counterexample through ref_mc's independent
   evaluators (Ok = a valid execution that genuinely exhibits the claimed
   violation at the claimed step); `step_trace` drives a fixed input
   sequence with first-match firing + on_error fallback (the production-
   parity tests' driver).

**SMT bounded.**

7. **First-match encoded as prefix-OR.** At each unrolled step, fires[t]
   = enabled[t] AND NOT(enabled[0] OR ... OR enabled[t-1]) in firing
   order - the same order the exact engine uses; alive[i+1] = alive[i] AND
   any-fire, so deadlock paths die within the unrolling.
8. **Property encoding.** `always(phi)`: violation = OR over live steps of
   NOT phi(i). `eventually(phi)`: never = AND over live steps of NOT
   (alive AND phi), PLUS a repeated-configuration constraint (some pair of
   equal configurations - a cycle that can be iterated forever), so "never
   within k" becomes a genuine liveness violation; SAT yields the first
   violating step / first repeated pair (the lasso).
9. **PASS is always incomplete.** All checks UNSAT -> "PASS WITHIN BOUND k
   (incomplete - no completeness claim)" with status pass-within-bound
   and exit 0; solver-inconclusive -> status unknown, exit 2. Sound FAIL
   within the bound, clearly labeled.
10. **Parity-critical leaf-variable convention.** Step variables are z3
    CONSTANTS with fixed names (s_<i>, v_<i>_<j>, ev_<i>, fld_<i>_<g>);
    the C builders receive them as pointers, the Rust builders recreate
    them by name - z3 hash-consing returns the SAME node, so both
    backends build structurally identical formulas.

Code: `src/mc/ref_mc_exact.rs::bnode_key`, `src/mc/ref_mc.rs::match_effect`,
`src/mc/ref_mc.rs::mon_step`, `src/mc/ref_mc_exact.rs::liv_analyze`,
`src/mc/ref_mc.rs::verify_counterexample`, `src/mc/ref_mc.rs::step_trace`,
`src/mc/smt_plan.rs::SmtTrans`, `src/mc/smt_emit.rs::emit_rust_spec`,
`src/mc/smt_emit.rs::emit_c_spec`,
`src/codegen/backends/rust/mc.rs::SMT_ENGINE_RUST`

Refs: [model checking, SMT/SAT solving](REFERENCES.md#model-checking-smt-sat-solving)

<a id="dev:algorithms-monitor-compile"></a>
## Monitor compilation (PSL translation)

The monitor compiler (`src/codegen/monitor.rs`) is a language-agnostic PSL-to-monitor
translator: it compiles property/assumption formulas from the Phase 3 subset
into a `MonitorPlan` - a tree of check nodes that every backend renders with
identical semantics (backend parity principle). The plan is the single source
of truth: Rust and C codegen render the same tree, so both backends step
monitors identically on the same input sequence. Compilation runs at codegen
time; the resulting plan is baked into every generated artifact (production
FSM, MC engine state layout, test harness), so all of them agree by
construction. Semantics are pinned by D-P3-3 ([DECISIONS.md](DECISIONS.md)): samples carry
post-step values, sample 0 is the initial configuration, and an obligation's
violation is confirmed at its deadline sample. Formulas outside the R1-R4
monitor subset still parse and validate; codegen in every backend emits the
identical "outside the monitor subset; skipped" warning and generates no
monitor for them.

### L1 - Abstract view

**Compile.** `compile_formula` wraps one recursive pass, `compile_check`, over
the formula structure with two threading parameters: an anchor range (the
samples at which the check applies) and an `in_temporal` flag (whether a
temporal ancestor exists). Temporal-operator-free subformulas are lowered by
`compile_signal` into per-sample boolean signals. The result is a
`MonitorPlan { label, is_assumption, root }`; compilation failure (`Err`)
means the formula is outside the monitor subset - no monitor is generated and
every backend warns with identical text.

**Node tree.** Five node kinds cover the whole subset: `RangeCheck` (a
per-sample expression that must hold at every sample in an anchor range),
`DelayedCheck` (a one-sample delay register implementing `p -> next q`),
`Obligation` (a bounded-eventually countdown with a pending model), and the
boolean connectives `And` / `Or`. Every node carries a sticky `failed` flag;
the property is violated when the root fails, and the first failing sample
wins.

**Reference interpreter.** `ReferenceMonitor` steps a compiled plan sample by
sample with the exact algorithm the backends render - the same pending model,
the same deadline confirmation - so tests and differential suites pin the same
observable behavior (violation sample + trigger step) as generated code.

```mermaid
flowchart TD
    F["property or assumption formula"] --> CF["compile_formula - the R1-R4 subset gate"]
    CF --> SUB{inside the monitor subset?}
    SUB -->|no| SKIP["Err: no monitor generated; identical skip warning in every backend"]
    SUB -->|yes| CC["compile_check recursion - anchor range + in_temporal threaded down; temporal-operator-free parts lowered by compile_signal to per-sample signals"]
    CC --> PLAN["MonitorPlan tree: RangeCheck / DelayedCheck / Obligation / And / Or - sticky failed flag per node, root failure = property violation"]
    PLAN --> RENDER["every backend renders the same tree identically: production FSM, MC state layout, test harness"]
    RENDER --> STEP["step per sample with the D-P3-3 algorithm; first failing sample wins"]
```

Code: `src/codegen/monitor.rs::compile_formula`, `src/codegen/monitor.rs::MonitorPlan`,
`src/codegen/monitor.rs::MonNode`, `src/codegen/monitor.rs::ReferenceMonitor`

### L2 - Key data structures and invariants

**Per-sample signals (`SignalExpr` / `SignalAtom`).** A signal is a
temporal-operator-free subformula: atoms are a boolean RFS expression over
variables and the post-step state (`VarExpr`), an input pattern just taken
(`InputIs`), an output pattern emitted (`OutputHas`), or the constant `true`
(trigger of bare obligations); combined with `Not` / `And` / `Or`.
`compile_signal` returns `Option`, not `Result`: `None` when a temporal
operator is present, and callers decide whether that is an error (the R1-R4
messages) or a different shape. The public wrapper `formula_to_signal` is what
the Phase 4 liveness engine and the test planner use to render obligation
bodies / safety leaves as per-sample evaluators.

**Anchor ranges (`AnchorRange`).** A check applies at samples `[from, to]`
with `to = None` unbounded; `all()` is the top-level range `[0, inf)`,
`shifted()` adds one (the effect of `next`). Invariant: a bare signal compiles
to a `RangeCheck` over the FULL range - an invariant, not a one-shot. Sample 0
has no input/outputs, so a one-shot reading would make I/O atoms vacuously
false and assumptions like `assume a : input_is(Tick)` would prune every
trace.

**Node invariants (`MonNode`).**
- `DelayedCheck { antecedent, consequent, range }`: `antecedent(i) ->
  consequent(i + 1)` for every anchor i; checked at sample s = i + 1 with a
  one-sample delay register holding the antecedent evaluated at s - 1. The
  register starts false, so the first checkable sample is vacuous (D-P3-3).
  Stateless apart from the register; no trigger step.
- `RangeCheck { expr, range }`: stateless - evaluated against the current
  sample index on every step; violation at the first failing sample inside the
  range.
- `Obligation { bound, trigger, body, range }`: for every anchor i in `range`
  where `trigger(i)` holds, `body` must hold at some j with i <= j <= i +
  bound - 1 (bound >= 1); for bound == 0 the body must hold at i itself. State
  is the D-P3-3 pending model (`pending`, `remaining`, sticky
  `trigger_step`); a re-trigger while pending is ignored - safe because the
  pending obligation has the earliest deadline and the monitor stops at the
  first confirmed violation.
- `And`: fails when ANY child has failed; `Or`: fails when ALL children have
  failed (each child's failure is witnessed at a definite sample, so the
  conjunction of failures is confirmed when the last child fails).

**D-P3-3 semantics invariants.** Samples carry post-step values; sample 0 is
the initial configuration (`input_is` / `output_has` are false there). An
obligation triggered at sample i with bound N requires its body to hold at
some j in [i, i + N - 1]; the violation is CONFIRMED at the deadline sample
i + N - 1 (the countdown reaches 0) - not one sample past.
`bounded_eventually[0]` means "the body must hold at the trigger sample
itself" (violation confirmed at the trigger sample). `always[N] p`: p must
hold at samples 0..N-1. `next p`: p must hold one sample later, vacuous when
the trace ends.

**Monitor-compilability restrictions (R1-R4).** Enforced by
`compile_formula`; formulas outside still parse and validate, but every
backend emits the identical skip warning (`property '<name>' is outside the
monitor subset; skipped` / `assume '<name>' ...`) and generates no monitor:
- **R1:** no `bounded_eventually` under negation (directly or indirectly) -
  it would be unbounded liveness.
- **R2:** a `bounded_eventually[N] b` node requires `b` temporal-operator-free
  and may appear (a) at top level, or (b) inside an `always` / `always[N]`
  body - except under another `bounded_eventually` and not under `next`; its
  trigger is the implication antecedent when it is directly the consequent of
  `->`, else the constant `true`.
- **R3:** `always[N]` only at top level or under boolean connectives - never
  under another temporal operator.
- **R4:** `next` requires a temporal-operator-free body.

Liveness operators (`eventually` / `until`, D-P4-8) are outside the subset
entirely: they need unbounded future analysis that a per-sample monitor cannot
express (MC-only).

**Reference-interpreter invariants.** `MonState` mirrors what backends
generate, node for node. `step_node` returns the node's CURRENT-SAMPLE failure
status ("now failing"): a per-sample check fails while its expression holds
false; an obligation fails only once its deadline has been confirmed
(terminal); And/Or combine their children's current statuses. The sticky
`failed` flag is set when `now` is true and stays set - it is what the root
reports as the property violation. Using per-sample (not sticky) child status
for Or/And composition is essential: disjuncts may fail at different samples
and recover, so a disjunction fails only while ALL of its children fail at the
SAME sample.

Code: `src/codegen/monitor.rs::SignalExpr`, `src/codegen/monitor.rs::SignalAtom`,
`src/codegen/monitor.rs::AnchorRange`, `src/codegen/monitor.rs::MonNode`,
`src/codegen/monitor.rs::compile_check`, `src/codegen/monitor.rs::compile_signal`,
`src/codegen/monitor.rs::formula_to_signal`, `src/codegen/monitor.rs::MonState`

### L3 - Implementation details (important ones emphasized)

1. **The pending model is the most important semantic detail.** The exact
   algorithm both backends render (sample s, trigger signal a, body signal b,
   bound N >= 1):

   ```text
   a = in_range(s) && eval(trigger at s)
   b = eval(body at s)
   if not pending and a:      pending = true; remaining = N; trigger_step = s
   if pending:
       if b:                  pending = false
       else:                  remaining -= 1
                               if remaining == 0: VIOLATION confirmed at sample s
   ```

   The violation is confirmed at the deadline sample i + N - 1 (D-P3-3), not
   one past - tighter counterexamples, matching the countdown. `bound == 0` is
   special-cased: the body must hold at the trigger sample itself, violation
   confirmed there. A re-trigger while pending is ignored (the pending
   obligation has the earliest deadline; the monitor stops at the first
   confirmed violation). Pinned by the fin_ack tests: violation at the exact
   deadline, same-step satisfaction, deadline-sample satisfaction, and
   one-past-deadline is a violation.
2. **Per-sample vs sticky composition (essential for Or/And).** `step_node`
   returns current-sample status; And fails when any child is now failing, Or
   fails only when ALL children are now failing at the same sample. Disjuncts
   may fail at different samples and recover - using sticky child flags would
   falsely report a violation (pinned by
   `disjunction_of_invariants_children_fail_at_different_samples`: `fin || ack`
   with each failing on alternating samples never violates).
3. **Self-anchoring of bounded constructs (the R2/R3 interplay).** A top-level
   bare `be[N]` or a top-level implication with a `be[N]` consequent is
   ONE-SHOT: the anchor range is `{0}` only - `p(0)` starts the countdown and
   `p(i)` for i > 0 never triggers it. Under `always` / `always[N]` the anchors
   are that operator's range (all samples / `0..=N-1`) - the recurring reactive
   "whenever p, then f within N" form. The `in_temporal` flag threaded through
   `compile_check` drives this choice.
4. **The delay register for `p -> next q`.** A one-sample delay register holds
   the antecedent evaluated at s - 1; checked at the shifted range (s >= 1).
   The register starts false, so no check fires before the first antecedent
   evaluation (vacuous at sample 0). Stateless apart from the register; no
   trigger step.
5. **Signal-level implication desugaring.** `l -> r` with both sides
   temporal-operator-free compiles to a `RangeCheck` of `!l || r` - a
   per-sample check, NOT a `DelayedCheck`. Only `p -> next q` and
   `p -> be[N] b` get dedicated node kinds.
6. **`compile_signal` returns Option, not Result.** `None` when a temporal
   operator is present; callers decide whether that is an error (the R1-R4
   messages) or a different shape. The public wrapper `formula_to_signal` is
   what the Phase 4 liveness engine and the test planner use to render
   obligation bodies / safety leaves as per-sample evaluators.
7. **The reference interpreter pins generated code.**
   `ReferenceMonitor::step` returns true when the failure is NEWLY confirmed at
   this sample; `trigger_step` is propagated via `min_trigger_at` (the earliest
   trigger step among the currently failing children, -1 for a pure per-sample
   check failure). Used by the monitor-compiler tests and the differential
   suites to pin the same observable behavior (violation sample + trigger step)
   as generated code.
8. **Out-of-subset handling is uniform.** `compile_formula` returns
   `Err(msg)`; the backends emit the identical warning text and generate no
   monitor, and `src/mc/plan.rs::monitor_layouts` skips them in the MC state
   layout (no monitor, no state). The `info` command reports the same R1-R4
   status (`monitored` / `skipped: <reason>`) so it never disagrees with
   generated code. Liveness operators are a separate rejection (D-P4-8) -
   MC-only, not monitorable.

Code: `src/codegen/monitor.rs::step_node`, `src/codegen/monitor.rs::min_trigger_at`,
`src/codegen/backends/rust/fsm.rs::emit_monitors`,
`src/codegen/backends/c/fsm.rs::emit_monitors`, `src/mc/plan.rs::monitor_layouts`

Refs: [model checking, SMT/SAT solving](REFERENCES.md#model-checking-smt-sat-solving)

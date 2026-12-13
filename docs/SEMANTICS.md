# RFS Formal Semantics

Normative semantics of the RFS v1 language surface as implemented by the
toolchain. This document is the reference that Phase 6 tasks implement and test
against: the brute-force reference model checker (`src/mc/ref_mc.rs`, task 3.2) and
the independent evaluators (tasks 4.4/4.5) are coded directly from it, so any
document/implementation mismatch surfaces as a test failure.

Where the implementation is ambiguous, this document states the IMPLEMENTED
behavior and flags it in a footnote. Source pointers at the end of sections are
for verification, not reading - the document is self-contained.

---

## 1. Notation and scope

**Scope.** The semantics apply to ONE RFS module. A source file may contain
several modules; every codegen command (`production`, `test`, `mc` of both
backends) runs on the FIRST module of the file, and multi-module files are
otherwise rejected by validation when items conflict across modules.

**Machine.** An RFS module describes a finite input/output transition system

```text
M = (Q, Sigma, V, q0, delta, Lambda)
```

- `Q` - the finite set of control states (variants of the `State` enum);
- `Sigma` - the finite set of input events (flattened constructors with finite
  payload fields);
- `V` - the finite set of variable valuations;
- `q0 in Q` - the initial state;
- `delta` - the guarded transition relation (section 3);
- `Lambda` - the finite set of output actions.

**Notation.**

| Symbol | Meaning |
|---|---|
| `c = (q, v, m)` | a configuration: control state `q`, variable valuation `v`, monitor transition state `m` (section 9.2) |
| `pi = c0 -> c1 -> ...` | a run (path); `ck` is reached by step `k` from `c(k-1)` |
| sample `s` | the per-position record the property layer evaluates (section 4); position 0 of `pi` is sample 0, position `k >= 1` is the sample of step `k` |
| `v[x]` / `v'` | value of variable `x` in valuation `v`; valuation after a step |

**Value convention.** A `bit<N>` value is an unsigned N-bit vector; every
arithmetic result is taken mod 2^N. The Rust backend computes in a u128
intermediate and masks; the C backend relies on fixed-width wrapping plus a
mask - identical results for all defined cases, with one flagged latent
divergence in generated C (footnote [^c-ub] in section 2.2). Booleans are
`false < true`. Enum values order by declaration where an order is needed
(section 9.4).

---

## 2. Automaton model

### 2.1 Module structure

A module contains, in any order: enum declarations, one `initial` state,
event groups, output groups, variable declarations, transitions, `prop`
formulas, `assume` formulas, and at most one `on_error` block. The module header
may carry an optional version string:

```rfs
module name version "1.0.0" { ... }
```

The version is a quoted string (no escapes, no whitespace) stored in the IR
(`Module.version`) and emitted as `SPEC_VERSION` (Rust) / `#define
RFS_SPEC_VERSION` (C). It is METADATA: it has no effect on any semantics
below. The parser accepts any such string; format validation of the v1.0
header (`^\d+\.\d+(\.\d+)?$`) is added by Phase 6 task 2 (decision D-P6-1) -
until then, specs without a header are legacy v0.x and behave identically.

### 2.2 Types and values

| Type | Values |
|---|---|
| `bool` | `false`, `true` |
| `bit<N>` | unsigned integers `0 ..= 2^N - 1` |
| `EnumName` | the enum's declared variants, in declaration order |

The expression language is pure and total. Operators and their semantics (all
results of a bitvector operation are reduced mod 2^w of the result width):

| Operator | Semantics |
|---|---|
| `+`, `-`, `*` | wrapping arithmetic mod 2^w |
| `<<`, `>>` | logical shift; if the shift amount `>= w` the result is `0`; `>>` never sign-extends (values are unsigned) [^c-ub] |
| `~`, unary `-` | bitwise complement / two's complement within width w (`-x = 0 - x mod 2^w`) |
| `&`, `\|`, `^` | bitwise; on `bool` operands `&`/`\|` act as logical connectives |
| `==`, `!=` | equality over the full value (enums by variant identity) |
| `<`, `<=`, `>`, `>=` | unsigned comparison of the full values |
| `!` | boolean negation |
| `&&`, `\|\|` | boolean connectives, short-circuit in generated code; truth-functional for model checking |

There is NO division. Typing follows explicit, no-implicit-conversion rules
(task 3L): (R1) constant expressions - integer literals combined with
arithmetic/bitwise operators and unary minus - are FULL-PRECISION integer
literals, folded at compile time with signed i128 intermediates by the shared
stage `src/lang/fold.rs`; overflow is an error, never a silent wrap. (R2) every
arithmetic and bitwise operator requires EQUAL operand widths; a constant
meeting a `bit<N>` operand is checked against that width (rule R4), and two
constants form a full-precision constant. (R3) shifts are the sole width
exception: the result takes the shifted VALUE's width, except a constant value
shifted by a VARIABLE amount, which takes the shift amount's width; the right
operand must be a bitvector or integer literal. (R4) constant-to-bitvector
conversion: a positive constant that does not fit `bit<N>` is an ERROR unless
explicitly cast; a negative constant whose two's-complement form fits
(`abs(C) <= 2^(N-1)`) is a WARNING ("implicit conversion of negative constant
to unsigned bit-vector") with the value being the two's-complement encoding; a
negative constant that does not fit is an ERROR unless explicitly cast. (R5)
the explicit conversion `bit<N>(expr)` - tightest binding, zero-extension or
high-bit truncation, operand must be a bitvector (a constant expression is
legal - the cast IS the explicit conversion; for any constant C, `bit<N>(C)` =
C mod 2^N) - is the ONLY explicitness mechanism and suppresses R4 diagnostics.
Bitwise operations on negative constants use the unsigned two's-complement
representation of the constant (full precision). Comparisons require identical
types or a constant against a vector (rule R4 applies); logical operators
require boolean operands. (R6) assignment values: the value expression's type
must be IDENTICAL to the target variable's declared type - `bit<N>` with equal
N, the same enum type, or bool; a constant-expression value is checked by rule
R4 against that width. A width change is possible ONLY through the explicit
`bit<N>(...)` cast (R5) - an uncast mismatched assignment is a validation error
naming the cast escape (task 6A: before this rule, a bare path value skipped
every typing site, so `set y = x` with `x: bit<3>` and `y: bit<2>` validated,
and the engines disagreed - ref_mc and production stored the unmasked value,
the generated MC engines masked it, and SMT-bounded panicked). Guard, formula
expression atoms, and assignment values must type-check as shown above.

[^c-ub]: Historical divergence, RESOLVED by Phase 6 task 2a (found in the
    Phase 6 task 1 cross-check pass). The RUST backend implements the table
    exactly: shifts are guarded (`amount >= width -> 0`), arithmetic uses u128
    intermediates with wrapping ops + mask. The GENERATED C code previously
    rendered `((l) op (r)) & mask` relying on C integer promotion, which is
    well-defined only while the intermediate stays in range: (a) a shift by a
    VARIABLE amount >= the promoted left-operand width (>= 32 for
    `bit<8..32>` left operands, >= 64 for `bit<64>`) was undefined behavior in
    C - Rust defines it as `0`; (b) multiplying two `bit<16>` values whose
    product exceeds INT_MAX was signed overflow (undefined behavior) in C. No
    valid example or test exercised either case at the time (all variable
    shift amounts were `bit<2>`; no example used `*`), so all existing parity
    pins held - but the divergence was reachable from a spec such as
    `set w = w << k;` with `k: bit<8>`. Task 2a fixed the C lowering:
    shifts render uint64-wide operands with a runtime `amount >= width -> 0`
    guard (one uniform form for literal and variable amounts), multiplication
    computes in a uint64_t-wide intermediate, and
    `examples/valid/50_wide_ops.rfs` + `tests/wide_ops_parity_test.rs` pin the
    boundary behavior cross-backend (see `src/codegen/backends/C.md` section 4).
    Generated C is now well-defined for all inputs.

### 2.3 Events and outputs

Events and outputs are declared in groups; each group has named constructor
variants with finite payload fields of the types above:

```rfs
event Recv(Syn)
event Recv(Ack(ack_seq: bit<4>))
output Reply(Ok(code: bit<8>))
```

For code generation and model checking, groups are FLATTENED into one variant
list (inputs and outputs separately, declaration order): a single-variant group
whose variant name equals the group name keeps the bare name (`event Tick` ->
input `Tick`); otherwise the base name is `group_variant`; colliding names get
numeric suffixes (`Name`, `Name2`, ...). Every input alphabet element used by
the model checker and every production `Input::`/`Output::` enum variant is one
flattened constructor.

### 2.4 Variables and the initial configuration

```rfs
var seq: bit<4> init 0
var mode: Mode init Mode::Normal
var enabled: bool init false
```

Each variable has a type (`bool`, `bit<N>`, enum) and an initializer expression.
The initial configuration `c0` is `(q0, v0, m0)` where `v0[x]` is the value of
x's initializer and `m0` is the monitors' initial state (section 9.2).

Initializer expressions are CONSTANT EXPRESSIONS (or enum paths / boolean
literals): both MC modes evaluate them with NO variables bound, so an
initializer that references another variable is rejected by BOTH engines at
entry with the identical message "not a constant expression" - there is no
cross-variable evaluation order to define. A constant-expression initializer is
folded at full precision (rule R1) and must fit the var's declared width under
rule R4: an out-of-range init is a validation error in both modes, before any
engine runs. Codegen renders initializers as a struct literal over the folded
constants; this document treats `v0` as well-defined for every spec that
passes validation AND both engines' constant-init check.

---

## 3. Transition relation

### 3.1 Transition structure and pattern matching

```rfs
transition S on EventPattern where Guard {
  next T;
  emit OutputExpr;      # zero or more
  set var = expr;       # zero or more, distinct vars
  priority N;           # optional
}
```

- `S`, `T` are `State` variants; exactly one `next` is required. This is a
  deliberate design choice, not an omission: NO implicit or invisible transition
  exists - a transition that stays in its own state is written explicitly as
  `next <same-state>`, and a body with no `next` is ill-formed. Rationale:
  implicit behaviour routinely leads to subtle errors, so the language keeps
  every transition explicit and visible even at the cost of some extra code.
- The event pattern selects a variant of an event group and constrains its
  payload fields. Field patterns: `_` (wildcard), `name` (bind the field to
  `name`), an integer/boolean literal, or `Enum::Variant`; a named pattern
  match `name: <pattern>` binds while constraining. A BARE group pattern
  (`on Recv`) matches every variant of the group. Anonymous enum-variant field
  patterns are NOT supported (`on E(Mode::Normal)` is rejected; the named form
  `on E(x: Mode::Normal)` is supported).
- The guard is a boolean expression, optional (absent guard = `true`).
- A transition matches an input iff its pattern matches AND its guard evaluates
  to true.

### 3.2 Guard and action evaluation environment

Guards, emit arguments, and assignment values are evaluated in an environment
containing: the CURRENT control state (`state`), the OLD variable values,
and the pattern bindings of the matched input. All right-hand sides read OLD
values - see 3.3.

### 3.3 Actions and simultaneous updates

When a transition fires on input `e` from configuration `(q, v)`, it produces
next state `T`, outputs (the emitted output expressions, in declaration order),
and a new valuation `v'`. Variable updates are SIMULTANEOUS: every assignment
right-hand side is evaluated against the OLD valuation `v` (generated code uses
temporary locals in both backends), then all assignments are applied together.
There is no sequential dependency between assignments in one transition, and a
transition may not assign the same variable twice (parse error). Each
assignment's value must type-check as IDENTICAL to the target variable's
declared type (rule R6, section 2.2) - no implicit conversion.

The step relation is:

```text
(q, e, v) -->* (T, v', O)
```

where `O` is the output list; `*` marks that several transitions may be enabled
at once (resolved per mode, section 3.5).

### 3.4 Priorities and firing order

Within one state, transitions are ordered by EFFECTIVE priority: `priority N`
descending, default 0 for unmarked transitions; ties keep declaration order
(stable sort). This is the FIRING ORDER of the generated FSM and of the model
checker's successor enumeration. Cross-state ordering is irrelevant (only the
active state can match).

Validator constraints on overlapping transitions (same state):

| Situation | Severity |
|---|---|
| identical pattern + identical guard (both absent or structurally equal) | error: duplicate transition (the second is unreachable) |
| identical pattern + two different explicit priorities | allowed (deterministic order pinned) |
| identical pattern + duplicate explicit priority value | error: duplicate priority |
| identical pattern, no priorities on either, guards differing or one missing | warning: the pair "share[s] an event pattern with different guards and no priorities; first match wins in source order" - pin intent with distinct `priority N;` |

Priorities need only be unique per (state, pattern); numbers may be reused
across different patterns in the same state. Guards are compared structurally -
overlapping guards like `x < 5` / `x >= 3` produce the warning even if some
inputs are disjoint.

### 3.5 Deterministic vs nondeterministic modes

- **Deterministic mode (production, default MC):** for each input, at most one
  transition fires - the FIRST matching transition in firing order. Generated
  production code is a `match`/if-chain in exactly this order, so production
  behavior is deterministic by construction. A spec is "deterministic" in the
  strong sense (at most one enabled transition per input) when no two
  transitions of the same state with overlapping patterns can both be enabled;
  priorities make the OBSERVED behavior deterministic even when several are.
- **Nondeterministic MC mode (`--nondet`):** every enabled transition is a
  separate successor of the configuration (all matches, in firing order). This
  explores scheduler/environment choices that deterministic mode hides; it is
  used to check properties against ALL possible resolutions of overlapping
  guards. See section 6.8 for the fairness policy that applies here.

### 3.6 `on_error` fallback

```rfs
on_error {
  next Safe;
  emit Alert(Code(9));   # optional emits
}
```

At most one per module; `next` is mandatory. When NO transition matches an
input in the current state, `on_error` executes INSTEAD of reporting an
unexpected event: it moves to its declared state and emits its outputs. It has
no pattern bindings and cannot assign variables - all variable values carry
over unchanged. It fires from ANY state. In model checking it is just a final
fallback arm (section 9.5); without `on_error`, an unmatched input is an
unexpected event (section 8).

### 3.7 `Tick` and timers

There is NO special-casing of `Tick` in the semantics: `Tick` is an ordinary
unit event variant, enumerated by the model checker like any other input, and
matched by production code like any other input. Timeouts are modeled by
declaring a timer variable and decrementing it (or resetting it) on `Tick`
transitions; "time passing" in a model-checking run is exactly the sequence of
`Tick` inputs the environment chooses.

---

## 4. Property sampling

A run is observed as a SEQUENCE OF SAMPLES. Position 0 is the initial
configuration:

```text
sample 0:  state = q0, vars = v0, input = NONE, outputs = []
```

For each step `k >= 1`, sample `k` records the transition just taken:

```text
sample k:  input      = the input consumed by step k
           outputs    = the outputs emitted by step k (declaration order)
           from_state = state before the step
           to_state   = state after the step
           vars       = the POST-step variable valuation
```

Consequences, which every operator below relies on:

- Atomic propositions (expression atoms) are evaluated at POST-STEP values:
  `state` is the target state of the step, variables are the new values.
- `input_is(...)` / `output_has(...)` refer to the TRANSITION JUST TAKEN. At
  sample 0 there is no input and no output, so both atoms are FALSE there.
- Monitors are stepped at sample 0 (when the machine is constructed) and after
  every successful step; a property can therefore already be violated at
  sample 0 (e.g. an invariant on the initial state).
- The same configuration reached via different inputs carries DIFFERENT labels
  for `input_is`/`output_has` atoms - labels are edge-based, not purely
  configuration-based (section 6.5).

---

## 5. PSL operator semantics

Formulas are built from atoms with boolean connectives and temporal operators.
This section defines the MONITORABLE subset: its meaning over a (finite or
infinite) sample sequence, as evaluated by the online monitors that every
backend generates from the shared `MonitorPlan`. The unbounded liveness
operators (`eventually`, `until`) are NOT monitorable; their path semantics are
given in section 6.

### 5.1 Atoms (per-sample signals)

| Atom | True at sample s iff |
|---|---|
| `<boolean expression>` | the expression evaluates to true on sample s's post-step values (`state` = target state, `vars` = new valuation; at s=0 the initial configuration) |
| `input_is(EventPattern)` | the input consumed at sample s matches the pattern (false at s=0). Pattern matching is as in 3.1, but a named field BINDS its payload value into the formula body's scope - evaluation-order dominance: a use is legal only where every left-to-right short-circuit path reaching it has already matched the binding atom; `_` binds nothing. A bound name is referenceable at LATER samples inside temporal-operator bodies (`next`, `always`, `always[N]`, `bounded_eventually[N]`, `eventually`, `until`) that the establishing atom DOMINATES (outside-in flow, Phase 18 task 8B): the use refers to the TRIGGER-TIME capture - the value at the sample where the atom matched, not any value at the use's sample. A bind introduced INSIDE a temporal body never escapes it (inside-out barrier) |
| `output_has(OutputPattern)` | AT LEAST ONE of the outputs emitted at sample s matches the pattern (false at s=0). A named field CONSTRAINS an already-bound name (type identity by name); a not-yet-bound name CAPTURES the field value of the FIRST output in the sample's emission order that matches the pattern (Phase 18 task 8B - the atom's truth condition is unchanged by the capture: `output_has(P(x))` holds exactly when `output_has(P(_))` does). Captures are referenceable at later samples under the same outside-in rule as `input_is` binds |

### 5.2 Boolean connectives

`! f`, `f && g`, `f || g`, `f -> g` are truth-functional over the per-sample
values of their operands, with `f -> g` = `(!f) || g`. Formula-level `&&`/`||`
are distinct from the expression ladder: an operand that is not a keyword atom
or parenthesized formula falls through to the NON-BOOLEAN expression level.
Known precedence corner case (implemented): `a || b -> c` parses as
`a || (b -> c)`; parenthesize implications for clarity.

Composition rule for compound monitors: a conjunction fails when ANY child is
failing at the current sample; a disjunction fails only while ALL children are
failing AT THE SAME SAMPLE. Children may fail and recover on different samples,
so per-sample (not sticky) child status is what composes - `p || q` is NOT
violated by `p` failing at sample 0 and `q` failing at sample 1.

### 5.3 `next`

`next (f)` requires the signal-level formula `f` to hold one sample later:

- top-level `next (f)`: `f` must hold at every sample s >= 1; sample 0 is
  vacuous (a trace with only the initial sample never violates it).
- `p -> next q` (p, q signals): for every check sample s >= 1, `p(s-1) ->
  q(s)` - a one-sample delay register holds the antecedent; the register starts
  false, so no check fires before the first antecedent evaluation. Under a
  temporal operator with anchor range R (e.g. `always[N]`), checks occur at
  samples in R+1.
- `next` requires a temporal-operator-free body (restriction R4).

### 5.4 `always` and `always[N]`

- `always (f)`: `f` must hold at EVERY sample from 0 onward (unbounded range).
- `always[N] (f)` with N >= 1: `f` must hold at samples `0 ..= N-1`; no check
  occurs after sample N-1. `always[0]` is a validation error.
- `always[N]` is allowed only at top level or under boolean connectives - never
  under another temporal operator (restriction R3).

### 5.5 `bounded_eventually[N]`

`bounded_eventually[N] (f)` is an OBLIGATION with a countdown, where `f` must
be temporal-operator-free:

- **Top level** (not under a temporal operator): the obligation is pending from
  sample 0: `f` must hold at some sample j in `[0, N-1]`; if it never does, the
  violation is CONFIRMED at sample N-1 (the deadline). For N = 0 the body must
  hold at sample 0 itself (violation confirmed at sample 0).
- **As the consequent of an implication** `p -> bounded_eventually[N] (f)`
  (N >= 1): for every anchor sample i in the enclosing range where `p(i)`
  holds, `f` must hold at some j in `[i, i+N-1]`; the violation is confirmed at
  sample i+N-1 if the body never held. A re-trigger while an obligation is
  pending is IGNORED (the pending obligation has the earliest deadline; the
  monitor stops at the first confirmed violation). At TOP LEVEL (no enclosing
temporal operator) the anchor range is `{0}` only: the implication is
ONE-SHOT - `p(0)` starts the countdown and `p(i)` for i > 0 never triggers it.
- **Inside `always`/`always[N]` bodies:** same trigger model, with anchors in
  that operator's range (all samples for `always`, samples `0..=N-1` for
  `always[N]`) - this is the reactive "whenever p, then f within N" form.
- **Persistent consequents** `p -> always (f)` (and `p -> always[N] (f)`) are
  ONE-SHOT at top level exactly like bounded-eventually consequents: the anchor
  range is `{0}` only - `p(0)` activates a carried check of `f` at every later
  sample until trace end or failure, and `p(i)` for i > 0 never activates it.
  Wrapped in `always (...)` the same implication becomes REACTIVE (a fresh
  carried check starts at every sample where `p` holds) - the monitor state
  retains the trigger-time captures until the check fails or the trace ends,
  the most demanding carried-state shape.
- The obligation must not be negated (R1) and may not appear under another
  `bounded_eventually` or under `next` (R2).

**Trigger-time capture in obligations (Phase 18 task 8B).** When the trigger or
the body names bound fields, each trigger at sample i snapshots the binding
environment - the values captured by dominating establishers AT SAMPLE i - and
the body at a later sample j evaluates against that SNAPSHOT, not j's fresh
environment. One snapshot per pending obligation (per-trigger capture): under
`always`, every firing sample starts a fresh obligation carrying its own
values. A `bounded_eventually[0]` body is same-sample as the trigger - no
carried state, exactly the task 5B same-sample case.

**Obligation stepping algorithm** (the exact model both backends render; sample
s, trigger signal a, body signal b, bound N >= 1):

```text
a = in_range(s) && eval(trigger at s)
b = eval(body at s)
if not pending and a:      pending = true; remaining = N; trigger_step = s
if pending:
    if b:                  pending = false
    else:                  remaining -= 1
                           if remaining == 0: VIOLATION confirmed at sample s
```

Worked example (N = 3, trigger at i, body never holds): s=i remaining 3->2,
s=i+1 remaining 2->1, s=i+2 remaining 1->0 - violation confirmed at i+2; if the
body holds at any of i..i+2 the obligation clears.

**Monitor-compilability restrictions (R1-R4).** Formulas outside R1-R4 still
parse and validate, but codegen in EVERY backend emits the identical warning
(`property '<name>' is outside the monitor subset; skipped` / `assume '<name>'
is outside the monitor subset; skipped`) and generates no monitor for that
label:

- **R1:** no `bounded_eventually` under negation (directly or indirectly).
- **R2:** a `bounded_eventually[N] b` node requires `b` temporal-operator-free
  and may appear (a) at top level, or (b) inside an `always`/`always[N]` body -
  except under another `bounded_eventually` and not under `next`; its trigger
  is the implication antecedent when it is directly the consequent of `->`,
  else the constant `true`.
- **R3:** `always[N]` only at top level or under boolean connectives - never
  under `next`, `always`, `always[N]`, or `bounded_eventually`.
- **R4:** `next` allowed anywhere safety is allowed, except inside a
  bounded-eventually body (see R2).

### 5.6 `value_at(time, expr)` - sample-designated evaluation

`value_at(time, expr)` evaluates the EXPRESSION `expr` at a designated sample
relative to the current check sample, instead of at the current sample's
post-step valuation (5.1). It is an expression operator: it has `expr`'s type
(bool, bit<N>, enum) and may appear anywhere an expression may - inside atoms,
formula bodies, comparisons, arithmetic. It is a FORMULA-language operator and
is rejected in transition guards, assignments, initializers, and emit arguments
(those evaluate at the post-step valuation by construction).

| `time` | `expr` is evaluated at | status |
|---|---|---|
| `now` | the current sample's post-step valuation - identical to bare `expr` (a symmetry no-op; desugars away) | implemented |
| `prev` | the PREVIOUS sample's post-step valuation (= the current sample's pre-step valuation) | implemented |
| `trigger` | the enclosing obligation's TRIGGER SAMPLE - the sample where the antecedent held (definition below) | implemented (task 8D) |
| `trigger_prev` | the sample BEFORE the trigger sample | implemented (task 8D) |

**The trigger sample (task 8D).** A trigger sample exists exactly where an
obligation is anchored to a triggering event - three shapes:
- **Reactive bounded obligation** `A -> bounded_eventually[N](B)` (including
  always-wrapped forms): the trigger sample of an instance is the sample where
  `A` held - the antecedent's sample, per anchor.
- **Persistent consequent** `A -> always(B)`: the sample where `A` held (the
  activation sample); the body reads it at every later sample.
- **Top-level one-shot** `bounded_eventually[N](B)`: sample 0 - there is no
  antecedent, so the obligation's single instance is anchored at the initial
  sample.

Everywhere else (bare top level, a plain `always` body without an implication,
inside `until` operands, under `next`) NO trigger sample exists - a
`trigger`/`trigger_prev` reference there is a validation error (the scoping
rule below). The definition deliberately excludes `until`: its left operand is
checked throughout a prefix, so it has no single trigger sample.

Restrictions:
- **No nested `value_at`** inside `expr` - every occurrence is a single-step
  reference (a structural validation error). This keeps each `prev` a plain
  one-sample look-back.
- **Temporal operators cannot appear in `expr`** by construction - they are
  formula constructors, not expression constructors; there is nothing to check.
- **Scoping rule (task 8D):** `trigger`/`trigger_prev` are valid ONLY inside a
  body where a trigger sample is defined - a `bounded_eventually[N]` body that
  is an implication consequent (`A -> be[N](B)`, including always-wrapped
  reactive forms), a top-level one-shot BE, or a persistent always consequent
  (`A -> always(B)`). The reading is STRICT: the reference must sit in the
  consequent's own body subtree - a BE buried under another constructor inside
  the consequent (e.g. `A -> next(be[N](...))`) has no trigger, because the
  obligation it introduces is anchored by the NEXT sample, not by `A`. The
  rule is inherited by the whole body subtree of a legal shape. Everywhere else
  the validator rejects the reference with a pinned diagnostic.

Vacuity at sample 0 (the soundness core): `value_at(prev, e)` at absolute
sample s reads configuration s-1; at s = 0 no previous sample exists, so the
evaluation does not happen. Consequences per enclosing construct:
- **Universal anchors** (top-level property, `always` body): anchor 0 is DROPPED
  - the check at sample 0 is vacuous. Sound exactly like the `next_depth`
  trailing-anchor clipping: dropping an anchor can only miss a violation, never
  create a false FAIL.
- **BE obligation instances**: a body evaluation at absolute sample 0 (only
  possible for an obligation triggered at sample 0, first window position) is
  OMITTED from the satisfaction disjunction (contributes false; the obligation
  stays pending over the remaining window). Exact semantics, not a weakening:
  "exists j in [0,N-1] with x==5 at j-1" = "x==5 at some sample in [0,N-2]" -
  the j=0 disjunct references a non-existent sample and is simply absent.
- **Under `next`**: the body evaluates at s+1 >= 1 always, so
  `next (value_at(prev, e))` is NEVER vacuous - it reads configuration s (net
  shift 0 relative to the anchor). A prev under a next is therefore SHIFTED,
  not unshifted-at-the-anchor, and does not trigger the anchor-0 drop.
- `value_at(now, e)` is never vacuous (it is `e`).

Vacuity at the trigger sample (task 8D): an obligation INSTANCE triggered at
sample 0 has no pre-trigger sample, so:
- **`trigger_prev` in the body + trigger at sample 0:** the instance is
  VACUOUSLY SATISFIED - it can never be a violation. The whole anchored-BE
  instance at trigger i=0 renders satisfied (in the violation OR it contributes
  false); a one-shot BE with a trigger_prev body is skipped entirely. Do NOT
  saturate to sample 0's vars - that would read the trigger sample's own
  valuation (semantically `now`, not `prev`) and silently change the check.
- **`trigger` in the body + trigger at sample 0:** WELL-DEFINED - it reads the
  initial configuration's valuation. No vacuity.
- `prev`/`now` inside an obligation body keep their rules above unchanged (prev
  is relative to the BODY's evaluation sample, not the trigger).

The trigger snapshots compose freely with task 8B's payload capture: captures
read PAYLOAD fields at the trigger sample, `value_at(trigger, ...)` reads STATE
variables there - both refer to the same anchor. And they inherit task 3A's
weak-at-trace-death rule: a pending obligation whose deadline lies past path
death is unconfirmable, whether or not its body references the trigger.

The pre-step referent is what makes "payload vs prior state" invariants native:
e.g. `always (output_has(AppendEntry) -> input_is(AppendOk(A(idx))) && idx >
value_at(prev, last_log_index))` states that every emitted append advanced the
log index beyond its PRE-step value - expressible only with `prev` (a post-step
read of `last_log_index` returns the very value being compared). See
`examples/valid/59_value_at_prev.rfs` and the retired C1 witness in
`INEXPRESSIBLE.md`. The full user-facing treatment - visualized timelines for
every designator, vacuity case, and restriction - is section 13 of
docs/user/PROPERTIES.md (`value_at: reading other samples, visualized`).

---

## 6. Liveness: strong vs weak, fairness

### 6.1 Operators and path semantics

Two unbounded liveness operators exist; both are MODEL-CHECKING-ONLY (any
formula containing them is outside the monitor subset - identical skip warning
in production/test codegen of every backend):

```rfs
eventually (p)          # p holds at some position of the path
p until q               # WEAK until
```

On a (finite or infinite) path pi, position 0 is the initial sample and
position k >= 1 is the sample of step k:

- `eventually (p)` (strong liveness, F p): true on pi iff p holds at SOME
  position of pi.
- `p until q` - WEAK until: true on pi iff
  `[exists k >= 0: q(pi[k]) and for all j < k: p(pi[j])]`
  OR `[for all k: p(pi[k])]` (q never holds but p holds forever).
  A sample where both p and q hold satisfies the formula (q is checked before
  not-p). STRONG until is expressible as `p until q && eventually q`; a
  separate `weak_until` operator does not exist - RFS `until` IS weak until.

**Precedence** (implemented): `!` binds TIGHTER than `until` (`!a until b` =
`(!a) until b`); `&&`/`||`/`->` bind looser (`a && b until c` = `a && (b
until c)`); compound operands need parentheses: `(a && b) until c`.

### 6.2 Scope rules

A top-level property may combine obligations `eventually p` / `p until q` with
boolean operators (`!`, `&&`, `||`, `->`) at the top level; obligation operands
must be BOOLEAN formulas over atomic propositions (no temporal operators
inside). Deeper nesting of liveness under a temporal operator, or temporal
operators inside a liveness property, produces a CODEGEN diagnostic (clear
message, never a parse error) and the property is SKIPPED - the binary still
compiles and runs without that property.

### 6.3 Model-level validity and skeleton decomposition

A top-level liveness property HOLDS in the model iff it holds on EVERY infinite
path from the initial configuration (under the fairness policy of section 6.8).
At codegen time each such property is decomposed into a top-level BOOLEAN
SKELETON whose leaves are:

- **safety leaf s:** true on pi iff s holds at every position of pi;
- **`eventually p` leaf:** true on pi iff p holds at some position of pi;
- **`p until q` leaf:** true on pi per the weak-until semantics above.

The property is violated in the model iff some (fair) infinite path falsifies
the skeleton.

### 6.4 Algorithm: per-leaf progress automata

The analysis runs on the COMPLETED reachable graph (section 9.5), or on the
explored subgraph when truncated (section 6.7). Each leaf is tracked by a small
deterministic PROGRESS AUTOMATON whose state is eventually constant on every
infinite path:

| leaf | states | transition | satisfied limit states |
|---|---|---|---|
| safety s | ok, bad | ok -> bad when s is false (bad absorbing) | ok |
| eventually p | wait, done | wait -> done when p holds (done absorbing) | done |
| p until q | ok, sat, bad | ok -> sat when q holds; ok -> bad when p fails and q has not held yet (sat, bad absorbing) | ok, sat |

For a property with L leaves the product of its automata has at most 3^L
states. The check: (1) BFS over (configuration, product state) pairs from the
initial pair; (2) every product cycle realizes exactly one LIMIT VECTOR (all
automaton transitions are one-way, so all states on a cycle carry the same
per-leaf value); (3) the property is violated iff some realizable limit vector
falsifies the skeleton.

This is equivalent to the fixpoint characterizations over the POSITION graph
(positions = samples): `neg(eventually p)` = greatest fixpoint of `{pos: not
p(pos) and exists successor in B}` (in finite systems, `always eventually p`
and `eventually p` fail on exactly the same paths: a reachable cycle avoiding
p); `neg(p until q)` for WEAK until = backward reachability, staying in
`{pos: not q(pos)}`, to the target `{pos: not p(pos)}`.

### 6.5 Edge-based labels

Position labels are evaluated per SAMPLE: position 0 uses the initial-
configuration sample (no input), position k uses the sample of step k. Therefore
`input_is`/`output_has` atoms inside obligation bodies depend on the EDGE
taken, not only on the target configuration - the same configuration reached
via different inputs can carry different labels. The product analysis reads
labels per edge; in the fixpoint statements this is intrinsic to the position
graph.

### 6.6 Counterexamples

A liveness violation is reported as a LASSO: prefix path + cycle, printed with
one cycle iteration (text report) or as `prefix`/`cycle`/`cycle_length`
(JSON). Summary line fields: `reason=liveness-violation label=<L> step=S`
where S is the position where the CYCLE BEGINS. Human-facing fields: the
property formula, the violation step, the cycle length, and a note naming each
falsified leaf ("safety subformula false at step k", "eventually body never
holds on the path", "until left fails at step k without right holding").

### 6.7 Truncated mode soundness

When BFS stops at `--max-states` or a timeout, the liveness analysis runs on
the explored subgraph only. A witness found inside it is SOUND (all its edges
are real transitions), so the result is FAIL; otherwise the UNKNOWN status
stands. A truncated run NEVER reports pass-complete for a liveness-bearing spec.

### 6.8 Fairness

- **Deterministic mode (default):** environment fairness by construction -
  every input is explored adversarially and there is no scheduler
  nondeterminism, so NO fairness filter applies; every reachable cycle is a
  valid counterexample candidate.
- **`--nondet` mode:** strong TRANSITION FAIRNESS. A bad cycle is a valid
  counterexample only if EVERY transition enabled at some state of the cycle is
taken on the cycle. Since a simple cycle takes exactly one outgoing edge per
visit, each cycle state must have exactly ONE explored successor (and, in
truncated mode, must have been fully expanded). The filter restricts the
stay-edge subgraph to such "closed" configurations; any fair bad cycle consists
of closed configurations, so the restriction preserves completeness.

---

## 7. Assumptions and handler policies

### 7.1 Language and role

Assumptions use the SAME property language as properties:

```rfs
assume name : formula ;
```

Properties describe SYSTEM obligations; assumptions describe ENVIRONMENT
guarantees. An assumption is a monitor-subset formula (R1-R4 apply identically).

### 7.2 Online enforcement and handler policies

Assumption monitors are ALWAYS ACTIVE in generated code (never gated by build
mode, unlike property monitors which are debug-gated in production output). A
confirmed assumption violation at a step is reported through the ASSUMPTION
HANDLER path with the violated label; the handler returns a policy:

| Policy | Effect |
|---|---|
| `Continue` | the step proceeds as if nothing happened (violation recorded only in statistics/traces) |
| `Stop` | the step returns an assumption-violation error (`StepError::AssumptionViolation { label }` / C `RFS_ASSUMPTION_VIOLATION`); state is NOT updated |
| `Panic` | the program panics/aborts with the label |

The plain production entry point `Fsm::step(input)` uses the PANIC handler; the
delegate `Fsm::step_with_handler(input, handler)` lets callers choose. The C
backend mirrors this with a function-pointer handler and CONTINUE/STOP/PANIC
policies (default handler aborts).

### 7.3 Sample-0 behavior

The machine steps its assumption monitors at sample 0 during construction.
If an ACTIVE assumption is already violated at the initial configuration, the
constructor PANICS (production and model-checker binaries alike) - assumptions
must hold at the initial configuration by design.

### 7.4 Selection

`--assumes all|none|labels` selects which assumptions are active (default
`all`). `labels` is a comma-separated list filtered against the module's known
assumption labels; UNKNOWN LABELS ARE SILENTLY DROPPED. Only selected
assumptions contribute monitor state to MC configurations (section 9.2) and
only they prune or panic.

### 7.5 Interaction with model-checking search

In exact MC, an assumption violation on a SUCCESSOR prunes that successor:
the input is removed from exploration from that configuration (other inputs
from the same configuration are still explored). Pruning is checked BEFORE
property violations: a successor that violates both an active assumption and a
property is pruned, not reported as a property violation. `--assumes none`
explores everything.

### 7.6 Out-of-subset assumptions

An assumption outside the monitor subset (R1-R4, or containing
`eventually`/`until`) generates NO monitor and is skipped with the identical
warning - it is NOT enforced by production code or by the model checker.
[^assume-skip]

[^assume-skip]: IMPLEMENTED BEHAVIOR, flagged gap: unbounded liveness
assumptions are documented but not checked anywhere; only monitor-subset
assumptions (including bounded liveness) are enforced. Users needing an
`eventually`-style environment guarantee must express it as a bounded form or
accept that it is advisory.

---

## 8. Error and deadlock semantics

### 8.1 Unexpected events in production code

When no transition matches the input AND the module has no `on_error` block,
the step FAILS with an unexpected-event error WITHOUT updating state: Rust
returns `Err(StepError::UnexpectedEvent)`, C returns status
`RFS_UNEXPECTED_EVENT`. The caller decides recovery (this is the Result-based
handling; the FSM itself stays in its current configuration).
With an `on_error` block, the fallback of section 3.6 executes instead.

### 8.2 Property violations in production code

When property monitors are enabled (always in test/mc output; in PRODUCTION
output only under debug builds - release builds pay zero monitor cost), a
confirmed property violation at a step:

- records a STICKY violation `{ label, step, trigger_step }` that is never
  cleared (`trigger_step` = the sample that started the failing obligation,
  absent for plain per-sample failures);
- makes the step return `Err(StepError::PropertyViolation { label, step })`
  WITHOUT applying the transition (state/vars unchanged).

### 8.3 Unexpected inputs in model checking

In exact MC, an input that matches no transition and has no `on_error`
TERMINATES THAT PATH: the successor is not enqueued, the event is counted in
the `unexpected terminations` statistic (with the first occurrence recorded as
a counterexample), and the STATUS IS UNCHANGED - RFS treats unexpected events
as a normal Result-based outcome of the production semantics, not as a model
failure. A configuration whose inputs are ALL unexpected-or-pruned is a
deadlock (next subsection) UNLESS it is a declared terminal state, in which
case its unmatched inputs are normal trace ends and are NOT counted as
unexpected terminations.

### 8.4 Deadlock - precise definition

A reachable configuration c is DEADLOCKED iff it has NO SUCCESSOR at all AND
it is NOT a declared terminal state: for EVERY input in the canonical input
enumeration (section 9.4), either no transition matches and there is no
`on_error` fallback, or every enabled successor of that input is pruned by an
active assumption monitor. Notes:

- **Declared terminal states are normal ends, not deadlocks (task 5D).** A
  state declared `terminal <State>` is one in which traces may END normally.
  Such a configuration has no successors BY DESIGN, so it is excluded from the
  deadlock check: reaching it completes the search with status unchanged (a
  normal end), its unmatched inputs are NOT counted as unexpected
  terminations (section 8.3), and any liveness obligation (`bounded_eventually[N]`)
  whose deadline lies past the terminal end is weak/vacuous - the path ended
  normally before the deadline, so the obligation is unconfirmable, not a
  violation (the same trace-death rule SMT mode applies via its `alive[]`
  gate). A terminal state must have no outgoing transitions and must not be
  the initial state (both are validation errors); multiple terminals are
  allowed.
- `Tick` participates like any other input in the enumeration. A NON-terminal
  state that is merely MISSING a transition for some input (e.g. no Tick
  transition) does NOT deadlock: that input's path terminates as an unexpected
  termination (section 8.3) while the other inputs still have successors.
  Deadlock requires that NO input at all has a surviving successor AND the
  state is not declared terminal - e.g. a no-exit state that was never marked
  `terminal`.
- With an `on_error` block, unmatched inputs always have a fallback successor,
  so deadlock can still occur ONLY via assumption pruning of every fallback
  (and every real) successor.
- Deadlock is a FAILURE: status `fail`, `reason=deadlock`, `label=-`,
  `step=` the depth of the dead configuration; the counterexample is the
  terminal configuration itself (depth, state, vars).

---

## 9. Model checking

### 9.1 Architecture

The model checker is GENERATED per backend from ONE shared codegen-time plan
(`src/mc/plan.rs`): input abstraction analysis, configuration encoding layout,
canonical traversal spec, and liveness obligation decomposition are computed
once in the Rust tool and embedded as constants/tables in BOTH generated
binaries, so behavior is identical by construction. The generated MC binary
embeds the SAME production FSM core that ships (MC = production core +
runtime), so checked behavior equals shipped behavior.

### 9.2 Configuration encoding

A configuration is the tuple `(state index, packed variables, monitor
transition states)`, bit-packed little-endian into a fixed byte buffer that the
visited set hashes:

1. **State index:** `ceil_log2(#states)` bits (0 when there is at most one
   state).
2. **Variables,** declaration order: `bool` = 1 bit, `bit<N>` = N bits, enum =
   `ceil_log2(#variants)` bits.
3. **Monitor blocks:** properties in declaration order, then SELECTED
   assumptions in declaration order. Only monitor nodes with persistent state
   contribute bits: an obligation node with bound >= 1 contributes 1 bit
   (pending) + `ceil_log2(bound+1)` bits (remaining counter); a delayed-check
   (`next`) node contributes 1 bit (antecedent register). Per-sample checks and
   boolean composition carry no persistent state. The sticky `failed`/
   `trigger_step` flags are deliberately NOT part of the configuration: every
   enqueued configuration has no confirmed failure yet (a safety failure
   terminates the search before enqueue), so those flags are invariant on all
   live configurations.

### 9.3 Abstraction rules (representative inputs)

**The representative-input rule.** For each event variant, each payload field
is either CONCRETE or ABSTRACTED:

- A field is **concrete** iff it is REFERENCED by at least one of:
  (a) a transition guard, emit argument, or assignment value - via a pattern
      BINDING whose bound name is actually USED in that expression (binding a
      field without using it does NOT reference it);
  (b) an `input_is` pattern with CONSTRAINING field patterns (integer/boolean
      literals or enum-variant matches) anywhere in any property OR assumption
      formula, including under temporal operators and inside liveness bodies.
      Wildcards, fresh binds, and bound-name constraints in `input_is` fix no
      payload value and do not count as constraining; only literal/enum-variant
      field patterns do. A bind whose name is USED in an expression or
      constrained by an `output_has` pattern DOES make its field concrete - the
      property depends on the captured value (task 5B).
- An **abstracted** field is collapsed to a single REPRESENTATIVE value:
  `bool` -> `false`, `bit<N>` -> `0`, enum -> the FIRST declared variant.

Concrete fields are enumerated over their FULL canonical domain (section 9.4);
abstracted fields take only their representative. The unit-test generator and
the fuzz-mode input list use ONE representative input per variant (all fields
representative).

**Soundness.** An abstracted field cannot influence which transitions are
enabled, what outputs are produced, how variables evolve, or the truth of any
property atom - so every concrete run has an identical ABSTRACT counterpart
(same enabled transitions, same outputs, same variable evolution, same
per-sample property labels). Liveness results are sound in both directions: a
violation found in the abstract model is witnessed by a real path (lift the
representative inputs to any concrete values), and a pass-complete result on
the abstract model holds for the concrete one (every concrete path projects to
an abstract path with identical labels).

### 9.4 Canonical enumeration and successor order

Determinism is defined by CANONICAL ORDER, independent of data-structure
internals (Rust and C may use different containers but must report identical
status/counterexample):

- **Inputs:** event variants in DECLARATION order; within a variant, payload
  fields in declaration order; values ASCENDING - bool `false < true`;
  `bit<N>` `0 ..= 2^N-1`; enum in declaration order.
- **Transitions:** per state, firing order (section 3.4: effective priority
  descending, declaration order for ties). In deterministic mode the first
  matching transition fires; in `--nondet` mode all matches are successors, in
  this order. The `on_error` fallback is a final additional effect appended
  only when no real transition matched (it is never a sibling of a matched
  transition for the same input).

### 9.5 Exact reachable-state exploration (default mode)

Level-synchronous BFS over configurations, starting from c0 (whose sample-0
monitors have already been stepped; a sample-0 property violation is reported
immediately as FAIL with step 0):

1. Expand the current level: for each configuration, enumerate all inputs in
   canonical order and, per input, the enabled effects (deterministic: first
   only; nondet: all), in firing order.
2. For each effect, step the monitors at sample index = depth + 1:
   - assumption monitor confirms a violation -> PRUNED (not enqueued);
   - property monitor confirms a violation -> FAIL(property-violation): the
     search STOPS and the counterexample is the path to this successor;
   - otherwise the successor configuration is produced.
3. Visited check at ENQUEUE time on the packed configuration bytes; parent
   pointers (parent config id + input index + transition id) support
   counterexample reconstruction; graph edges are recorded for every success
   (including edges to already-visited configurations) for the liveness
   analysis.
4. A configuration with NO surviving successor (all inputs unexpected or
   pruned) -> FAIL(deadlock) (section 8.4).
5. After BFS completes, run the liveness analysis of section 6.4 on the
   completed graph.

Counters: `states` = configurations enqueued (including c0); `transitions` =
enabled effects processed (success + pruned + violation; unexpected inputs do
NOT count); `max_depth` = greatest depth reached.

### 9.6 Bounded / fuzz mode (`--mode fuzz`, legacy)

The seeded random engine drives the production FSM with RANDOM representative
input sequences. Deterministic RNG: a 64-bit LCG with constants
6364136223846793005 (multiplier) and 1442695040888963407 (increment); doubles
are the top-53 bits scaled to [0,1). SAME SEED + SAME CONFIGURATION =>
IDENTICAL RUN in both backends.

Flags: `--bound N` (steps per run, default 5), `--runs N` (default 20),
`--seed N` (default 12345), `--assumes all|none|labels`, `--violate
label:prob:percent%` (repeatable/comma-separated; missing fields default to
prob=1.0, percent=100.0), `--unexpected-prob P` (default 0.0).

At EVERY step the engine attempts phases in this ORDER (first success wins):

1. **Forced assumption violation:** for each active directive (active when a
   per-run draw with its `prob` succeeds), and at each step with probability
   `percent%`, scan the representative inputs in canonical order for one whose
   trial step (with a stop handler) confirms a violation of that label -
   assumption OR property labels - and inject it. A forced input that stops on
   an assumption violation ends the run as `assumption-violated:<label>`; a
   forced input that confirms a property violation ends the checker with the
   counterexample trace (exit 1).
2. **Unexpected injection:** with probability `unexpected-prob`, pick a UNIFORM
   random representative input from ALL inputs and inject it; if it is
   unexpected, the run ends as `unexpected-event`.
3. **Allowed random input:** pick uniformly at random among the representative
   inputs that are currently ALLOWED - allowed = a trial step with a stop
   handler returns Ok OR confirms a property violation (inputs that confirm
   property violations are allowed ON PURPOSE: the checker wants to find them).
   If NO input is allowed, the run ends as `stuck`. Injecting an allowed input
   can still end the run: unexpected -> `unexpected-event`; assumption stop ->
   `assumption-violated:<label>`.

After each injected step, a confirmed property violation terminates the whole
checker with the trace (exit 1). Run statuses aggregate into the summary line:
`model-check summary: runs=R bound=B completed=C unexpected=U
assumption_stops=A property_violations=P` (the last field is always 0 - a
violation exits immediately; it stays for format stability).

### 9.7 Status taxonomy and labeling rules (exact mode)

| status | human line | exit code | meaning |
|---|---|---|---|
| `pass-complete` | `PASS (complete)` | 0 | the FULL reachable graph was explored AND every property (safety via monitors, liveness via the section-6 analysis) holds on it |
| `fail` | `FAIL` | 1 | a counterexample exists; `reason` is `property-violation`, `liveness-violation`, or `deadlock` |
| `unknown-state-limit` | `UNKNOWN (state limit reached)` | 2 | the search stopped at `--max-states` (or timeout) before completion; NO completeness claim |

Every report starts with the machine-readable SUMMARY LINE (parity-checked,
exact format):

```text
model-check summary: status=<s> states=N transitions=M max_depth=D
```

plus, on failure, ` reason=<r> label=<L> step=S` (deadlock uses `label=-` and
the dead configuration's depth as `step`). A statistics block follows:
`unexpected terminations`, conditional `first unexpected`, `monitor size`
(encoded bit width of all property + assumption monitors), `memory estimate`.
FAIL reports then print the property-specific counterexample: property
violation (trigger/violation steps + vars + full I/O trace), deadlock (the
terminal configuration), or liveness (a lasso, section 6.6). With
`--counterexample-format json` the same data is emitted as ONE compact JSON
document (fixed key order; byte-identical across backends).

**LABELING RULES (the "no false PASS" invariant):**

1. `pass-complete` is reported ONLY when the reachable graph was FULLY explored
   (state cap not hit, no timeout) and all safety monitors stayed clean AND the
   liveness analysis found no falsifying limit vector on the completed graph.
2. `unknown-state-limit` is NEVER a completeness claim: a truncated run may
   still report `fail` (a counterexample inside the explored subgraph is sound
   - all its edges are real transitions), but it can NEVER report
   `pass-complete`.
3. `fail` always carries a concrete counterexample of the stated reason; the
   reported violation step/label is the FIRST confirmed one in canonical
   traversal order (deterministic, parity-pinned).
4. `--timeout-sec` (default 0 = off) is wall-clock only and NOT
   parity-guaranteed; it never affects which result a given machine would
   otherwise report.

### 9.8 Determinism and parallelism

Exact mode contains NO randomness: the same spec + flags give byte-identical
reports in both backends. `--threads N > 1` runs a two-phase per-level expansion
(parallel expansion of disjoint frontier ranges, then a SEQUENTIAL canonical
commit that fixes the next level's order and detects violations), so results
are BYTE-IDENTICAL to `--threads 1` for any N. `--fast` is runtime-only and
NON-PARITY: workers stop scheduling once any finds a violation and the first
found one is reported - sound (never a false pass) but run-dependent.

### 9.9 SMT bounded mode (feature-gated, outside the v1 guarantee)

`--mode smt-bounded` (codegen `smt` feature + `--smt-bound N`, default 10;
runtime `--bound N`) performs k-step unrolling of the transition system over
bitvectors with a shared z3 spec rendered identically by both backends. Exit
codes 0/1/2; PASS results are ALWAYS labeled INCOMPLETE (`PASS WITHIN BOUND k
(incomplete - no completeness claim)`).

**Property support (tasks 1A, 3G).** The DEFAULT class is checked
unconditionally: top-level `always`, `always[N]`, `eventually`, and one-shot
`bounded_eventually[N]`, plus bare boolean top-level properties and top-level
`next (...)` - the latter two desugared to `always(...)` before encoding,
exactly as exact mode anchors a bare signal at every sample (task 3G) - whose
bodies may use boolean combinations of expressions plus the cheap step
operators `input_is(...)`, `output_has(...)` and `next (...)`. Variable
initializers may be constant expressions: each is folded to the same constant
exact mode produces, with the rule-4 fit check applied at validation (tasks
3H/3L); an init referencing another var is rejected by both modes with the
identical message. A top-level one-shot `bounded_eventually[N] (f)` is
violated only if the path SURVIVES to its deadline sample N-1 and f holds at
no sample in 0..N; if the path dies earlier (an unhandled input freezes the
configuration before the deadline), the deadline sample does not exist and
the obligation is unconfirmable - no violation claim (task 3A, matching
section 5.5). `input_is`/`output_has` match exactly as in section 5.3
(pattern matching per 3.1; wildcards constrain nothing, literal field arguments
compare against the consumed input's / emitted output's payload); they are false
at sample 0 (no transition just taken). **Formula-pattern binding (tasks 5B,
8B).** A named `input_is` field binds its payload into the formula body by
aliasing every use to the ESTABLISHING SAMPLE's field var (`fld_{i}_{g}`) -
same-step when the use is dominance-guarded at the same sample, TRIGGER-STEP
when the use sits inside a temporal body the atom dominates (the unrolling
keeps every step's field vars alive, so the cross-sample reference is a plain
var index - no carried state, no new quantifiers). A named `output_has` field
constrains an already-bound name the same way; a not-yet-bound name CAPTURES
the first matching output's field value in emission order (the section 5.1
determinism rule) via a per-step capture storage built as a reverse-order ite
chain so the FIRST match wins. Type identity by name applies across samples;
cross-width uses require the task 3L cast. `next (p)`
holds at anchor i iff p holds at step i+1; anchors within one step of the
horizon (i + depth >= k for the property's maximum `next` nesting depth)
are DROPPED - sound (a dropped anchor can only miss a violation, never create
a false FAIL). A `next` obligation is ALSO weak at trace death (task 3A,
matching section 8.3): if no transition fires at step i (an unhandled input
freezes the configuration into a self-loop), the successor sample does not
exist as an execution, so `next (p)` at anchor i is satisfied vacuously -
the body is never checked against the frozen artifact. Renamed event
parameters (`Reply(R(rk))` for declared field
`rkey`) are supported unconditionally: pattern bindings alias to the
declared field positionally, so guards may reference the binding name.

The FULL class - `until`, `bounded_eventually[N]` under another temporal
operator, and any temporal operator nested under another (including under
`next`) - is checked only with `--full-properties` (both surfaces: `rfs mc-ref
--mode smt-bounded --full-properties` and the generated SMT binaries). Its
expansions are quantifier-free and horizon-truncated: an ANCHORED
`bounded_eventually[N]` at anchor q (an implication consequent or a body under
another temporal operator) becomes the disjunction over j in q..q+N-1 of the
body at j, ORed with `NOT alive[q+N-1]` - weak at trace death: if the path
dies before the deadline the obligation is unconfirmable, not a violation
(task 3A D2, matching section 5.5's terminal-state rule); a window exceeding
the horizon (q+N-1 >= k) is PENDING outright - no violation claim; bound 0
checks the body at the anchor sample itself. A TOP-LEVEL one-shot
`bounded_eventually[N]` keeps its plain horizon-clipped disjunction (its check
site applies the deadline gate + pending guard itself). `p until
q` becomes (some j < k with q(j) and p throughout 0..<j - strictly before,
per the weak-until definition in section 6.1) OR (p throughout 0..<k) - the
second disjunct is horizon-truncated, weaker than true "p forever", which
keeps the expansion sound (no false FAILs; no completeness claim either way).
Without the flag, every FULL property is OMITTED with a per-property stderr
warning naming it and the flag, and the summary line
gains `properties_omitted=M` only when M > 0 (existing captures stay
byte-identical).

**Assumptions (task 3C).** Each SELECTED assumption's formula is asserted at
every sample it covers as a base constraint - `always[N]` clips at N, and a
`next`-bearing body drops its trailing anchors exactly as properties do (the
shifted horizon does not exist there). The assertion is alive-gated: a dead
sample does not exist in exact mode (the path terminated on the unmatched
input), so the obligation is weak there - the same weakening section 8.3
gives `next`. Only inputs satisfying every active assumption are allowed:
this IS section 7.5's successor pruning, expressed as per-step SMT facts.
The CHEAP class - top-level `always`/`always[N]` over an input-constraining
body (`input_is(...)` patterns and boolean guards over payload fields, no
temporal nesting) - is asserted by default; the EXPENSIVE class (top-level
`eventually`/`bounded_eventually`/`until`, or a temporal operator nested
under another) only with `--full-assumptions` - a DISTINCT gate from
`--full-properties`, so expensive properties and cheap assumptions (or the
reverse) can be combined. Without the flag each omitted assumption raises a
per-assumption stderr warning naming it and the flag, and the summary line
gains `assumptions_omitted=M` only when M > 0. Selection follows section 7.4:
`--assumes all|none|labels` (default `all`, unknown labels silently dropped);
`none` encodes zero assumptions and reproduces the assumption-free verdict
byte-for-byte. A SELECTED assumption already violated at the initial
configuration is rejected by ALL THREE smt-bounded engines before any solver
work with exact mode's byte-identical error - `assumption '<label>' violated
at initial configuration (sample 0)`, exit 1 (task 3M; the check compiles each
selected assumption with the section 5 monitor compiler, so an out-of-subset
assumption is skipped exactly as exact mode skips it).

**on_error blocks (task 3C).** An `on_error` block adds the section 3.6
catch-all fallback as a lowest-priority transition from ANY state: any input
no declared transition matches takes it - next-state only, NO variable
assignments (the on_error construct carries none) - so the path stays alive
where exact mode would terminate it on the unexpected input. The next-state
equation becomes `ite(any_fire, chain, on_error_next)` and the `alive`
recurrence gains the fallback disjunct; `input_is`/`output_has` are then
evaluated against the ACTUAL input (the class variable + payload fields)
rather than the fire predicates, because the unmatched input is still
consumed (section 3.6's on_error sample). The fallback's emits mark the
matching `output_has` atoms true at the steps that took it.

**Enum support and multi-variant wildcards (task 3D).** Enum-typed variables,
enum-typed concrete payload fields, enum paths in expressions (`Color::Red`),
enum-variant patterns in `input_is`/`output_has`, and bare group patterns over
multi-variant groups in transitions are all accepted and encoded FAITHFULLY to
exact mode: an enum value is its variant's DECLARATION-ORDER INDEX in a
`bit<ceil_log2(N)>` word - the same encoding exact mode uses at configuration
build time (same index order, same width), so every boolean fact exact mode
derives about enum values holds identically under smt-bounded. Witness traces
print the variant NAME, not the index. When N is NOT a power of two, values in
that width that name no variant (N=3 -> value 3) are PHANTOM: the unrolling
asserts `fld < N` for every enum field at every step so the solver cannot take
a phantom value for an unconstrained field (which would dodge cross-sample
capture equalities and panic the witness display); when N is exactly a power of
two every width value names a variant and no constraint is emitted (the literal
N would not fit in the field width). A bare group pattern fires on ANY of
the group's variants: `enabled_t(i)` is the OR over the group's classes of
(state-match AND `ev_i == c` AND guard), and such a transition carries no
payload bindings (validator rule - formula and transition patterns alike
introduce none for a bare group), so one guard/assignment conversion serves
every class. The `input_is` atom additionally tests that the ACTUAL input was
the arm's class (`ev_i == ci`): without it a wildcard would make every covered
arm true at once and mask violations exact mode reports. Large-group wildcards
are enabled by default - profiling a 16-variant group at bound 5 solves in
milliseconds, so no `--full-properties` gating is triggered.

This mode is a bug-hunting extension; the v1.0 completeness guarantees above
apply to exact mode only. The residual differences between the modes -
completeness of PASS, counterexample form, and the declared flag-gated
omissions - are documented in docs/user/MODEL_CHECKING.md section 10.

**`value_at` encoding (task 8C).** `value_at(prev, e)` converts `e` with its
variable references pointed at step i-1's var/state arrays - a plain index into
the unrolled per-step configuration, EXACTLY parallel to the cross-sample
payload-capture aliasing (`fld_{trigger}_{g}`): the unrolling keeps every step's
full configuration alive, so no new quantifiers and no carried state are needed.
`value_at(now, e)` desugars to `e`. The sample-0 vacuity rules (5.6) become: a
prev-bearing universal property's anchor loop starts at 1 (anchor 0 dropped),
and a BE body disjunct at absolute sample 0 renders false - both sound (only
violations can be missed, never false FAILs). A prev under `next` is shifted
(checked at s+1 >= 1) and never triggers the anchor-0 drop. All three smt-bounded
engines (in-process + both generated backends) apply the identical clipping, so
verdicts agree byte-for-byte with exact mode's carried-previous-valuation monitor.
`value_at(trigger, e)` / `value_at(trigger_prev, e)` (task 8D) convert `e`
against the ANCHOR step's var/state arrays (`v_i`/`s_i`) and anchor-minus-1
(`v_{i-1}`/`s_{i-1}`) respectively - the anchored-BE rendering already knows the
trigger sample `i`, so this is the same plain-index pattern: no new quantifiers,
no carried state. The vacuity gates (5.6) render as: an anchored-BE instance at
anchor 0 whose body uses trigger_prev contributes TRUE to the satisfaction
disjunction (the instance is vacuously satisfied), and a one-shot BE with a
trigger_prev body is skipped entirely (no solver call). Exact mode mirrors this
with monitor-carried trigger snapshots: when the antecedent holds, the monitor
snapshots the current configuration (`trigger`) and its carried previous-sample
configuration (`trigger_prev`, task 8C's state) into the obligation, and an
instance triggered at sample 0 with a trigger_prev body is born satisfied. The
snapshots are encoded into the BFS configuration key GATED ON USAGE: the
trigger-sample words are keyed whenever the body reads `trigger` (genuinely
carried state - by the time the body evaluates, the machine has advanced), and
the pre-trigger words ONLY when the body reads `trigger_prev` (task 8D.8 - an
unread pre-trigger snapshot must not split the key; encoding it for trigger-only
bodies inflated their state spaces ~2^w-fold). Trigger-free monitors keep
byte-identical keys to pre-8D.

---

## 10. Cross-references

**Normative sources this document was verified against (implementation ground
truth):** `src/mc/plan.rs` (abstraction analysis, configuration encoding,
canonical traversal spec, liveness decomposition), `src/codegen/monitor.rs`
(MonitorPlan compiler + reference interpreter - the executable spec of section
5), `src/codegen/mc_concepts.rs` (status taxonomy, summary line, forced-violation
wire format, phase strategy, JSON report model),
`src/codegen/backends/rust/fsm.rs` / `c/fsm.rs` (transition lowering,
simultaneous updates, on_error, step/commit, monitor rendering),
`src/codegen/backends/rust/mc.rs` / `c/mc.rs` (exact engine, liveness engine,
fuzz runtime), `src/lang/validator.rs` + `src/lang/parser.rs` (accepted surface:
priorities, duplicates, patterns, typing).

**Design documents:** `DESIGN.md` sections 2-4 (architecture, core semantics,
MC constraints), 11 (model-checking plan incl. liveness algorithm and the
corrected weak-until equation), 12 (property language plan), 20 (Phase 2
decisions D1-D10: priorities, on_error, version header, C type mapping), 21
(Phase 3 monitor decisions D-P3-1..6 incl. R1-R4 and deadline semantics), 22
(Phase 4 MC decisions D-P4-1..14), 23 (Phase 5 toolchain decisions D-P5-1..14).
`DESIGN.md` section 3 (core semantics), 12 (property language plan), 5
(RFS v0 language subset - the surface this document applies to).

**User documentation (Phase 6 task 7):** `docs/user/LANGUAGE.md`,
`docs/user/PROPERTIES.md`, `docs/user/MODEL_CHECKING.md` derive their semantics
from this document; `docs/user/FAQ.md` covers abstraction and assumptions.

**Executable references:** the brute-force reference MC (`src/mc/ref_mc.rs`,
Phase 6 task 3.2) implements sections 2-9 directly with deliberately different
data structures; the differential suites (Phase 6 tasks 4.x) cross-check it
against the generated engines.
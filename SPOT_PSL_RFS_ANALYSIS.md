# SPOT_PSL_RFS_ANALYSIS.md - Spot's LTL/PSL/SERE vs the RFS formula language

Research/analysis (2026-12-09): what parts of the languages accepted by **Spot**
(the LTL/PSL-to-Buechi-automata translator, https://spot.lre.epita.fr) have a
semantic counterpart in the **RFS** formula language, and what does not. Special
focus: the SERE (semi-extended regular expression) part of PSL.

Sources:
- Spot: `concepts.html` (LTL / PSL-linear-fragment / SERE operator tables) and
  the linked `tl.pdf` (full syntax + semantics, section 2.3 boolean operators,
  2.4 temporal operators incl. bounded sugar, 2.5 SERE operators, 2.6 SERE-LTL
  binding operators, 2.7 quantifiers, Appendix A rewrite identities).
- RFS: `docs/SEMANTICS.md` section 4 (property sampling), 5 (monitorable subset:
  atoms, boolean connectives, `next`, `always[N]`, `bounded_eventually[N]`,
  `value_at`, restrictions R1-R4), 6 (liveness: strong `eventually`, WEAK
  `until`, top-level boolean skeleton decomposition, scope rules), 7 (assumptions).

Scope notes:
- Spot supports FUTURE operators only (no O/Y/H past operators) - so RFS's
  `value_at(prev/now/trigger/trigger_prev)` has no Spot counterpart in this
  comparison; it is an RFS extension beyond Spot's LTL.
- RFS model-checks INFINITE paths over a FINITE state graph (exact BFS with
  fairness, or SMT-bounded); Spot translates formulas to Buechi automata for
  arbitrary omega-regular properties. The two tools answer the same question
  ("does every path satisfy phi?") by different means - the comparison below is
  about what each INPUT LANGUAGE can state.
- RFS atoms are strictly richer than Spot atomic propositions: a Spot AP is a
  bare boolean; an RFS atom is a typed boolean expression over state/vars, or
  `input_is(pattern)` / `output_has(pattern)` with payload BINDING and
  trigger-time CAPTURE (SEMANTICS 5.1) - no Spot equivalent exists.

## 1. Comparison table

Legend for the effort column: SMALL = one operator through the existing five
surfaces (parser, validator, ref monitor, generated monitors via the shared
MonitorPlan, SMT encoder) + docs; MODERATE = new IR node with non-trivial
monitor/SMT semantics; LARGE = a new language LAYER (e.g. bounded SEREs as
online DFAs); VERY LARGE = omega-regular/Buechi machinery (reimplementing
ltl2tgba inside RFS). "Definable" = expressible today from existing operators,
zero implementation.

| Spot PSL/LTL/SERE pattern | RFS analogue if exists | Detailed description of meaning | Can be implemented in RFS, if analogue does not exist - suggested RFS syntax pattern | Efforts of implementation, if analogue does not exist |
|---|---|---|---|---|
| **LTL: `X f`** (weak next) | `next (f)` - DIRECT | f must hold one sample later. Spot: identical on infinite traces. RFS: top-level `next (f)` is vacuous at sample 0; `p -> next q` is a one-sample delay register (SEMANTICS 5.3). Restriction: RFS `next` requires a temporal-operator-free body (R4) - Spot's X composes freely. | n/a - exists | - |
| **LTL: `X[!] f`** (strong next) | none | Differs from X only under FINITE-trace semantics (LTLf): the trace must have a next position. Spot is "progressively introducing" LTLf; on infinite traces X[!] = X. RFS checks infinite paths over finite graphs, so the distinction never arises. | Not applicable - no finite-trace mode in RFS | N/A |
| **LTL: `F f`** (eventually) | `eventually (f)` - DIRECT | Strong liveness: f holds at SOME position of the path (position 0 included). Both tools: identical. RFS restriction: model-checking-only operator, top-level boolean skeleton only, operand must be a boolean formula over atoms (no temporal operators inside - SEMANTICS 6.2). | n/a - exists | - |
| **LTL: `G f`** (always) | `always (f)` - DIRECT | f holds at EVERY position from now on (position 0 included). Both tools: identical. RFS: monitorable safety, checked online by every backend's monitors. | n/a - exists | - |
| **LTL: `f U g`** (strong until) | no single operator - DEFINABLE: `f until g && eventually g` | Strong until: there EXISTS j with g(j) and f(i) for all i < j (g must actually occur). RFS `until` is WEAK, so strong until = weak until plus the liveness obligation that g occurs - exactly the combination SEMANTICS 6.1 documents ("STRONG until is expressible as `p until q && eventually q`"). Legal as a top-level skeleton. | Definable today; a native `strong_until` operator would be cosmetic sugar | DEFINABLE (zero); native operator: SMALL if ever wanted |
| **LTL: `f W g`** (weak until) | `f until g` - DIRECT (RFS `until` IS weak until) | Weak until: (exists k: g(k) and f before it) OR (f holds forever, g never comes). RFS 6.1 defines `p until q` with exactly this disjunction; a sample where both hold satisfies it (q checked before not-p). | n/a - exists | - |
| **LTL: `f R g`** (weak release) | no single operator - DEFINABLE: `g until (f && g)` | Weak release: g holds until f&g becomes true; if f&g never comes, g must hold forever. Spot Appendix A: `f R g = g W (f & g)`. Substituting RFS's weak until for W gives the right-hand form; verified equivalent position-by-position (the terminating position j requires f(j) and g(j), and all earlier positions require only g). | Definable today | DEFINABLE (zero); native operator: SMALL |
| **LTL: `f M g`** (strong release / mask) | no single operator - DEFINABLE: `g until (f && g) && eventually (f && g)` | Strong release: like weak release but f&g MUST occur. Spot Appendix A: `f M g = g U (f & g)` - strong until, which RFS spells as weak-until-and-eventually (previous row). | Definable today | DEFINABLE (zero); native operator: SMALL |
| **LTL sugar: `X[n] f`** (nested next) | none | f must hold exactly n steps from now. Requires composing X with itself - RFS forbids a temporal operator inside a `next` body (R4), so even `next (next (f))` is rejected. | Yes - windowed next: `next[N] (f)`; the monitor countdown machinery already exists in `bounded_eventually`, an offset start is a small generalization | SMALL-MODERATE |
| **LTL sugar: `F[n:m] f`** (eventually within n..m steps) | PARTIAL - `bounded_eventually[N] (f)` covers the window [0, N-1] only | f must hold at some position in [n, m]. The n = 0 case is RFS's top-level/anchored `bounded_eventually[N]`. Shifted windows (n > 0) need `next^n (bounded_eventually[m-n+1] (f))` - forbidden by R2 (no BE under next). | Yes - windowed bounded-eventually: `bounded_eventually[n..m] (f)`; countdown starts after n samples instead of at the anchor | MODERATE |
| **LTL sugar: `F[n:] f`** (= X[n] F f) | none | f must hold at some position >= n. Combines a shifted window with unbounded liveness - RFS skips liveness under temporal operators (6.2). | Yes - same windowed extension plus an offset liveness leaf in the skeleton decomposition | MODERATE-LARGE |
| **LTL sugar: `G[n:m] f` / `G[n:] f`** | PARTIAL - `always[N] (f)` covers [0, N-1] only | f must hold at every position in [n, m] (or from n on). The n = 0 case is RFS's `always[N]`. Shifted windows need the same offset generalization. | Yes - windowed always: `always[n..m] (f)` | SMALL-MODERATE |
| **Boolean: `!`, `&`/`&&`, `\|`/`||`, `->`** | `!`, `&&`, `||`, `->` - DIRECT | Truth-functional connectives over per-sample values; `->` = `(!f) || g`. RFS adds restrictions Spot does not have: no `bounded_eventually` under negation (R1), liveness scope rules (6.2). Per-sample (not sticky) composition of `||` children is documented in 5.2. | n/a - exists | - |
| **Boolean: `^`** (xor) | no operator - DEFINABLE: `(a && !b) || (!a && b)` | Exclusive or. Definable from RFS's existing formula-level connectives for any formula operands (not just expressions). | Definable today | DEFINABLE (zero) |
| **Boolean: `<->`** (iff) | no operator - DEFINABLE: `(a && b) || (!a && !b)` | Biconditional. Same story as xor. | Definable today | DEFINABLE (zero) |
| **SERE: `[*0]`** (empty word) / **`1`** (any single letter) | no sequence level; formula-level `true`/`false` plays the boolean-SERE role in binding contexts (`{1}[]-> f = f`, `{[*0]}[]-> f = 1` per Spot's trivial identities) | `[*0]` matches the empty prefix; `1` matches exactly one position regardless of propositions. As standalone properties they are trivial (true/false); their real use is inside larger SEREs and bindings. | Only with a SERE layer (they are its base cases) | part of the SERE layer |
| **SERE: atomic proposition `a`** | RFS atoms - DIRECT and RICHER | Spot: a matches a single position where a is true. RFS: boolean expressions over post-step state/vars, plus `input_is(pattern)` / `output_has(pattern)` with payload binding/capture - strictly more expressive than bare APs. | n/a - exists (and exceeds Spot) | - |
| **SERE: `f \| g`** (union) | `\|\|` for formula-level operands only | The trace prefix matches f OR g. For boolean f, g this is RFS's `||`. No sequence-level union exists in RFS. | Only with a SERE layer | part of the SERE layer |
| **SERE: `f && g`** (intersection) | `&&` for formula-level operands only | The SAME prefix matches both f and g (lengths must agree). For boolean operands Spot's own identities say `&&` and `&` coincide - that is exactly RFS's `&&`. No sequence-level intersection in RFS. | Only with a SERE layer | part of the SERE layer |
| **SERE: `f & g`** (NLM intersection) | none | Non-Length-Matching intersection: one of f, g matches a PREFIX of what the other matches. Genuinely sequence-level; no boolean collapse. | Only with a SERE layer (DFA product with prefix acceptance) | part of the SERE layer (LARGE) |
| **SERE: `f ; g`** (concatenation) - THE CORE GAP | no native operator; PARTIAL analogues: (a) universal bounded "whenever f, then g within N" = `always (f -> bounded_eventually[N] (g))` - native reactive obligation; (b) existential "f eventually followed by g" = witness-latch idiom: `var saw_f: bool init false` + `set saw_f = saw_f \|\| f` on every transition + `eventually (saw_f && g)`; (c) unbounded universal "every f is eventually followed by g" - NOT expressible (liveness under a temporal operator is skipped, 6.2) | Split the prefix into a part matching f and a continuation matching g. This is the operator RFS lacks entirely: RFS properties are anchored per-sample (always / one-shot-at-0 / implication-triggered), never "a pattern of samples occurs". The witness-latch idiom works only when f, g are plain expressions (no temporal content) and covers the existential case; it adds machine state that Spot's automata get for free. | Yes - a BOUNDED SERE subset is implementable: every bounded SERE matches a finite language, and online matching of a finite language is a small DFA stepped per sample - the same shape as RFS's existing obligation monitors. Suggested syntax: sequence literals in property position with Spot-compatible binding, e.g. `{f ; g}[]-> h` (universal suffix implication) and `{f ; g}!` (strong closure = "the pattern eventually completes"); unbounded `[*]` stays out of the subset | LARGE for the bounded subset (new IR layer + DFA construction + five-surface parity + docs); VERY LARGE if unbounded Kleene star is included (Buechi acceptance) |
| **SERE: `f : g`** (fusion) | none; collapses to `&&` for boolean operands (Spot identity `b1 : b2 = b1 && b2`) | Like concatenation but the two parts SHARE their boundary letter: f matches up to and including position k, g matches from k on. For boolean f, g the shared letter is just the conjunction at one position - hence the collapse. General fusion is sequence-level. | Only with a SERE layer (offset the second DFA by -1) | part of the SERE layer |
| **SERE: `f [*i..j]`** (bounded ;-iteration) | PARTIAL - `always[N] (f)` = f[*N] anchored at sample 0 for boolean f (f must hold at N consecutive samples from now); no general bounded iteration, no i > 0 lower bound as a sub-expression | f repeated between i and j times, concatenated. The top-level boolean case is RFS's `always[N]`; anything compositional (e.g. `(a ; b)[*2..3]`) has no referent. | With the bounded SERE layer (bounded iteration of a finite-language DFA is still finite) | part of the SERE layer |
| **SERE: `f [*i..]`** (unbounded ;-iteration / Kleene star) | none - RFS has NO Kleene star anywhere | f repeated i or more times, unboundedly. Produces an infinite language - matching it online requires omega-regular (Buechi) acceptance, the machinery Spot exists to build and RFS does not have. | Only with full Buechi support; NOT recommended - RFS's finite-state design and its liveness skeleton (3^L progress automata) are the bounded alternative for the patterns real specs need | VERY LARGE |
| **SERE: `f [:*i..j]` / `[:*i..]`** (:-iteration) | none | Iteration of FUSION instead of concatenation. Spot extension - not even in standard PSL (tl.pdf 2.5.1 notes this explicitly). Lowest priority of all SERE operators. | Only with the SERE layer, and only after fusion exists | part of the SERE layer (deprioritized) |
| **SERE: `first match(f)`** | none | f matches, and NO proper prefix of the matched word matches f (SVA-derived; Spot builds it by deleting transitions out of accepting states). Useful for "the FIRST time the pattern completes" properties. | Only with the SERE layer (accepting-state freeze is a one-line DFA transformation once DFAs exist) | part of the SERE layer |
| **SERE sugar: `b[->i..j]` / `b[=i..j]`** (SVA goto / followed-by-equality) | none | `b[->i..j]` = "b false for a while, then true at the i..j-th occurrence"; `b[=i..j]` adds b false again afterwards. Syntactic sugar over `!b[*0..] ; b[*i..j]` - needs the SERE layer to desugar into. | Only with the SERE layer (then free as sugar) | part of the SERE layer |
| **SERE sugar: `f ##[i..j] g`** (SVA delay/concatenation) | none; closest native relative is `bounded_eventually[N]` for the "within N steps" fragment, but not composable as a sequence operator | f, then a gap of i..j arbitrary letters, then g. Desugars to `f ; 1[*i-1..j-1] ; g` - again needs the SERE layer. | Only with the SERE layer (then free as sugar) | part of the SERE layer |
| **Binding: `{r}[]-> f`** (universal suffix implication) | for BOOLEAN r: `always (r -> f)` (safety f) and `always (r -> bounded_eventually[N] (f))` (bounded f) - DIRECT, this is RFS's reactive obligation form with task-8B trigger-time capture; for general SERE r: none | For EVERY prefix of the trace that matches r, f must hold from the match's last position on. The boolean-r case is exactly what RFS obligations implement (anchor at every sample where the trigger holds). General r needs sequence matching first. | Boolean r: exists. General r: with the SERE layer - the binding itself is then just "run the r-DFA, and on each accepting step activate the f-monitor" | boolean r: exists; general r: part of the SERE layer |
| **Binding: `{r}<>-> f`** (existential suffix implication) | none - RFS has no EXISTENTIAL anchor operator (top-level `bounded_eventually` is one-shot from sample 0 only, SEMANTICS 5.5) | For SOME prefix matching r, f must hold from the match's last position on. No RFS construct says "after some occurrence of a pattern" - obligations are universal (every trigger) or one-shot-at-0. Witness-latch simulation possible for simple boolean r (`eventually (saw_r && <f-from-here-on>)` - and the "from here on" part then needs its own latch, so the idiom degrades quickly). | With the SERE layer (existential activation of the f-monitor on first acceptance); a standalone `eventually_after(r) (f)` operator for boolean r would be a cheap precursor | LARGE with the SERE layer; boolean-r precursor: MODERATE |
| **Binding: `{r}`** (weak closure) | none | The trace satisfies {r} iff some finite prefix matches r, OR every prefix can still be EXTENDED into a match (liveness-flavored: an infinite trace that never completes r but could always potentially complete it satisfies {r} - tl.pdf 2.6.1's `a;a;a;...` example). No RFS concept corresponds. | Only with the SERE layer plus Buechi-style acceptance for unbounded r | VERY LARGE |
| **Binding: `!{r}`** (negated weak closure) | none; for boolean r collapses to `!r` (Spot identity) | Safety-flavored dual of {r}: no prefix matches r AND no extension of any prefix can match - "the pattern is impossible on this trace and all its continuations". | Only with the SERE layer (complement DFA + dead-state detection) | LARGE-VERY LARGE |
| **Binding: `{r}!`** (strong closure = `{r}<>-> 1`) | for BOOLEAN r: `eventually (r)` - DIRECT; for general r: none | "Some prefix of the trace matches r" - the sequence eventually completes. Boolean r is RFS's strong liveness verbatim. | Boolean r: exists. General r: with the SERE layer (acceptance = satisfaction) | boolean r: exists; general r: part of the SERE layer |
| **Binding: `{r}[]=> f` / `{r}<>=> f`** (off-by-one variants) | none | Defined by Spot as `{r ; 1}[]-> f` / `{r ; 1}<>-> f` - the obligation starts one sample AFTER the match ends. Pure sugar over concatenation + binding. | Free once the SERE layer exists (desugars to existing operators) | part of the SERE layer |
| **Quantifiers: `\exists a : f` / `\forall a : f`** | none - RFS has no proposition quantification (payload binding is value-level, a different mechanism with no Spot equivalent) | Quantify over atomic propositions: f must hold for some / every valuation of a. RFS atoms are open-ended boolean expressions - there is no closed set of propositions to range over, so the operator would have to be restricted to named atoms only. | Implementable only in a restricted form (quantification over a declared finite atom set, desugared to conjunctions/disjunctions); low value given pattern binding already covers the practical cases | MODERATE if restricted; not recommended |

## 2. SERE deep-dive (special interest)

**Why RFS has no SERE layer.** Spot's whole architecture is omega-regular-language
translation: SEREs are regular languages over finite words, bindings close them
into omega-regular properties, and everything compiles to a Buechi automaton.
RFS takes the opposite route - it never builds automata from formulas. Safety
properties compile to small online MONITORS (the shared MonitorPlan rendered by
every backend), liveness to per-leaf PROGRESS AUTOMATA (3^L product, SEMANTICS
6.4) checked on the completed reachable graph under fairness. A SERE would have
to be matched sample-by-sample inside that monitor world: bounded SEREs are
finite languages, so an online DFA suffices and fits the monitor architecture;
unbounded SEREs need Buechi acceptance, which is exactly the machinery RFS
deliberately avoids.

**What already covers SERE-shaped needs today.**
- Universal bounded "pattern then response": `always (trigger -> bounded_eventually[N] (body))`
  - the reactive obligation with trigger-time capture (task 8B) is a boolean-r
  instance of `{r}[]-> f`.
- Existential "pattern eventually happens": `eventually (expr)` for boolean
  patterns; witness-latch variables (`var saw: bool init false; set saw = saw ||
  expr`) for "first A then B" shapes - the idiom INEXPRESSIBLE.md documents for
  the C5 class.
- Consecutive-sample repetition: `always[N] (f)` = f[*N] at anchor 0.
- One-step history: `value_at(prev, e)` - a bounded past reference with NO Spot
  counterpart (Spot has no past operators at all).

**What a bounded-SERE extension would look like.** A new IR layer of sequence
nodes (`;`, `|`, `&&`, bounded `[*i..j]`, boolean leaves) validated to be
BOUND-ONLY, compiled per property to a deterministic matcher (subset construction
over the leaf monitors) that reports "matched at sample k" events; bindings then
reuse the existing obligation machinery: `{r}[]-> f` = activate an f-monitor on
every match event, `{r}!` = a liveness leaf satisfied by any match event. Five-
surface parity as usual (ref monitor, both generated backends via MonitorPlan,
in-process SMT, generated SMT). Effort LARGE - it is a new language layer, not an
operator.

**Recommendation.** Do not pursue unbounded SEREs (Kleene star, weak closure) in
RFS: that is Spot's territory and would import Buechi construction into a tool
whose design principle is finite, model-checkable formulas. If real specs start
needing multi-step pattern properties, add the BOUNDED subset first - it composes
with everything RFS already has (payload capture at match time would generalize
task 8B's trigger snapshots) and keeps every formula decidable by the existing
monitor + progress-automata pipeline.

## 3. Summary counts

Of the 35 distinct Spot input-language patterns tabulated:
- **8 have a direct RFS analogue**: X, F, G, W (until - RFS `until` IS weak
  until), the four boolean connectives, atoms (RHS richer), `{r}[]-> f` and
  `{r}!` for boolean r.
- **5 are definable today with zero implementation**: strong until U, weak
  release R, strong release M (all via `until` + `eventually`, per Appendix A
  identities), xor, iff.
- **4 are partial** (the n = 0 / anchor-0 / boolean cases exist, the general
  case does not): F[n:m], G[n:m], f[*i..j], f;g-as-universal-bounded-obligation.
- **4 are implementable without any new layer**: X[n], shifted F[n:m] /
  G[n:m] windows (one windowed-countdown generalization of the existing bounded
  operators, SMALL-MODERATE) and F[n:] (same plus an offset liveness leaf in
  the skeleton decomposition, MODERATE-LARGE).
- **12 require a SERE layer** (LARGE for the bounded subset, VERY LARGE if
  unbounded): ; : & [*i..j]-general [*i..] [:*] first-match, the SVA sugars,
  `{r}<>-> f` general-r, `{r}`, `!{r}`, off-by-one bindings.
- **2 are not applicable / not recommended**: X[!] (no finite-trace mode),
  quantifiers (no closed atom set; payload binding covers the practical cases).

RFS-only features with no Spot counterpart (for completeness): `value_at(now/
prev/trigger/trigger_prev)` sample-designated evaluation, payload pattern
binding and trigger-time capture, assumptions with handler policies (`assume`
+ on_error), nondeterministic mode, Tick/timers, bounded state-space checking
with truncation soundness.

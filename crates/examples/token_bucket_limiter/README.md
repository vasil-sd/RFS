# token_bucket_limiter - Token-bucket rate limiter FSM

## What it demonstrates
- A token-bucket rate limiter: tokens refill up to a fixed capacity (the burst bound), each
  admitted request consumes one token, and a request with no token available is throttled
  (delayed) instead of served. The safety core is the **token-balance guard**: a request is
  admitted only when a token is actually available, so the bucket can never be drained below
  zero - which is what keeps the admitted rate bounded by the configured rate and the burst
  bounded by the capacity. RFS features: bit-vector token accounting with a capacity cap,
  guarded transitions with explicit priorities for the refill/consume cases, and an
  arithmetic invariant (tokens stay within [0, capacity]) that pins "never exceed rate".
- The automaton is drawn from the standard token-bucket algorithm used by rate limiters
  (network shapers, API gateways). Rationale: arithmetic + window reasoning - the balance
  guard and the capacity cap together pin the core invariant that the admitted rate never
  exceeds the configured rate and the burst is bounded by the capacity.

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Idle : Refill(n), tokens + n <= capacity (tokens += n)
    Idle --> Idle : Refill(n), tokens + n > capacity (tokens = capacity)
    Idle --> Serving : Request, tokens > 0\nemit Admit (tokens -= 1)
    Idle --> Throttled : Request, tokens == 0\nemit Delay
    Serving --> Serving : Request, tokens > 0\nemit Admit (tokens -= 1)
    Serving --> Throttled : Request, tokens == 0\nemit Delay
    Serving --> Serving : Refill(n) (capped at capacity)
    Throttled --> Throttled : Request\nemit Delay
    Throttled --> Idle : Refill(n) (tokens restored)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 3 states, 2 events, 2 outputs,
the two variables, and the monitored property. Rationale: the analysis gate that runs
before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (19 states): `tokens_bounded` holds - the
bucket is never drained below zero and never refilled above the capacity, so the admitted
rate never exceeds the configured rate and the burst is bounded by the capacity. The
negative variant `fail.rfs` removes the token-balance guard so a request is admitted even
with no token - a pinned **property-violation** CE on `tokens_bounded` at step 1 (a Request
with tokens=0 is admitted, draining the bucket below zero so tokens wraps to 63 > capacity
8); `fixed.rfs` re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a rate limiter with
token-accounting arithmetic compiles to shippable gateway / shaper code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (token-balance guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/token_bucket_limiter
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test token_bucket_limiter   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=19`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=tokens_bounded step=1`; the CE
  shows a Request admitted with tokens=0, draining the bucket below zero so tokens wraps to
  63 (past the capacity of 8) - the rate limiter exceeding its configured rate. The fix
  re-adds the balance guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

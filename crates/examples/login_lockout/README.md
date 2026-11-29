# login_lockout - Authentication / login lockout FSM

## What it demonstrates
- An authentication / login-lockout state machine - the discrete auth flow of a
  PIN-protected device with MFA: Idle -> Authenticating (PIN entry, failures counted) ->
  MfaPending (the MFA step must complete before success) -> SessionActive (a session with
  a bounded lifetime that can be refreshed WITHIN the window) -> Expired; three bad PINs
  (or a failed MFA) engage LOCKOUT, which releases only after the cooldown elapses. The
  safety core is the **session-expiry guard on refresh**: a session that has reached the
  end of its window cannot be refreshed into continued access - it expires. RFS features:
  an auth-state machine with counter and timer variables, guarded transitions and explicit
  priorities, an output-anchored bounded-validity invariant (a refreshed token always
  carries a fresh full window), and lockout/validity counter invariants.
- The automaton is drawn from the standard PIN + MFA authentication flow of smart cards,
  HSMs and mobile devices (the failure-count lockout with cooldown, the out-of-band MFA
  step, and the bounded session lifetime with refresh). Rationale: auth-state safety +
  timers - "lockout engages after N failures and releases only after the cooldown", "a
  session expires and cannot be refreshed past its window (bounded validity)", and "MFA
  must complete before success".

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Authenticating : LoginReq (failures = 0)\nemit PromptPin
    Authenticating --> MfaPending : GoodPin\nemit PromptMfa
    Authenticating --> Authenticating : BadPin, failures + 1 < 3 (failures += 1)\nemit PromptPin
    Authenticating --> Locked : BadPin, failures + 1 >= 3 (lockout = 4)\nemit LockEngaged
    Authenticating --> Idle : Tick (failures = 0)
    MfaPending --> SessionActive : MfaOk (session_ttl = 7)\nemit GrantSession
    MfaPending --> Locked : MfaFail (lockout = 4)\nemit LockEngaged
    SessionActive --> SessionActive : Tick, session_ttl > 0 (session_ttl -= 1)
    SessionActive --> Expired : Tick, session_ttl == 0
    SessionActive --> SessionActive : RefreshReq, session_ttl > 0 (session_ttl = 7)\nemit IssueRefreshedToken
    SessionActive --> Expired : RefreshReq, session_ttl == 0\nemit RejectRefresh
    Locked --> Locked : Tick, lockout > 0 (lockout -= 1)
    Locked --> Idle : Tick, lockout == 0\nemit UnlockReady
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 6 states, 7 events, 7 outputs, the
three variables, and the three monitored properties. Rationale: the analysis gate that
runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (51 states): `no_refresh_past_expiry` holds -
a refresh is honored only within the window and rotates the token to a fresh full window,
so a session that reached the end of its window expires instead of being refreshed into
continued access; `session_validity_bounded` holds (the lifetime never exceeds the window);
and `lockout_cooldown_bounded` holds (the cooldown only counts down - lockout releases
exactly when it has fully elapsed). The negative variant `fail.rfs` removes the
session-expiry guard so a refresh is honored at ANY remaining lifetime and re-issues the
token WITHOUT rotating it - a pinned **property-violation** CE on `no_refresh_past_expiry`
at step 5 (a session granted with ttl 7 ticks down to 6, then a RefreshReq re-issues the
token leaving ttl at 6 - an unrotated refresh that also fires past expiry); `fixed.rfs`
re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: an auth-state machine
with failure counters, cooldowns and session lifetimes compiles to shippable
authentication-service code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (session-expiry guard on refresh removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/login_lockout
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test login_lockout   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=51`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_refresh_past_expiry step=5`;
  the CE shows a session ticking down to ttl 6 and a RefreshReq re-issuing the token
  without rotating it - a refresh honored outside the window discipline. The fix re-adds
  the expiry guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

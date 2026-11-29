# oauth2_authcode - OAuth2 authorization-code grant FSM

## What it demonstrates
- The OAuth2 (RFC 6749) authorization-code grant as a per-client state machine: Idle ->
  Authorizing (a redirect is sent carrying a freshly generated state parameter) ->
  CodeReceived (the authorization server's reply echoed a MATCHING state, so the code is
  accepted) -> TokenIssued (the code was exchanged for an access token with a bounded
  lifetime) -> Revoked. The safety core is the **state-check guard**: a token may be
  issued only after a code reply whose state parameter matches the one we generated -
  this is what defeats the CSRF / code-injection attack on the grant. RFS features: a
  staged credential-exchange machine with guarded transitions and explicit priorities, an
  output-anchored safety invariant (no `IssueToken` without a verified state), a
  same-step input/output correlation written with a task-5B formula binding
  (`input_is(CodeReply(R(s, c))) && output_has(RejectCode) -> s != expected_state`), and
  a bounded-liveness property under an assumption.
- The automaton is drawn from RFC 6749 section 4.1 (the authorization-code grant): the
  client redirects the user-agent to the authorization endpoint with a `state` parameter,
  the server replies with a code that echoes `state`, and the client exchanges the code
  for tokens at the token endpoint. Rationale: staged credential exchange with a
  CSRF/replay invariant - "no token without a valid code AND a matching state", "a
  refresh rotates the token (no reuse)", and "revocation is honored" (the revoked state
  is terminal).

## The machine
```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Authorizing : StartAuth (expected_state = 5)\nemit SendRedirect
    Authorizing --> CodeReceived : CodeReply, s == expected_state (code = c, state_matched = true)
    Authorizing --> Idle : CodeReply, s != expected_state\nemit RejectCode
    CodeReceived --> TokenIssued : ExchangeReq (token_ttl = 7)\nemit IssueToken(Code(code))
    TokenIssued --> TokenIssued : RefreshReq, token_ttl > 0 (token_ttl = 7)\nemit IssueRefreshedToken
    TokenIssued --> TokenIssued : RefreshReq, token_ttl == 0\nemit RejectRefresh
    TokenIssued --> Idle : Tick, token_ttl == 0\nemit TokenExpired
    TokenIssued --> Revoked : RevokeReq\nemit RevokeAck
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 5 states, 6 events, 7 outputs, the
four variables, and the four monitored properties plus the assumption. Rationale: the
analysis gate that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (177 states): `no_token_without_matching_state`
holds - a token is issued only after a code reply whose state matched, so the CSRF /
code-injection attack on the grant is impossible; `rejected_reply_mismatched` holds (a
code reply rejected on the spot always carried a mismatched state - the task-5B binding
correlates the input payload with the output at the same step); `refresh_rotates` holds
(a refreshed token always carries a fresh full window, no reuse); and under the
`server_replies` assumption `auth_completes` holds (the authorization attempt leaves
Authorizing within bounded steps). The negative variant `fail.rfs` removes the state-check
guard so ANY code reply is accepted and `state_matched` is never set - a pinned
**property-violation** CE on `no_token_without_matching_state` at step 3 (StartAuth, then a
CodeReply with state 0 against expected 5 is accepted into CodeReceived, then ExchangeReq
issues the token unverified); `fixed.rfs` re-adds the guard and re-runs to PASS.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their reports
are **byte-identical** to each other and to mc-ref. The failing variant's CE is identical
across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a staged
credential-exchange machine with state-parameter arithmetic compiles to shippable
identity-provider / client code in both backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (state-check guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/oauth2_authcode
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test oauth2   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=177`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=no_token_without_matching_state step=3`;
  the CE shows StartAuth generating state 5, a CodeReply carrying state 0 being accepted
  into CodeReceived with state_matched still false, and ExchangeReq issuing the token -
  a token without a verified state. The fix re-adds the guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

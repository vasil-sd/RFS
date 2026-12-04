# raft_election_log - Raft leader election & log replication FSM

## What it demonstrates
- A single-node view of the Raft (Ongaro & Ousterhout) consensus machine: the
  follower / candidate / leader roles, request-vote and append-entry RPCs, and
  heartbeat preemption. The safety core is the **majority-vote guard**: this node
  declares itself leader only once it holds a quorum (3 of 5) of the votes for its
  term - which is exactly what keeps **at most one leader per term**. The log index
  is monotonic: an append-entry only advances `last_log_index`, so a committed entry
  is never lost (stated natively with `value_at(prev)` - every emitted `AppendEntry`
  was a genuine forward advance: its index strictly exceeds the PRE-step log index).
  RFS features: mutual exclusion over time (a counter invariant on the votes held),
  a log-append invariant stated natively with `value_at(prev, last_log_index)`, and
  guarded transitions with explicit priorities for the overlapping vote-grant cases.
- The automaton is drawn from the Raft paper's election and replication state
  machines (Figure 2 / Figure 5). Rationale: this is the strongest distributed-safety
  teaching example in the set - "at most one leader per term" is the canonical
  mutual-exclusion-over-time property, and the log-index monotonicity is the
  committed-entries-never-lost invariant.

## The machine
```mermaid
stateDiagram-v2
    [*] --> Follower
    Follower --> Candidate : ElectionTimeout (term += 1, votes = 1)\nemit RequestVote
    Follower --> Follower : VoteReq(t > term) (term = t)\nemit GrantVote
    Follower --> Follower : VoteReq(t <= term)\nemit RejectVote
    Candidate --> Leader : VoteGranted, votes + 1 >= 3\nemit DeclareLeader
    Candidate --> Candidate : VoteGranted, votes + 1 < 3 (votes += 1)
    Candidate --> Follower : VoteReq(t > term) (term = t, votes = 0)\nemit GrantVote
    Candidate --> Follower : Heartbeat(t >= term) (term = t, votes = 0)
    Leader --> Leader : AppendOk(idx > last_log_index) (last_log_index = idx)\nemit AppendEntry
    Leader --> Leader : AppendOk(idx <= last_log_index) (ignored)
    Leader --> Follower : Heartbeat(t > term) (term = t, votes = 0)
```

## RFS modes demonstrated
### Specification & analysis (`rfs validate`, `rfs info`)
The spec parses and validates; `rfs info` reports the 3 states, 6 events, 5 outputs,
the four variables, and the two monitored properties. Rationale: the analysis gate
that runs before any codegen/MC.

### Model checking - in-process (`rfs mc-ref`, exact)
`pass.rfs` model-checks to **PASS complete** (8064 states): `single_leader_per_term`
holds - this node is Leader only while it holds a majority (votes >= 3), so two nodes
can never both believe they won the same term - and `log_append_only_advances` holds
(every emitted AppendEntry advanced the log index, so committed entries are never
lost). The negative variant `fail.rfs` removes the majority-vote guard so a single
grant (this node's own vote plus one) declares it leader - a pinned **property-
violation** CE on `single_leader_per_term` at step 2 (ElectionTimeout -> Candidate with
votes=1, then one VoteGranted -> Leader with votes=2 < 3); `fixed.rfs` re-adds the
guard and re-runs to PASS.

> **Simplification note.** Raft's *leader-completeness* liveness ("an available node
> eventually becomes leader") was deliberately omitted: it requires a strong
> availability assumption (no higher-term preemption while candidate) that interacts
> with the vote-grant timing in a way that is fragile to model at this single-node
> abstraction. The two safety invariants above are the flagship distributed-safety
> properties and are what the negative defect targets.

### Model checking - generated binaries (rust + c)
Both backends' MC binaries are generated, compiled, and run in exact mode; their
reports are **byte-identical** to each other and to mc-ref. The failing variant's CE
is identical across all three engines.

### Production code generation (rust + c)
`rfs codegen rust production` and `rfs codegen c production` both compile the FSM
warning-free - the generated-C compiler-agnosticism bar. Rationale: a consensus
election machine with quorum arithmetic compiles to shippable controller code in both
backends.

## Files layout
| File | Role |
|---|---|
| `pass.rfs` | the valid spec that model-checks to PASS complete |
| `fail.rfs` | the one-defect variant (majority-vote guard removed) - pinned CE |
| `fixed.rfs` | the corrected spec (= pass.rfs) that re-runs to PASS |
| `run.sh` | drives all demonstrated RFS modes |
| `captures/` | pinned text + JSON counterexamples / diagnostics |
| `README.md` | this walkthrough |

## Build / run / test
Prerequisites: the project toolchain (see `TOOLCHAIN.md`) and gcc. Then:
```sh
cd crates/examples/raft_election_log
./run.sh                 # drives validate/info, mc-ref exact, both-backends MC + production
cargo test --test example_projects_test raft_election_log   # the pinned test leg
```

## Expected results
- `rfs mc-ref pass.rfs` -> `status=pass-complete states=8064`.
- `rfs mc-ref fail.rfs` -> `reason=property-violation label=single_leader_per_term step=2`;
  the CE shows ElectionTimeout (votes=1) then a single VoteGranted declaring Leader with
  votes=2 < 3 - a node leading without a majority. The fix re-adds the `votes + 1 >= 3`
  guard and re-runs to PASS.
- Both generated MC backends agree byte-for-byte; both production backends compile
  warning-free.

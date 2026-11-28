# Phase 18, Task 5E - Implementation details

> Written for a future LLM session: after reading `START.md`, the
> `docs/roadmap/` set (`INTRO.md` + `PROTOCOL.md` + `FORMATTING.md`) and this file,
> the assistant must be able to start implementation of the task immediately without
> re-deriving scope.

## Goal
Adopt the task-5D terminal-state feature across the project's OWN examples, docs, and
schema fixtures - so the feature is demonstrated on real educational specs and the now-obsolete
"add an absorbing self-loop to avoid deadlock" workaround narrative is retired. This is an
audit-then-fix follow-up: the audit (already performed, findings recorded below) found that
(1) the spec-json schema already supports both `terminal_states` and task-3L's `cast` kind but
the CI fixtures never exercise them; (2) six examples are genuine terminal-state rewrite
candidates (four true sinks that currently deadlock, two self-loop sinks); and (3) FAQ.md
section 4 still carries the pre-5D deadlock-of-terminal wording and recommends self-loops as
the first fix. Effort MODERATE - mostly mechanical rewrites + capture/training/pin regeneration
+ a doc sweep.

## Context
Task 5D implemented `terminal <State>` (a state in which traces may END normally, not a
deadlock). This task makes the project use its own feature. The audit that scoped this task
found three gaps:

**Gap 1 - schema fixtures do not exercise the new fields.** The committed spec-json schema
(`crates/examples/json_schema_ci/work/schemas/spec-json.json`) ALREADY supports both the
additive `terminal_states` key (an optional array of strings - verified ABSENT from the module
object's `required` list, so old documents still validate) and task 3L's `cast` expression kind
(`{kind:"cast", width:<int>, expr:<expr>}`). A real document containing BOTH was validated
cleanly under `python3 -m jsonschema`. BUT the CI fixtures `crates/examples/json_schema_ci/
{pass,fail}.rfs` contain NEITHER a terminal state NOR a cast, so the `validate.sh` schema check
never actually tests those two fields. If a future change broke the schema's handling of either,
CI would not catch it.

**Gap 2 - examples that should use terminal states.** A full scan of all 53 valid examples plus
every `crates/examples/*` spec for no-exit (sink) states found:

- TRUE SINKS - a state with NO outgoing transitions that currently FAILS exact MC with
  `reason=deadlock`. Declaring it `terminal` makes the machine PASS (its properties still hold
  on the paths to the sink). Confirmed deadlocking today:
  - `examples/valid/04_tcp_handshake_like.rfs` - `Established` (a finished handshake)
  - `examples/valid/15_bounded_eventually.rfs` - `Complete`
  - `examples/valid/16_next_property.rfs` - `B`
  - `examples/valid/42_bounded_liveness_protocol.rfs` - `Done`
- SELF-LOOP SINKS - a state that is already an absorbing sink but only PASSES because of
  artificial self-loop arms added to avoid deadlock. Declaring it `terminal` lets those
  self-loops be DELETED (a pure simplification, no semantic change):
  - `examples/valid/43_sliding_window.rfs` - `Done` has `Done on Tick -> Done` and
    `Done on Ack(...) -> Done` (both pure self-loops)
  - `crates/examples/quic_loss_recovery/{pass,fail,fixed}.rfs` - `Done` has `Done on RecvAck ->
    Done` and `Done on Tick -> Done` (both pure self-loops)
- NOT candidates (rewriting would defeat the teaching purpose): `23_dead_state.rfs` (`Dead` - a
  deadlock demo), `crates/examples/mc_deadlock_fail/04_tcp_handshake_like.rfs` (the deadlock
  NEGATIVE control - must keep deadlocking), `crates/examples/invalid_spec_diagnosis/*`, and the
  incidental syntax/structure demos `27_trailing_commas`, `28_comments`, `29_empty_module`,
  `30_multi_module`.
- Borderline (evaluate per-case, likely LEAVE): `39_endpoint_protocol.rfs` + `41_property_
  monitors.rfs` (`Closed` - may be an intentional re-openable protocol state rather than a true
  terminal). Reset-edge states are INTENTIONAL re-runnability via an explicit Reset input and are
  NOT terminal candidates: `51_lifted_syntax` (`Done on Reset -> Idle`), `printer_thermal`
  (`Done on Reset -> Idle`), `sip_call_signaling` (`Terminated -> Invited`).

**Gap 3 - docs still teach the old workaround.** `docs/user/FAQ.md` section 4 ("Why does my
working spec fail MC with deadlock?") still (a) cites "a terminal state with no outgoing
transitions" as the canonical deadlock example, (b) recommends absorbing self-loops as the
FIRST-preference fix, and (c) lists specs 04/15/16/42 as failing exact MC with deadlock - all of
which becomes obsolete once those specs adopt `terminal` and the FAQ recommends it first.

## Scope
- IN: the json_schema_ci fixture update; the six example rewrites (04/15/16/42/43 + quic_loss_
  recovery x3) with their capture/training/pin regeneration; the FAQ.md section 4 rewrite; a
  docs/user sweep (EXAMPLES.md, PROPERTIES.md, USAGE.md, README.md) for stale self-loop advice.
- OUT: changing any MC-engine or validator behaviour (that was task 5D); rewriting the NOT-
  candidate examples; adding NEW examples (53_terminal_states.rfs already exists from 5D).

## Planned actions
1. **Schema fixtures (Gap 1).** Add a `terminal <State>` declaration and a task-3L explicit cast
   (`bit<N>(expr)`) to `crates/examples/json_schema_ci/pass.rfs` so the emitted IR JSON carries
   both `terminal_states` and a `cast` expression. Confirm `validate.sh` (python3 + jsonschema)
   still passes - proving the schema accepts both new fields on a real document. Leave fail.rfs
   as the negative control (it must still be rejected by validation, not by the schema).
2. **True-sink rewrites (Gap 2a).** For each of `04_tcp_handshake_like`, `15_bounded_eventually`,
   `16_next_property`, `42_bounded_liveness_protocol`: add `terminal <SinkState>` and confirm the
   spec now model-checks `pass-complete` under exact MC (it deadlocked before). Verify each spec's
   properties still hold on the paths to the sink (a liveness property like `eventually (state ==
   Done)` must still be satisfiable - it is, since the sink is reachable). These are fenced into
   the training set and generated-code tests, so regenerate snippets + the generated code after.
3. **Self-loop rewrites (Gap 2b).** For `43_sliding_window` and `quic_loss_recovery/{pass,fail,
   fixed}`: add `terminal Done` and DELETE the pure self-loop arms (`Done on ... -> Done`). Confirm
   the specs still model-check `pass-complete` (now with fewer transitions - the summary's
   transition count drops). For 43, update the pinned stdout in `tests/backend_parity_test.rs::
   mc_liveness_example_43_exact_parity` (the state/transition counts change). For quic_loss_recovery,
   regenerate ALL 13 byte-pinned capture files under `crates/examples/quic_loss_recovery/captures/`
   via its run.sh / the example_projects_test.
4. **FAQ rewrite (Gap 3).** Rewrite `docs/user/FAQ.md` section 4: recommend `terminal <State>` as
   the FIRST-preference fix for a genuine DONE state (before self-loops); replace the stale "a
   terminal state with no outgoing transitions" canonical-deadlock sentence with the post-5D rule
   (a no-exit state deadlocks ONLY if it is not declared terminal); update the failing-spec list
   (04/15/16/42 now PASS, so they move from "fail with deadlock" to "use terminal").
5. **docs/user sweep.** Check `EXAMPLES.md` (reference the rewritten examples + 53_terminal_states),
   `PROPERTIES.md` (liveness-at-a-terminal-end is weak/vacuous - note it where bounded_eventually /
   until are discussed), `USAGE.md` and `README.md` (any self-loop-workaround advice should point at
   `terminal`). Update only where the old workaround is actually recommended.
6. **Regenerate + verify.** Regenerate training snippets + aggregate (`cargo test-training` green),
   regenerate generated code (`cargo test-generated-code` green - the count moves only because the
   rewritten specs change, which is expected), update any remaining test pins, and run the full
   matrix (build / test / clippy / fmt / inventory audit EXACT / sync-check / dev_docs_test /
   docs_md_test).

## Task deliverables
- `crates/examples/json_schema_ci/pass.rfs` carrying a terminal state + a cast (schema-exercised).
- Six rewritten example specs using `terminal` (04/15/16/42/43 + quic_loss_recovery x3), each
  model-checking as expected.
- Regenerated captures (quic_loss_recovery), training snippets, and test pins.
- Rewritten FAQ.md section 4 + the docs/user sweep.
- `PHASE_18_TASK_5E_STATUS.md` per FORMATTING.md section 6.2.

## Task exit criteria
- `json_schema_ci` validates a document that carries BOTH `terminal_states` and a `cast` expression
  (the two new schema fields are actually exercised in CI).
- Every true-sink rewrite (04/15/16/42) model-checks `pass-complete` under exact MC where it
  deadlocked before; every self-loop rewrite (43 + quic_loss_recovery) still passes with the
  self-loops deleted.
- The deadlock NEGATIVE control (`mc_deadlock_fail/04_tcp_handshake_like`) STILL deadlocks (untouched).
- All captures / training snippets / test pins regenerated and green; `cargo test-training`,
  `cargo test-generated-code`, and the full matrix pass; inventory audit EXACT; sync-check clean.
- FAQ.md section 4 recommends `terminal` first and no longer cites a terminal state as a deadlock;
  docs/user carries no stale self-loop-workaround advice.

## Non-goals
- No MC-engine or validator behaviour change (task 5D's scope).
- No rewrite of the NOT-candidate examples (23_dead_state, mc_deadlock_fail, invalid_spec_diagnosis,
  the syntax/structure demos) - their sinks are incidental to the teaching point.
- No conversion of reset-edge states (51_lifted_syntax, printer_thermal, sip_call_signaling) - the
  explicit Reset input is intentional re-runnability, not a terminal end.
- No NEW examples (53_terminal_states.rfs already exists from task 5D).

## Task corrections (optional)

| Correction | Description + rationale |
|------------|-------------------------|
| Three spec-43-driven example crates needed quiescence updates | The plan's action 6 said "update any test pins" but did not name the example CRATES that generate their FSM from spec 43 and drive it to Done: `async_handler` (futures Stream), `sync_handler` (channel), and `c_sync_handler` (C). Each had a "quiescence tick" phase that stepped a Tick at Done expecting it absorbed (the old self-loop). With Done terminal, that tick is now an unexpected event (a normal end), so each driver was updated to expect the terminal-end outcome (`AsyncOutcome::Error` / `ChannelOutcome::Error` / `RFS_UNEXPECTED_EVENT`) instead of an absorbed no-output step. |
| benchmark_mc_test + backend_parity pins re-pinned | 43's BFS metrics dropped (94/188/22 -> 90/178/21) when its two Done self-loops were removed, so `benchmark_mc_test::pin_for` and the `backend_parity_test` Pinned table + pass/fail split (16/9 -> 20/5) were re-pinned. The `mc_json_five_status_reason_cases` deadlock case moved from example 04 (now passes) to example 41 (still a non-terminal Closed sink). |

## Other information
- The audit commands that produced the findings: a python scan of every `examples/valid/*.rfs` and
  `crates/examples/*/*.rfs` computing no-exit states (`states - transition_sources`); `rfs mc-ref
  --mode exact` on each true-sink candidate to confirm the deadlock; `python3 -m jsonschema` on a
  probe document carrying both new fields. The borderline cases (39/41 Closed) should be judged by
  reading whether the protocol intends Closed to be re-openable - if it has no re-open edge, it is a
  true terminal and may be converted; if the protocol can restart from Closed, leave it.

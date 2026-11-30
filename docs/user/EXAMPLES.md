# Examples Walkthrough

Curated walkthroughs of the example specs in [examples/valid/](../../examples/valid/):
what each one demonstrates, its state machine as a diagram, and what exact model
checking says about it (real `rfs mc-ref` results from this repository). Syntax
primer: [LANGUAGE.md](LANGUAGE.md); properties: [PROPERTIES.md](PROPERTIES.md).

**Table of contents**

1. [How to use the examples](#1-how-to-use-the-examples)
2. [01 - trivial two-state machine](#2-01---trivial-two-state-machine)
3. [03 - timeout and retry](#3-03---timeout-and-retry)
4. [04 - TCP-handshake-like endpoint](#4-04---tcp-handshake-like-endpoint)
5. [43 - sliding-window ARQ (deep dive)](#5-43---sliding-window-arq-deep-dive)
6. [44 - token ring](#6-44---token-ring)
7. [45 - elevator](#7-45---elevator)
8. [47 - HTTP/2-like stream state machine](#8-47---http2-like-stream-state-machine)
9. [48 - USB-like control transfer](#9-48---usb-like-control-transfer)
10. [49 - CAN-like arbitration and error states](#10-49---can-like-arbitration-and-error-states)
11. [The TLA+ adaptations](#11-the-tla-adaptations)
12. [Other examples - the real-world FSM catalogue](#12-other-examples---the-real-world-fsm-catalogue)

## 1. How to use the examples

```sh
rfs validate --input rfs examples/valid     # all 50 valid specs parse + validate, exit 0
rfs mc-ref examples/valid/43_sliding_window.rfs   # model-check one in-process
rfs diagram --format table examples/valid/03_timeout_retry.rfs   # text transition matrix
```

Dropping a new `.rfs` file into `examples/valid/` (or `examples/invalid/`) is
all it takes to join the file-driven test suite - no test-code change.

| Spec | Demonstrates | Exact MC result |
|---|---|---|
| 01 | minimal two-state machine | PASS, 2 states |
| 03 | guards on a timer variable, Tick timeouts | PASS, 8 states |
| 04 | payload events, properties + assumption, terminal state | PASS, `Established` is a declared terminal |
| 43 | sliding-window ARQ, liveness, input abstraction, terminal state | PASS, 90 states |
| 44 | token ring, concrete wide field stress | PASS, 26113 states |
| 45 | priorities everywhere, bounded vs unbounded liveness sizing | PASS, 8082 states |
| 47 | HTTP/2-like stream FSM, wrap-detection guards | PASS, 434 states |
| 48 | USB control transfer, NAK retry ceiling, absorbing error state | PASS, 104 states |
| 49 | CAN arbitration + error-counter bands | PASS, 240 states |

## 2. 01 - trivial two-state machine

[01_trivial_two_state.rfs](../../examples/valid/01_trivial_two_state.rfs) is the
smallest possible spec: two states, one input, a version header.

```rfs
module trivial {
  enum State { A, B }
  initial A
  event Go
  transition A on Go { next B; }
  transition B on Go { next A; }
}
```

```mermaid
stateDiagram-v2
    [*] --> A
    A --> B : Go
    B --> A : Go
```

Every input is handled in every state, so there are no unexpected terminations
and no deadlock: `PASS (complete)`, 2 states, 2 transitions, max depth 1.

## 3. 03 - timeout and retry

[03_timeout_retry.rfs](../../examples/valid/03_timeout_retry.rfs): the canonical
timer pattern - a `bit<3>` countdown decremented on `Tick`, with two guarded
arms (retry while time remains, drop when exhausted).

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Sending : Send (timer = 3)
    Sending --> Idle : Ack
    Sending --> Sending : Tick, timer > 0 (timer -= 1, emits Retry)
    Sending --> Idle : Tick, timer == 0 (emits Drop)
```

The two `Tick` arms share a pattern with different guards and NO priorities -
the validator would warn on such a pair; here the guards are disjoint
(`timer > 0` vs `timer == 0`) so first-match-in-source-order is safe. Result:
PASS, 8 states (2 states x timer values that matter).

## 4. 04 - TCP-handshake-like endpoint

[04_tcp_handshake_like.rfs](../../examples/valid/04_tcp_handshake_like.rfs):
payload events (`Recv(Ack(ack_seq: bit<4>))`), a guarded match against the
sequence number, and the three property forms in one spec:

```rfs
prop syn_ack : always (input_is(Recv(Syn)) -> output_has(Send(SynAck))) ;
prop timeout_progress : always (state == SynSent -> bounded_eventually[10] (state != SynSent)) ;
assume env_tick : always (bounded_eventually[5] (input_is(Tick))) ;
```

```mermaid
sequenceDiagram
    participant P as peer
    participant E as endpoint
    P->>E: Recv Syn
    E-->>P: Send SynAck (seq = 1)
    Note over E: state SynSent, timer counts down on Tick
    P->>E: Recv Ack with ack_seq == seq
    Note over E: state Established
```

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> SynSent : Recv Syn (emits Send SynAck)
    SynSent --> Established : Recv Ack, ack_seq == seq
    SynSent --> SynSent : Tick, timer > 0 (timer -= 1)
    SynSent --> Idle : Tick, timer == 0 (emits Drop)
```

**Terminal state:** `Established` is declared `terminal` (task 5D) - a finished
handshake is a genuine DONE state, so traces may end there normally. Exact MC
reports `PASS (complete)`: before task 5D this spec deadlocked at `Established`
(a no-exit state with no surviving successor for ANY input), the single most
common "my spec works but MC fails" situation - see
[FAQ.md](FAQ.md#why-does-my-working-spec-fail-mc-with-deadlock). Declaring the
sink `terminal` is now the preferred fix over adding absorbing self-loop arms.

## 5. 43 - sliding-window ARQ (deep dive)

[43_sliding_window.rfs](../../examples/valid/43_sliding_window.rfs) is the
protocol behind the example crates (sync_handler / async_handler /
c_sync_handler all drive it end to end). A sender with a window of 4 over
sequence numbers 0..8; time is modeled by `Tick`; on each tick the sender
either sends the next frame (while there is room) or the receiver acknowledges
the oldest unacked frame.

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Active : Tick
    Idle --> Idle : out-of-band Ack dropped
    Active --> Done : Tick, all 8 sent and acked (priority 2)
    Active --> Active : Tick, room in window - emits SendFrame, next_seq += 1 (priority 1)
    Active --> Active : Tick, unacked frames remain - emits RecvAck, acked += 1
    Active --> Active : out-of-band Ack dropped
    Done --> Done : any input absorbed
```

```mermaid
sequenceDiagram
    participant S as sender (spec 43)
    participant R as receiver (abstracted into Tick arms)
    Note over S: Idle, Tick wakes it to Active
    S->>R: SendFrame seq 0
    S->>R: SendFrame seq 1
    R-->>S: RecvAck seq 0
    S->>R: SendFrame seq 2
    Note over S,R: ... window never exceeds 4 unacked frames ...
    R-->>S: RecvAck seq 7
    Note over S: next_seq == 8 and acked == 8 -> Done
```

Key ideas to notice:

- **Priorities order overlapping guards:** the completion arm (priority 2)
  beats the send arm (priority 1) when both could fire on the same Tick.
- **Input abstraction in action:** `Ack(Seq(seq: bit<4>, checksum: bit<32>))`
  - neither field is referenced by any guard/emit/assignment, so the model
  checker collapses BOTH to single representative values. The state space is
  independent of the checksum's width (94 states, not 94 x 2^32).
- **Liveness under an assumption:** `prop terminates : eventually (state ==
  Done)` plus `assume env_tick` - completion is PROVEN only because the
  environment keeps ticking. Relax it (`--assumes none`) and the proof no
  longer applies.
- **Terminal state:** `Done` is declared `terminal` (task 5D) - the protocol has
  finished, so traces end there normally instead of needing absorbing self-loop
  arms to avoid a reported deadlock (see spec 04 above for the same pattern).

Result: `PASS (complete)`, 90 states / 178 transitions / max depth 21. Run the
real session (both exit 0 and print byte-identical data lines - 19 ticks,
frames/acks [0..8], 5 dropped out-of-band acks, max window 4):

```sh
cargo run -p sync_handler                       # Rust, over std mpsc channels
make -C crates/examples/c_sync_handler run RFS_BIN=$PWD/target/debug/rfs   # C mirror (bare `rfs` on PATH works too)
```

## 6. 44 - token ring

[44_token_ring.rfs](../../examples/valid/44_token_ring.rfs): a single state,
four ring positions in a `bit<2>` variable. The token passes one node per Tick
(`holder + 1` wraps 3 -> 0); a node with a pending request is granted when the
token arrives.

```mermaid
flowchart LR
    N0[node 0] --> N1[node 1]
    N1 --> N2[node 2]
    N2 --> N3[node 3]
    N3 --> N0
```

Properties: a safety invariant (`holder_no_request` - the current holder never
has a pending request), three unbounded liveness properties (each startup
request is eventually granted), and one BOUNDED per-instance property (node 1's
request is granted within 25 samples of being set).

**Abstraction stress, by design:** `Request` carries a `bit<16>` payload the
protocol never inspects - abstraction collapses it to one value. The token's
carried frame ID (`data: bit<8>`) IS concrete (updated every pass) and
multiplies the state space by 256 - the contrast is the point. Result:
`PASS (complete)`, 26113 states / 104452 transitions / max depth 268.

## 7. 45 - elevator

[45_elevator.rfs](../../examples/valid/45_elevator.rfs): four floors, up/down
call vectors as `bit<8>` masks, one floor moved per Tick, priorities 1-3
ordering serve/move/reverse arms in every state. Two calls wait at startup (up
at floor 2, down at floor 3).

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Up : Tick, a call waits above
    Idle --> Down : Tick, a call waits below
    Idle --> Idle : Tick, no call anywhere
    Up --> Idle : Tick, call at current floor (serves it)
    Up --> Up : Tick, keep going up
    Up --> Down : Tick, top reached and a call waits below
    Down --> Idle : Tick, call at current floor (serves it)
    Down --> Down : Tick, keep going down
    Down --> Up : Tick, bottom reached and a call waits above
```

Properties: `idle_no_local_call` (safety - the elevator never idles while a
passenger waits at its floor) and two unbounded liveness properties for the
startup calls. Two deliberate design notes in the header comments:

- **Per-instance bounded liveness was kept OUT of this spec on purpose:** each
  `always (pending -> bounded_eventually[N] ...)` obligation adds about N
  countdown states to every configuration where the bit is set - two bound-80
  obligations blew this spec past the sizing target (1M+ states). The bounded
  form lives in spec 44 instead.
- **ONE environment assumption:** two independent bounded-eventually assumptions
  over disjoint event sets admit prefixes where both deadlines land on the same
  sample - no single input can satisfy both, so every successor is pruned and
  exact MC reports a SPURIOUS deadlock. A real modeling trap, documented in the
  spec.

Result: `PASS (complete)`, 8082 states under its own assumption; with
`--assumes none` it FAILs liveness (`up2_served`) - see
[MODEL_CHECKING.md section 6](MODEL_CHECKING.md#counterexamples).

## 8. 47 - HTTP/2-like stream state machine

[47_http2_stream.rfs](../../examples/valid/47_http2_stream.rfs): a single-
endpoint abstraction of one HTTP/2 stream. `send_window` (`bit<5>`, initial 16)
is the peer's flow-control grant; `SEND_DATA(w)` consumes w; `WINDOW_UPDATE(w)`
adds w, CAPPED at the representable maximum - the cap arm fires exactly when
the bit<5> sum would wrap (`send_window + w < send_window`, wrapping arithmetic
as a wrap detector). `Closed` absorbs every input via self-loop arms (it is not
declared `terminal` - the stream model keeps it as an absorbing sink).

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Open : SendData with w > 0 and room in window
    Open --> HalfClosedRemote : EndStream from the peer
    Open --> HalfClosedLocal : local Ack - application done sending
    HalfClosedRemote --> Closed : local Ack
    HalfClosedLocal --> Closed : EndStream from the peer
    Open --> Closed : RstStream
    HalfClosedLocal --> Closed : RstStream
    HalfClosedRemote --> Closed : RstStream
    Closed --> Closed : any input absorbed
```

Properties: `closed_terminal` (a `next`-based invariant), `rst_goes_closed`,
`grant_only_when_alive`, and a bounded liveness property - after the local half
closes, the stream reaches Closed within 8 samples, supported by the
`peer_ends` assumption. Result: `PASS (complete)`, 434 states / 21857
transitions / max depth 7.

## 9. 48 - USB-like control transfer

[48_usb_control_transfer.rfs](../../examples/valid/48_usb_control_transfer.rfs):
device-side abstraction of one control transfer (fixed length-4 payload). SETUP
opens it; `DATA(n)` delivers n bytes - the packet carrying the LAST remaining
byte completes the data stage; NAK grows a retry counter and a NAK at the
`bit<2>` ceiling (3) aborts into Error.

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> SetupSent : Setup (emits SetupReceived)
    SetupSent --> DataStage : Data with n < data_left
    SetupSent --> StatusStage : Data with n == data_left (emits DataComplete)
    DataStage --> DataStage : Data with n < data_left
    DataStage --> StatusStage : Data with n == data_left (emits DataComplete)
    SetupSent --> Error : fourth consecutive Nak
    DataStage --> Error : fourth consecutive Nak
    SetupSent --> Stalled : Stall
    DataStage --> Stalled : Stall
    StatusStage --> Idle : Ack (emits StatusAcked) or Reset
    Stalled --> Idle : Reset (emits ResetDone)
    Error --> Error : Data-phase bus activity absorbed
```

Properties: `no_double_setup`, `status_only_when_complete`, `error_terminal`
(all safety) and `completes_after_setup` - a started transfer reaches
StatusStage or Stalled within 16 samples, a TIGHT bound derived from the
`env_progress` assumption (worst case: four 1-byte packets each delayed to the
assumption deadline). The `Error` state is absorbing for DATA-phase activity on
purpose (host re-initialization out of scope) - and deliberately does NOT absorb
SETUP, which keeps `no_double_setup` provable when Error becomes reachable via
`--assumes none`. Result: `PASS (complete)`, 104 states / 340 transitions /
max depth 15.

## 10. 49 - CAN-like arbitration and error states

[49_can_arbitration.rfs](../../examples/valid/49_can_arbitration.rfs):
transmitter-node abstraction of a CAN frame cycle. TX_REQ starts a frame (the
arbitration ID is never inspected - abstraction collapses it); ARB_WIN/ARB_LOSE
resolve arbitration (a LOST arbitration is not an error, per CAN semantics);
ACK_OK completes the data phase; ACK_ERR grows the transmit error counter by 4
and promotes ON THE STEP the threshold is crossed.

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Arbitration : TxReq (tx_id += 1)
    Arbitration --> Data : ArbWin (emits ArbWon)
    Arbitration --> Idle : ArbLose - not an error
    Data --> Ack : AckOk (emits DataSent)
    Data --> ErrorActive : AckErr, counter reaches 16 or more
    Data --> ErrorPassive : AckErr, counter lands in band 8 to 15
    Data --> Idle : AckErr, counter stays below 8
    Ack --> Idle : BusIdle (emits FrameComplete)
    ErrorPassive --> ErrorActive : BusOff (escalation) or AckErr past threshold
    ErrorPassive --> ErrorPassive : AckErr, still in band
    ErrorActive --> ErrorActive : AckErr (counter saturates at 31)
    ErrorPassive --> Idle : Recover (emits ErrorCleared, counter = 0)
    ErrorActive --> Idle : Recover (emits ErrorCleared, counter = 0)
```

Properties: five safety invariants including the error bands (`ErrorActive` only
at/above 16; `ErrorPassive` exactly in [8, 16)) and one bounded liveness
property (`idle_after_ack`, supported by the `env_bus_idle` assumption). The
counter saturates at the bit<5> maximum 31 via the same wrap-detection guard
pattern as spec 47. Result: `PASS (complete)`, 240 states / 448 transitions /
max depth 41.

## 11. The TLA+ adaptations

[examples/valid/tla_adapted/](../../examples/valid/tla_adapted/) holds six specs
adapted from public TLA+ resources (tla-by-example and the TLA+ Examples repo):
31 traffic light, 32 TCP endpoint, 33 German transfer protocol, 34 single-lane
bridge, 35 bounded buffer, 36 echo node.

The adaptation strategy (see KB.md section 4.7 for the full table):

- model ONE endpoint/controller rather than the full distributed system;
- replace other processes with input events and assumptions;
- replace unbounded sequences/sets/functions with finite enums, booleans, small
  bitvectors, or explicit abstraction;
- make autonomous TLA+ steps input-driven (usually via `Tick`);
- translate `TypeOK` into static types plus RFS properties;
- document what was abstracted away - network queues, fairness, global
distributed invariants.

## 12. Other examples - the real-world FSM catalogue

The walkthroughs above cover the language-feature teaching specs in
[examples/valid/](../../examples/valid/). This section indexes a second,
broader catalogue: **50 real-world FSM example projects** under
[crates/examples/](../../crates/examples/) - 20 protocol machines (networking /
transport / storage / application), 15 control machines (embedded / device /
industrial control), and 15 other machines (consensus / workflow /
hardware-digital / security / UI / AI). Each one models a recognizable real
system at its discrete state level and demonstrates the full RFS workflow on
it: specification and static analysis (`rfs validate`, `rfs info`), model
checking in-process AND with both generated backends - a POSITIVE run (PASS
complete) and a NEGATIVE run with an introduced defect, a pinned
counterexample trace or diagnostic, and the one-line fix that re-runs to PASS
- plus production code generation in BOTH the Rust and C backends compiling
warning-free. Five of them additionally ship a large-state-space `full.rfs`
twin checked via smt-bounded + fuzz where exact MC is infeasible (the state
space has no meaningful abstraction), and three are workspace-member crates
showcasing production integration (rfs-adapters, property monitors,
`#![no_std]`). Every row links to the example's README, which carries the
state diagram, the demonstrated RFS modes with rationale, the exact build/run
commands, and the pinned expected results.

| Title | Short FSM description + rationale | README |
|---|---|---|
| `tcp_full_states` | The complete TCP connection machine (RFC 793/9293) - handshake plus the entire teardown half (FIN_WAIT_1/2, CLOSE_WAIT, CLOSING, LAST_ACK, TIME_WAIT), with bit<32> sequence numbers and a retransmit timer. Showcases bit-vector sequence arithmetic, bounded liveness under a "peer acknowledges" assumption, a pinned half-open-deadlock counterexample, and the flagship large-state-space twin: a full-width `full.rfs` checked via smt-bounded + fuzz instead of exact MC. | [README](../../crates/examples/tcp_full_states/README.md) |
| `tls13_handshake` | The TLS 1.3 handshake (RFC 8446) - ClientHello through Finished with abort paths on version/cipher mismatch, tracking the negotiated cipher and the handshake-transcript hash. Showcases ordering safety (no application data before Finished), a pinned downgrade-guard counterexample, and wide bit-vector use in the transcript hash. | [README](../../crates/examples/tls13_handshake/README.md) |
| `quic_loss_recovery` | The QUIC connection-level loss-recovery machine (RFC 9000) - packet-number space, RTT estimation, PTO timer, congestion window, retransmission of ack-eliciting packets. Showcases bounded liveness under a "network delivers" assumption, a pinned infinite-retransmit-loop lasso counterexample, and strong bit-vector RTT/cwnd arithmetic; ships a large-state-space `full.rfs` twin checked via smt-bounded + fuzz. | [README](../../crates/examples/quic_loss_recovery/README.md) |
| `dhcp_client` | The DHCP client (RFC 2131) - INIT through BOUND with RENEWING/REBINDING lease maintenance, T1/T2 timers and the offered address as variables. Showcases no-silent-expiry liveness, one-address-at-a-time mutual exclusion, timer arithmetic, and a pinned deadlock counterexample from a dropped T1 transition. | [README](../../crates/examples/dhcp_client/README.md) |
| `dns_resolver` | A recursive resolver's per-query machine - query, retry with the next nameserver, timeout, response validation, TTL cache. Showcases bounded retry liveness, no-stale-answer safety, and a pinned stale-entry counterexample; its `full.rfs` twin models a large TTL cache (the cache content IS the state) checked via smt-bounded + fuzz. | [README](../../crates/examples/dns_resolver/README.md) |
| `arp_resolution` | Per-entry ARP resolution (RFC 826) - INCOMPLETE with pending retransmits to RESOLVED, aging to deletion, gratuitous-ARP updates. Showcases no-stale-forward safety, resolution liveness under a "responder replies" assumption, at-most-one-pending-request (no storm), and a pinned unresolvable-entry liveness counterexample. | [README](../../crates/examples/arp_resolution/README.md) |
| `stp_port_states` | The Spanning Tree Protocol port machine (IEEE 802.1D) - DISCOVERING through FORWARDING with BLOCKING backup ports and root-bridge election by BPDU comparison. Showcases single-root mutual exclusion, the loop-free invariant, bounded convergence, and a pinned double-forwarding counterexample. | [README](../../crates/examples/stp_port_states/README.md) |
| `bgp_fsm` | The BGP peer session machine (RFC 4271) - Idle through Established with NOTIFICATION back-edges, hold timer and keepalive count. Showcases no-UPDATE-before-Established ordering safety, no-stuck-session liveness under a "peer responds" assumption, and a pinned premature-UPDATE counterexample. | [README](../../crates/examples/bgp_fsm/README.md) |
| `ospf_neighbor` | The OSPF neighbor machine (RFC 2328) - Down through Full with the DD packet sequence-number handshake and master/slave role resolution. Showcases reach-Full-or-drop liveness, DD sequence continuity, single-master mutual exclusion, and a pinned dual-master counterexample. | [README](../../crates/examples/ospf_neighbor/README.md) |
| `sip_call_signaling` | The SIP invite transaction and dialog (RFC 3261) - INVITE through final response and ACK, BYE teardown, re-INVITE modify, CANCEL. Showcases every-INVITE-gets-a-final-response liveness, no-orphaned-dialog safety, and a pinned Established-after-CANCEL counterexample. | [README](../../crates/examples/sip_call_signaling/README.md) |
| `mqtt_qos_session` | The MQTT session and QoS delivery machine (OASIS) - CONNECT/CONNACK then PUBLISH with the QoS 0/1/2 handshakes (PUBACK; PUBREC/PUBREL/PUBCOMP), SUBSCRIBE/SUBACK, DISCONNECT. Showcases QoS-2 exactly-once delivery (no duplicate AND no loss), in-flight packet-id accounting, and a pinned duplicate-delivery counterexample; ships a `full.rfs` twin over the full 16-bit packet-id space checked via smt-bounded + fuzz. | [README](../../crates/examples/mqtt_qos_session/README.md) |
| `coap_retransmit` | The CoAP confirmable-exchange machine (RFC 7252) - CON vs NON exchanges, retransmission with exponential backoff, RESET on token mismatch. Showcases bounded-retry liveness (ACK or abandon), no-response-to-mismatched-token safety, the backoff ceiling, and a pinned lost-ACK infinite-loop counterexample. | [README](../../crates/examples/coap_retransmit/README.md) |
| `ppp_lcp_ipcp` | The PPP link-negotiation machine (RFC 1661/1332) - LCP dead through open with Configure-Req/Ack/Nak/Reject, PAP/CHAP auth, then IPCP negotiation before data flows. Showcases no-data-before-LCP-open ordering safety, consistent-option-set-or-close, and a pinned premature-IPCP counterexample. | [README](../../crates/examples/ppp_lcp_ipcp/README.md) |
| `iscsi_login` | The iSCSI login and session machine (RFC 7143) - the nop-in/nop-out login exchange through the full-feature to operational phase, with logout and session recovery. Showcases no-I/O-before-operational ordering safety, clean single logout, recovery idempotence, and a pinned premature-I-O counterexample. | [README](../../crates/examples/iscsi_login/README.md) |
| `fibrechannel_login` | The Fibre Channel FLOGI/PLOGI login machine (FC-FS) - NOP through logged-in with RSCN registration and logout. Showcases at-most-one-logged-in-state-per-port mutual exclusion, no duplicate concurrent logins, clean logout to NOP, and a pinned double-login counterexample. | [README](../../crates/examples/fibrechannel_login/README.md) |
| `nvme_controller` | The NVMe controller and queue lifecycle (NVM Express) - reset through initialized to enabled, admin plus IO submission/completion queue pairs, asynchronous event requests. Showcases no-I/O-before-enabled ordering safety, every-submission-gets-a-completion liveness under a "device completes" assumption, clean-shutdown flush, and a pinned premature-submission counterexample; ships a `full.rfs` twin with many deep queue pairs checked via smt-bounded + fuzz. | [README](../../crates/examples/nvme_controller/README.md) |
| `sata_link_power` | The SATA link and power state machine (ACS Link Power Management) - Active/Partial/DevSlumber/Slumber with H2D/D2H cross-port transitions and wake. Showcases no-command-while-asleep safety, symmetric entry/exit (no stuck Slumber), host/device power-state consistency, and a pinned command-in-Slumber counterexample. | [README](../../crates/examples/sata_link_power/README.md) |
| `usb_device_link` | The USB device and link state machine (USB 2.0/3.x) - Default through Addressed to Configured with Suspend/Recovery and U0/U1/U2 link-power management. Showcases no-data-in-Suspend safety, resume-restores-configuration, unique-device-addresses mutual exclusion, and a pinned data-token-in-Suspend counterexample. | [README](../../crates/examples/usb_device_link/README.md) |
| `bt_gatt_session` | The Bluetooth GATT client/server session machine (Core Spec Vol 3) - advertising through connecting to connected, service discovery, read/write/notify per characteristic over L2CAP channels. Showcases notifications-only-to-subscribed-clients safety, no write to an unmapped characteristic, in-spec connection parameters, and a pinned unsubscribed-notify counterexample. | [README](../../crates/examples/bt_gatt_session/README.md) |
| `kerberos_auth` | The Kerberos authentication machine (RFC 4120) - AS-REQ/AS-REP for the TGT, TGS-REQ/TGS-REP for the service ticket, AP-REQ/AP-REP for service access, with renewal and a replay cache. Showcases no-service-access-without-valid-unexpired-TGT credential-chaining safety, bounded clock skew, no replayed authenticator, and a pinned expired-TGT counterexample. | [README](../../crates/examples/kerberos_auth/README.md) |
| `blc_motor_foc` | The mode layer of a brushless-DC field-oriented controller - standstill through precharge, rotor alignment, field-oriented running, braking, to fault, with the analog current loops abstracted to threshold guards. Showcases safe-stop latching on overcurrent/overtemperature, no phase drive during a fault, alignment-before-running ordering, and a pinned non-latching-fault counterexample. | [README](../../crates/examples/blc_motor_foc/README.md) |
| `bms_protection` | A battery-pack manager - idle through charging, full, discharging, balancing, to protection/fault, with per-cell voltage, state-of-charge and pack temperature as variables. Showcases never-above-Vmax / never-below-Vmin hard safety, latching thermal shutdown until cooldown, the balancing-window interlock; also a workspace-member crate demonstrating `--with-property-monitors` (a debug-gated monitor catches an injected over-voltage violation, the release twin is zero-cost). | [README](../../crates/examples/bms_protection/README.md) |
| `solar_inverter` | A grid-tied inverter - off through standby, MPPT tracking, grid-tied operation, to islanded/fault with anti-islanding detection on grid loss. Showcases anti-islanding-trip-and-relay-open safety, the no-backfeed invariant, confirmed-fault-before-islanding, and a pinned missed-trip counterexample. | [README](../../crates/examples/solar_inverter/README.md) |
| `wind_turbine_ctrl` | A wind turbine controller - parked through starting, ramp-up, rated, pitch control, to cut-out and emergency stop, driven by wind-speed thresholds. Showcases no-overspeed blade-pitch safety, bounded gust-to-feather reaction, irreversible-until-repermitted cut-out, and a pinned above-rated-RPM counterexample. | [README](../../crates/examples/wind_turbine_ctrl/README.md) |
| `hvac_thermostat` | A thermostat - idle through heating, cooling, fan-only, defrost, to fault, with hysteresis bands around setpoints. Showcases never-heating-and-cooling-simultaneously mutual exclusion, in-dead-band temperature under an actuator-delays assumption, defrost-only-when-frozen, and a pinned simultaneous-valves counterexample. | [README](../../crates/examples/hvac_thermostat/README.md) |
| `traffic_light_ctrl` | A signal controller - per-phase green through yellow to red with an all-red clearance interval, pedestrian requests, emergency-vehicle preemption, and a flasher fault mode. Showcases never-two-conflicting-approaches-green safety, all-red before every phase change, bounded cycle time, a safe preemption gap; its `next`-form step-semantic property is the smt-bounded demonstration restored by task 3B. | [README](../../crates/examples/traffic_light_ctrl/README.md) |
| `vending_machine` | A vending machine - idle through coin-inserted, product-selected, dispensing, to change-due, with out-of-stock and jam branches. Showcases no-product-without-full-payment safety, the correct-change arithmetic invariant, jam-refunds-the-money; its top-level `bounded_eventually[N]` property is the second smt-bounded demonstration restored by task 3B. | [README](../../crates/examples/vending_machine/README.md) |
| `washing_machine` | A washer - door-locked through filling, agitating, draining, spinning, rinsing, to done, with fault branches. Showcases door-unlocks-only-when-stopped-and-drained compound-guard safety, no spin with the door open, bounded spin-speed ramp, and a pinned premature-unlock counterexample. | [README](../../crates/examples/washing_machine/README.md) |
| `vehicle_power_modes` | A vehicle electrical power manager - ACCESSORY through ON, RUN, SLEEP, to HIBERNATE with multiple wake sources and brown-out load-shedding. Showcases no-high-load-rail-in-SLEEP safety, consistent-mode-return-from-any-wake liveness, priority-ordered load shedding, and a pinned infotainment-rail-in-sleep counterexample. | [README](../../crates/examples/vehicle_power_modes/README.md) |
| `atm_transaction` | An ATM/POS transaction machine - idle through card-read, PIN-entry, authorized, to dispensing/printing, with timeout, jam, and security-lockout branches. Showcases no-cash-without-authorization safety, lockout-after-N-bad-PINs counter invariant, card returned on every exit path, and a pinned pre-authorization-dispense counterexample. | [README](../../crates/examples/atm_transaction/README.md) |
| `uav_flight_modes` | A drone flight-mode machine - disarmed through armed-idle, takeoff, hover, mission, to RTL, landing, failsafe, gated by GPS lock and battery level. Showcases no-arming-without-GPS+IMU-ready ordering safety, bounded signal-loss-to-RTL-failsafe reaction, the never-crossed geofence invariant, and a pinned low-satellite-arming counterexample. | [README](../../crates/examples/uav_flight_modes/README.md) |
| `cnc_tool_change` | A machining-center tool-change cycle (M06) - home through move-to, engage, operate/cut, to retract and return, with joint limits and collision guards. Showcases never-two-tools-engaged-at-once mutual exclusion, home-before-any-motion ordering, the in-soft-limits axis invariant, and a pinned second-tool-engage counterexample. | [README](../../crates/examples/cnc_tool_change/README.md) |
| `printer_thermal` | A 3D printer print and thermal machine - idle through bed/nozzle heating, leveling, printing, paused, to cooling/done, with a thermal-runaway fault. Showcases runaway-aborts-on-deviation safety, no motion while overheated interlock, pause-preserves-position, and a pinned ignored-deviation counterexample. | [README](../../crates/examples/printer_thermal/README.md) |
| `plc_conveyor_seq` | A multi-station conveyor line - per station enable through load-detect, process, to unload, with sensor interlocks between stations. Showcases no-process-into-occupied-downstream interlock safety, the no-load-lost-or-duplicated conservation invariant, the pinch-point interlock, and a pinned missing-clear-check counterexample. | [README](../../crates/examples/plc_conveyor_seq/README.md) |
| `watchdog_reset` | A watchdog/reset controller - running through window-violation to timeout-reset, plus a brown-out reset path. Showcases reset-asserts-only-on-genuine-timeout-or-brown-out safety (no spurious reset while feeding in-window), the enforced feed window (too early or too late both fault), and a pinned out-of-window-feed counterexample. | [README](../../crates/examples/watchdog_reset/README.md) |
| `raft_election_log` | A single-node view of the Raft consensus machine (Ongaro & Ousterhout) - follower/candidate/leader roles, heartbeat, request-vote and append-entry RPCs. Showcases at-most-one-leader-per-term mutual exclusion via the majority-vote guard, the committed-entry-never-lost log invariant, leader-completeness liveness under a quorum assumption; the flagship distributed-safety example of the set. | [README](../../crates/examples/raft_election_log/README.md) |
| `two_phase_commit` | The two-phase-commit coordinator and participant machines - in-doubt through prepared to commit/abort, with timeout recovery. Showcases all-or-nothing atomicity (no participant commits without a coordinator commit decision), in-doubt-always-resolves liveness under a "coordinator recovers" assumption, and a pinned self-commit counterexample. | [README](../../crates/examples/two_phase_commit/README.md) |
| `circuit_breaker` | A circuit-breaker resilience machine - closed through open (on a failure threshold) to half-open (after a cooldown) and back on the probe outcome. Showcases no-request-passes-while-open safety, bounded half-open probes, close-only-on-successful-probe (no flapping without evidence), and a pinned pass-through-while-open counterexample. | [README](../../crates/examples/circuit_breaker/README.md) |
| `token_bucket_limiter` | A token-bucket rate limiter - refill through consume, burst, to throttle, with token accounting over time. Showcases the admitted-rate-never-exceeds-configured-rate invariant, the capacity-bounded burst, no-starvation liveness under a fairness assumption, and a pinned over-consumption counterexample. | [README](../../crates/examples/token_bucket_limiter/README.md) |
| `cache_writeback` | A cache-line controller - idle through read-hit, read-miss-fetch, write-allocate, writeback-dirty, invalidate, with M/E/S/I line states and the dirty bit. Showcases no-stale-read-after-invalidate coherence safety, dirty-line-written-back-before-replacement (no data loss), coherence-rule-respecting transitions, and a pinned lost-write counterexample. | [README](../../crates/examples/cache_writeback/README.md) |
| `pcie_ltssm` | The PCIe link training state machine (PCIe Base Spec) - Detect through Polling, Configuration, to L0, with Recovery and L1/L2 low-power, width/speed negotiation. Showcases reaches-L0-or-disables-cleanly liveness (no stuck training), no-data-TLPs-during-Recovery safety, symmetric negotiated speed, and a pinned data-in-recovery counterexample. | [README](../../crates/examples/pcie_ltssm/README.md) |
| `uart_i2c_line` | A UART TX/RX bit-level line machine - idle through start-bit, data-bits, to stop-bit with framing-error detection, plus the I2C controller start/ack/data/stop sequence. Showcases framing-error-detection-on-a-bad-stop-bit safety, frame atomicity (no byte mid-transmission), correct I2C ack/nak handling; also a workspace-member crate compiled in a genuinely `#![no_std]` environment. | [README](../../crates/examples/uart_i2c_line/README.md) |
| `bus_arbiter` | A bus arbiter / interrupt-grant machine - request through grant, service, to deassert, with priority arbitration across requestors. Showcases at-most-one-grant-active-at-any-time mutual exclusion, fair higher-priority granting, no-starvation liveness under a bounded-request assumption, and a pinned double-grant counterexample. | [README](../../crates/examples/bus_arbiter/README.md) |
| `oauth2_authcode` | The OAuth2 authorization-code flow (RFC 6749) - redirect through authorize, code exchange, token, refresh, to revoke, with nonce/state anti-CSRF. Showcases no-token-without-valid-code-and-matching-state CSRF safety, refresh-rotates-the-token (no reuse), honored revocation, and a pinned mismatched-state counterexample. | [README](../../crates/examples/oauth2_authcode/README.md) |
| `fw_conntrack` | A stateful firewall connection-tracking entry machine - NEW through ESTABLISHED to RELATED, plus INVALID, with per-protocol state and NAT. Showcases no-outside-reply-to-a-NEW-flow stateful-filtering safety, RELATED-tracked-to-parent (e.g. ICMP errors), idle-connection-reaping liveness, and a pinned outside-initiated-reply counterexample. | [README](../../crates/examples/fw_conntrack/README.md) |
| `login_lockout` | An authentication / login lockout machine - idle through authenticating, success/failure-count, to locked, session-active, token-refresh, with an MFA step. Showcases the lockout-engages-after-N-failures counter invariant, release-only-after-cooldown, no-refresh-past-the-session-window bounded validity, MFA-before-success, and a pinned past-expiry-refresh counterexample. | [README](../../crates/examples/login_lockout/README.md) |
| `update_rollout` | A software-update / deployment rollout machine - idle through download, verify-signature, stage, canary, to promote/rollback and reboot. Showcases no-boot-from-an-unverified-image integrity safety, canary-failure-triggers-rollback, the atomic A/B switch (no bricked state), and a pinned bad-signature-boot counterexample. | [README](../../crates/examples/update_rollout/README.md) |
| `media_player` | A media-player UI state machine - stopped through buffering, playing, paused, seeking, to ended/error, with buffer-underrun handling. Showcases no-seek-during-buffer-underrun safety, the pause-preserves-exact-position invariant, always-recoverable-to-stopped (no dead state), and a pinned underrun-seek counterexample. | [README](../../crates/examples/media_player/README.md) |
| `game_ai_fsm` | A game AI / character controller machine - idle through patrol, alert, chase, attack, flee, to dead, stimulus-driven, plus a platformer controller (grounded / airborne / jumping / falling / wall-slide). Showcases never-two-mutually-exclusive-behaviors-active mutual exclusion, stuck-state-recovery liveness, the below-health-threshold flee guard, and a pinned simultaneous-attack-flee counterexample. | [README](../../crates/examples/game_ai_fsm/README.md) |
| `approval_workflow` | An approval / business-process workflow machine - draft through submitted, in-review, approved/rejected, to escalated and executed, with delegation and SLA timers. Showcases no-execution-without-approval ordering safety, escalation-on-SLA-breach liveness, exactly-one-terminal-state (no double-execution), and a pinned unapproved-execution counterexample. | [README](../../crates/examples/approval_workflow/README.md) |

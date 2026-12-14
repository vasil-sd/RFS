# Fixture SRC inventory (test-scope integration suite)

Synthetic rows encoding the known scopes the suite asserts. The pipeline root
`parse_source` is STANDALONE (nothing else in the fixture depends on it except
t_three) - seeding alpha or beta must NOT reach it, so the "no root" rationale
lines are testable; seeding the root itself prints the GLOBAL CHANGE verdict.

## All functions

| Function | Depends | Component | Functionality | Short description | Documented in |
|---|---|---|---|---|---|
| src/a.rs::alpha |  | A | a | leaf fn A - reached by helper H and inline test |  |
| src/b.rs::beta |  | B | b | leaf fn B - reached directly by t_two |  |
| src/lang/parser.rs::parse_source |  | Parser | p | the pipeline root (global-change verdict trigger) |  |

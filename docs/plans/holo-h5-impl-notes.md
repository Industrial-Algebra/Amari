# H5 implementation evidence

Base `b38cc9cb`, feature/holo-h5-impl. Native x86_64 Linux, rustc 1.100.0 (0ef1bc386), contract §6 environment throughout. Counts below are selected (not filtered totals). Legacy checked API retained only until the coordinated caller cutover in U6.

## U1 — hard selectors

RED: `cargo test -p amari-holographic --test h5_selectors --message-format short`, 3 intended, 0 ran, exit 101. Verbatim diagnostics:
```text
amari-holographic/tests/h5_selectors.rs:2:69: error[E0432]: unresolved import `amari_holographic::optical::PhaseSelector`: no `PhaseSelector` in `optical`
error: could not compile `amari-holographic` (test "h5_selectors") due to 1 previous error
```

GREEN: same native binary, default features, 3/3 passed (−1 vs 0 rad, signed ties, dark envelopes, mosaic and transposed grids).

## U2

RED on `7510a20c`: `cargo test -p amari-holographic --features serialize --test h5_selectors --message-format short`, exit 101, no tests executed. Verbatim failing diagnostics:
```text
amari-holographic/tests/h5_selectors.rs:20:19: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:29:11: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:33:18: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:35:18: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:37:22: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:37:61: error[E0599]: no variant, associated function, or constant named `InvalidBeta` found for enum `OpticalError` in the current scope: variant, associated function, or constant not found in `OpticalError`
amari-holographic/tests/h5_selectors.rs:40:11: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:54:11: error[E0599]: no method named `soft_min_pair` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
error: could not compile `amari-holographic` (test "h5_selectors") due to 8 previous errors
```

GREEN: same binary and features, 5/5, including the four frozen references, β=200, exact antipodes and finite vs infinite ties.

## U3

RED on `cc379149`: `cargo test -p amari-holographic --features serialize --test h5_selectors --message-format short`, exit 101, no tests executed. Verbatim failing diagnostics:
```text
amari-holographic/tests/h5_selectors.rs:67:19: error[E0599]: no method named `nearest_codeword` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:72:11: error[E0599]: no method named `nearest_codeword` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:78:11: error[E0599]: no method named `mean_phase_distance` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:85:18: error[E0599]: no method named `nearest_codeword` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:87:11: error[E0599]: no method named `nearest_codeword` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:98:13: error[E0599]: no method named `mean_phase_distance` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
amari-holographic/tests/h5_selectors.rs:99:15: error[E0599]: no method named `nearest_codeword` found for struct `PhaseSelector` in the current scope: method not found in `PhaseSelector`
error: could not compile `amari-holographic` (test "h5_selectors") due to 7 previous errors
```

GREEN: same features, 7/7. Exact self matches switch index 1→0; two-pixel scores 1 vs 0.5 rad/pixel; wrap, duplicate and late mismatch checked.

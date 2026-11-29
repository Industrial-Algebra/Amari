# H5 implementation evidence

Base `b38cc9cb`, feature/holo-h5-impl. Native x86_64 Linux, rustc 1.100.0 (0ef1bc386), contract §6 environment throughout. Counts below are selected (not filtered totals). Legacy checked API retained only until the coordinated caller cutover in U6.

## U1 — hard selectors

RED: `cargo test -p amari-holographic --test h5_selectors --message-format short`, 3 intended, 0 ran, exit 101. Verbatim diagnostics:
```text
amari-holographic/tests/h5_selectors.rs:2:69: error[E0432]: unresolved import `amari_holographic::optical::PhaseSelector`: no `PhaseSelector` in `optical`
error: could not compile `amari-holographic` (test "h5_selectors") due to 1 previous error
```

GREEN: same native binary, default features, 3/3 passed (−1 vs 0 rad, signed ties, dark envelopes, mosaic and transposed grids).

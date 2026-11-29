# H4 implementation evidence — optical fields and signed Lee order

All Rust commands use native x86_64-unknown-linux-gnu unless noted, `RUSTUP_TOOLCHAIN=1.100.0`, with `CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER` unset.

## U1 — shape, storage and receiver checks

RED on `83e32879` plus tests only; default features. `cargo test -p amari-holographic --test h4_optical --message-format short`: exit 101, 3 intended, 0 ran (missing checked API). Verbatim diagnostics:
```text
amari-holographic/tests/h4_optical.rs:2:81: error[E0432]: unresolved import `amari_holographic::optical::OpticalError`
amari-holographic/tests/h4_optical.rs:8:37: error[E0599]: no method named `unwrap` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:9:34: error[E0599]: no method named `unwrap` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:27:39: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:28:40: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:29:50: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:30:49: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:31:46: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:32:46: error[E0599]: no method named `unwrap_err` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:33:23: error[E0599]: no associated function or constant named `from_packed` found for struct `BinaryHologram` in the current scope: associated function or constant not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:34:36: error[E0599]: no method named `unwrap_err` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:35:35: error[E0599]: no method named `unwrap_err` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:36:50: error[E0599]: no method named `unwrap_err` found for struct `CodebookConfig` in the current scope: method not found in `CodebookConfig`
amari-holographic/tests/h4_optical.rs:37:52: error[E0599]: no method named `unwrap_err` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:38:55: error[E0599]: no method named `unwrap_err` found for struct `TropicalOpticalAlgebra` in the current scope: method not found in `TropicalOpticalAlgebra`
amari-holographic/tests/h4_optical.rs:39:54: error[E0599]: no method named `unwrap_err` found for struct `LeeEncoderConfig` in the current scope: method not found in `LeeEncoderConfig`
amari-holographic/tests/h4_optical.rs:41:58: error[E0599]: no method named `unwrap_err` found for struct `LeeEncoderConfig` in the current scope: method not found in `LeeEncoderConfig`
amari-holographic/tests/h4_optical.rs:45:61: error[E0599]: no method named `unwrap_err` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:50:55: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:57:33: error[E0599]: no method named `unwrap` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:58:48: error[E0599]: no method named `unwrap` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:59:49: error[E0599]: no method named `unwrap` found for struct `TropicalOpticalAlgebra` in the current scope: method not found in `TropicalOpticalAlgebra`
amari-holographic/tests/h4_optical.rs:70:14: error[E0599]: no method named `unwrap` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:71:35: error[E0599]: no method named `unwrap` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:75:40: error[E0599]: no method named `unwrap` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:84:46: error[E0599]: no method named `unwrap` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:95:42: error[E0599]: no method named `unwrap_err` found for struct `OpticalRotorField` in the current scope: method not found in `OpticalRotorField`
amari-holographic/tests/h4_optical.rs:99:12: error[E0599]: no associated function or constant named `from_packed` found for struct `BinaryHologram` in the current scope: associated function or constant not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:103:12: error[E0599]: no associated function or constant named `from_packed` found for struct `BinaryHologram` in the current scope: associated function or constant not found in `BinaryHologram`
amari-holographic/tests/h4_optical.rs:106:36: error[E0599]: no method named `unwrap` found for struct `BinaryHologram` in the current scope: method not found in `BinaryHologram`
error: could not compile `amari-holographic` (test "h4_optical") due to 30 previous errors
```

RED `cargo test -p amari-holographic --doc -- optical::rotor_field::OpticalRotorField`, exit 101; 3 intended, 3 failed:
```text
test amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 37) - compile fail ... FAILED

failures:

---- amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 47) stdout ----
Test compiled successfully, but it's marked `compile_fail`.
---- amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 42) stdout ----
Test compiled successfully, but it's marked `compile_fail`.
---- amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 37) stdout ----
Test compiled successfully, but it's marked `compile_fail`.

failures:
    amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 37)
    amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 42)
    amari-holographic/src/optical/rotor_field.rs - optical::rotor_field::OpticalRotorField (line 47)

test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 20 filtered out; finished in 0.09s

error: doctest failed, to rerun pass `-p amari-holographic --doc`
```

## Stop — §6.4 adapter preflight (before U1 GREEN)

On an isolated `git archive 83e32879` with the worktree Cargo.lock, native target, default GPU features plus `holographic`, ran the mandatory H1 adapter job as a preflight, not as final-HEAD evidence. The selected Mesa ICD existed. Command (with the Rust environment above):
```sh
CARGO_TARGET_DIR=/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/target \
VK_ICD_FILENAMES=/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json \
WGPU_BACKEND=vulkan CI=true cargo test -p amari-gpu --features holographic --test h1_shader_parity -- --ignored --nocapture
```
Expected 1 pass / 101 WGSL records. Selected 1, failed 1, no dispatch/readback. Exit 101:
```text
running 1 test

thread 'h1_shader_parity' (3129334) panicked at amari-gpu/tests/h1_shader_parity.rs:30:5:
Vulkan adapter enumeration is required
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
test h1_shader_parity ... FAILED

failures:

failures:
    h1_shader_parity

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p amari-gpu --test h1_shader_parity`
```

Host diagnosis: `LD_LIBRARY_PATH` was unset; `ctypes.CDLL("libvulkan.so.1")` returned `libvulkan.so.1: cannot open shared object file: No such file or directory`. The loader exists at `/nix/store/xin0b9mlvl6w1qqhvr2nfdcv5qns1b13-vulkan-loader-1.4.350.0/lib`, as documented in `holo-h1-impl-notes.md`. Owner: local verification environment. Resume with the documented loader path and rerun this job; no environment fix has been certified here. No skip, fallback or retry counted as evidence.

Implementation stopped at U1 RED commit `344b5334`; partial U1 edits remain uncommitted. U2–U6 and the six-item final-HEAD battery have not run. No rewrite/H1/H2/H3 change or push. No frozen law or threshold changed.

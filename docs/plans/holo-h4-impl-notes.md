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

Host diagnosis: `LD_LIBRARY_PATH` was unset; `ctypes.CDLL("libvulkan.so.1")` returned `libvulkan.so.1: cannot open shared object file: No such file or directory`. The loader exists at `/nix/store/xin0b9mlvl6w1qqhvr2nfdcv5qns1b13-vulkan-loader-1.4.350.0/lib`, as documented in `holo-h1-impl-notes.md`. Owner: local verification environment. On resumption the orchestrator certified this job at stop head `07e17438`: 1 passed, 101 WGSL records / 25,856 coefficients. The final battery still requires a fresh run. Certified GPU environment:

```sh
export LD_LIBRARY_PATH=/nix/store/xin0b9mlvl6w1qqhvr2nfdcv5qns1b13-vulkan-loader-1.4.350.0/lib
export VK_ICD_FILENAMES=/nix/store/dv3gad7cjnnnzbfsv7jslvj9fmn5420j-mesa-26.1.4/share/vulkan/icd.d/lvp_icd.x86_64.json
export WGPU_BACKEND=vulkan CI=true
```
 No skip, fallback or retry counted as evidence.

Implementation stopped at U1 RED commit `344b5334`; partial U1 edits remain uncommitted. U2–U6 and the six-item final-HEAD battery have not run. No rewrite/H1/H2/H3 change or push. No frozen law or threshold changed.

## Resumed U1 — focused GREEN, all-features gate stopped

At `07e17438` plus U1 worktree implementation, native Rust environment as above: `cargo test -p amari-holographic --test h4_optical` selected and passed all 3, exit 0. `cargo test -p amari-holographic --doc -- optical::rotor_field::OpticalRotorField` selected and passed all 3 mutation compile-fails, exit 0. This is not a unit-wide GREEN.

Mandatory `cargo test -p amari-holographic --all-features`, expected every binary green. First (library) binary: 158 ran, 157 passed, 1 failed, 0 ignored; cargo exit 101. Subsequent binaries did not run. Verbatim:
```text

failures:

---- optical::tests::test_complex_binding_chain stdout ----

thread 'optical::tests::test_complex_binding_chain' (3149717) panicked at amari-holographic/src/optical/tests.rs:333:49:
called `Result::unwrap()` on an `Err` value: InvalidRotor
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    optical::tests::test_complex_binding_chain

test result: FAILED. 157 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.16s

error: test failed, to rerun pass `-p amari-holographic --lib`
```

Owner: H4 optical multiplication. The failing line is the first reverse unbinding in the existing three-factor 32×32 random-field chain. `bind` still accumulates unprojected f32 rotor products before passing them to the new U1 raw-component admission check. The legal input chain fails with `InvalidRotor`. Correct the producer (reproject the direction separately from the envelope), not the norm bound or test. The existing test is already RED for this behavior.

Stopped on the unit gate before committing U1 GREEN or starting U2 implementation. Remaining U1 release and final gates not run. Worktree patch: `/tmp/h4-run/u1-gate.patch`, SHA-256 `f272cef3583cc09b02dea0e45f39afca420c84663a6ad29782e66fcda7b6cb99`; full output `/tmp/h4-run/u1-all`. No changes in protected components.

U1 GREEN after authorized reprojection: the unit direction of each bind product is projected using f64 hypot before storing f32; the envelope and 2e-7 bound are unchanged. This portion of U2 landed early because bind constructs fields. No U2 reciprocal/identity-product RED is waived. All-features `cargo test -p amari-holographic --all-features` and release `cargo test -p amari-holographic --release --test h4_optical` (3/3), both exit 0. Raw output `/tmp/h4-run/u1-final-all` and `/tmp/h4-run/u1-rel`.

## U2 — checked reciprocal and coefficient geometry

RED on `2dab46f9` plus tests, `cargo test -p amari-holographic --test h4_optical --message-format short`, 6 intended, 0 executed, exit 101:
```text
amari-holographic/tests/h4_optical.rs:131:20: error[E0599]: no method named `conjugate` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:139:21: error[E0599]: no method named `checked_inverse` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:147:18: error[E0599]: no method named `checked_inverse` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:153:14: error[E0599]: no method named `checked_inverse` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
amari-holographic/tests/h4_optical.rs:197:32: error[E0599]: no method named `conjugate` found for struct `OpticalFieldAlgebra` in the current scope: method not found in `OpticalFieldAlgebra`
error: could not compile `amari-holographic` (test "h4_optical") due to 5 previous errors
```

GREEN: `cargo test -p amari-holographic --all-features --test h4_optical` debug and release each 6/6; unfiltered `cargo test -p amari-holographic --all-features` 227 passed / 16 ignored, exit 0.

## U3 — the signed Lee order

RED (preceding U2 GREEN plus tests), `cargo test -p amari-holographic --test h4_optical --message-format short`, 8 intended, 0 ran, exit 101:
```text
amari-holographic/tests/h4_optical.rs:251:19: error[E0599]: no method named `encode_amplitude` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:260:19: error[E0599]: no method named `encode_amplitude` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:277:19: error[E0599]: no method named `encode_duty` found for struct `GeometricLeeEncoder` in the current scope
amari-holographic/tests/h4_optical.rs:286:19: error[E0599]: no method named `ideal_order_power_duty` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:292:26: error[E0599]: no method named `ideal_order_power_duty` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:304:15: error[E0599]: no method named `ideal_order_power_amplitude` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:310:18: error[E0599]: no method named `encode_amplitude` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:312:11: error[E0599]: no method named `ideal_order_power_amplitude` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
amari-holographic/tests/h4_optical.rs:322:22: error[E0599]: no method named `encode_duty` found for struct `GeometricLeeEncoder` in the current scope
amari-holographic/tests/h4_optical.rs:323:22: error[E0599]: no method named `ideal_order_power_duty` found for struct `GeometricLeeEncoder` in the current scope: method not found in `GeometricLeeEncoder`
error: could not compile `amari-holographic` (test "h4_optical") due to 10 previous errors
```

GREEN: debug/release all-features H4 8/8 each; unfiltered all-feature crate 229 passed / 15 ignored, exit 0. Returned packed rows match all five signed DFT certificates.

## U4 — sampling limits

RED on preceding U3 GREEN plus sampling tests, default `cargo test -p amari-holographic --test h4_optical`, exit 101 (range refusal absent); supersedes the old non-decoding roundtrip test.
```text
running 10 tests
test checked_pixel_and_padding ... ok
test inverse_is_not_conjugate ... ok
test checked_carrier_domain ... FAILED
test shape_before_index ... ok
test no_scale_cutoff ... ok
test power_is_mean_local_incident_order_power ... ok
test receiver_shape_precedes_shortcuts ... ok
test signed_coefficient_geometry ... ok
test carrier_edge_collisions ... ok
test lee_bits_signed_dft ... ok

failures:

---- checked_carrier_domain stdout ----

thread 'checked_carrier_domain' (3169334) panicked at amari-holographic/tests/h4_optical.rs:391:63:
called `Result::unwrap_err()` on an `Ok` value: LeeEncoderConfig { carrier_frequency: -0.01, carrier_angle: 0.0, dimensions: (1, 1) }
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    checked_carrier_domain

test result: FAILED. 9 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p amari-holographic --test h4_optical`
```

GREEN: debug/release H4 10/10 each, all-features crate 230 passed / 15 ignored, exit 0.

## U5 — validated restore

RED on `6190e280` plus tests; `cargo test -p amari-holographic --features serialize --test h4_optical u5_restore`, 11 selected, exit 101:
```text
running 11 tests
test u5_restore::restore_preserves_valid_wire ... ok
test u5_restore::restore_rejects_carrier_and_codebook_config ... FAILED
test u5_restore::restore_rejects_nonfinite ... FAILED
test u5_restore::restore_rejects_packed_length ... FAILED
test u5_restore::restore_rejects_envelope_and_rotor ... FAILED
test u5_restore::restore_explicit_seed_book_replay ... ok
test u5_restore::restore_rejects_short_and_long_vectors ... FAILED
test u5_restore::restore_rejects_zero_and_overflowed_shapes ... FAILED
test u5_restore::restore_roundtrips_non_aligned_mask ... ok
test u5_restore::restore_rejects_nonzero_padding ... FAILED
test u5_restore::validated_restore ... FAILED

failures:

---- u5_restore::restore_rejects_carrier_and_codebook_config stdout ----

thread 'u5_restore::restore_rejects_carrier_and_codebook_config' (3172480) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"carrier_angle":0.0,"carrier_frequency":0.6,"dimensions":[2,2]}`; expected `InvalidCarrier`
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- u5_restore::restore_rejects_nonfinite stdout ----

thread 'u5_restore::restore_rejects_nonfinite' (3172482) panicked at amari-holographic/tests/h4_optical.rs:489:22:
restore accepted invalid non-finite payload; expected `NonFinite`

---- u5_restore::restore_rejects_packed_length stdout ----

thread 'u5_restore::restore_rejects_packed_length' (3172484) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"dimensions":[1,1],"data":[]}`; expected `LengthMismatch`

---- u5_restore::restore_rejects_envelope_and_rotor stdout ----

thread 'u5_restore::restore_rejects_envelope_and_rotor' (3172481) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"amplitude":[1.0],"bivector":[0.0],"dimensions":[1,1],"scalar":[0.0]}`; expected `InvalidRotor`

---- u5_restore::restore_rejects_short_and_long_vectors stdout ----

thread 'u5_restore::restore_rejects_short_and_long_vectors' (3172485) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"amplitude":[1.0,1.0,1.0,1.0],"bivector":[0.0,0.0,0.0,0.0],"dimensions":[2,2],"scalar":[1.0,1.0,1.0]}`; expected `LengthMismatch`

---- u5_restore::restore_rejects_zero_and_overflowed_shapes stdout ----

thread 'u5_restore::restore_rejects_zero_and_overflowed_shapes' (3172486) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"amplitude":[],"bivector":[],"dimensions":[0,2],"scalar":[]}`; expected `EmptyDimension`

---- u5_restore::restore_rejects_nonzero_padding stdout ----

thread 'u5_restore::restore_rejects_nonzero_padding' (3172483) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"dimensions":[3,3],"data":[129,3]}`; expected `NonZeroPadding`

---- u5_restore::validated_restore stdout ----

thread 'u5_restore::validated_restore' (3172488) panicked at amari-holographic/tests/h4_optical.rs:411:22:
restore accepted invalid wire `{"dimensions":[2,2],"scalar":[1.0,1.0,1.0,1.0],"bivector":[0.0,0.0,0.0,0.0],"amplitude":[]}`; expected `LengthMismatch`


failures:
    u5_restore::restore_rejects_carrier_and_codebook_config
    u5_restore::restore_rejects_envelope_and_rotor
    u5_restore::restore_rejects_nonfinite
    u5_restore::restore_rejects_nonzero_padding
    u5_restore::restore_rejects_packed_length
    u5_restore::restore_rejects_short_and_long_vectors
    u5_restore::restore_rejects_zero_and_overflowed_shapes
    u5_restore::validated_restore

test result: FAILED. 3 passed; 8 failed; 0 ignored; 0 measured; 10 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p amari-holographic --test h4_optical`
```

GREEN: serde-enabled all-feature debug and release H4 21/21 each, all-feature crate 241 passed / 15 ignored, exit 0. Raw decode routes through the same storage/config constructors.

## U6 — executable boundaries

Node RED against a fresh `wasm-pack build --dev --target web` on archived pre-migration `83e32879`, `node scripts/test-h4-wasm.mjs /tmp/h4-run/base-web`, exit 1:
```text
Amari WASM module initialized with complete mathematical computing support
file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h4-wasm.mjs:14
  const mask=encoder.encodeAmplitude(field), expected=new Uint8Array(128);
                     ^

TypeError: encoder.encodeAmplitude is not a function
    at file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h4-wasm.mjs:14:22

Node.js v24.18.0
```
GPU RED on preceding U5 green plus tests, `cargo test -p amari-gpu --features holographic --test h4_optical_parity --message-format short`, one intended, zero ran, exit 101:
```text
amari-gpu/src/holographic.rs:1338:12: error[E0308]: mismatched types: expected `OpticalRotorField`, found `Result<OpticalRotorField, OpticalError>`
amari-gpu/src/holographic.rs:1569:19: error[E0616]: field `dimensions` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1572:32: error[E0616]: field `dimensions` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1572:54: error[E0616]: field `dimensions` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1601:29: error[E0616]: field `dimensions` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1604:32: error[E0616]: field `carrier_angle` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1605:32: error[E0616]: field `carrier_angle` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1612:56: error[E0616]: field `carrier_frequency` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1741:56: error[E0616]: field `dimensions` of struct `LeeEncoderConfig` is private: private field
amari-gpu/src/holographic.rs:1741:12: error[E0308]: mismatched types: expected `BinaryHologram`, found `Result<BinaryHologram, OpticalError>`
amari-gpu/src/holographic.rs:1181:12: error[E0308]: mismatched types: expected `OpticalRotorField`, found `Result<OpticalRotorField, OpticalError>`
amari-gpu/src/holographic.rs:1592:20: error[E0599]: no method named `encode` found for enum `std::result::Result<T, E>` in the current scope: method not found in `std::result::Result<GeometricLeeEncoder, OpticalError>`
error: could not compile `amari-gpu` (lib) due to 12 previous errors
```

U6 catalog RED (`aa083f9e` plus new test): `cargo test -p amari-discovery --test h4_optical_surface`, 1 selected, exit 101 before regeneration:
```text
running 1 test
test optical_catalog_distinguishes_width_and_field_amplitude ... FAILED

failures:

---- optical_catalog_distinguishes_width_and_field_amplitude stdout ----

thread 'optical_catalog_distinguishes_width_and_field_amplitude' (3188270) panicked at amari-discovery/tests/h4_optical_surface.rs:33:13:
missing WasmGeometricLeeEncoder.encodeAmplitude
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    optical_catalog_distinguishes_width_and_field_amplitude

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

error: test failed, to rerun pass `-p amari-discovery --test h4_optical_surface`
```

Extra U2 boundary check during consumer migration (`bbb8cf2d` + tests), `cargo test -p amari-holographic --test h4_optical singular_suffix_is_not_hidden_by_reciprocal_overflow -- --exact`. Under “any zero key pixel”, a later singularity takes priority over an earlier unrepresentable reciprocal. RED 1 selected, exit 101:
```text
failures:

---- singular_suffix_is_not_hidden_by_reciprocal_overflow stdout ----

thread 'singular_suffix_is_not_hidden_by_reciprocal_overflow' (3190000) panicked at amari-holographic/tests/h4_optical.rs:161:5:
assertion `left == right` failed
  left: Unrepresentable
 right: SingularEnvelope
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    singular_suffix_is_not_hidden_by_reciprocal_overflow

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 10 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p amari-holographic --test h4_optical`
```

GREEN: full all-features H4 binary 22/22, exit 0.

U6 GREEN: fresh web target (`wasm-pack build --dev --target web` in amari-wasm); `node scripts/test-h4-wasm.mjs "$pkg"` verified five packed masks and typed errors. The TS example compiled with TypeScript 5.9.3. `cargo test -p amari-gpu --features holographic --test h4_optical_parity -- --nocapture` passed 1/1 under the certified Vulkan environment: llvmpipe LLVM 21.1.8, 10×128 CPU bytes and 10×512 actual WGSL mask bytes checked. Signed bind and extreme cosine controls ran on both paths. The new discovery test passed 1/1; shard verification selected all 78 unique discovery binaries. Regenerated WASM then structural catalogs; only amari-gpu, amari-holographic, amari-wasm, generated-wasm and the manifest changed. No optical code path required migration in fusion. Legacy selector names and seed derivation remain until H5.

## Combined clean-head verification

Implementation head `1e93c6237fb0d5d34fdc4ec53a16b5ae4820ab7d`. Native target x86_64-unknown-linux-gnu and web target wasm32-unknown-unknown, Rust 1.100.0 and the certified GPU environment above. All six command groups completed (each exit 0). A new doc warning linking to a private norm constant was fixed by printing the literal bound, with no catalog change. The full battery is repeated on the documentation/evidence commit itself; logs for any exact presented SHA are `/tmp/h4-run/final-<full SHA>-*/{sha,commands,results}` + one output per command. Implementation evidence, not independent review.

| Gate | Results |
|---|---|
| Holographic | default 230 passed / 14 ignored; all features 243 / 14; release all-feature H4 22/22; H1 5/5 |
| Downstream | rewrite check and tests 560/560, no ignores or edits; fusion 43 passed / 7 ignored; wasm-lib 141; GPU H3 1 |
| Generated web | fresh web build; H1, H3, H4 Node scripts; strict TypeScript, all passed |
| Lavapipe | H1: 101 WGSL records, 25,856 coefficients; H4: 10 small masks, 10 dispatched 1024×4 masks, 5,120 shader bytes compared, signed bind and tiny/large cosines |
| Discovery | ordered clean regen, no diff or untracked artifacts; drift 1, wasm catalog 41, traits 31, all binaries 1,240 passed / 1 ignored, probe/wire 18; 78 shard targets |
| Quality | fmt, warning-denied scoped clippy, scoped rustdoc passed. Pre-existing rustdoc warnings in non-optical GPU and WASM modules remain. |

Commands (shell-escaped; $$pkg was a fresh temporary directory):
```sh
cargo test -p amari-holographic
cargo test -p amari-holographic --all-features
cargo test -p amari-holographic --release --all-features --test h4_optical
cargo test -p amari-holographic --all-features --test h1_kernel
cargo check -p amari-rewrite --features holographic-guidance
cargo test -p amari-rewrite --features holographic-guidance
cargo test -p amari-fusion --features holographic
cargo test -p amari-wasm --lib
cargo test -p amari-gpu --features holographic --test h3_memory
wasm-pack build --dev --target web --out-dir /tmp/tmp.WWRlW12wJ9
node scripts/test-h1-wasm.mjs /tmp/tmp.WWRlW12wJ9
node scripts/test-h3-wasm.mjs /tmp/tmp.WWRlW12wJ9
node scripts/test-h4-wasm.mjs /tmp/tmp.WWRlW12wJ9
node /home/lucien/working/industrial-algebra/Anima/Cliffy/cliffy-tsukoshi/node_modules/typescript/bin/tsc --noEmit --strict --moduleResolution bundler --module esnext --target ES2022 --lib ES2022\,DOM /tmp/tmp.WWRlW12wJ9/h4-optical.ts
cargo test -p amari-gpu --features holographic --test h1_shader_parity -- --ignored --nocapture
cargo test -p amari-gpu --features holographic --test h4_optical_parity -- --nocapture
bash scripts/generate-discovery-wasm-surface.sh
cargo run -p amari-discovery --example generate_catalog -- .
git diff --exit-code -- amari-discovery/catalog/
cargo test -p amari-discovery generated_equals_checked_in
cargo test -p amari-discovery --test catalog_wasm
cargo test -p amari-discovery --test catalog_traits
cargo test -p amari-discovery
cargo test -p amari-discovery --features standard-probes --test h3_recall --test probe_holographic --test wire_schema_registry
python3 scripts/run-discovery-test-shard.py --verify
cargo fmt --all -- --check
cargo clippy -p amari-holographic -p amari-wasm -p amari-gpu -p amari-fusion -p amari-discovery --all-targets --all-features -- -D warnings
cargo doc -p amari-holographic -p amari-wasm -p amari-gpu -p amari-fusion -p amari-discovery --all-features --no-deps
```

Resolution: explicit duty ignores the envelope; exponent sign is attached to the positive carrier bin. The JS mask constructor still accepts unpacked binary values, while `fromPacked` validates literal mask bytes. On GPU bind the shader supplies the direction; the envelope is admitted from the f64 host product to prevent device denormal flushing from changing the law. Host rescaling protects the f32 similarity shader. Neither of the two recorded stops is open. No H5 selector closure, hardware, release, or independent-review claim.

## Implementation review R1 — P1: represented GPU directions

RED on `672a84c5` plus tests only, certified lavapipe environment, `cargo test -p amari-gpu --features holographic --test h4_optical_parity -- --nocapture`: exit 101, one selected. Distinct fields dispatched before testing exact identity on a separately allocated clone.
```text
running 1 test
optical adapter: AdapterInfo { name: "llvmpipe (LLVM 21.1.8, 256 bits)", vendor: 65541, device: 0, device_type: Cpu, driver: "llvmpipe", driver_info: "Mesa 26.1.4 (LLVM 21.1.8)", backend: Vulkan }
optical path: shader=false pixels=1024 masks=10 bytes_per_mask=128 (each byte and row checked)
optical adapter: AdapterInfo { name: "llvmpipe (LLVM 21.1.8, 256 bits)", vendor: 65541, device: 0, device_type: Cpu, driver: "llvmpipe", driver_info: "Mesa 26.1.4 (LLVM 21.1.8)", backend: Vulkan }
distinct-field WGSL cosine=0.32242775 CPU=0.32242775, pixels=4096

thread 'h4_optical_parity' (3334101) panicked at amari-gpu/tests/h4_optical_parity.rs:30:17:
assertion `left == right` failed
  left: 0.99999994
 right: 1.0
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
test h4_optical_parity ... FAILED

failures:

failures:
    h4_optical_parity

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s

error: test failed, to rerun pass `-p amari-gpu --test h4_optical_parity`
```

GREEN on `ed3ab641` plus P1 fix: same adapter-required command, 1/1, exit 0. Equality compares all three arrays bitwise after receiver/finite checks, and still rejects identical dark fields. Distinct fields run the normalized-direction shader; 4,096-pixel comparison matched the CPU within `5e-7`. The clamp is unchanged.

## Implementation review R1 — P2: finite selector parameters

RED on `e3dedb6a` plus tests. Native `cargo test -p amari-holographic --test h4_optical selector_numeric_ingress_is_finite -- --exact` (1 selected, exit 101):
```text
running 1 test
test selector_numeric_ingress_is_finite ... FAILED

failures:

---- selector_numeric_ingress_is_finite stdout ----

thread 'selector_numeric_ingress_is_finite' (3334956) panicked at amari-holographic/tests/h4_optical.rs:17:13:
assertion `left == right` failed
  left: Ok((OpticalRotorField { scalar: [1.0], bivector: [0.0], amplitude: [1.0], dimensions: (1, 1) }, 1))
 right: Err(NonFinite)
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    selector_numeric_ingress_is_finite

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 11 filtered out; finished in 0.00s

error: test failed, to rerun pass `-p amari-holographic --test h4_optical`
```
Fresh web build (dev, target web, exit 0), `node scripts/test-h4-wasm.mjs "$pkg"` (exit 1):
```text
Amari WASM module initialized with complete mathematical computing support
node:internal/modules/run_main:107
    triggerUncaughtException(
    ^

AssertionError [ERR_ASSERTION]: Missing expected exception.
    at reject (file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h4-wasm.mjs:10:32)
    at file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h4-wasm.mjs:39:3 {
  generatedMessage: false,
  code: 'ERR_ASSERTION',
  actual: undefined,
  expected: [Function (anonymous)],
  operator: 'throws',
  diff: 'simple'
}

Node.js v24.18.0
```

GREEN on `16c72cae` plus tolerance check: same native test 1/1, and the Node test on a fresh web build passed, exits 0. The float inputs on the legacy tropical surface are β and tolerance. β already refused nonfinite inputs; tolerance now does likewise after shape validation but before cloning, iteration or shortcuts. The native and JS tests cover NaN and both infinities. Dimensions and iteration count are integers; the existing JS safe wasm32-integer checks remain in force. No H5 selection algorithm change.

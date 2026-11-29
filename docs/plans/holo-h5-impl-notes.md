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

## U4

RED on `7c00c6e2`: `cargo test -p amari-holographic --features serialize --lib optical::codebook --message-format short`, exit 101, no tests executed. Verbatim failing diagnostics:
```text
amari-holographic/src/optical/codebook.rs:357:13: error[E0425]: cannot find function `seed_octets` in this scope: not found in this scope
amari-holographic/src/optical/codebook.rs:361:30: error[E0599]: no associated function or constant named `derive_seed_v1` found for struct `codebook::OpticalCodebook` in the current scope: associated function or constant not found in `codebook::OpticalCodebook`
amari-holographic/src/optical/codebook.rs:372:34: error[E0599]: no associated function or constant named `derive_seed_v1` found for struct `codebook::OpticalCodebook` in the current scope: associated function or constant not found in `codebook::OpticalCodebook`
amari-holographic/src/optical/codebook.rs:395:31: error[E0599]: no variant, associated function, or constant named `SeedProtocolRequired` found for enum `optical::OpticalError` in the current scope: variant, associated function, or constant not found in `optical::OpticalError`
amari-holographic/src/optical/codebook.rs:399:31: error[E0599]: no variant, associated function, or constant named `SeedProtocolRequired` found for enum `optical::OpticalError` in the current scope: variant, associated function, or constant not found in `optical::OpticalError`
amari-holographic/src/optical/codebook.rs:403:58: error[E0599]: no variant, associated function, or constant named `SeedProtocolRequired` found for enum `optical::OpticalError` in the current scope: variant, associated function, or constant not found in `optical::OpticalError`
amari-holographic/src/optical/codebook.rs:406:11: error[E0599]: no method named `enable_v1_registration` found for struct `codebook::OpticalCodebook` in the current scope: method not found in `codebook::OpticalCodebook`
amari-holographic/src/optical/codebook.rs:410:31: error[E0599]: no method named `unwrap` found for unit type `()` in the current scope: method not found in `()`
amari-holographic/src/optical/codebook.rs:413:50: error[E0599]: no method named `unwrap` found for unit type `()` in the current scope: method not found in `()`
error: could not compile `amari-holographic` (lib test) due to 9 previous errors
```

GREEN: same native serialize codebook suite: test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 147 filtered out; finished in 0.00s. LE, reversed-prefix negative model, empty, composed/decomposed and NUL fixtures; both wire modes, exact large integer, late opt-in and warm caches.

## U5 — isolated build failures

RED at `8cc5a59f`. All three checks exited 101. For the library, `cargo check -p amari-holographic --lib --message-format short` with (1) `--target x86_64-unknown-linux-gnu --no-default-features` and (2) `--target wasm32-unknown-unknown` (defaults). Third: fresh path-only consumer, dependency defaults disabled, native `cargo check --offline --message-format short`. Verbatim diagnostics (excerpt):
```text
amari-holographic/src/optical/algebra.rs:186:24: error: cannot find macro `vec` in this scope
amari-holographic/src/optical/algebra.rs:187:24: error: cannot find macro `vec` in this scope
/home/lucien/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/getrandom-0.4.3/src/backends.rs:176:17: error: The wasm32/64-unknown-unknown are not supported by default; you may need to enable the "wasm_js" crate feature. For more information see: https://docs.rs/getrandom/0.4.3/#webassembly-support
error: could not compile `getrandom` (lib) due to 1 previous error
/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-holographic/src/optical/algebra.rs:186:24: error: cannot find macro `vec` in this scope
/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-holographic/src/optical/algebra.rs:187:24: error: cannot find macro `vec` in this scope
```

`cargo tree -p <crate> --target wasm32-unknown-unknown -e features -i getrandom@0.4.3`: standalone holographic graph then wrapper graph:
```text
getrandom v0.4.3
├── getrandom feature "default"
│   └── rand v0.10.4
│       ├── rand feature "alloc"
│       │   └── rand feature "std"
│       │       ├── rand feature "default"
│       │       │   └── amari-holographic v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-holographic)
│       │       │       ├── amari-holographic feature "default" (command-line)
│       │       │       └── amari-holographic feature "std"
│       │       │           └── amari-holographic feature "default" (command-line)
│       │       └── rand feature "thread_rng"
│       │           └── rand feature "default" (*)
│       ├── rand feature "default" (*)
│       ├── rand feature "getrandom"
│       │   └── rand feature "sys_rng"
│       │       ├── rand feature "default" (*)
│       │       └── rand feature "thread_rng" (*)
│       ├── rand feature "std" (*)
│       ├── rand feature "std_rng"
│       │   ├── rand feature "default" (*)
│       │   └── rand feature "thread_rng" (*)
│       ├── rand feature "sys_rng" (*)
│       └── rand feature "thread_rng" (*)
├── getrandom feature "std"
│   └── rand feature "std" (*)
└── getrandom feature "sys_rng"
    └── rand feature "sys_rng" (*)
getrandom v0.4.3
├── getrandom feature "default"
│   ├── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm)
│   │   └── amari-wasm feature "default" (command-line)
│   └── rand v0.10.4
│       └── rand_distr v0.6.0
│           ├── rand_distr feature "alloc"
│           │   └── rand_distr feature "std"
│           │       └── rand_distr feature "default"
│           │           ├── amari-flynn v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-flynn)
│           │           │   ├── amari-flynn feature "alloc"
│           │           │   │   └── amari-flynn feature "std"
│           │           │   │       └── amari-flynn feature "default"
│           │           │   │           └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│           │           │   ├── amari-flynn feature "default" (*)
│           │           │   └── amari-flynn feature "std" (*)
│           │           └── amari-probabilistic v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-probabilistic)
│           │               ├── amari-probabilistic feature "default"
│           │               │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│           │               └── amari-probabilistic feature "std"
│           │                   └── amari-probabilistic feature "default" (*)
│           ├── rand_distr feature "default" (*)
│           └── rand_distr feature "std" (*)
│       ├── rand feature "alloc"
│       │   ├── rand feature "std"
│       │   │   ├── rand feature "default"
│       │   │   │   ├── amari-flynn v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-flynn) (*)
│       │   │   │   ├── amari-holographic v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-holographic)
│       │   │   │   │   ├── amari-holographic feature "default"
│       │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   └── amari-holographic feature "std"
│       │   │   │   │       └── amari-holographic feature "default" (*)
│       │   │   │   ├── amari-measure v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-measure)
│       │   │   │   │   ├── amari-measure feature "default"
│       │   │   │   │   │   ├── amari-calculus v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-calculus)
│       │   │   │   │   │   │   ├── amari-calculus feature "default"
│       │   │   │   │   │   │   │   ├── amari-functional v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-functional)
│       │   │   │   │   │   │   │   │   ├── amari-functional feature "default"
│       │   │   │   │   │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   │   │   │   │   └── amari-functional feature "std"
│       │   │   │   │   │   │   │   │       └── amari-functional feature "default" (*)
│       │   │   │   │   │   │   │   ├── amari-topology v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-topology)
│       │   │   │   │   │   │   │   │   ├── amari-topology feature "default"
│       │   │   │   │   │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   │   │   │   │   └── amari-topology feature "std"
│       │   │   │   │   │   │   │   │       └── amari-topology feature "default" (*)
│       │   │   │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   │   │   └── amari-calculus feature "std"
│       │   │   │   │   │   │       └── amari-calculus feature "default" (*)
│       │   │   │   │   │   ├── amari-functional v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-functional) (*)
│       │   │   │   │   │   ├── amari-probabilistic v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-probabilistic) (*)
│       │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   └── amari-measure feature "std"
│       │   │   │   │       ├── amari-calculus feature "std" (*)
│       │   │   │   │       └── amari-measure feature "default" (*)
│       │   │   │   ├── amari-optimization v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-optimization)
│       │   │   │   │   ├── amari-optimization feature "default"
│       │   │   │   │   │   └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   │   ├── amari-optimization feature "std"
│       │   │   │   │   │   └── amari-optimization feature "default" (*)
│       │   │   │   │   └── amari-optimization feature "wasm"
│       │   │   │   │       └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
│       │   │   │   └── amari-probabilistic v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-probabilistic) (*)
│       │   │   ├── rand feature "thread_rng"
│       │   │   │   └── rand feature "default" (*)
│       │   │   └── rand_distr feature "std" (*)
│       │   └── rand_distr feature "alloc" (*)
│       ├── rand feature "default" (*)
│       ├── rand feature "getrandom"
│       │   └── rand feature "sys_rng"
│       │       ├── rand feature "default" (*)
│       │       └── rand feature "thread_rng" (*)
│       ├── rand feature "std" (*)
│       ├── rand feature "std_rng"
│       │   ├── rand feature "default" (*)
│       │   └── rand feature "thread_rng" (*)
│       ├── rand feature "sys_rng" (*)
│       └── rand feature "thread_rng" (*)
├── getrandom feature "std"
│   └── rand feature "std" (*)
├── getrandom feature "sys_rng"
│   └── rand feature "sys_rng" (*)
└── getrandom feature "wasm_js"
    └── amari-wasm v0.24.1 (/home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/amari-wasm) (*)
```

GREEN: `bash -x scripts/check-h5-builds.sh`, exit 0. All 14 standalone states, four independent client target/default states (including Error bounds) and the actual wrapper check passed.

## U6 — web and caller migration

RED at `47d995cb`: fresh `wasm-pack build --dev --target web --out-dir "$pkg"` exited 0; `node scripts/test-h5-wasm.mjs "$pkg"` exited 1:
```text
Amari WASM module initialized with complete mathematical computing support
file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h5-wasm.mjs:9
const s = new WasmPhaseSelector(1, 1);
          ^

TypeError: WasmPhaseSelector is not a constructor
    at file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h5-wasm.mjs:9:11

Node.js v24.18.0
```

U6 catalog RED: `cargo test -p amari-discovery --test h5_phase_surface`, 1 ran, exit 101 before regeneration:
```text

failures:

---- catalog_advertises_selectors_and_explicit_seed_opt_in stdout ----

thread 'catalog_advertises_selectors_and_explicit_seed_opt_in' (3505365) panicked at amari-discovery/tests/h5_phase_surface.rs:28:32:
missing WasmPhaseSelector
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    catalog_advertises_selectors_and_explicit_seed_opt_in

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

error: test failed, to rerun pass `-p amari-discovery --test h5_phase_surface`
```

U6 web GREEN: fresh dev web build; H5 and migrated H4 Node scripts exit 0. Both book handles were reusable; null and freed list entries threw `Error` with `InvalidFieldList`. Generated `nearestCodeword` returns `{index,meanDistance}` via a typed interface; `getSeed` is `bigint | undefined`. Strict TS 5.9.3 compiled `h4-optical.ts` and `h5-phase.ts`. No JS object is consumed to borrow a book entry.

U6 migration GREEN: after the Rust cutover, all-features H4 23/23 and H5 7/7; legacy module deleted. Root/crate/Web docs, TS declarations, demos and audit executable migrated; historical artifacts retained. Catalog generated at clean `40a5fc9f`, WASM first, structural second. Intended changes only: holographic and wasm crate catalogs, generated wasm catalog, manifest. H5 catalog test 1/1, 79 discovery shard targets registered.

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

## Combined clean-head verification

All six §6 groups passed at implementation HEAD `73497a6e`. The evidence-only commit containing this table is also subject to an unchanged, full clean-HEAD rerun; the runner records that exact commit in `sha`. Logs: `/tmp/h5-log/final-<HEAD>-*/` (`commands`, `results`, per-command stdout/stderr). Node 24.18.0, wasm-pack 0.15.0, TS 5.9.3. Native and WASM targets as in U5. Counts below are passed, with pre-existing ignores noted; zero failed.

| Gate | Observed |
|---|---|
| U5 isolated matrix | 14 standalone, 4 external single-dependency client, 1 actual web wrapper check, exit 0 |
| Holographic default / all / no-default | 232 / 247 / 232 passed; 12 ignored doctests each. All-feature Rayon tests exercised native pools. H4 fixtures 23/23 incl. release; H1 kernel 5/5; H5 selectors 7/7, codebook 12/12 |
| Rewrite, fusion, wasm-lib, GPU memory | rewrite check + 569 passed, 0 ignored; fusion 43 passed, 7 ignored; wasm-lib 141; GPU H3 1 |
| Fresh web + TS | H1/H3/H4/H5 Node scripts all passed; strict generated-declaration type check of all 3 optical TS examples passed |
| Lavapipe | llvmpipe (LLVM 21.1.8, Mesa 26.1.4), Vulkan CPU adapter. H1: 101 WGSL records / 25,856 coefficients; H4: 10 × 128 CPU bytes, 10 × 512 dispatched WGSL bytes; distinct-field cosine GPU 0.32242778 vs CPU 0.32242775. Both 1/1. No shader changed |
| Discovery | ordered regeneration, no drift or untracked outputs; drift test 1, catalog_wasm 41, catalog_traits 31, full suite 1,241 passed / 1 ignored, standard probe/wire suites 18; 79 uniquely assigned test targets |
| Quality | workspace fmt; all-target/all-feature Clippy on the five-crate scope and no-default Clippy on holographic with warnings denied; scoped docs exit 0, no additional rustdoc warning messages relative to H4 |

### Resolutions and exclusions

* The accepted merged tree supersedes the draft's 560 rewrite tests: enforced **569** and zero ignores, with no `amari-rewrite` or golden diff. H1 multiplication, H2 bundling and H3 membership untouched.
* Admission precedes shortcuts: shape errors are not hidden by an empty book, a winner or an invalid β. H4's former nonfinite refusal for positive infinite β was superseded by the H5 explicit hard-min law. JS needs an `InvalidFieldList` code for a malformed list or disposed handle; a synchronous shared-reference callback preserves input handles.
* Rust std is required in every state. Web `parallel` is compile-only. Frozen seeds are portable integers, not a promise of identical generated fields across tools. The old big-endian integer is a byte-model control only.
* No failed mandatory gate, missing runner or rewrite-visible change. Expected pre-implementation RED failures are not stop-events. No push, release, merge or independent acceptance claimed.

### Commands (clean HEAD)

`RUSTUP_TOOLCHAIN=1.100.0`; unset `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_TARGET`, `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`. GPU: `WGPU_BACKEND=vulkan CI=true`, with the operator-provided lavapipe ICD and Vulkan-loader paths.

```sh
bash -x scripts/check-h5-builds.sh 
cargo test -p amari-holographic --all-features --test h5_selectors 
cargo test -p amari-holographic --features serialize --lib optical::codebook 
cargo test -p amari-holographic --no-default-features 
cargo test -p amari-holographic 
cargo test -p amari-holographic --all-features 
cargo test -p amari-holographic --release --all-features --test h4_optical 
cargo test -p amari-holographic --all-features --test h1_kernel 
cargo check -p amari-rewrite --features holographic-guidance 
cargo test -p amari-rewrite --features holographic-guidance 
awk /test\ result:\ /\{p+=\$4\;\ i+=\$8\}\ END\{print\ p\,i\;exit\ \!\(p==569\ \&\&\ i==0\)\} /tmp/h5-log/final-73497a6eda42cd9e6c2819d58e7f56f73e693c8c-2U2WY/rewrite 
cargo test -p amari-fusion --features holographic 
cargo test -p amari-wasm --lib 
cargo test -p amari-gpu --features holographic --test h3_memory 
wasm-pack build --dev --target web --out-dir /tmp/tmp.3PflGgh7iz 
node scripts/test-h1-wasm.mjs /tmp/tmp.3PflGgh7iz 
node scripts/test-h3-wasm.mjs /tmp/tmp.3PflGgh7iz 
node scripts/test-h4-wasm.mjs /tmp/tmp.3PflGgh7iz 
node scripts/test-h5-wasm.mjs /tmp/tmp.3PflGgh7iz 
node /home/lucien/working/industrial-algebra/Anima/Cliffy/cliffy-tsukoshi/node_modules/typescript/bin/tsc --noEmit --strict --moduleResolution bundler --module esnext --target ES2022 --lib ES2022\,DOM /tmp/tmp.3PflGgh7iz/h4-optical.ts /tmp/tmp.3PflGgh7iz/h5-phase.ts /tmp/tmp.3PflGgh7iz/h5-optical.ts 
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
cargo clippy -p amari-holographic --no-default-features --all-targets -- -D warnings 
cargo doc -p amari-holographic -p amari-wasm -p amari-gpu -p amari-fusion -p amari-discovery --all-features --no-deps 
```

## Implementation review R1: P2 #1 — typed list admission

RED on `9bc9894c`, fresh `wasm-pack build --dev --target web` followed by `node scripts/test-h5-wasm.mjs "$pkg"`: build exit 0, Node exit 1. Verbatim:
```text
Amari WASM module initialized with complete mathematical computing support
wasm-bindgen: imported JS function that was not marked as `catch` threw an error: getter

Stack:
Error: getter
    at Array.get (file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h5-wasm.mjs:23:77)
    at file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22515:29
    at logError (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:23493:18)
    at __wbg_get_d7176cfb76d71114 (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22514:57)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array<_>>::get::__wbg_get_d7176cfb76d71114 externref shim (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[38885]:0x82453b)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array>::get (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[10996]:0x632756)
    at amari_wasm.wasm.amari_wasm[7c8ef35e6c92f00f]::optical::copy_fields (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[2539]:0x3a38b7)
    at amari_wasm.wasm.<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[3667]:0x44225b)
    at amari_wasm.wasm.<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase::_::__wasm_bindgen_generated_WasmPhaseSelector_minAbsPhase::{closure#0} (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[3374]:0x41dc74)
    at amari_wasm.wasm.wasm_bindgen[921f6625e59f6a0d]::__rt::maybe_catch_unwind::<<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase::_::__wasm_bindgen_generated_WasmPhaseSelector_minAbsPhase::{closure#0}, core[d941ad8722425d2e]::result::Result<amari_wasm[7c8ef35e6c92f00f]::optical::WasmOpticalRotorField, wasm_bindgen[921f6625e59f6a0d]::JsValue>> (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[22786]:0x774a8a)
wasm-bindgen: imported JS function that was not marked as `catch` threw an error: length

Stack:
Error: length
    at Object.get (file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h5-wasm.mjs:25:31)
    at file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22528:30
    at logError (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:23493:18)
    at __wbg_length_b03a0fabb109b1e9 (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22527:60)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array<_>>::length::__wbg_length_b03a0fabb109b1e9 externref shim (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[40396]:0x82a8b3)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array>::length (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[15094]:0x6cce5e)
    at amari_wasm.wasm.amari_wasm[7c8ef35e6c92f00f]::optical::copy_fields (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[2539]:0x3a3832)
    at amari_wasm.wasm.<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[3667]:0x44225b)
    at amari_wasm.wasm.<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase::_::__wasm_bindgen_generated_WasmPhaseSelector_minAbsPhase::{closure#0} (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[3374]:0x41dc74)
    at amari_wasm.wasm.wasm_bindgen[921f6625e59f6a0d]::__rt::maybe_catch_unwind::<<amari_wasm[7c8ef35e6c92f00f]::optical::WasmPhaseSelector>::min_abs_phase::_::__wasm_bindgen_generated_WasmPhaseSelector_minAbsPhase::{closure#0}, core[d941ad8722425d2e]::result::Result<amari_wasm[7c8ef35e6c92f00f]::optical::WasmOpticalRotorField, wasm_bindgen[921f6625e59f6a0d]::JsValue>> (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[22786]:0x774a8a)
wasm-bindgen: imported JS function that was not marked as `catch` threw an error: Cannot perform 'IsArray' on a proxy that has been revoked

Stack:
TypeError: Cannot perform 'IsArray' on a proxy that has been revoked
    at Array.isArray (<anonymous>)
    at file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22523:31
    at logError (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:23493:18)
    at __wbg_isArray_bcf1376d0d732d08 (file:///tmp/tmp.ekLUq7DjCv/amari_wasm.js:22522:61)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array>::is_array::__wbg_isArray_bcf1376d0d732d08 externref shim (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[40402]:0x82a8e9)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array>::is_array (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[16693]:0x6f9d14)
    at amari_wasm.wasm.<js_sys[370c9384405b62c6]::Array as wasm_bindgen[921f6625e59f6a0d]::cast::JsCast>::is_type_of (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[26680]:0x7ac42d)
    at amari_wasm.wasm.<wasm_bindgen[921f6625e59f6a0d]::JsValue as wasm_bindgen[921f6625e59f6a0d]::cast::JsCast>::has_type::<js_sys[370c9384405b62c6]::Array> (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[27787]:0x7ba192)
    at amari_wasm.wasm.<wasm_bindgen[921f6625e59f6a0d]::JsValue as wasm_bindgen[921f6625e59f6a0d]::cast::JsCast>::dyn_ref::<js_sys[370c9384405b62c6]::Array> (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[20740]:0x7515c0)
    at amari_wasm.wasm.amari_wasm[7c8ef35e6c92f00f]::optical::copy_fields (wasm://wasm/amari_wasm.wasm-04160b2a:wasm-function[2539]:0x3a3775)
node:internal/modules/run_main:107
    triggerUncaughtException(
    ^

AssertionError [ERR_ASSERTION]: Expected values to be strictly deep-equal:
+ actual - expected

  [
+   undefined,
+   undefined,
+   undefined
-   'InvalidFieldList',
-   'InvalidFieldList',
-   'InvalidFieldList'
  ]

    at file:///home/lucien/working/industrial-algebra/Amari/.worktrees/holo-audit/scripts/test-h5-wasm.mjs:34:8 {
  generatedMessage: true,
  code: 'ERR_ASSERTION',
  actual: [ undefined, undefined, undefined ],
  expected: [ 'InvalidFieldList', 'InvalidFieldList', 'InvalidFieldList' ],
  operator: 'deepStrictEqual',
  diff: 'simple'
}

Node.js v24.18.0
```

GREEN: fresh dev web build and same Node script, both exit 0. Throwing index getter, throwing length getter and revoked array proxy all produce `InvalidFieldList`; input handles remain usable. All list properties are read into a JS-reference snapshot before borrowing its fields.

## Implementation review R1: P2 #2 — simulator phase wrap

RED on `ff125cad`: in `examples-suite`, `vitest run src/pages/Holographic.test.tsx` ran the actual card with fixed draws, 1 failed, exit 1. Verbatim:
```text
 FAIL  src/pages/Holographic.test.tsx > selects the nearest complete codeword across the phase wrap
AssertionError: expected [ 'Codeword 0: 0.110000', …(2) ] to deeply equal [ 'Codeword 0: 0.110000', …(2) ]

- Expected
+ Received

  [
    "Codeword 0: 0.110000",
-   "Codeword 1: 0.050000 ← selected",
-   "Codeword 2: 0.080000",
+   "Codeword 1: -0.050000",
+   "Codeword 2: -0.080000 ← selected",
  ]

 ❯ src/pages/Holographic.test.tsx:17:63
     15|     fireEvent.click(run);
     16|     const output = await within(card).findByText(/Query distances to c…
     17|     expect(output.textContent?.match(/Codeword \d: [^\n]+/g)).toEqual([
       |                                                               ^
     18|       'Codeword 0: 0.110000', 'Codeword 1: 0.050000 ← selected', 'Code…
     19|     ]);

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/1]⎯


 Test Files  1 failed (1)
      Tests  1 failed (1)
   Start at  17:45:11
   Duration  942ms (environment 33%, tests 27%, import 25%, setup 8%, transform 7%, worker 1%)

```

GREEN: same actual 32×32 simulator card, 1/1. Unsigned principal distances `[0.11, 0.05, 0.08]` select index 1. Only the simulator changed; Rust phase distance was already correct.

### R1 combined verification

Clean implementation head `49f4cac0` passed all six §6 groups plus `examples-suite` typecheck and Vitest (59/59 across 13 files). The same 37-command battery is repeated after committing this evidence; exact-HEAD outputs are recorded in `/tmp/h5-log/final-<HEAD>-*/{commands,results,sha}`. Rewrite: 569 passed, zero ignored. Discovery: 1,241 passed / 1 ignored, including the 31-test trait suite, with 18 standard-probe/wire tests run separately and no regenerated catalog drift. H1 and H4 dispatched parity passed under lavapipe, including 101 WGSL records. All web scripts, strict generated-declaration TS checks, host/web/consumer matrix, both Clippy configurations, formatting and docs passed. No R1 edits to rewrite or H1–H3, no stop-events, no push.

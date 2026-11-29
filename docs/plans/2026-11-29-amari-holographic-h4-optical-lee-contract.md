# Amari holographic H4 — optical fields and the signed Lee order

**Contract draft for independent review · 2026-11-29 · base `6777f54b`.** A binary amplitude mask is not a complex field. This contract specifies which Fourier coefficient represents the field, in what units, and when sampling destroys that interpretation. It authorizes neither implementation nor release.

## 1. Context and provenance

The [Phase A register](../audits/2026-11-18-amari-holographic-audit.md) at `10f60c19` is the source of the finding IDs. [H1](2026-11-24-amari-holographic-h1-kernel-contract.md), [H2](2026-11-25-amari-holographic-h2-binding-domain-contract.md) and [H3](2026-11-24-amari-holographic-h3-memory-contract.md) have landed; their Clifford certificates and memory laws stand. Optical components are **f32**, not H1's f64 blade coefficients. [H5](2026-11-29-amari-holographic-h5-selectors-portability-contract.md) consumes H4's shape/error contract; it does not set the optical transfer function.

Replayed `cargo run --release --manifest-path docs/audits/holographic-repro/Cargo.toml --bin optical` on the base under the §6 environment (exit 0; the Hamming panic is caught by the probe). These are simulated samples, not instrument measurements:

| Finding | Observed at this head | Unit |
|---|---|---|
| O1/O2 | At phase .37, widths .25 and .75 both give magnitude .22510168; a phase-only field is all on. At half duty the measured power is .10134153 but the API returns .40528470. | U3 |
| O3 | Opposite phases differ at bin 8 (240 pixels), not DC/Nyquist (0 pixels); phase ramps move the order onto the boundaries. | U4 |
| O4/O7 | Key envelope .5, value .8 → unbound .2; self-cosine 0 at `1e-6` and `1e10`; 28 squarings from phase .7 → norm 10.507562, self-cosine 110.40886. | U1/U2 |
| O8/O9 | `(2,0)` aliases `(0,1)` on 2×2; a 1×1 selector accepts two 2×2 fields. On 64-bit release `(2^63,2)` constructs length 0. Restore accepts a 2×2 field with no amplitudes and a one-bit mask with popcount 8. Valid codebook replay still works. | U1/U5 |

## 2. Decisions (normative for implementation review)

| ID | Choice and rationale | Rejected alternative |
|---|---|---|
| D1 | Accept **normalized field amplitude** with an explicit transfer gain; expose pulse width separately. Choose the narrow arc `asin(A)/π`, the unique monotone branch in `[0,½]` including a dark zero. | Calling width amplitude; using the complementary wide arc; silently clipping or normalizing a whole input frame. |
| D2 | Quote **one signed order, incident-power denominator**, and distinguish ideal local order power from measured discrete-bin power. Permit encoding at DC/Nyquist as diagnostic sampling. | Phase-only/±1 mask efficiency, summing both orders, promising recoverability after only a carrier-range check. |
| D3 | Separate conjugation and certified reciprocal. Store a unit phase rotor separately from a nonnegative envelope (not limited to one in the algebra). No writable coefficient slices. | Treating reverse as a general inverse, or renormalizing the envelope to hide rotor drift or failed inverse. |
| D4 | One checked, positive 2-D shape and validated restore across Rust, JS and GPU. Reject malformed wire data; do not repair it on read. | Empty algebra identities, flat-index-only checks, trimming extra coefficients/bits or silently rescaling a corrupt rotor. |

## 3. Frozen public surface

Notation in both contracts: `S=(usize,usize)` (width,height), `F=OpticalRotorField`, `H=BinaryHologram`, `R<T>=Result<T,OpticalError>` in `amari_holographic::optical`. These are signature abbreviations, not new public wrapper types. Methods are `pub`; grouped names below are individual methods. Keep pure read-only slice and shape accessors. No parallel infallible API taking unchecked geometry.

| Receiver | Signature or exact change from `6777f54b` |
|---|---|
| `F` | `new(phase:Vec<f32>,amplitude:Vec<f32>,dimensions:S)->R<Self>`; `from_phase(Vec<f32>,S)`, `identity(S)`, `uniform(f32,f32,S)`, `random(S,u64)` each → `R<Self>`; `set_pixel(&mut self,x:usize,y:usize,phase:f32,amplitude:f32)->R<()>`; remove `scalars_mut/bivectors_mut/amplitudes_mut`. `phase_at/amplitude_at/rotor_at` retain parameters, wrap return in `R`. `total_energy(&self)->f64`; `normalize(&mut self)->R<()>`, `normalized(&self)->R<Self>`. |
| `H` | `from_bools(&[bool],S)`, `zeros(S)`, `ones(S)` → `R<Self>`; `from_packed(data:Vec<u8>,dimensions:S)->R<Self>`. `get/set/toggle/xor/hamming_distance/normalized_hamming_distance` retain parameters, wrap return in `R`. |
| `OpticalFieldAlgebra` | `new(S)->R<Self>`; `bind(&self,&F,&F)->R<F>`, `conjugate(&self,&F)->R<F>`, `checked_inverse(&self,&F)->R<F>`, `unbind(&self,key:&F,bound:&F)->R<F>`, `similarity(&self,&F,&F)->R<f32>`. Remove `inverse`. For `bundle/bundle_uniform/scale/add_phase/mean_phase/phase_variance` keep arguments, wrap result in `R`; `identity/random` on already checked dimensions return `F`. |
| `LeeEncoderConfig`, `GeometricLeeEncoder` | Config `new(S,f32)`, `with_angle(S,f32,f32)` → `R<Self>`, fields private with read-only accessors. Encoder `new(LeeEncoderConfig)->R<Self>`, `with_frequency(S,f32)->R<Self>`; replace `encode/theoretical_efficiency` with `encode_amplitude(&self,field:&F)->R<H>`, `encode_duty(&self,phase:&F,duty:&[f32])->R<H>` (ignores envelope), `ideal_order_power_amplitude(&self,field:&F)->R<f64>`, `ideal_order_power_duty(&self,duty:&[f32])->R<f64>`. `modulate(&self,&F)->R<F>` preserves envelope. Remove arbitrary `encode_with_threshold` from this encoder. |
| Other shape-bearing types | `CodebookConfig::new(S,u64)->R<Self>`; private dimensions/base seed with getters, `OpticalCodebook::new(CodebookConfig)->R<Self>`. Until H5, `TropicalOpticalAlgebra::new(S)->R<Self>` and every operation accepting fields keeps arguments and wraps its old result in `R` (validate even singleton/empty paths). H5 replaces these selector names. |
| Boundaries | JS `encodeAmplitude/encodeDuty/idealOrderPowerAmplitude/idealOrderPowerDuty`, `checkedInverse/conjugate`; other migrated names follow existing camelCase. Result errors throw JS `Error` with `code` equal to Rust variant name. GPU `GpuOpticalField::encode_lee_amplitude(&self,&F,&LeeEncoderConfig)` replaces `encode_lee` (same async result type); expose optical causes as `GpuHolographicError::Optical(OpticalError)`. No new GPU duty API required. |

## 4. Remediation law and RED-first units

For each U, add named tests to a durable target, run on the parent and record the counterexample (a compiling fixture failing its assertion, or a missing-API compile failure). Implement only after RED, rerun, refactor green, then run the combined gates. Do not use the encoder itself to compute expected bits.

### U1 — One admissible field, mask and index (O7/O8)

**RED:** `shape_before_index` rejects `(2,0)` and `(0,2)` on 2×2; `(usize::MAX/2+1,2)` must not wrap even in release. `no_mutable_escape` must fail to compile mutation through any coefficient accessor. Test both zero axes at every factory and wrong receiver dimensions including a singleton reduction. Equal *area* (1×4 vs 2×2) is not equal shape.

**Law:** require both axes positive (`EmptyDimension`), `checked_mul` for area, checked storage layout for each array (`SizeOverflow`, including impossible Vec capacity); validate before size-dependent allocation/indexing. Exact shape including receiver (`ShapeMismatch`) before flattening, reduction, short-circuit or mutation. Lengths exactly area (`LengthMismatch`); independently require `x<w && y<h` (`OutOfBounds`) before `y*w+x`. Packed length `n/8 + usize::from(n%8!=0)`, bit `i%8` of byte `i/8`, unused **high** bits zero (`NonZeroPadding`). Enforce this after `invert` as well. Empty *codebook* valid; empty *grid* never valid. No guarantee against environmental allocator exhaustion.

All phases/components/envelopes finite (`NonFinite`); envelopes ≥0 (`NegativeAmplitude`). Phase from radians gives `(s,b)=(cos φ,sin φ)`; every stored rotor satisfies `abs(hypot_f64(s,b)-1) ≤ 2e-7`, including zero-envelope pixels (their stored phase need not be observable). Invalid raw rotor → `InvalidRotor`. Validate full pixel before update; failures leave all bytes unchanged. These invariants extend to random, bundle, modulation, shader readback and serde, not just `new`. Until H5 replaces the selector, refuse any invalid legacy arithmetic result (`Unrepresentable`), including the β=200 NaN; that refusal is not closure of O5.

### U2 — Inverse, rotor drift and coefficient geometry (O4/O7)

**RED:** `inverse_is_not_conjugate`: for key `.5 exp(.2i)`, value `.8 exp(.4i)`, conjugate rebinding returns `.2 exp(.4i)` whereas unbinding must recover `.8 exp(.4i)`. `no_scale_cutoff`: one-pixel real self cosine at `1e-6` and `1e10` = **1**; normalize either to unit energy. Replay 28 successive self-bindings from `(.7 rad, A=1)`; assert U1 rotor norm, envelope exactly 1 and self-cosine exactly 1 at **each** step (not a long-time phase accuracy certificate).

**Law:** write `u=(s+ib)/hypot(s,b)` for the represented direction, `z=A u`. Bind by complex multiplication with envelope product, reproject direction separately. Conjugate maps `(u,A)→(conj(u),A)`; reciprocal maps `(u,A)→(conj(u),1/A)`. Any zero key pixel → `SingularEnvelope`, nonfinite arithmetic result, overflow on output, or nonzero envelope rounded to zero → `Unrepresentable` (ordinary rounding to a finite nonzero f32 is allowed). No epsilon singularity. A successful inverse requires **both** full identity products against `1+0i`, per-pixel max real/imag absolute residual ≤ `5e-7`; otherwise `InverseResidual`. `unbind(k,t)=bind(checked_inverse(k)?,t)` with arithmetic failure propagated. The .5/.8 recovery test compares real and imaginary coefficients with absolute error ≤ `5e-7`; exact dark values permitted. Reject one singular pixel in an otherwise good field and reciprocal of minimum positive f32 subnormal; succeed on `1e-20` and `1e20`.

`similarity = Re Σ conj(z_i) v_i / (sqrt(Σ A_i²) sqrt(Σ B_i²))`; reduce in f64 or equivalently scaled arithmetic, no fixed floor. Zero norm → `ZeroNorm`, otherwise finite in `[-1,1]`, absolute error ≤ `5e-7` against independent f64 fixture; identical nonzero representations give exactly 1. Antipodes → −1, quadrature → 0, phase π/2 versus its conjugate → −1 (not +1). `total_energy=Σ A²` in f64; normalize envelopes only by `sqrt(total_energy)`. Zero-energy normalization fails atomically. Weighted bundle is complex sum `Σ w_j z_j` with finite signed weights; polar-decompose, exact zero → `(1,0,A=0)`; no tiny-signal erasure (singleton `1e-11`, weight 1, relative error ≤ `5e-7`). Empty list → `EmptyInput`; length mismatch distinct. Real scale supports negative factors via π rotation and nonnegative envelope. Arithmetic ingress NaN/∞ → `NonFinite`, not a successful NaN. Mean phase of exactly zero rotor resultant → `UndefinedPhase`.

### U3 — Width, amplitude and power of one order (O1/O2)

**RED:** `lee_bits_signed_dft` reads the **returned packed bytes**, not predicted transmission. Use a uniform `N=1024` horizontal row, carrier `f=8/N`, phase `.37` rad. Independently integrate each actual bit with `C[k]=Σ_x B[x] exp(-2πikx/N)/N` in f64. Frozen amplitude-mode certificates (popcount exact; each component absolute error ≤ `2e-8`):

| A | popcount | Re C[8] | Im C[8] |
|---:|---:|---:|---:|
| 0 | 0 | 0 | 0 |
| .25 | 80 | .0721677012 | .0278381543 |
| .50 | 176 | .1526939903 | .0589005717 |
| .75 | 272 | .2200703755 | .0848905114 |
| 1 (also `from_phase`) | 512 | .2970106502 | .1145696504 |

**Law:** let `t=2π f(x cos θ + y sin θ)` at integer pixel centres. For a width `0<D<1` transmit 1 iff `cos(t+φ)>cos(πD)` (equality off); explicitly all off at `D=0`, all on at `D=1`. Finite normalized `A,D∈[0,1]`; no modulo, per-frame rescale or clamp (`AmplitudeOutOfRange`, `DutyOutOfRange`; `NonFinite` first for NaN/∞). `encode_amplitude` sets `D=asin(A)/π`; `encode_duty` takes the supplied independent widths. In a continuous period the transmitted arc `[-πD,πD]` has DC `D` and `c₁=(1/2π)∫ exp(-it) dt=sin(πD)/π` over that arc. Phase advance multiplies the **positive** order by `exp(+iφ)`; negative is its conjugate. Hence `c₊=A exp(iφ)/π` in amplitude mode: normalized proportional field, not absolute unit throughput.

For a **0/1 amplitude** grating under unit incident intensity, one ideal order carries `|c₊|²`. API reports the pixel mean of **local ideal** `sin²(πD)/π²` (or `A²/π²`); endpoints `D=0,1` exactly zero. Not squared mean, measured Fourier-bin power, or power divided by transmitted power. Assert `1/π²=.10132118364233778` at `A=1` or `D=.5`, `[A=0,1]` → `.5/π²`, each within `1e-12` absolute. At `D=.5`, fixture above, **sampled** `|C[8]|²=.10134153115 ± 2e-8`, distinctly not `.40528470`. At `D=.25,.75`, identical sampled magnitude `.22510168 ± 2e-8` but different DC; `D=1` all on independent of φ. Old amplitude semantics fail these joint controls. Test invalid width vector length, nonfinite/out-of-range width, algebra-valid `A=2` rejected by amplitude encoder and power API. On the continuous integral side, the negative carrier order has the opposite phase, not a second independent data channel.

### U4 — Sampling limits, not a decoder (O3)

**RED:** replace the old purported round trip with `carrier_edge_collisions`. Horizontal `N=1024`, `A=1`, phases `±.37`: at `k=8`, masks differ and `C[8]` is conjugated under the phase flip (within `2e-8` componentwise); at `k=0,512` require identical masks for those phases, not successful recovery. At carrier 8 add `φ[x]=.37+2πqx/N`: `q=3` → positive bin 11 (`|C[11]|=.31831039 ± 2e-8`); `q=-8` → all on; `q=504` → alternating, `C[512]=.5` within `2e-8`. Include a non-square, integral-bin vertical carrier: `.37`, `A=1`, 3×128, `f=1/128`, `θ=π/2`, rows repeat horizontally and the per-column `C[1]` matches the U3 last row.

Accept finite `0≤f≤.5` cycles/pixel and finite angle (`InvalidCarrier` for finite out-of-range frequency). This is an **encoder** domain, not an order-separation guarantee. With horizontal positive carrier and baseband half-width `W`, even avoiding DC/Nyquist requires `W < min(f,.5−f)`; finite apertures, bias/DC modulation, binary harmonics, off-bin leakage, oblique carriers and aliasing can still mix orders. No claim of arbitrary-field inversion, ideal hardware efficiency or universal bitwise CPU/GPU agreement at floating threshold ties.

### U5 — Restore validates exactly what constructors validate (O8/O9)

**RED:** under `serialize`, `validated_restore` must reject the replay's zero-length amplitude and `{"dimensions":[1,1],"data":[255]}`. Test individual short/long vectors, zero/overflowed shapes, negative envelope, nonfinite entries in a float-capable deserializer, rotor `(0,0)` and `(2,0)`; packed length too short/long, one high tail bit, and config carrier/shape violations including codebook config read outside a book. Decode through the same checked ingress, serde `custom` error carrying the corresponding variant name; no public derive bypass. Keep valid wire field names (`dimensions,scalar,bivector,amplitude` or `dimensions,data`); preserve accepted stored coefficients/bytes exactly on decode. Round-trip non-byte-aligned 3×3 with indices 0,7,8 set → bytes `[0x81,0x01]`, popcount 3; valid field and explicit-seed book replay controls. H5 owns seed versioning, not dimension validation.

### U6 — Executable consumer migration

**RED:** run actual generated Node bindings on `fromPhase` and the U3 mask, a rejected shape and a rejected write. Test 2×2 field and mask invalid column, transposed equal area, zero dimension and overflowing area, nonfinite amplitude, singular inverse, packed bytes, and unchanged state after error. Validate incoming JS dimensions/indices as finite nonnegative safe integers in wasm32 `usize` range **before** narrowing (negative/fractional/`2**32+1` → `InvalidInteger`, never a wrapped valid input). Preserve errors across `bundle`, accessors and constructors, not just `encode`. Reject nonbinary bytes in the JS unpacked pattern constructor (`InvalidBit`).

`amari-gpu/src/holographic.rs` dispatches `GpuOpticalField::{bind,similarity,encode_lee}` at **4096 pixels**. Exercise actual small dispatch and actual WGSL on 1024×4 (repeat the U3 row), reading back all mask bytes and checking each row against the independent oracle. Test unit/dark, .25/.75, opposite phases, invalid amplitude/config before dispatch; compare bind phase and envelope product and tiny/huge cosine cases to U2, within its tolerances. No fallback masquerading as shader evidence; host-side scaling/validation for safe f32 shader range is permitted. No GPU bundle shader completion is implied.

## 5. Migration and boundaries

* Rust/JS: choose `encoder.encode_amplitude(&field)?` / `encodeAmplitude(field)` for complex amplitude; if old pixels were intended **widths**, use `encode_duty(&phase,old_widths)?` / `encodeDuty`. Width 1 now explicitly all on; no promise of identical legacy boundary bits. Old `theoreticalEfficiency` cannot be renamed without checking units and input meaning. Recompute power rather than relabel measured values.
* For a phase adjoint use `conjugate`; for recovery use `checked_inverse`/`unbind` and handle zero or unrepresentable keys. Replace writable component views with checked phase/envelope construction or `set_pixel`. Correcting a signed envelope needs its original meaning: for a known signed real scale use `abs(A)` and add π for negative `A`; never silently fix an unknown snapshot.
* Namespace new masks, power caches and inverse/retrieval artifacts (`lee-amplitude-v1`, `lee-duty-v1`, optical-field law version). Preserve old bits only as historical masks. Replay **original phase, envelope/width, shape and carrier** to generate new masks; replay original keys/values to rebuild derived recalls. A thresholded mask does not retain the operands; a bad wire shape does not determine missing pixels. If originals unavailable, quarantine, do not reinterpret. Do not claim external application or display-hardware validation.
* H4 makes no selector/attractor, cross-platform seed, bare-metal, calibrated membership or release promise. O8 receiver checks apply to the legacy selector until H5 replaces it. Do not change rewrite, H1 multiplication, H2 bundling, or H3 membership to get green.

## 6. Verification and review gates

Both implementer **and independent reviewer** execute the entire battery on the presented head. Use Rust `1.100.0` (`RUSTUP_TOOLCHAIN=1.100.0`), unset `CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER`. Record SHA, actual command/features/target, expected vs selected counts, outputs and exit; skipped, filtered-to-zero or ignored-only execution is not evidence. These are implementation gates, not results of this draft.

1. `cargo test -p amari-holographic`; `cargo test -p amari-holographic --all-features`; in addition run the new H4 tests in release (including serde) and `cargo test -p amari-holographic --all-features --test h1_kernel` **5/5**. B1 is owned by H5, not inferred green here.
2. `cargo check -p amari-rewrite --features holographic-guidance` and **`cargo test -p amari-rewrite --features holographic-guidance` (560 expected, no ignores)**. Changed golden/ranking/count without coordinated provenance → stop, no rewrite patch. `cargo test -p amari-fusion --features holographic`, `cargo test -p amari-wasm --lib`, `cargo test -p amari-gpu --features holographic --test h3_memory`.
3. Fresh `pkg=$(mktemp -d)`; `(cd amari-wasm && wasm-pack build --dev --target web --out-dir "$pkg")`; `node scripts/test-h1-wasm.mjs "$pkg"`, `node scripts/test-h3-wasm.mjs "$pkg"`, and new `node scripts/test-h4-wasm.mjs "$pkg"` (U6). Errors, not `WebAssembly.RuntimeError` traps. Compile matching TypeScript examples.
4. Required lavapipe Vulkan job: install `mesa-vulkan-drivers`, select `VK_ICD_FILENAMES` pointing at its lvp ICD, `WGPU_BACKEND=vulkan CI=true`. `cargo test -p amari-gpu --features holographic --test h1_shader_parity -- --ignored --nocapture` (one pass, 101 records on WGSL); new `cargo test -p amari-gpu --features holographic --test h4_optical_parity -- --nocapture` (U6). Record adapter, dispatch path/count and readback; adapter unavailable → blocked/fail, never skip.
5. Regenerate in order: `bash scripts/generate-discovery-wasm-surface.sh`, `cargo run -p amari-discovery --example generate_catalog -- .`; review intended changes, commit them with implementation, rerun both on clean head; `git diff --exit-code -- amari-discovery/catalog/` and no untracked catalog outputs. Run `cargo test -p amari-discovery generated_equals_checked_in` and `cargo test -p amari-discovery --test catalog_wasm`. **Separately run `cargo test -p amari-discovery --test catalog_traits` AND `cargo test -p amari-discovery` (all test binaries)**, plus `cargo test -p amari-discovery --features standard-probes --test h3_recall --test probe_holographic --test wire_schema_registry`. A regenerated catalog did not catch H2's trait-surface regression (`954b56de`). Neither reviewer may substitute drift-only evidence.
6. `cargo fmt --all -- --check`; `cargo clippy $scope --all-targets --all-features -- -D warnings`; `cargo doc $scope --all-features --no-deps`, where `scope='-p amari-holographic -p amari-wasm -p amari-gpu -p amari-fusion -p amari-discovery'` (shell word list). Fix new rustdoc errors/warnings. Audit crate docs, examples and all Rust/JS callers for obsolete power/inverse claims.

Separate contract and implementation loops, **12 rounds max each**, zero unresolved P1/P2 and operator sign-off required. At the cap, failed mandatory gate, unexpected downstream break or proposed exclusion, stop and report revision, failing evidence and owner; no scope waiver by inference. Only the operator merges or couples this package to a release.

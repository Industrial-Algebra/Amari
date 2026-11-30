# amari-holographic

Holographic Reduced Representations and Vector Symbolic Architectures for the Amari mathematical computing library.

## Supported targets and features

Rust std is required on native hosts and JS-hosted `wasm32-unknown-unknown`.
`default-features = false` does **not** provide a freestanding build. `std` is
only a compatibility marker. `serialize` enables serde; `parallel` enables native
Rayon; `full` enables both. Web execution is serial, with JS entropy; compiling
`parallel` for wasm is not a claim of browser multiworker support.

## Overview

`amari-holographic` provides implementations of various binding algebras for holographic memory and vector symbolic architectures (VSA). These high-dimensional distributed representations enable storing and retrieving associations through algebraic operations.

## 0.25.0 Clifford migration

Raw `Cl3` coefficients remain `[1,e1,e2,e3,e12,e13,e23,I]` in each of the 32 blocks of a 256-coefficient key. The kernel has changed: `e13 * e2` formerly produced `+I`, but Euclidean anticommutation gives `−I`. Keep original raw operands; invalidate all previously computed bindings (including derived keys), indexes and traces. Replay from those operands, in dependency order, into a new versioned cache namespace before switching readers. Do not import an old lossy trace without the source records. Update WASM callers to handle a JS error when a key has a singular factor or nonfinite coefficients; values need not be invertible. Select the named right Clifford dual, metric Hodge star or formal complement according to the intended operation rather than blindly renaming an old `dual()` call.

## Key Concepts

### Vector Symbolic Architectures (VSA)

VSA systems use high-dimensional vectors (typically 1000+ dimensions) with three core operations:

| Operation | Symbol | Purpose | Property |
|-----------|--------|---------|----------|
| **Binding** | `⊛` | Create associations | Result dissimilar to inputs |
| **Bundling** | `⊕` | Superposition | Result similar to all inputs |
| **Similarity** | `sim(a,b)` | Compare representations | Cosine similarity |

### Holographic Reduced Representations (HRR)

HRR stores key-value associations in superposition:

```
memory = (key₁ ⊛ value₁) ⊕ (key₂ ⊛ value₂) ⊕ ... ⊕ (keyₙ ⊛ valueₙ)
```

Retrieval uses unbinding:
```
retrieved_value ≈ key⁻¹ ⊛ memory
```

## Supported Algebras

### ProductCliffordAlgebra (Recommended)

Product of K copies of Cl(3,0,0). Provides O(64K) compute complexity with dimension 8K.

```rust
use amari_holographic::{ProductCliffordAlgebra, BindingAlgebra};

type ProductCl3x32 = ProductCliffordAlgebra<32>; // 256-dimensional

let key = ProductCl3x32::random_versor(2);
let value = ProductCl3x32::random_versor(2);
let bound = key.bind(&value);

// Retrieve
let retrieved = key.unbind(&bound)?;
assert!(retrieved.similarity(&value)? > 0.9);
```

**Advantages:**
- Linear scaling: O(K) for dimension 8K
- Exact inverse exists for versors
- High capacity: O(K / ln K) items

### CliffordAlgebra

General Clifford algebras Cl(p,q,r) wrapping `amari-core::Multivector`.

```rust
use amari_holographic::{CliffordAlgebra, BindingAlgebra};

type Cl8 = CliffordAlgebra<8, 0, 0>; // 256-dimensional

let a = Cl8::random_versor(2);
let b = Cl8::random_versor(2);
let product = a.bind(&b);
```

**Properties:**
- Dimension: 2^(p+q+r)
- Compute: O(4^n) for geometric product
- Full geometric algebra semantics

### Cl3 (Optimized)

Optimized 3D Clifford algebra with fully unrolled operations.

```rust
use amari_holographic::{Cl3, BindingAlgebra};

let a = Cl3::random_versor(2);
let b = Cl3::random_versor(2);
let product = a.bind(&b); // Unrolled, no loops
```

**Performance:**
- Fixed 8 coefficients: `[scalar, e1, e2, e3, e12, e13, e23, e123]`
- Fully unrolled geometric product
- Building block for ProductCliffordAlgebra

### FHRRAlgebra

Fourier Holographic Reduced Representation using frequency-domain operations.

```rust
use amari_holographic::{FHRRAlgebra, BindingAlgebra};

type FHRR256 = FHRRAlgebra<256>;

let key = FHRR256::random_unitary();
let value = FHRR256::random_unitary();
let bound = key.bind(&value); // Element-wise complex multiplication
```

**Properties:**
- Binding: Element-wise complex multiplication
- Simple inverse: Complex conjugate (for unitary elements)
- Efficient: O(D) operations

### MAPAlgebra

Multiply-Add-Permute bipolar algebra with self-inverse property.

```rust
use amari_holographic::{MAPAlgebra, BindingAlgebra};

type MAP256 = MAPAlgebra<256>;

let key = MAP256::random_bipolar();
let value = MAP256::random_bipolar();

// Self-inverse: key.bind(key) ≈ identity
let bound = key.bind(&value);
let retrieved = key.bind(&bound); // Same as unbind!
```

**Properties:**
- Bipolar: All coefficients are ±1
- Self-inverse: Every element is its own inverse
- Hardware-friendly: XOR operations map to binding

## Holographic Memory

The `HolographicMemory<A>` type provides key-value storage in superposition:

```rust
use amari_holographic::{HolographicMemory, AlgebraConfig, ProductCliffordAlgebra, BindingAlgebra};

type ProductCl3x32 = ProductCliffordAlgebra<32>;

// Create memory
let mut memory = HolographicMemory::<ProductCl3x32>::new(AlgebraConfig::default());

// Store associations
let key1 = ProductCl3x32::random_versor(2);
let value1 = ProductCl3x32::random_versor(2);
memory.store(&key1, &value1);

let key2 = ProductCl3x32::random_versor(2);
let value2 = ProductCl3x32::random_versor(2);
memory.store(&key2, &value2);

// Retrieve
let result = memory.retrieve(&key1);
println!("Confidence: {}", result.confidence);
println!("Similarity to original: {}", result.value.similarity(&value1));

// Check capacity
let info = memory.capacity_info();
println!("Items: {} / {}", info.item_count, info.theoretical_capacity);
```

### Memory Features

- **Key tracking**: Enable with `with_key_tracking()` for attribution
- **Batch storage**: `store_batch(&pairs)` for efficient bulk insertion
- **Capacity monitoring**: SNR-based confidence and capacity warnings
- **Memory merging**: Combine multiple memories with `merge()`

## Resonator Networks

Resonator networks clean up noisy retrievals by iteratively projecting toward valid codebook items:

```rust
use amari_holographic::{Resonator, ResonatorConfig, ProductCliffordAlgebra, BindingAlgebra};

type ProductCl3x32 = ProductCliffordAlgebra<32>;

// Create codebook of valid states
let codebook: Vec<ProductCl3x32> = (0..10)
    .map(|_| ProductCl3x32::random_versor(2))
    .collect();

// Create resonator
let config = ResonatorConfig {
    max_iterations: 50,
    convergence_threshold: 0.999,
    initial_beta: 1.0,
    final_beta: 100.0,
};
let resonator = Resonator::new(codebook, config)?;

// Clean up noisy input
let noisy = ProductCl3x32::random_versor(2); // Some noisy retrieval
let result = resonator.cleanup(&noisy);

println!("Converged: {}", result.converged);
println!("Best match index: {}", result.best_match_index);
println!("Final similarity: {}", result.final_similarity);
```

### Factorization

Resonators can factorize bound pairs to recover original factors:

```rust
let result = resonator_a.factorize(&bound_pair, &resonator_b);
println!("Factor A similarity: {}", result.factor_a.similarity(&original_a));
println!("Factor B similarity: {}", result.factor_b.similarity(&original_b));
```

## Optical Field Operations

The `optical` module provides GA-native optical field operations for Lee hologram encoding, enabling integration with DMD-based optical systems. Optical components use `f32`, not the `f64` blade coefficients of the binding kernel, so their tolerances and error contract are separate.

### Mathematical Background

Complex numbers are isomorphic to the even subalgebra of Cl(2,0):

```
Complex: z = a + bi           where i² = -1
GA:      R = a + b·e₁₂        where (e₁₂)² = -1

Isomorphism:
    i  ↔  e₁₂  (unit bivector)
    z* ↔  R†   (reverse/conjugate)
    |z|² ↔ R·R† (norm squared)
```

An optical field at position (x,y) is represented as a unit direction times a separate nonnegative envelope:

```
E(x,y) = A(x,y) · exp(φ(x,y) · e₁₂)
       = A(x,y) · (cos(φ) + sin(φ)·e₁₂)
```

The envelope is stored apart from the rotor and is not limited to one. A zero-envelope pixel keeps a valid unit rotor even though its phase need not be observable.

### OpticalRotorField

Every shape-bearing constructor is checked and returns `Result<_, OpticalError>`. The shape is admitted before any size-dependent allocation, indexing or flattening:

```rust
use amari_holographic::optical::OpticalRotorField;

let phases = vec![0.0, std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_2];
let mut field = OpticalRotorField::from_phase(phases, (3, 1))?;

let random_field = OpticalRotorField::random((64, 64), 42)?;
let uniform = OpticalRotorField::uniform(0.0, 0.5, (64, 64))?;
let grid = OpticalRotorField::new(
    vec![0.0, 0.0, 0.0, 0.0],
    vec![0.5, 0.5, 0.5, 0.5],
    (2, 2),
)?;

// Access components: indices are checked, and results are fallible.
let phase = field.phase_at(1, 0)?;      // π/4
let amplitude = field.amplitude_at(1, 0)?; // 1.0
field.set_pixel(0, 0, 0.25, 0.5)?;
```

Each factory validates the exact `(width, height)` grid: both axes must be positive (`EmptyDimension`), the area and storage layout must be representable (`SizeOverflow`), and component vector lengths must equal the area (`LengthMismatch`). `x < w && y < h` is checked before `y*w + x` (`OutOfBounds`). Equal area is not equal shape: a `(1, 4)` field is rejected by a `(2, 2)` receiver (`ShapeMismatch`).

All phases and envelopes must be finite (`NonFinite`) and envelopes nonnegative (`NegativeAmplitude`); stored rotors satisfy `abs(hypot(s, b) - 1) <= 2e-7`, otherwise `InvalidRotor`. A failed write leaves the field unchanged. The coefficient accessors `scalars()`, `bivectors()` and `amplitudes()` are read-only; there are no writable coefficient slices.

`total_energy()` is `Σ A²` in `f64`. `normalize()`/`normalized()` scale envelopes by `sqrt(total_energy)` and fail atomically on zero energy (`ZeroNorm`).

### OpticalFieldAlgebra

VSA operations on optical rotor fields. The receiver shape is checked against every argument before arithmetic:

```rust
use amari_holographic::optical::{OpticalFieldAlgebra, OpticalRotorField};

let algebra = OpticalFieldAlgebra::new((64, 64))?;

let a = OpticalRotorField::random((64, 64), 1)?;
let b = OpticalRotorField::random((64, 64), 2)?;

// Binding = rotor multiplication (phase addition, envelopes multiply).
let bound = algebra.bind(&a, &b)?;

// Conjugate is the phase adjoint; it does not invert the envelope.
let adjoint = algebra.conjugate(&a)?;

// checked_inverse is the certified reciprocal: conj(u) / A.
let inv = algebra.checked_inverse(&a)?;

// unbind(key, bound) = bind(checked_inverse(key)?, bound)
let recovered = algebra.unbind(&a, &bound)?;

// Similarity over the represented complex coefficients.
let sim = algebra.similarity(&a, &a)?; // exactly 1.0 for nonzero a

// Bundling (weighted complex superposition); empty input is rejected.
let bundled = algebra.bundle(&[a.clone(), b.clone()], &[0.5, 0.5])?;
```

| VSA Operation | Complex Form | GA Form |
|---------------|--------------|---------|
| Binding | z₁ · z₂ | R₁ · R₂ (rotor product) |
| Conjugation | z* | R† (reverse) |
| Reciprocal | 1 / z | conj(u) / A (certified) |
| Bundling | Σ wᵢzᵢ | Σ wᵢRᵢ (weighted sum) |
| Similarity | Re Σ conj(z₁)z₂ / (‖z₁‖‖z₂‖) | f64 normalized inner product |

`unbind` propagates every arithmetic failure instead of silently renormalizing. Any exactly-zero key envelope is `SingularEnvelope` (there is no epsilon singularity cutoff); overflow or a nonzero envelope that rounds to zero is `Unrepresentable`; a reciprocal whose full identity products exceed the `5e-7` per-pixel residual is `InverseResidual`. `similarity` rejects zero-norm inputs (`ZeroNorm`) and returns a finite value in `[-1, 1]`; identical nonzero representations give exactly 1, antipodes -1 and quadrature 0. `scale` supports negative factors by rotating the direction by π and scaling the envelope by `|factor|`. `add_phase` binds a uniform unit field. `mean_phase` fails with `UndefinedPhase` when the rotor resultant is exactly zero.

### GeometricLeeEncoder

A binary amplitude mask is not a complex field. The encoder encodes a normalized amplitude `A ∈ [0, 1]` as the narrow pulse width `D = asin(A)/π`, or takes independently supplied duty widths. The carrier is a separate, checked rotor field:

```rust
use amari_holographic::optical::{GeometricLeeEncoder, OpticalRotorField};

// Carrier frequency and angle are validated; frequency is finite and in [0, 0.5].
let encoder = GeometricLeeEncoder::with_frequency((1024, 1), 8.0 / 1024.0)?;

let field = OpticalRotorField::uniform(0.37, 0.5, (1024, 1))?;

// Amplitude mode: normalized field amplitude, positive-order gain 1/π.
let hologram = encoder.encode_amplitude(&field)?;

// Duty mode: independent widths, envelope ignored.
let widths = vec![0.5_f32; 1024];
let duty_mask = encoder.encode_duty(&field, &widths)?;

// Pixel mean of local ideal one-order power relative to incident intensity.
let power = encoder.ideal_order_power_amplitude(&field)?;
let duty_power = encoder.ideal_order_power_duty(&widths)?;

println!("Fill factor: {}", hologram.fill_factor());
println!("Ideal order power: {power:.8}");
```

`LeeEncoderConfig::new`/`with_angle` validate the shape and the carrier domain (`InvalidCarrier` for a finite out-of-range frequency, `NonFinite` for NaN/∞). Fields are private with read-only accessors. `encode_amplitude` rejects envelopes outside `[0, 1]` (`AmplitudeOutOfRange`); `encode_duty` rejects non-finite or out-of-range widths and a wrong length. A width of exactly 0 is all off and exactly 1 is all on. The transmitted arc `[-πD, πD]` of one period gives DC `D` and `c₁ = sin(πD)/π`, so a phase advance multiplies the positive order by `exp(+iφ)` and the negative order is its conjugate. `ideal_order_power_amplitude`/`ideal_order_power_duty` report the pixel mean of the local ideal `sin²(πD)/π²` (or `A²/π²`) for one order under unit incident intensity; this is not squared mean power, measured Fourier-bin power, or power divided by transmitted power.

The encoder is not a decoder. Avoiding DC and Nyquist requires `W < min(f, 0.5 - f)` for baseband half-width `W`, and finite apertures, bias/DC modulation, binary harmonics, off-bin leakage, oblique carriers and aliasing can still mix orders. A carrier-range check promises no recoverability, and CPU/GPU bitwise agreement at floating threshold ties is not guaranteed. Encoding at DC or Nyquist is permitted only as a diagnostic sampling case.

### BinaryHologram

Bit-packed binary pattern for hardware interface:

```rust
use amari_holographic::optical::BinaryHologram;

let pattern = vec![true, false, true, false, true, true, false, false];
let mut hologram = BinaryHologram::from_bools(&pattern, (8, 1))?;

assert!(hologram.get(0, 0)?);
assert!(!hologram.get(1, 0)?);

println!("Fill factor: {}", hologram.fill_factor());
println!("Popcount: {}", hologram.popcount());

// Hamming distance between equally shaped holograms.
let other = BinaryHologram::ones((8, 1))?;
println!("Hamming distance: {}", hologram.hamming_distance(&other)?);

// Restore from packed bytes; padding bits must be zero.
let restored = BinaryHologram::from_packed(hologram.as_bytes().to_vec(), (8, 1))?;
```

`from_bools`, `zeros`, `ones` and `from_packed` are checked. `get`/`set`/`toggle`/`xor`/`hamming_distance`/`normalized_hamming_distance` check the receiver shape and pixel bounds and return `Result`. The packed length is exactly `n/8 + usize::from(n%8 != 0)`, bit `i%8` of byte `i/8` is pixel `i`, and unused high bits must be zero (`NonZeroPadding`) after construction and after `invert`. Empty grids are never valid.

### OpticalCodebook

Seed-based symbol mapping for compact serialization. A new book derives
portable v1 seeds; a restored legacy book stays explicit-only until it opts
in:

```rust
use amari_holographic::optical::{OpticalCodebook, CodebookConfig, SymbolId};

let config = CodebookConfig::new((64, 64), 12345)?;
let mut codebook = OpticalCodebook::new(config)?;

// New books derive portable FNV-1a-64 v1 seeds from the base seed.
codebook.register(SymbolId::new("AGENT"))?;
codebook.register(SymbolId::new("ACTION"))?;

// Explicit seeds are authoritative in both modes and never re-derived.
codebook.register_with_seed(SymbolId::new("CUSTOM"), 99999);

// Portable derivation: base_seed.to_le_bytes() || exact UTF-8 || 0xff,
// folded with FNV-1a-64. No Rust Hash, no native-endian integer write.
let seed = OpticalCodebook::derive_seed_v1(12345, &SymbolId::new("AGENT"));

// Get field for symbol (generated on first access, cached).
let agent_field = codebook.get(&SymbolId::new("AGENT"));

// Export the actual seed map for persistence (compact!).
let seeds = codebook.export_seeds();

// Restore: import replaces the whole map without re-derivation.
let mut restored = OpticalCodebook::new(CodebookConfig::new((64, 64), 12345)?)?;
restored.import_seeds(seeds);
```

`CodebookConfig::new` and `OpticalCodebook::new` are checked; dimensions and
base seed are private with accessors, and an empty codebook is valid.
`register`/`register_all` derive the v1 seed and overwrite that symbol's
entry (deliberate re-registration can change a restored explicit seed); on a
restored explicit-only book they fail with `SeedProtocolRequired` without
mutation until `enable_v1_registration()` is called, which changes only
future derivations. The wire format (feature `serialize`) records
`seed_derivation`: `"fnv1a64-le-utf8-ff-v1"` for a book deriving v1 seeds or
`"explicit-only"` for a restored legacy book; a missing tag on legacy input
means explicit-only, an unknown tag is `UnsupportedSeedVersion`, and a
duplicate symbol is `DuplicateSymbol`. Import replaces the entire seed map,
clears the cache and preserves the mode; register, update and remove
invalidate the affected cache entry. Saved seeds are authoritative but are
not a portability guarantee for fields: replay requires the same dimensions
and a compatible generator, and FNV-1a is not collision-resistant, so the
symbol, never the seed, identifies an entry.

### PhaseSelector

Phase selectors rank stored unit directions pixelwise by angular distance to
identity, and scan a book for the nearest complete codeword relative to a
query. They are phase heuristics, not a min-plus semiring: there is no
shortest-path cost algebra, and selection does not distribute over `bind`
(binding a selector result differs from selecting bound operands).

```rust
use amari_holographic::optical::{PhaseSelector, OpticalRotorField};

let selector = PhaseSelector::new((64, 64))?;

let a = OpticalRotorField::random((64, 64), 1)?;
let b = OpticalRotorField::random((64, 64), 2)?;

// Hard selection: copy the pixelwise winner, first index on equal scores.
let nearest_identity = selector.min_abs_phase(&[a.clone(), b.clone()])?;
let farthest_identity = selector.max_abs_phase(&[a.clone(), b.clone()])?;

// Coherent mixture of the two complex fields, weighted by phase distance.
// beta = +infinity is a hard minimum; negative or NaN beta is InvalidBeta.
let soft = selector.soft_min_pair(&a, &b, 10.0)?;

// Mean unsigned angular separation in radians per pixel. For a sum distance
// multiply the mean by the valid pixel count.
let distance = selector.mean_phase_distance(&a, &b)?;

// Exact nearest-codeword scan relative to the query: one supplied field,
// never a pixelwise mosaic.
let query = OpticalRotorField::random((64, 64), 42)?;
let book = vec![a, b];
let phase_match = selector.nearest_codeword(&query, &book)?;
println!("index {} at {} rad/pixel", phase_match.index, phase_match.mean_distance);
```

Selection compares `atan2(|b|, s)` on stored phase metadata (dark pixels
included, so it is not optical-intensity distinguishability) and copies the
winner's full `(s, b, A)` exactly. `min_abs_phase`/`max_abs_phase` validate
every element's shape before returning a winner and reject an empty list
(`EmptyInput`); a singleton returns itself. `soft_min_pair` evaluates the
exponents in `f64` and returns the polar form of the weighted complex sum,
which can cancel: exact zero is `(1, 0, 0)`, and a unit envelope need not
survive coherent addition. `nearest_codeword` requires a nonempty book and
returns `PhaseMatch { index, mean_distance }`; duplicate entries keep the
first index, an identical query matches exactly, and every book entry is
validated even when an earlier entry already wins. A match is not evidence
of successful reconstruction, denoising, memory membership or a phase-space
evolution. The selector is separate from H2's attention/majority reducer
and H3's reconstruction certificate.

### Migration notes (H4)

Names for the new masks and derived artifacts are versioned: `lee-amplitude-v1` for `encode_amplitude` masks, `lee-duty-v1` for `encode_duty` masks, and an optical-field law version for caches. Preserve pre-migration masks only as historical artifacts; do not relabel them as current output. Regenerate masks by replaying the original phase, envelope or width, shape and carrier. Rebuild derived recalls by replaying the original keys and values, because a thresholded mask does not retain its operands and a bad wire shape does not determine missing pixels. If the originals are unavailable, quarantine the artifact rather than reinterpreting it. A signed envelope needs its original meaning: for a known signed real scale use `abs(A)` and add π for negative `A`; never silently repair an unknown snapshot. For an adjoint use `conjugate`; for recovery use `checked_inverse`/`unbind` and handle zero or unrepresentable keys. Do not claim external application or display-hardware validation from these results.

### Migration notes (H5: selectors, seeds, targets)

* `tropical_add`/`tropical_sum` → `min_abs_phase(&[...])?`; the max analog → `max_abs_phase`. `tropical_mul` → ordinary optical `bind`. Old `soft_tropical_add` → `soft_min_pair(a, b, beta)` only if the intended operands were coherent complex fields: the mixture weights full amplitudes and can cancel, so a new mixed output is not legacy interpolation.
* `attractor_converge(initial, book, budget, tol)` → `let m = selector.nearest_codeword(&initial, &book)?; let selected = &book[m.index];`. Do not infer acceptance, convergence or zero iterations from `m.index` or the distance.
* Version selector results and discard old convergence flags and rank caches; rebuild from the original ordered fields, query, book, scales and β. A saved winner cannot recover the losers or the initial query.
* Before upgrading a book, export the **actual explicit seeds**, dimensions, generator provenance and base seed. Restore them without re-registration (explicit seeds are never rehashed). Base seed plus symbol names cannot generally recover historical seeds of unknown origin; use the original environment or archive the fields. To extend a legacy book deliberately, call `enable_v1_registration()` and then register **new** symbols. Quarantine derived bindings lacking sufficient provenance instead of mixing namespaces.
* `default-features = false` now means fewer optional dependencies, **not** a `no_std` build: native and JS-hosted wasm32 deployments still use Rust std, and no alloc-only drop-in port is promised. Do not advertise an unsupported embedded target.

## Binding-domain migration

Use `TypedKey::try_new(element)?` for retrieval keys (bipolar MAP, unitary FHRR, or certified ProductClifford factors). `bind_key` and `unbind_key` preserve the distinction between a key and an arbitrary value. `unbind_general(&element, &bound)?` is left division by a certified general inverse; `correlation` is not division. Do not silently project stored keys into a new class.

`similarity` and `norm` now return `AlgebraResult<f64>`. Coefficient cosine is Euclidean-only; use `normalized_metric_pairing` for a signed Clifford pairing. A zero lane has no cosine. For identical valid nonzero operands, cosine returns exactly 1. Neither a signed metric value nor a load heuristic establishes key membership.

FHRR `cyclic_shift(s)` is now `rotate_bins(s)`; it moves whole complex bins, not time samples. `permute_bins` and Product `shuffle_components` require bijections. Use `try_new` for checked shapes. The rewrite encoder calls trait `permute` and keeps the same positional meaning.

Replace pairwise attention folds with `A::bundle_all(&ordered_items, beta)?`. Do not merge pre-bundled chunks: at β=0 `[0,0,4]` averages to 4/3 globally, not 2. Binding distributes over additive superposition, not over voting or other nonlinear cleanup. A hard tie follows the first input, so reversing the inputs can change it. Version stored scores and cached bundles and replay original ordered inputs; neither compressed aggregates nor nonunit keys have a generic migration.

Replace `algebra::logsumexp` with `algebra::log_sum_exp(a,b,beta)?` for an unnormalized sum (undefined at β=0), or `algebra::log_mean_exp(a,b,beta)?` for the continuous mean limit. Neither accepts a negative inverse temperature.

## API Reference

### Core Trait: `BindingAlgebra`

```rust
pub trait BindingAlgebra: Clone + Send + Sync {
    // Required methods
    fn zero() -> Self;
    fn identity() -> Self;
    fn bind(&self, other: &Self) -> Self;
    fn inverse(&self) -> AlgebraResult<Self>;
    fn unbind(&self, other: &Self) -> AlgebraResult<Self>;
    fn bundle(&self, other: &Self, beta: f64) -> AlgebraResult<Self>;
    fn similarity(&self, other: &Self) -> AlgebraResult<f64>;
    fn norm(&self) -> AlgebraResult<f64>;
    fn normalize(&self) -> AlgebraResult<Self>;
    fn permute(&self, shift: usize) -> Self;
    fn dimension(&self) -> usize;
    fn from_coefficients(coeffs: &[f64]) -> AlgebraResult<Self>;
    fn to_coefficients(&self) -> Vec<f64>;
    fn random_vector() -> Self;
    fn random_versor(num_factors: usize) -> Self;

    // Provided methods
    fn superpose(&self, other: &Self) -> AlgebraResult<Self>;
    fn scale(&self, factor: f64) -> AlgebraResult<Self>;
    fn bundle_all(items: &[Self], beta: f64) -> AlgebraResult<Self>;
    fn estimate_snr(&self, num_items: usize) -> f64;
    fn theoretical_capacity(&self) -> usize;
}
```

Use `superpose` for additive accumulation such as a holographic memory trace
`T = Σ keyᵢ ⊛ valueᵢ`; its magnitude grows as evidence is added. Use `bundle`
for attention or cleanup, where softmax weighting keeps the result bounded.
Weighted accumulation composes `scale` and `superpose`:

```rust
let weighted = BindingAlgebra::scale(&binding, weight)?;
trace = BindingAlgebra::superpose(&trace, &weighted)?;
```

### AlgebraConfig

```rust
pub struct AlgebraConfig {
    pub bundle_beta: f64,        // Temperature for bundling (default: 1.0)
    pub retrieval_beta: f64,     // Temperature for retrieval (default: f64::INFINITY)
    pub similarity_threshold: f64, // Threshold for "probably contains" (default: 0.5)
}
```

### HolographicMemory<A>

```rust
impl<A: BindingAlgebra> HolographicMemory<A> {
    pub fn new(config: AlgebraConfig) -> Self;
    pub fn with_key_tracking(config: AlgebraConfig) -> Self;

    pub fn store(&mut self, key: &A, value: &A);
    pub fn store_batch(&mut self, pairs: &[(A, A)]);

    pub fn retrieve(&self, key: &A) -> RetrievalResult<A>;
    pub fn retrieve_at_temperature(&self, key: &A, beta: f64) -> RetrievalResult<A>;

    pub fn probably_contains(&self, key: &A) -> bool;
    pub fn capacity_info(&self) -> CapacityInfo;

    pub fn clear(&mut self);
    pub fn merge(&mut self, other: &Self);

    pub fn item_count(&self) -> usize;
    pub fn trace(&self) -> &A;
}
```

### RetrievalResult<A>

```rust
pub struct RetrievalResult<A: BindingAlgebra> {
    pub value: A,              // Retrieved value (after cleanup)
    pub raw_value: A,          // Raw retrieved value
    pub confidence: f64,       // Estimated confidence [0, 1]
    pub attribution: Vec<(usize, f64)>, // Which keys contributed
    pub query_similarity: f64, // Similarity to query key
}
```

### Resonator<A>

```rust
impl<A: BindingAlgebra> Resonator<A> {
    pub fn new(codebook: Vec<A>, config: ResonatorConfig) -> HolographicResult<Self>;

    pub fn cleanup(&self, noisy: &A) -> CleanupResult<A>;
    pub fn factorize(&self, bound: &A, other: &Resonator<A>) -> FactorizationResult<A>;

    pub fn codebook_size(&self) -> usize;
    pub fn get_codebook_item(&self, index: usize) -> Option<&A>;
}
```

## Capacity and Performance

### Theoretical Capacity

All algebras provide theoretical capacity of O(D / ln D) where D is dimension:

| Algebra | Dimension | Capacity (~items) |
|---------|-----------|-------------------|
| ProductCl3x32 | 256 | ~46 |
| ProductCl3x128 | 1024 | ~147 |
| FHRR1024 | 1024 | ~147 |
| MAP2048 | 2048 | ~280 |

### Performance Guidelines

- **Stay below 50% capacity** for reliable retrieval
- **Use versors** (products of vectors) for better invertibility
- **Monitor SNR**: Confidence drops as items are added
- **Use resonators** for noisy retrievals

## Features

```toml
[dependencies]
amari-holographic = { version = "0.15", features = ["parallel"] }
```

| Feature | Description |
|---------|-------------|
| `std` | Compatibility marker only; Rust std is always required |
| `serialize` | Serde serialization support |
| `parallel` | Native Rayon parallelism (a compile gate on wasm, not a browser multiworker claim) |
| `full` | `parallel` + `serialize` |

The `optical` module is always available and uses `rand` and `rand_chacha` for deterministic random generation.

## Integration

### With amari-fusion

```rust
// TropicalDualClifford has built-in binding operations
use amari_fusion::TropicalDualClifford;

let tdc1 = TropicalDualClifford::<f64, 8>::random_with_scale(1.0);
let tdc2 = TropicalDualClifford::<f64, 8>::random_with_scale(1.0);

let bound = tdc1.bind(&tdc2);
let similarity = tdc1.similarity(&tdc2);
```

### With amari-gpu

```rust
use amari_gpu::{GpuHolographic, GpuHolographicMemory};

// GPU-accelerated batch operations
let gpu = GpuHolographic::new_product_cl3x32().await?;

let results = gpu.batch_bind(&keys_flat, &values_flat).await?;
let similarities = gpu.batch_similarity(&a_flat, &b_flat).await?;
```

## Examples

### Semantic Memory

```rust
// Store word associations
let mut memory = HolographicMemory::<ProductCl3x32>::new(AlgebraConfig::default());

let dog = ProductCl3x32::random_versor(2);
let animal = ProductCl3x32::random_versor(2);
let bark = ProductCl3x32::random_versor(2);

// dog IS-A animal
memory.store(&dog, &animal);

// dog CAN bark
let can = ProductCl3x32::random_versor(2);
memory.store(&dog.bind(&can), &bark);

// Query: what can dog do?
let query = dog.bind(&can);
let result = memory.retrieve(&query);
println!("Dog can: similarity to bark = {}", result.value.similarity(&bark));
```

### Role-Filler Binding

```rust
// Represent structured knowledge: "John loves Mary"
let john = ProductCl3x32::random_versor(2);
let mary = ProductCl3x32::random_versor(2);
let agent_role = ProductCl3x32::random_versor(2);
let patient_role = ProductCl3x32::random_versor(2);
let loves_frame = ProductCl3x32::random_versor(2);

// Create frame
let sentence = loves_frame
    .bind(&agent_role.bind(&john))
    .bind(&patient_role.bind(&mary));

// Query: who is the agent?
let agent_query = loves_frame.bind(&agent_role);
let agent = agent_query.unbind(&sentence)?;
println!("Agent similarity to John: {}", agent.similarity(&john));
```

## License

MIT OR Apache-2.0

# Optical Field Operations (amari-holographic)

GA-native Lee hologram encoding for DMD displays and VSA-based optical processing.

Optical components are `f32` rotor fields: a unit direction plus a separate
nonnegative envelope. The H4 checked surface replaced the earlier unchecked
calls (`encode`, `theoreticalEfficiency`, `inverse`). Every geometry- or
value-bearing operation now either returns a checked value or throws a JS
`Error` whose `code` is the Rust `OpticalError` variant name.

## Quick Start

```typescript
import init, {
  WasmOpticalRotorField,
  WasmBinaryHologram,
  WasmGeometricLeeEncoder,
  WasmOpticalFieldAlgebra,
  WasmOpticalCodebook,
  WasmTropicalOpticalAlgebra
} from '@justinelliottcobb/amari-wasm';

async function opticalDemo() {
  await init();

  // Create optical rotor fields (phase + nonnegative envelope on a grid).
  const field1 = WasmOpticalRotorField.random(256, 256, 12345n);
  const uniform = WasmOpticalRotorField.uniform(0.0, 0.5, 256, 256);

  // Lee hologram encoding for DMD display.
  // Amplitude mode: normalized A in [0, 1] -> duty asin(A)/π.
  const encoder = WasmGeometricLeeEncoder.withFrequency(256, 256, 0.25);
  const hologram = encoder.encodeAmplitude(uniform);

  console.log(`Fill factor: ${hologram.fillFactor()}`);
  console.log(`Ideal order power: ${encoder.idealOrderPowerAmplitude(uniform)}`);

  // Independent duty widths produce a separately versioned mask.
  const widths = new Float32Array(256 * 256).fill(0.5);
  const dutyMask = encoder.encodeDuty(uniform, widths);

  // Get binary data for hardware interface.
  const binaryData = hologram.asBytes();

  // VSA operations on optical fields (receiver shape is checked).
  const algebra = new WasmOpticalFieldAlgebra(256, 256);
  const bound = algebra.bind(field1, uniform);
  const similarity = algebra.similarity(field1, field1); // 1.0

  // Recovery uses the certified reciprocal, not mere conjugation.
  const recovered = algebra.unbind(field1, bound);

  // Seed-based symbol codebook.
  const codebook = new WasmOpticalCodebook(64, 64, 42n);
  codebook.register("AGENT");
  codebook.register("ACTION");
  const agentField = codebook.get("AGENT");

  // Clean up WASM memory.
  field1.free(); uniform.free(); hologram.free();
  dutyMask.free(); bound.free(); recovered.free(); agentField?.free();
}

opticalDemo();
```

## Errors

Validation and arithmetic failures throw a JS `Error` (never a
`WebAssembly.RuntimeError` trap) with `error.code` set to the Rust variant name,
for example `EmptyDimension`, `SizeOverflow`, `ShapeMismatch`,
`LengthMismatch`, `OutOfBounds`, `NonZeroPadding`, `NonFinite`,
`NegativeAmplitude`, `InvalidRotor`, `SingularEnvelope`, `Unrepresentable`,
`InverseResidual`, `ZeroNorm`, `EmptyInput`, `UndefinedPhase`,
`AmplitudeOutOfRange`, `DutyOutOfRange`, `InvalidCarrier`, `InvalidInteger` or
`InvalidBit`.

Incoming dimensions, seeds and pixel indices are validated as finite
nonnegative safe integers in the wasm32 `usize` range before narrowing, so a
negative, fractional or `2**32 + 1` input is rejected as `InvalidInteger`
instead of wrapping. A rejected write leaves the field or mask unchanged.

## API Reference

### WasmOpticalRotorField

- `new(phase, amplitude, width, height)`: checked construction from arrays
- `random(width, height, seed)`: random phase field (deterministic)
- `uniform(phase, amplitude, width, height)`: uniform field
- `identity(width, height)`: identity field (phase = 0, envelope = 1)
- `fromPhase(phases, width, height)`: identity envelope from a phase array
- `phaseAt(x, y)`: phase at a point (radians); out-of-bounds throws
- `amplitudeAt(x, y)`: envelope at a point; out-of-bounds throws
- `setPixel(x, y, phase, amplitude)`: checked write
- `getScalars()`, `getBivectors()`, `getAmplitudes()`: read-only copies
- `totalEnergy()`: sum of squared envelopes
- `normalized()`: normalized copy; zero energy throws `ZeroNorm`

Both axes must be positive, the area and layout must be representable, array
lengths must equal the area, and the envelope must be finite and nonnegative.
There is no writable coefficient view; use `setPixel` or a checked constructor.

### WasmGeometricLeeEncoder

- `withFrequency(width, height, frequency)`: horizontal carrier encoder
- `new(width, height, frequency, angle)`: angled carrier encoder
- `encodeAmplitude(field)`: normalized amplitude mask (`D = asin(A)/π`)
- `encodeDuty(phase, duty)`: independent widths; the envelope is ignored
- `idealOrderPowerAmplitude(field)`: pixel mean of local ideal `A²/π²`
- `idealOrderPowerDuty(duty)`: pixel mean of local ideal `sin²(πD)/π²`
- `modulate(field)`: modulated field before thresholding
- `carrierFrequency`, `carrierAngle`: read-only configuration accessors

The carrier frequency must be finite and in `[0, 0.5]`; a finite out-of-range
value throws `InvalidCarrier`. Widths of exactly 0 are all off and exactly 1 are
all on. Power is one signed order relative to unit incident intensity. It is not
a measured Fourier-bin power, not squared mean power, and not divided by
transmitted power. This is an encoder, not a decoder: sampling can still mix
orders, and a carrier-range check promises no recoverability.

### WasmBinaryHologram

- `new(pattern, width, height)`: checked construction from unpacked per-pixel bytes
- `zeros(width, height)`, `ones(width, height)`: uniform masks
- `get(x, y)`, `set(x, y, value)`, `toggle(x, y)`: bounds-checked access
- `fillFactor()`: fraction of "on" pixels
- `hammingDistance(other)`, `normalizedHammingDistance(other)`: shape-checked
- `asBytes()`: packed binary data (bit `i%8` of byte `i/8`, LSB-first)
- `inverted()`: inverted copy

Bytes are binary: any value other than 0 or 1 throws `InvalidBit`. Unused high
padding bits must be zero (`NonZeroPadding`). Empty grids are never valid.

### WasmOpticalFieldAlgebra

- `bind(a, b)`: rotor multiplication (phase addition, envelopes multiply)
- `unbind(key, bound)`: `bind(checkedInverse(key), bound)`
- `conjugate(field)`: phase adjoint; does not invert the envelope
- `checkedInverse(field)`: certified reciprocal `conj(u) / A`
- `bundle(fields, weights)`: weighted complex superposition
- `bundleUniform(fields)`: equal-weight bundle
- `similarity(a, b)`: normalized inner product in `[-1, 1]`
- `scale(field, factor)`: envelope scale; a negative factor rotates by π
- `addPhase(field, phase)`: add a constant phase
- `meanPhase(field)`, `phaseVariance(field)`: phase statistics

Every operation checks the receiver shape. `checkedInverse` throws
`SingularEnvelope` for any zero envelope pixel (there is no epsilon cutoff),
`Unrepresentable` for overflow or a nonzero reciprocal that would round to
zero, and `InverseResidual` when the identity products exceed the certified
residual. `similarity` throws `ZeroNorm` on a zero-energy operand.
`meanPhase` throws `UndefinedPhase` when the rotor resultant is exactly zero.

### WasmOpticalCodebook

- `new(width, height, baseSeed)`: checked codebook construction
- `register(symbol)`: register symbol with auto-seed
- `registerWithSeed(symbol, seed)`: register with a specific seed
- `registerAll(symbols)`: register many symbols
- `get(symbol)`: get or generate the field for a symbol
- `generate(symbol)`: generate without caching
- `contains(symbol)`: check registration
- `getSeed(symbol)`: seed for a registered symbol
- `symbols()`: registered symbol names
- `clearCache()`, `remove(symbol)`

Codebook dimensions and base seed are checked on construction. An empty
codebook is valid. H5 owns cross-platform seed versioning.

### WasmTropicalOpticalAlgebra

- `tropicalAdd(a, b)`: pointwise minimum phase magnitude
- `tropicalMax(a, b)`: pointwise maximum phase magnitude
- `tropicalMul(a, b)`: binding (phase addition)
- `softTropicalAdd(a, b, beta)`: soft minimum with temperature
- `phaseDistance(a, b)`, `normalizedPhaseDistance(a, b)`: phase distance
- `attractorConverge(initial, attractors, maxIter, tolerance)`: attractor dynamics

Until H5 replaces the selectors, every operation validates its shape and throws
on invalid input. An invalid legacy arithmetic result is refused with
`Unrepresentable`. H4 makes no selector or attractor promise.

## Migration Notes

Use `encodeAmplitude(field)` for a complex amplitude field. If old pixels were
intended as **widths**, use `encodeDuty(phase, oldWidths)` instead; width 1 is
now explicitly all on and legacy boundary bits are not promised. Do not rename
`theoreticalEfficiency` without checking units and input meaning; recompute
power instead of relabeling measured values.

For a phase adjoint use `conjugate`; for recovery use `checkedInverse`/`unbind`
and handle zero or unrepresentable keys. Replacing a writable component view
requires checked phase/envelope construction or `setPixel`. A signed envelope
needs its original meaning: for a known signed real scale use `abs(A)` and add π
for negative `A`; never silently repair an unknown snapshot.

Namespace new masks and caches (`lee-amplitude-v1`, `lee-duty-v1`, optical-field
law version). Preserve old masks only as historical artifacts. Replay the
original phase, envelope or width, shape and carrier to regenerate masks, and
replay original keys and values to rebuild derived recalls. If the originals are
unavailable, quarantine the artifact rather than reinterpreting it. Do not claim
external application or display-hardware validation.

## Use Cases

- **Holographic Displays**: Lee hologram encoding for DMD and SLM devices
- **Optical Computing**: phase-encoded VSA operations for optical neural networks
- **Symbol Processing**: codebook-based optical symbol manipulation

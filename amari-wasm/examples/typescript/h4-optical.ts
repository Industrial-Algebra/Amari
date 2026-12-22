// The generated wasm-bindgen declarations reference Symbol.dispose, so this
// example explicitly requests the disposable lib when the compiler only has
// ES2022 in scope.
/// <reference lib="esnext.disposable" />

// H4 optical consumer example.
//
// Compiled against the generated `amari_wasm.js` bindings (copy this file into
// a fresh web-target package directory, then run tsc --noEmit). Every checked
// call either succeeds or throws a JS Error whose `code` is the Rust
// `OpticalError` variant name; nothing narrows a dimension or index silently.
import init, {
  WasmBinaryHologram,
  WasmGeometricLeeEncoder,
  WasmOpticalFieldAlgebra,
  WasmOpticalRotorField,
} from './amari_wasm.js';

type CodedError = Error & { code?: string };

function expectCode(code: string, action: () => void): void {
  try {
    action();
  } catch (error) {
    if (!(error instanceof Error)) {
      throw error;
    }
    const coded = error as CodedError;
    if (coded.code !== code) {
      throw new Error(`expected ${code}, received ${String(coded.code)}: ${coded.message}`);
    }
    return;
  }
  throw new Error(`expected ${code}, but the call succeeded`);
}

function snapshot(field: WasmOpticalRotorField): string {
  return JSON.stringify([
    Array.from(field.getScalars()),
    Array.from(field.getBivectors()),
    Array.from(field.getAmplitudes()),
  ]);
}

await init();

// U3: a normalized-amplitude row, one signed order, incident-power denominator.
const n = 1024;
const encoder = WasmGeometricLeeEncoder.withFrequency(n, 1, 8 / n);
const phaseRow = new Float32Array(n).fill(0.37);
const amplitudeRow = WasmOpticalRotorField.uniform(0.37, 0.5, n, 1);
const fromPhaseRow = WasmOpticalRotorField.fromPhase(phaseRow, n, 1);

const mask = encoder.encodeAmplitude(amplitudeRow);
const unitMask = encoder.encodeAmplitude(fromPhaseRow);
const duty = new Float32Array(n).fill(0.5);
const allOn = new Float32Array(n).fill(1);
const dutyMask = encoder.encodeDuty(amplitudeRow, duty);
const allOnMask = encoder.encodeDuty(amplitudeRow, allOn);

const ideal = encoder.idealOrderPowerAmplitude(amplitudeRow);
const idealUnit = encoder.idealOrderPowerAmplitude(fromPhaseRow);
const idealDuty = encoder.idealOrderPowerDuty(duty);
const idealAllOn = encoder.idealOrderPowerDuty(allOn);
// Half the pixels dark, half at A=1: the pixel mean is 0.5/π².
const mixed = new Float32Array(n);
mixed.fill(1, n / 2);
const mixedRow = new WasmOpticalRotorField(phaseRow, mixed, n, 1);
const idealMixed = encoder.idealOrderPowerAmplitude(mixedRow);

if (mask.popcount() !== 176 || unitMask.popcount() !== 512) {
  throw new Error(`unexpected amplitude popcounts ${mask.popcount()}/${unitMask.popcount()}`);
}
if (dutyMask.popcount() !== 512) {
  throw new Error(`half duty should be half on, received ${dutyMask.popcount()}`);
}
if (allOnMask.popcount() !== n) {
  throw new Error(`duty 1 should be all on, received ${allOnMask.popcount()}`);
}
if (Math.abs(ideal - 0.25 / Math.PI ** 2) > 1e-12) {
  throw new Error(`A=0.5 ideal power ${ideal} is not 0.25/π²`);
}
if (Math.abs(idealUnit - 1 / Math.PI ** 2) > 1e-12) {
  throw new Error(`A=1 ideal power ${idealUnit} is not 1/π²`);
}
if (Math.abs(idealMixed - 0.5 / Math.PI ** 2) > 1e-12) {
  throw new Error(`mixed 0/1 ideal power ${idealMixed} is not 0.5/π²`);
}
if (Math.abs(idealDuty - 1 / Math.PI ** 2) > 1e-12) {
  throw new Error(`half duty ideal power ${idealDuty} is not 1/π²`);
}
if (idealAllOn !== 0) {
  throw new Error(`all-on duty has zero ideal order power, received ${idealAllOn}`);
}
if (mask.asBytes().length !== 128) {
  throw new Error(`packed length should be 128 bytes, received ${mask.asBytes().length}`);
}

// Sampling caveat: at DC and Nyquist opposite phases cannot be separated.
const edge = WasmGeometricLeeEncoder.withFrequency(n, 1, 0.5);
const negative = WasmOpticalRotorField.uniform(-0.37, 0.5, n, 1);
if (edge.encodeAmplitude(negative).hammingDistance(edge.encodeAmplitude(amplitudeRow)) !== 0) {
  throw new Error('Nyquist carrier unexpectedly separated opposite phases');
}

// U1/U2: checked geometry, unchanged state after a rejected write, reciprocal.
const grid = WasmOpticalRotorField.identity(2, 2);
const before = snapshot(grid);
expectCode('OutOfBounds', () => grid.phaseAt(2, 0));
expectCode('OutOfBounds', () => grid.setPixel(0, 2, 0.7, 0.9));
expectCode('NonFinite', () => grid.setPixel(0, 0, 0, Number.NaN));
expectCode('NegativeAmplitude', () => grid.setPixel(0, 0, 1, -1));
if (snapshot(grid) !== before) {
  throw new Error('a rejected write mutated the field');
}

const algebra = new WasmOpticalFieldAlgebra(2, 2);
expectCode('ShapeMismatch', () =>
  algebra.bind(grid, WasmOpticalRotorField.identity(1, 4)),
);
expectCode('EmptyDimension', () => WasmOpticalRotorField.identity(0, 2));
expectCode('SizeOverflow', () => WasmOpticalRotorField.identity(65536, 65536));
expectCode('NonFinite', () => WasmOpticalRotorField.uniform(0, Number.POSITIVE_INFINITY, 1, 1));
expectCode('SingularEnvelope', () =>
  algebra.checkedInverse(WasmOpticalRotorField.uniform(0.2, 0, 2, 2)),
);
expectCode('InvalidInteger', () => grid.phaseAt(-1, 0));
expectCode('InvalidInteger', () => grid.phaseAt(2 ** 32 + 1, 0));

const key = WasmOpticalRotorField.uniform(0.2, 0.5, 2, 2);
const value = WasmOpticalRotorField.uniform(0.4, 0.8, 2, 2);
const bound = algebra.bind(key, value);
const recovered = algebra.unbind(key, bound);
if (Math.abs(recovered.amplitudeAt(0, 0) - 0.8) > 5e-7) {
  throw new Error(`reciprocal recovery ${recovered.amplitudeAt(0, 0)} is not 0.8`);
}
const adjoint = algebra.conjugate(key);
if (adjoint.amplitudeAt(0, 0) !== 0.5) {
  throw new Error('conjugate must preserve the envelope');
}
const tiny = WasmOpticalRotorField.uniform(0, 1e-6, 1, 1);
const unit = new WasmOpticalFieldAlgebra(1, 1);
if (unit.similarity(tiny, tiny) !== 1) {
  throw new Error('tiny self-similarity must be exactly 1');
}

// U5/U6: the JS constructor takes unpacked per-pixel bytes; `asBytes` packs.
const pattern = new Uint8Array([1, 1]);
const restored = new WasmBinaryHologram(pattern, 2, 1);
if (restored.popcount() !== 2 || restored.asBytes()[0] !== 0x03) {
  throw new Error('unpacked constructor did not pack both on pixels as 0x03');
}
expectCode('InvalidBit', () => new WasmBinaryHologram(new Uint8Array([2]), 1, 1));
expectCode('ShapeMismatch', () => restored.hammingDistance(WasmBinaryHologram.ones(1, 4)));
expectCode('OutOfBounds', () => restored.get(2, 0));

console.log(
  `H4 optical example: popcounts ${mask.popcount()}/${unitMask.popcount()}, ` +
    `ideal ${ideal.toFixed(8)}/${idealUnit.toFixed(8)}, recovery ${recovered.amplitudeAt(0, 0)}`,
);

grid.free();
key.free();
value.free();
bound.free();
recovered.free();
adjoint.free();
tiny.free();
unit.free();
amplitudeRow.free();
fromPhaseRow.free();
mixedRow.free();
mask.free();
unitMask.free();
dutyMask.free();
allOnMask.free();
restored.free();

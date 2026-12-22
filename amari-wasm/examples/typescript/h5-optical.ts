// The generated wasm-bindgen declarations reference Symbol.dispose, so this
// example explicitly requests the disposable lib when the compiler only has
// ES2022 in scope.
/// <reference lib="esnext.disposable" />

// H5 phase-selector and portable-seed consumer example.
//
// Compiled against the generated `amari_wasm.js` bindings (copy this file into
// a fresh web-target package directory, then run tsc --noEmit). Every checked
// call either succeeds or throws a JS Error whose `code` is the Rust
// `OpticalError` variant name; nothing narrows a dimension or index silently.
// List calls borrow their input handles, so fields passed to a selector stay
// usable afterwards.
import init, {
  WasmOpticalRotorField,
  WasmPhaseSelector,
  WasmOpticalCodebook,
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

function close(actual: number, expected: number, what: string): void {
  if (Math.abs(actual - expected) > 5e-7) {
    throw new Error(`${what}: ${actual} != ${expected}`);
  }
}

await init();

// Hard selectors rank stored unit directions pixelwise by angular distance to
// identity and copy the winner exactly. Equal scores keep the first index, so
// the signed pair (+1, -1) makes input order observable.
const selector = new WasmPhaseSelector(1, 1);
const first = WasmOpticalRotorField.uniform(1, 1, 1, 1);
const second = WasmOpticalRotorField.uniform(2, 1, 1, 1);
const minusOne = WasmOpticalRotorField.uniform(-1, 1, 1, 1);

if (selector.minAbsPhase([first, minusOne]).phaseAt(0, 0) !== 1) {
  throw new Error('equal scores must keep the first index (+1)');
}
if (selector.minAbsPhase([minusOne, first]).phaseAt(0, 0) !== -1) {
  throw new Error('equal scores must keep the first index (-1)');
}
if (selector.maxAbsPhase([first, second]).phaseAt(0, 0) !== 2) {
  throw new Error('maxAbsPhase must select the phase farthest from identity');
}
expectCode('EmptyInput', () => selector.minAbsPhase([]));
expectCode('ShapeMismatch', () =>
  selector.minAbsPhase([first, WasmOpticalRotorField.identity(2, 1)]),
);
expectCode('EmptyDimension', () => new WasmPhaseSelector(0, 1));

// Soft selection coherently mixes the actual complex fields. At beta = 200
// the mixture agrees with the first input per component; at beta = 1 the
// amplitude has the frozen reference 0.90511650924. beta = +Infinity is a
// hard minimum; negative or NaN beta is invalid.
close(selector.softMinPair(first, second, 200).phaseAt(0, 0), 1, 'soft beta=200 phase');
close(selector.softMinPair(first, second, 200).amplitudeAt(0, 0), 1, 'soft beta=200 amplitude');
close(selector.softMinPair(first, second, 1).amplitudeAt(0, 0), 0.90511650924, 'soft beta=1');
if (selector.softMinPair(first, second, Number.POSITIVE_INFINITY).phaseAt(0, 0) !== 1) {
  throw new Error('beta=+Infinity must delegate to the hard minimum');
}
expectCode('InvalidBeta', () => selector.softMinPair(first, second, Number.NaN));
expectCode('InvalidBeta', () => selector.softMinPair(first, second, -1));

// Mean unsigned angular separation in radians per pixel.
close(selector.meanPhaseDistance(first, second), 1, 'mean phase distance');

// Query-sensitive nearest codeword: the book [phase 1, phase 2] selects the
// query itself at distance 0, whichever entry is queried. The winner is one
// complete supplied field, never a pixelwise mosaic.
const book = [first, second];
for (const index of [0, 1]) {
  const match = selector.nearestCodeword(index === 0 ? first : second, book);
  if (match.index !== index || match.meanDistance !== 0) {
    throw new Error(`query ${index + 1} must select itself, received ${JSON.stringify(match)}`);
  }
}

// Every book entry is validated even when an earlier entry already matches,
// and an empty book is refused.
expectCode('ShapeMismatch', () =>
  selector.nearestCodeword(first, [...book, WasmOpticalRotorField.identity(1, 2)]),
);
expectCode('EmptyInput', () => selector.nearestCodeword(first, []));

// List calls borrow their inputs: the handles stay usable afterwards.
if (first.phaseAt(0, 0) !== 1 || second.phaseAt(0, 0) !== 2) {
  throw new Error('input handles must remain usable after list calls');
}

// Portable seeds: exact 64-bit BigInts. The v1 derivation folds FNV-1a-64
// over the little-endian base-seed bytes, the exact symbol UTF-8 bytes and a
// single 0xff octet. A new book derives v1 seeds on register;
// enableV1Registration affects only future derivations.
const base = 0x0102030405060708n;
const codebook = new WasmOpticalCodebook(1, 1, base);
if (codebook.getSeed('X') !== undefined) {
  throw new Error('an unregistered symbol has no seed');
}
codebook.enableV1Registration();
codebook.register('X');
if (codebook.getSeed('X') !== 0x6ad4880886c80eb8n) {
  throw new Error('symbol X must derive the frozen v1 seed');
}

// Exact UTF-8, no Unicode normalization: composed and decomposed e-acute
// stay distinct symbols with distinct seeds.
codebook.register('\u00e9');
if (codebook.getSeed('\u00e9') !== 0x4a6d5e7abfceffcan) {
  throw new Error('composed U+00E9 must derive the frozen v1 seed');
}
codebook.register('e\u0301');
if (codebook.getSeed('e\u0301') !== 0xde815b99afe883b0n) {
  throw new Error('decomposed e U+0301 must derive the frozen v1 seed');
}

// Explicit seeds are authoritative in both modes and are never re-derived.
codebook.registerWithSeed('X', 0xfffffffffffffffen);
if (codebook.getSeed('X') !== 0xfffffffffffffffen) {
  throw new Error('registerWithSeed must overwrite the derived seed');
}

// Reversing the first eight octets is the documented negative model, not a
// claim about big-endian execution.
const reversed = new WasmOpticalCodebook(1, 1, 0x0807060504030201n);
reversed.register('X');
if (reversed.getSeed('X') !== 0x8ff883bd769f9f50n) {
  throw new Error('the reversed-base negative model must differ');
}

console.log(
  'H5 selector example: hard/soft selectors, query indices 0 and 1, ' +
    'retained handles and six portable bigint seed fixtures passed',
);

first.free();
second.free();
minusOne.free();
selector.free();
codebook.free();
reversed.free();

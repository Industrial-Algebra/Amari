// Run against a fresh wasm-pack --target web package, not a mock.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const dir = resolve(process.argv[2]);
const { default: init, WasmPhaseSelector, WasmOpticalRotorField: F, WasmOpticalCodebook: B } = await import(pathToFileURL(`${dir}/amari_wasm.js`));
await init({module_or_path: await readFile(`${dir}/amari_wasm_bg.wasm`)});
const s = new WasmPhaseSelector(1, 1);
const book = [1, 2].map(p => F.uniform(p, 1, 1, 1));
const close = (x, y) => assert.ok(Math.abs(x - y) <= 5e-7, `${x} != ${y}`);
const reject = (code, op) => assert.throws(op, e => e instanceof Error && !(e instanceof WebAssembly.RuntimeError) && e.code === code);
for (const index of [1, 0]) assert.deepEqual(s.nearestCodeword(book[index], book), {index, meanDistance: 0});
close(s.meanPhaseDistance(...book), 1);
close(s.minAbsPhase(book).phaseAt(0, 0), 1);
close(s.maxAbsPhase(book).phaseAt(0, 0), 2);
close(s.softMinPair(...book, 200).amplitudeAt(0, 0), 1);
close(s.softMinPair(...book, 1).amplitudeAt(0, 0), .90511650924);
reject('ShapeMismatch', () => s.nearestCodeword(book[0], [...book, F.identity(1, 2)]));
reject('EmptyInput', () => s.nearestCodeword(book[0], []));
reject('InvalidFieldList', () => s.minAbsPhase([book[0], null]));
// Admission must finish before borrowing any field, even for an array proxy.
const throwingElement = Object.defineProperty([book[0]], 0, { get() { throw Error('getter'); } });
const throwingLength = new Proxy(book, { get(target, key) {
  if (key === 'length') throw Error('length');
  return Reflect.get(target, key);
} });
const revoked = Proxy.revocable(book, {});
revoked.revoke();
const ingressErrors = [throwingElement, throwingLength, revoked.proxy].map(fields => {
  try { s.minAbsPhase(fields); return 'accepted'; }
  catch (e) { return e instanceof Error && !(e instanceof WebAssembly.RuntimeError) ? e.code : 'not a JS Error'; }
});
assert.deepEqual(ingressErrors, Array(3).fill('InvalidFieldList'));
const freed = book[0].clone(); freed.free();
reject('InvalidFieldList', () => s.maxAbsPhase([freed]));
reject('InvalidBeta', () => s.softMinPair(...book, NaN));
reject('EmptyDimension', () => new WasmPhaseSelector(0, 1));
for (const [i, word] of book.entries()) close(word.phaseAt(0, 0), i + 1);
const b = new B(1, 1, 0x0102030405060708n);
assert.equal(b.getSeed('X'), undefined);
b.enableV1Registration();
for (const [name, seed] of [['X',0x6ad4880886c80eb8n],['',0x9604b6611f7f825en],['é',0x4a6d5e7abfceffcan],['e\u0301',0xde815b99afe883b0n],['x\0y',0x1980ad7cc618c3a1n]]) {
  b.register(name); assert.equal(b.getSeed(name), seed);
}
const reversed = new B(1, 1, 0x0807060504030201n);
reversed.register('X'); assert.equal(reversed.getSeed('X'), 0x8ff883bd769f9f50n);
b.registerWithSeed('X', 0xfffffffffffffffen); assert.equal(b.getSeed('X'), 0xfffffffffffffffen);
const decl = await readFile(`${dir}/amari_wasm.d.ts`, 'utf8');
assert.doesNotMatch(decl, /WasmTropicalOpticalAlgebra|attractorConverge/);
assert.match(decl, /getSeed\(symbol: string\): bigint \| undefined/);
console.log('H5 web: query indices 1→0, retained handles, coherent pair, typed refusals, six portable bigint fixtures and explicit overwrite passed');

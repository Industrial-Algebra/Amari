/// <reference lib="esnext.disposable" />
// Copy into a fresh --target web package to compile against its actual bindings.
import { WasmOpticalRotorField as Field, WasmPhaseSelector, WasmOpticalCodebook } from './amari_wasm.js';

export function choose(query: Field, book: Field[]) {
  const selector = new WasmPhaseSelector(query.width, query.height);
  const { index, meanDistance } = selector.nearestCodeword(query, book);
  // This is the original handle, not a synthetic field or a convergence flag.
  return { selected: book[index], radiansPerPixel: meanDistance };
}

export function seedOfX(): bigint | undefined {
  const book = new WasmOpticalCodebook(1, 1, 0x0102030405060708n);
  book.register('X');
  return book.getSeed('X');
}

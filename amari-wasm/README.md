# @industrialalgebra/amari-wasm

Use Amari’s Rust math libraries from JavaScript or TypeScript. The npm package
ships an ES module, its WebAssembly binary, and TypeScript declarations. Start
with a rotation in the browser or run the same web build from Node.js.

```sh
npm install @industrialalgebra/amari-wasm
```

**Upgrading from 0.24.1?** Starting with 0.25.0 (Thue), install and import
`@industrialalgebra/amari-wasm`. The old `@justinelliottcobb/amari-wasm`
package stays at 0.24.1. Update your imports and lockfile as well as your
manifest. See [migration notes](#migrating-to-thue) before reusing saved data.

## Browser: rotate a vector by 90°

This example needs no bundler. From the directory where you ran `npm install`,
copy the two runtime files into a directory your web server can serve:

```sh
mkdir -p public/amari
cp node_modules/@industrialalgebra/amari-wasm/amari_wasm.js public/amari/
cp node_modules/@industrialalgebra/amari-wasm/amari_wasm_bg.wasm public/amari/
```

Save this as `public/index.html`:

```html
<!doctype html>
<meta charset="utf-8">
<title>Amari quarter-turn</title>
<output id="result"></output>
<script type="module">
  import init, { WasmMultivector300, WasmRotor300 } from './amari/amari_wasm.js';

  await init();
  const e1 = WasmMultivector300.basisVector(0);
  const e2 = WasmMultivector300.basisVector(1);
  const plane = e1.outerProduct(e2);
  const rotor = WasmRotor300.fromBivector(plane, Math.PI / 2);
  const v = rotor.apply(e1);

  const xyz = [1, 2, 4].map(i => v.getCoefficient(i).toFixed(6));
  document.querySelector('#result').textContent = xyz.join(', ');
  for (const object of [v, rotor, plane, e2, e1]) object.free();
</script>
```

Run `python3 -m http.server 8000 --directory public` and open
`http://localhost:8000/`. The result is `0.000000, 1.000000, 0.000000`:
`e₁` rotated to **positive** `e₂` in the `e₁₂` plane.

Why `[1, 2, 4]`? `basisVector` takes a zero-based **axis** index, while
`getCoefficient` takes a **blade** index. In 3D the eight coefficient slots
are `1, e₁, e₂, e₁₂, e₃, e₁₃, e₂₃, e₁₂₃`. Slot 0 is the scalar; slot 3 is
`e₁₂`, not the third vector component.

`init()` fetches `amari_wasm_bg.wasm` relative to the JS module. Serve both
files over HTTP(S), with `application/wasm` for the binary. If a bundler moves
or renames the binary, pass its deployed URL explicitly, for example
`await init({ module_or_path: '/assets/amari_wasm_bg.wasm' })`. Initialize
before constructing objects. In long-running loops, call `.free()` on each
wrapper when you finish with it, then stop using that wrapper.

## Node.js: choose a metric at runtime

Save this as `metric.mjs` next to your `package.json` and run `node metric.mjs`
with Node.js 22 or 24. The npm build targets the web, so read the binary as
bytes rather than asking `fetch` to load a local `file:` URL.

```js
import { readFile } from 'node:fs/promises';
import init, { WasmGenericMultivector } from '@industrialalgebra/amari-wasm';

const entry = import.meta.resolve('@industrialalgebra/amari-wasm');
const binary = new URL('amari_wasm_bg.wasm', entry);
await init({ module_or_path: await readFile(binary) });

// Cl(2,1,0): two positive axes, one negative axis, no null axes.
const e3 = WasmGenericMultivector.basisVector(2, 1, 0, 2);
const square = e3.geometricProduct(e3);
console.log(square.getCoefficient(0)); // -1
square.free();
e3.free();
```

For a fixed signature, use a matching pair such as `WasmMultivector300` and
`WasmRotor300` for Cl(3,0,0). The other pairs use the suffixes `200`, `210`,
`310`, `030`, `410`, `500`, and `110`. For a runtime signature, pair
`WasmGenericMultivector` with `WasmGenericRotor`. Keep both the wrapper family
and the signature consistent, even when two objects have the same number of
coefficients. Generic rotor construction requires `p + q + r ≤ 6`.

## Beyond geometric algebra

Append either example to `metric.mjs` to reuse the initialized module.

### Differentiate a function

A dual number carries a value and a first derivative. `variable(3)` seeds the
derivative with 1, so squaring it evaluates both `x²` and `2x` at `x = 3`.

```js
import { WasmDualNumber } from '@industrialalgebra/amari-wasm';

const x = WasmDualNumber.variable(3);
const y = x.mul(x);
console.log(y.getReal(), y.getDual()); // 9 6
y.free();
x.free();
```

### Evaluate a short game

The cut `{−3 | 1}` asks for the simplest number strictly between −3 and 1.
It is zero, not the first integer above −3. Keep the game handles in the
same arena.

```js
import { WasmCgtArena, WasmShortSurreal } from '@industrialalgebra/amari-wasm';

const arena = new WasmCgtArena();
const minusThree = WasmShortSurreal.fromInteger(-3);
const left = minusThree.toGameIn(arena);
const right = arena.one();
const cut = arena.cut(left, right);
const value = WasmShortSurreal.fromGame(arena, cut);
console.log(value.format()); // 0
for (const object of [value, cut, right, left, minusThree, arena]) object.free();
```

### Find a binding

The installed `amari_wasm.d.ts` is the reference for JS names, argument types,
and return values. These are some starting points:

| Task | Exports |
| --- | --- |
| Tropical arithmetic and sequence decoding | `WasmTropicalNumber`, `WasmTropicalViterbi` |
| Gradients and branch policies | `WasmMultiDualNumber`, `WasmBranchPolicy` |
| Binary linear algebra and codes | `WasmGF2Matrix`, `WasmBinaryCode` |
| Associative memory and optical fields | `WasmHolographicMemory`, `WasmGeometricLeeEncoder` |
| Statistical checks and SMT-LIB2 generation | `WasmMonteCarloVerifier`, `WasmSmtProofObligation` |
| Topology and geometry | `WasmPersistentHomology`, `WasmGrassmannian` |
| Relativity and stochastic processes | `WasmFourVelocity`, `WasmGeometricBrownianMotion` |

Thue’s inverse rewriting, search, and native Z3 integration are Rust APIs in
[`amari-rewrite`](https://docs.rs/amari-rewrite/0.25.0/amari_rewrite/). The web
package does not run those examples or include the native solver.

## Migrating to Thue

- **JS names:** Use the numbered or generic classes above. The web module does
  not export `WasmMultivector`, `WasmRotor`, or `GA`. Call `geometricProduct`
  and `outerProduct` on multivectors.
- **Holographic memory:** Clifford binding now gives `e₁₃ e₂ = −e₁₂₃`. The
  coefficient layout is unchanged, but derived bindings and additive memory
  traces must be rebuilt from the original ordered inputs in a new namespace.
  Rescaling a compressed trace cannot restore the inputs. See the
  [migration guide](https://github.com/Industrial-Algebra/Amari/blob/v0.25.0/amari-holographic/README.md#0250-clifford-migration).
- **Recall:** `WasmHolographicMemory.withKeyTracking()` enables exact
  `membershipEvidence`. `nearestKeySimilarity` is a separate score, not a
  probability of membership. Singular or nonfinite retrieval keys can throw.

## Build from source

With Rust, the `wasm32-unknown-unknown` target, Node.js, and
[wasm-pack](https://wasm-bindgen.github.io/wasm-pack/) installed:

```sh
git clone https://github.com/Industrial-Algebra/Amari.git
cd Amari/amari-wasm
npm run build
```

`npm run build` writes the web build to `pkg/`. The repository also provides
`npm run build:node` and `npm run build:bundler` for local builds. Those
outputs are not separate entry points in the published web package.

[Source](https://github.com/Industrial-Algebra/Amari/tree/master/amari-wasm) ·
[Issues](https://github.com/Industrial-Algebra/Amari/issues) ·
[npm](https://www.npmjs.com/package/@industrialalgebra/amari-wasm)

Licensed under **MIT OR Apache-2.0**.

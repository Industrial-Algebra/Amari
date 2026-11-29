// Exercise the generated web target, including the wasm-bindgen number boundary.
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const dir=resolve(process.argv[2]);
const {default:init,WasmOpticalRotorField:F,WasmGeometricLeeEncoder:L,WasmOpticalFieldAlgebra:G,WasmBinaryHologram:H,WasmTropicalOpticalAlgebra:T}=await import(pathToFileURL(`${dir}/amari_wasm.js`));
await init({module_or_path:await readFile(`${dir}/amari_wasm_bg.wasm`)});
const widths=(n,d)=>new Float32Array(n).fill(d);
const reject=(code,op)=>assert.throws(op,e=>e instanceof Error && !(e instanceof WebAssembly.RuntimeError) && e.code===code);
const encoder=L.withFrequency(1024,1,8/1024);
for(const [a,count] of [[0,0],[.25,80],[.5,176],[.75,272],[1,512]]){
  const field=a===1?F.fromPhase(widths(1024,.37),1024,1):F.uniform(.37,a,1024,1);
  const mask=encoder.encodeAmplitude(field), expected=new Uint8Array(128);
  for(let x=0;x<1024;x++) if(a!==0 && Math.cos(2*Math.PI*8*x/1024+.37)>Math.cos(Math.asin(a))) expected[x>>3]|=1<<(x%8);
  assert.deepEqual(mask.asBytes(),expected); assert.equal(mask.popcount(),count);
  assert.ok(Math.abs(encoder.idealOrderPowerAmplitude(field)-a*a/Math.PI**2)<1e-12);
  const duty=widths(1024,1); assert.equal(encoder.encodeDuty(field,duty).popcount(),1024); assert.equal(encoder.idealOrderPowerDuty(duty),0);
}
const f=F.identity(2,2), mask=H.zeros(2,2), g=new G(2,2);
const snapshot=()=>[...f.getScalars(),...f.getBivectors(),...f.getAmplitudes(),...mask.asBytes()];const original=snapshot();
for(const [x,y] of [[2,0],[0,2]]){
 for(const op of [()=>f.phaseAt(x,y),()=>f.amplitudeAt(x,y),()=>f.setPixel(x,y,.7,.9),()=>mask.get(x,y),()=>mask.set(x,y,true),()=>mask.toggle(x,y)]) reject('OutOfBounds',op);
}
for(const v of [-1,.5,2**32+1,NaN,Infinity]){
 for(const op of [()=>F.identity(v,1),()=>H.zeros(1,v),()=>new G(v,1),()=>f.phaseAt(v,0),()=>mask.set(0,v,true)])reject('InvalidInteger',op);
}
for(const [x,y,code] of [[0,1,'EmptyDimension'],[1,0,'EmptyDimension'],[65536,65536,'SizeOverflow']]){
 for(const op of [()=>F.identity(x,y),()=>H.zeros(x,y),()=>new G(x,y)])reject(code,op);
}
reject('NonFinite',()=>f.setPixel(0,0,0,NaN));reject('NegativeAmplitude',()=>f.setPixel(0,0,1,-1));reject('NonFinite',()=>F.uniform(0,Infinity,1,1));
reject('ShapeMismatch',()=>g.bind(f,F.identity(1,4)));reject('ShapeMismatch',()=>g.bundleUniform([F.identity(1,4)]));
reject('LengthMismatch',()=>g.bundle([F.identity(2,2)],new Float32Array()));reject('EmptyInput',()=>g.bundleUniform([]));
reject('ShapeMismatch',()=>mask.hammingDistance(H.ones(1,4)));reject('InvalidBit',()=>new H(Uint8Array.of(2),1,1));
reject('SingularEnvelope',()=>g.checkedInverse(F.uniform(.2,0,2,2)));assert.deepEqual(snapshot(),original);
const key=F.uniform(.2,.5,2,2), val=F.uniform(.4,.8,2,2), bound=g.bind(key,val);assert.ok(Math.abs(g.unbind(key,bound).amplitudeAt(0,0)-.8)<5e-7);assert.equal(g.conjugate(key).amplitudeAt(0,0),.5);
const selector = new T(2, 2);
for (const bad of [NaN, Infinity, -Infinity]) {
  reject('NonFinite', () => selector.attractorConverge(f, [F.identity(2, 2)], 1, bad));
  reject('NonFinite', () => selector.attractorConverge(f, [], 0, bad));
  reject('NonFinite', () => selector.softTropicalAdd(f, f, bad));
}
console.log('H4 web bindings: 5 independently packed Lee rows, checked geometry/writes, bundle errors and reciprocal passed');

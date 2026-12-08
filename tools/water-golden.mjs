// Runs the voxel engine's water (tools/voxel-engine/farm/water.ts, from the farm demo) on a few small worlds and
// writes what it gives to src/voxel/testdata/water-golden.txt. The Rust port's tests (src/voxel/water.rs) build
// the same worlds and check they get the same water, cell for cell, and the same mesh.
// Usage: node --experimental-transform-types tools/water-golden.mjs
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
// water.ts imports Out from ../voxelcore; give it just that class, taken from voxelcore.ts as it is
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "water-golden-"));
const core = fs.readFileSync(path.join(here, "voxel-engine/voxelcore.ts"), "utf8");
const a = core.indexOf("export class Out {"), b = core.indexOf("\n}\n", a) + 3;
fs.writeFileSync(path.join(tmp, "out.ts"), core.slice(a, b));
const water = fs.readFileSync(path.join(here, "voxel-engine/farm/water.ts"), "utf8").replace('from "../voxelcore";', 'from "./out.ts";');
fs.writeFileSync(path.join(tmp, "water.ts"), water);
const { Water } = await import(pathToFileURL(path.join(tmp, "water.ts")).href);

const out = [];
const num = (v) => (Object.is(v, -0) ? "0" : String(v));
const put = (name, arr) => out.push(`#${name}`, Array.from(arr, num).join(" "));
const snap = (name, w) => {
  const l = [];
  for (const [i, v] of w.lvl) l.push(i, v);
  put(`${name}.lvl`, l);
  put(`${name}.active`, Array.from(w.active));
  put(`${name}.falling`, Array.from(w.falling));
};

// a small world: N x NY x N cells of u metres, solid below the ground heights g(I, K) (in cells)
function world(N, NY, u, g) {
  const occ = new Uint8Array(N * NY * N);
  for (let K = 0; K < N; K++) for (let I = 0; I < N; I++) for (let J = 0; J < Math.min(NY, g(I, K)); J++) occ[(J * N + K) * N + I] = 1;
  const grid = { N, NY, u, x0: 0.5, y0: -1, z0: 2, occAt: (I, J, K) => occ[(J * N + K) * N + I] };
  return { occ, grid, set(r, v) { for (let J = r[1]; J < r[4]; J++) for (let K = r[2]; K < r[5]; K++) for (let I = r[0]; I < r[3]; I++) occ[(J * N + K) * N + I] = v; } };
}

// 1. a pond in a bowl, then a trench dug from it; the pond runs in and levels out
{
  const N = 12, NY = 10, u = 0.5;
  const g = (I, K) => { const d = Math.hypot(I - 4, K - 4); return d < 4 ? 2 + Math.floor(d) : 6; };
  const w0 = world(N, NY, u, g), w = new Water(w0.grid);
  for (let K = 0; K < N; K++) for (let I = 0; I < N; I++) if (g(I, K) * u - 1 < 1.6) w.fillColumn(I, K, g(I, K), 1.6);
  snap("pond.filled", w);
  put("pond.mesh0", w.mesh());
  for (let s = 0; s < 30; s++) w.step();
  snap("pond.30", w);
  const r = [7, 3, 3, 12, 6, 5];
  w0.set(r, 0); w.wake(r);
  for (let s = 0; s < 12; s++) w.step();
  snap("pond.dug12", w);
  put("pond.mesh12", w.mesh());
  let n = 0;
  while (w.active.size && n < 600) { w.step(); n++; }
  out.push("#pond.settle", String(n));
  snap("pond.end", w);
  put("pond.mesh", w.mesh());
  put("pond.volume", [w.volume()]);
  // 2. a block dropped into the pond pushes the water up
  const rb = [3, 2, 3, 5, 5, 5];
  w0.set(rb, 1); w.displace(rb);
  snap("block.displaced", w);
  for (let s = 0; s < 60; s++) w.step();
  snap("block.60", w);
  put("block.mesh", w.mesh());
  put("block.volume", [w.volume()]);
}

// 3. water on a shelf runs off its edge and falls
{
  const N = 10, NY = 10, u = 0.25;
  const g = (I, K) => (I < 4 ? 7 : 1);
  const w0 = world(N, NY, u, g), w = new Water(w0.grid);
  for (let K = 0; K < N; K++) for (let I = 0; I < 2; I++) w.fillColumn(I, K, 7, -1 + 9 * u);
  w.wake([0, 0, 0, N, NY, N]); // (filled water rests until something wakes it)
  // a wall at the far end and along the sides of the shelf is the world's edge
  for (let s = 0; s < 3; s++) w.step();
  snap("fall.3", w);
  put("fall.mesh3", w.mesh());
  for (let s = 0; s < 5; s++) w.step();
  snap("fall.8", w);
  put("fall.mesh8", w.mesh());
  for (let k = 0; k < 40; k++) w.update(0.05);
  snap("fall.update", w);
  put("fall.mesh", w.mesh());
  put("fall.volume", [w.volume()]);
}

// 4. thin films: one on flat ground gathers into its neighbour; one by a drop runs over the edge
{
  const N = 8, NY = 6, u = 0.5;
  const g = (I, K) => (I >= 6 ? 0 : 2);
  const w0 = world(N, NY, u, g), w = new Water(w0.grid);
  const idx = (I, J, K) => (J * N + K) * N + I;
  w.lvl.set(idx(2, 2, 2), 0.03); w.active.add(idx(2, 2, 2));
  w.lvl.set(idx(3, 2, 2), 0.035); w.active.add(idx(3, 2, 2));
  w.lvl.set(idx(5, 2, 5), 0.02); w.active.add(idx(5, 2, 5));
  w.lvl.set(idx(1, 2, 6), 0.2); w.active.add(idx(1, 2, 6));
  for (let s = 0; s < 3; s++) { w.step(); snap(`film.${s}`, w); }
  let n = 0;
  while (w.active.size && n < 300) { w.step(); n++; }
  out.push("#film.settle", String(n));
  snap("film.end", w);
  put("film.mesh", w.mesh());
}

const dest = path.join(here, "../src/voxel/testdata/water-golden.txt");
fs.writeFileSync(dest, out.join("\n") + "\n");
fs.rmSync(tmp, { recursive: true });
console.log(`wrote ${dest}: ${out.length / 2} records`);

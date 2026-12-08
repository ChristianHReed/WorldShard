// Runs the original JS voxel engine (tools/voxel-engine/dist) on a set of test meshes and writes what it
// gives to src/voxel/testdata/golden.txt. The Rust port's tests (src/voxel/tests.rs) read the same inputs
// from that file and check they get the same boxes, faces, pieces and surfaces.
// Usage: node tools/voxel-golden.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const E = await import(pathToFileURL(path.join(here, "voxel-engine/dist/voxel-engine.js")).href);
const out = [];
const put = (name, arr) => out.push(`#${name}`, Array.from(arr, (v) => String(v)).join(" "));

// ── test meshes (6 floats a vertex: x y z r g b) ──
const box = (x0, y0, z0, x1, y1, z1, r, g, b) => {
  const c = (i) => [i & 1 ? x1 : x0, i & 2 ? y1 : y0, i & 4 ? z1 : z0];
  const o = [];
  for (const f of [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]])
    for (const k of [0, 1, 2, 0, 2, 3]) o.push(...c(f[k]), r, g, b);
  return o;
};
// a cylinder standing on y = 0 (sides and top), n sides
const cyl = (cx, cz, rad, h, n, r, g, b) => {
  const o = [];
  for (let i = 0; i < n; i++) {
    const a0 = (i / n) * Math.PI * 2, a1 = ((i + 1) / n) * Math.PI * 2;
    const x0 = cx + Math.cos(a0) * rad, z0 = cz + Math.sin(a0) * rad, x1 = cx + Math.cos(a1) * rad, z1 = cz + Math.sin(a1) * rad;
    o.push(x0, 0, z0, r, g, b, x1, 0, z1, r, g, b, x1, h, z1, r, g, b);
    o.push(x0, 0, z0, r, g, b, x1, h, z1, r, g, b, x0, h, z0, r, g, b);
    o.push(cx, h, cz, r, g, b, x1, h, z1, r, g, b, x0, h, z0, r, g, b);
  }
  return o;
};
// a rough ball: an octahedron split twice, pushed out to the radius
const ball = (cx, cy, cz, rad, r, g, b) => {
  let tri = [];
  const v = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
  for (const [a, b2, c] of [[0, 2, 4], [2, 1, 4], [1, 3, 4], [3, 0, 4], [2, 0, 5], [1, 2, 5], [3, 1, 5], [0, 3, 5]]) tri.push([v[a], v[b2], v[c]]);
  const norm = (p) => { const l = Math.hypot(p[0], p[1], p[2]); return [p[0] / l, p[1] / l, p[2] / l]; };
  const mid = (p, q) => norm([(p[0] + q[0]) / 2, (p[1] + q[1]) / 2, (p[2] + q[2]) / 2]);
  for (let s = 0; s < 2; s++) {
    const nt = [];
    for (const [a, b2, c] of tri) { const ab = mid(a, b2), bc = mid(b2, c), ca = mid(c, a); nt.push([a, ab, ca], [ab, b2, bc], [ca, bc, c], [ab, bc, ca]); }
    tri = nt;
  }
  const o = [];
  for (const t of tri) for (const p of t) o.push(cx + p[0] * rad, cy + p[1] * rad, cz + p[2] * rad, r, g, b);
  return o;
};

// 1. the example's red pole
const pole = box(0, 0, 0, 0.2, 2, 0.2, 0.8, 0.2, 0.2);
put("pole.in", pole);
{
  const m = E.voxelize(pole, 0.05);
  put("pole.model", [m.nx, m.ny, m.nz, m.cubes, m.ox, m.oy, m.oz]);
  put("pole.boxes", m.boxes.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  put("pole.surface", m.surface);
  const o = new E.Out(); E.faces(m, m.boxes, o);
  put("pole.faces", o.floats);
  const hash = (a, b, c) => { const s = Math.sin(a * 12.9898 + b * 78.233 + c * 37.719) * 43758.5453; return s - Math.floor(s); };
  const left = m.boxes.slice(), gone = E.blow(m, left, 42, 0, hash);
  put("pole.blow.gone", gone.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  put("pole.blow.left", left.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  const h = new E.Out(); E.faces(m, left, h);
  put("pole.blow.faces", h.floats);
}

// 2. a hut: walls, a door hole, a sloped roof and a chimney, in several colours; solid fill
const hut = [
  ...box(0, 0, 0, 2, 1.5, 0.12, 0.7, 0.55, 0.35), ...box(0, 0, 1.88, 2, 1.5, 2, 0.7, 0.55, 0.35),
  ...box(0, 0, 0, 0.12, 1.5, 2, 0.66, 0.5, 0.3), ...box(1.88, 0, 0, 2, 1.5, 2, 0.66, 0.5, 0.3),
  ...box(1.5, 1.5, 0.3, 1.7, 2.4, 0.5, 0.5, 0.5, 0.52),
];
// roof: two slopes
for (const [za, zb] of [[-0.1, 1], [2.1, 1]]) {
  const r = 0.6, g = 0.2, b = 0.15;
  hut.push(-0.1, 1.5, za, r, g, b, 2.1, 1.5, za, r, g, b, 2.1, 2.3, zb, r, g, b);
  hut.push(-0.1, 1.5, za, r, g, b, 2.1, 2.3, zb, r, g, b, -0.1, 2.3, zb, r, g, b);
}
put("hut.in", hut);
{
  const m = E.voxelize(hut, 0.1, { solid: true });
  put("hut.model", [m.nx, m.ny, m.nz, m.cubes, m.ox, m.oy, m.oz]);
  put("hut.boxes", m.boxes.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  put("hut.surface", m.surface);
  const o = new E.Out(); E.faces(m, m.boxes, o, { x: 3, y: 0.5, z: -2, yaw: 0.4, scale: 1.5 }, 0.8, 7, (x) => x < 0);
  put("hut.faces", o.floats);
  const left = m.boxes.slice(), gone = E.carve(left, 3, 0, -1, 9, 6, 4);
  put("hut.carve.gone", gone.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  put("hut.carve.left", left.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  const h = new E.Out(); E.faces(m, left, h);
  put("hut.carve.faces", h.floats);
}

// 3. cells: a little terrain with a cave, from fromCells, with a fixed grid
{
  const nx = 12, ny = 8, nz = 10, cells = new Int32Array(nx * ny * nz);
  for (let x = 0; x < nx; x++) for (let z = 0; z < nz; z++) {
    const top = 2 + ((x * 7 + z * 3) % 5);
    for (let y = 0; y < top; y++) cells[(y * nz + z) * nx + x] = y === top - 1 ? E.encode(0.3, 0.7, 0.2) : E.encode(0.5, 0.35, 0.2);
  }
  for (let x = 3; x < 8; x++) for (let z = 3; z < 6; z++) cells[(1 * nz + z) * nx + x] = 0; // a cave
  put("cells.in", cells);
  const m = E.fromCells(cells, 0.25, [10, -1, 4], [nx, ny, nz]);
  put("cells.boxes", m.boxes.flatMap((b) => [b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, b.c]));
  put("cells.surface", m.surface);
  const o = new E.Out(); E.faces(m, m.boxes, o);
  put("cells.faces", o.floats);
}

// 4. a shell: a tree (trunk and crown), smallest piece 0.1
const tree = [...cyl(0, 0, 0.18, 1.6, 8, 0.45, 0.3, 0.18), ...ball(0, 2.1, 0, 0.75, 0.25, 0.55, 0.2)];
put("tree.in", tree);
{
  const sh = E.shellOf(tree, 0.1);
  put("tree.pieces", sh.pieces.flatMap((p) => [p.x, p.y, p.z, p.s, p.t.length]));
  put("tree.pieces.t", sh.pieces.flatMap((p) => p.t));
  E.prepare(sh);
  const b = new E.Breakable(sh);
  const gone = b.blow(0.1, 0.8, 0.05, 0.22);
  put("tree.blow.gone", gone.flatMap((p) => [p.x, p.y, p.z, p.s, p.t.length]));
  put("tree.blow.cut", [...b.cut]);
  put("tree.blow.surface", b.surface());
  put("tree.near", [b.stuffNear(0, 0.5, 0, 0.05), b.stuffNear(0.1, 0.8, 0.05, 0.05), b.stuffNear(3, 3, 3, 0.1), b.stuffNear(0, 2.1, 0, 0.1),
    b.holds(0.1, 0.8, 0.05) ? 1 : 0, b.holds(0, 0.3, 0) ? 1 : 0]);
  // cut the trunk right through: the crown falls
  const gone2 = b.blowIn([-0.4, 1.0, -0.4], [0.4, 1.2, 0.4], (x, y, z) => y >= 1.0 && y <= 1.2);
  put("tree.slab.gone", gone2.flatMap((p) => [p.x, p.y, p.z, p.s, p.t.length]));
  const falling = b.collapse();
  put("tree.collapse.falling", falling.flatMap((p) => [p.x, p.y, p.z, p.s, p.t.length]));
  put("tree.collapse.fallcaps", b.fallCaps);
  put("tree.collapse.surface", b.surface());
  if (falling.length) put("tree.chunk", E.chunkOf(sh, falling[0]));
}

// 5. a built thing: a box of stuff (a wall of studs) with a skin; vol makes the inside
{
  const skin = [...box(0, 0, 0, 1.2, 1.0, 0.2, 0.8, 0.8, 0.75)];
  const vol = [];
  for (let i = 0; i < 4; i++) vol.push({ c: [0.1 + i * 0.33, 0.5, 0.1], a: [1, 0, 0], b: [0, 0, 1], n: [0, 1, 0], h: [0.02, 0.045, 0.5], k: 0, rgb: [0.7, 0.55, 0.3] });
  vol.push({ c: [0.6, 0.5, 0.01], a: [1, 0, 0], b: [0, 1, 0], n: [0, 0, 1], h: [0.6, 0.5, 0.006], k: 0, rgb: [0.9, 0.9, 0.88] });
  vol.push({ c: [0.6, 0.15, 0.1], a: [1, 0, 0], b: [0, 0, 1], n: [0, 1, 0], h: [0.05, 0.05, 0.1], k: 1, rgb: [0.3, 0.3, 0.35] });
  put("wall.in", skin);
  put("wall.vol", vol.flatMap((p) => [...p.c, ...p.a, ...p.b, ...p.n, ...p.h, p.k, ...p.rgb]));
  const sh = E.shellOf(skin, 0.1, vol);
  const b = new E.Breakable(sh);
  b.blow(0.45, 0.5, 0.1, 0.2);
  put("wall.blow.surface", b.surface());
  put("wall.near", [b.stuffNear(0.1, 0.5, 0.1, 0.03), b.stuffNear(0.45, 0.5, 0.1, 0.03), b.stuffNear(0.6, 0.15, 0.1, 0.02)]);
}

const file = path.join(here, "../src/voxel/testdata/golden.txt");
fs.writeFileSync(file, out.join("\n") + "\n");
console.log(`wrote ${file}: ${out.length / 2} sections, ${fs.statSync(file).size} bytes`);

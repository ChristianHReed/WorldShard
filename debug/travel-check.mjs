// Opens a page (software WebGPU, phone size), waits for the world, then jumps to each view (as fast travel does)
// and takes a picture. Usage: node travel-check.mjs <url> <out dir> <views.json>
import puppeteer from "puppeteer-core";
import fs from "node:fs";
const [base, out, viewsFile] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const views = JSON.parse(fs.readFileSync(viewsFile, "utf8"));
const log = [];
const note = (s) => { const l = `[${(performance.now() / 1000).toFixed(1)}s] ${s}`; log.push(l); console.log(l); };
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: true,
  args: ["--enable-unsafe-webgpu", "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--use-webgpu-adapter=swiftshader", "--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--window-size=1280,720"],
  protocolTimeout: 900000,
});
try {
  const page = await browser.newPage();
  page.on("console", (m) => { const t = m.text(); if (m.type() === "error" || /WARN|ERROR|panicked/.test(t)) note(`console.${m.type()}: ${t.slice(0, 300)}`); });
  page.on("pageerror", (e) => note(`pageerror: ${e.message}`));
  await page.setViewport({ width: 1280, height: 720 });
  await page.goto(`${base}?gfx=webgpu`, { waitUntil: "load", timeout: 180000 });
  await page.waitForFunction(() => !document.getElementById("loading"), { timeout: 360000, polling: 1000 });
  note("world drawing");
  await new Promise((r) => setTimeout(r, 8000));
  await page.screenshot({ path: `${out}/0-start.png` });
  for (const [name, v] of views) {
    const req = `${Date.now()};${v.x};${v.z};${v.yaw};${v.pitch};${v.hours};${v.fly ? 1 : 0};${v.y ?? 0}`;
    await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), req);
    await page.waitForFunction((x, z) => { const p = (window.wsPlayer || "").split(",").map(Number); return Math.abs(p[0] - x) < 60 && Math.abs(p[1] - z) < 60; }, { timeout: 180000, polling: 500 }, v.x, v.z).catch(() => note(`${name}: did not arrive`));
    await page.waitForFunction(() => { const m = /^(\d+)\/(\d+) built, \d+ in view, (\d+) kept/.exec(window.wsChunks || ""); return m && m[1] === m[2] && m[3] === m[2]; }, { timeout: 420000, polling: 2000 }).catch(() => note(`${name}: terrain still coming`));
    // the voxel ground, where there is one: wait till it shows (wsVox: "have/want built, n triangles, shown")
    await page.waitForFunction(() => { const v = window.wsVox || ""; const m = /^(\d+)\/(\d+) built/.exec(v); return !v || (m && m[1] === m[2] && v.endsWith("shown")); }, { timeout: 300000, polling: 2000 }).catch(() => note(`${name}: voxel ground still coming`));
    await new Promise((r) => setTimeout(r, 5000));
    await page.screenshot({ path: `${out}/${name}.png` });
    note(`${name}: ${await page.evaluate(() => window.wsChunks || "")}; voxels ${await page.evaluate(() => window.wsVox || "none")}`);
  }
} catch (e) { note(`error: ${e.message}`); }
fs.writeFileSync(`${out}/log.txt`, log.join("\n") + "\n");
await browser.close();

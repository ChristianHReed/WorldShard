// Opens the built game in headless Chrome (software WebGL), waits for the
// world to appear, walks forward for a few seconds and records what happened.
// Usage: node tools/smoke-test.mjs http://localhost:8080/ out-dir
import puppeteer from "puppeteer-core";
import fs from "node:fs";

// the game picks WebGPU where the browser has it; the main checks use WebGL 2
// (what software rendering does well), and WebGPU gets a try at the end
const base = process.argv[2] || "http://localhost:8080/";
const url = base + "?gfx=webgl";
const urlGpu = base + "?gfx=webgpu";
const out = process.argv[3] || "smoke";
fs.mkdirSync(out, { recursive: true });
const log = [];
const note = (s) => { const line = `[${(performance.now() / 1000).toFixed(1)}s] ${s}`; log.push(line); console.log(line); };

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || "/usr/bin/google-chrome",
  headless: true,
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--window-size=1280,720"],
  defaultViewport: { width: 1280, height: 720 },
  // software rendering on a slow runner can keep the page busy for minutes;
  // let the longer waits below run their full time
  protocolTimeout: 900000,
});
let ok = true;
try {
  // first, as a phone (iPhone-sized screen, touch)
  {
    const phone = await browser.newPage();
    phone.on("console", (m) => note(`phone console.${m.type()}: ${m.text()}`));
    phone.on("pageerror", (e) => note(`phone pageerror: ${e.message}`));
    await phone.emulate({
      viewport: { width: 390, height: 844, deviceScaleFactor: 3, isMobile: true, hasTouch: true },
      userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1",
    });
    phone.setDefaultNavigationTimeout(180000);
    await phone.goto(url, { waitUntil: "load" });
    try {
      await phone.waitForFunction(() => !document.getElementById("loading"), { timeout: 240000, polling: 500 });
      note("phone: world is drawing");
    } catch {
      ok = false;
      note("phone: TIMEOUT waiting for the world");
    }
    await new Promise((r) => setTimeout(r, 25000));
    const size = await phone.evaluate(() => { const c = document.getElementById("bevy"); return `${c.width}x${c.height}`; });
    note(`phone canvas: ${size}`);
    await phone.screenshot({ path: `${out}/0-phone.png` });
    // the map screen on a phone
    try {
      await phone.waitForFunction(() => !!window.wsMapInfo, { timeout: 300000, polling: 500 });
      await phone.click("#map-btn");
      // (the map's own tiles, drawn by the game while the map is open)
      await phone.waitForFunction(() => +(window.wsMapView || "0,0,0,0,0").split(",")[4] >= 3, { timeout: 180000, polling: 500 }).catch(() => note("phone map: tiles slow"));
      await new Promise((r) => setTimeout(r, 1500));
      await phone.screenshot({ path: `${out}/0b-phone-map.png` });
      note(`phone map: ${await phone.evaluate(() => window.wsMapView)}`);
    } catch (e) {
      ok = false;
      note(`phone map: ${e.message}`);
    }
    // the problem log: an error brings up the Problems button, and the
    // panel shows it, ready to copy or send as a GitHub issue
    try {
      await phone.evaluate(() => { document.getElementById("map-panel").hidden = true; console.error("smoke test: a pretend problem"); });
      await phone.waitForFunction(() => !document.getElementById("log-btn").hidden, { timeout: 30000, polling: 250 });
      await phone.click("#log-btn");
      await new Promise((r) => setTimeout(r, 1000));
      await phone.screenshot({ path: `${out}/0c-phone-problem-log.png` });
      const r = await phone.evaluate(() => ({
        text: document.getElementById("log-text").textContent,
        href: document.getElementById("log-send").href,
        sum: document.getElementById("log-sum").textContent,
      }));
      const good = r.text.includes("smoke test: a pretend problem") && r.href.startsWith("https://github.com/") && r.href.length <= 7000;
      if (!good) ok = false;
      note(`phone problem log: ${good ? "ok" : "PROBLEM"} (${r.text.split("\n").length} lines, send link ${r.href.length} chars; ${r.sum})`);
    } catch (e) {
      ok = false;
      note(`phone problem log: ${e.message}`);
    }
    await phone.close();
  }

  const page = await browser.newPage();
  page.on("console", (m) => note(`console.${m.type()}: ${m.text()}`));
  page.on("pageerror", (e) => note(`pageerror: ${e.message}`));
  page.on("requestfailed", (r) => note(`requestfailed: ${r.url()} ${r.failure()?.errorText}`));
  page.setDefaultNavigationTimeout(180000);
  await page.goto(url, { waitUntil: "load" });
  note("page loaded");
  try {
    await page.waitForFunction(() => !document.getElementById("loading"), { timeout: 240000, polling: 500 });
    note("loading cover removed (frames are drawing)");
  } catch {
    ok = false;
    note("TIMEOUT: loading cover never went away");
  }
  note(`first view (tiled loading): ${await page.evaluate(() => window.wsFirstView || "not reported")}`);
  await new Promise((r) => setTimeout(r, 6000));
  await page.screenshot({ path: `${out}/1-start.png` });
  note(`screenshot 1-start.png (chunks: ${await page.evaluate(() => window.wsChunks || "?")})`);
  // turn right round (by asking to travel to the same spot facing the other way): the land that was behind
  // (loaded coarse) is filled in as it comes into view, with no holes
  const here = (await page.evaluate(() => window.wsPlayer || "")).split(",").map(Number);
  if (here.length >= 3 && here.every((v) => Number.isFinite(v))) {
    const req = `${Date.now()};${here[0]};${here[1]};${here[2] + Math.PI};0.05;9;0;0`;
    await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), req);
  }
  await new Promise((r) => setTimeout(r, 1500));
  note(`turned round (chunks: ${await page.evaluate(() => window.wsChunks || "?")}; facing ${await page.evaluate(() => (window.wsPlayer || "").split(",")[2])})`);
  await new Promise((r) => setTimeout(r, 1500));
  await page.screenshot({ path: `${out}/1b-turned-round-soon.png` });
  await new Promise((r) => setTimeout(r, 8000));
  await page.screenshot({ path: `${out}/1c-turned-round-later.png` });
  note(`screenshots 1b-turned-round-soon.png, 1c-turned-round-later.png (chunks: ${await page.evaluate(() => window.wsChunks || "?")})`);
  if (here.length >= 3 && here.every((v) => Number.isFinite(v))) {
    const back = `${Date.now()};${here[0]};${here[1]};${here[2]};0.05;9;0;0`;
    await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), back);
  }
  await page.focus("#bevy");
  await page.keyboard.down("KeyW");
  await new Promise((r) => setTimeout(r, 8000));
  await page.keyboard.up("KeyW");
  await new Promise((r) => setTimeout(r, 6000));
  await page.screenshot({ path: `${out}/2-walked.png` });
  note("screenshot 2-walked.png");
  const save = await page.evaluate(() => localStorage.getItem("worldshard-save-v1"));
  note(`save in browser: ${save}`);
  if (!save) note("(no save yet: software rendering is very slow, so little game time has passed)");

  // The spots below were found on the full-size island; the game's world is a quarter that size now (half on
  // 2026-12-08, a quarter on 2026-12-13), so each is moved to the same place on it (and the same share of the
  // height when flying). A spot marked `real: true` is already in the game's own metres (for things that keep
  // their real size, like the farm).
  const S = 0.25;
  const scaled = (v) => (v.real ? v : { ...v, x: v.x * S, z: v.z * S, ...(v.y === undefined ? {} : { y: v.y * S }) });

  // Load a few saved spots to check night lighting, lava glow and the forests.
  const scenes = [
    ["3-everest-from-325km", { x: -621000, z: 324000, yaw: 0.785, pitch: 0.1, hours: 10 }],
    ["3b-everest-from-150km-flying", { fly: true, y: 40000, x: -338000, z: 41000, yaw: 0.785, pitch: 0.12, hours: 15.5 }],
    ["4-st-helens-from-the-north", { x: 279496, z: -64760, yaw: 3.1416, pitch: 0.12, hours: 15 }],
    ["5-south-forest", { x: 0, z: 991680, yaw: 0, pitch: 0.0, hours: 15 }],
    ["6-whole-island", { fly: true, y: 1400000, x: 0, z: 2600000, yaw: 0, pitch: -0.5, hours: 12 }],
    ["7-northeast-desert", { x: 976000, z: -563500, yaw: 1.047, pitch: 0.02, hours: 11 }],
    ["8-north-highlands", { x: 0, z: -1127000, yaw: 3.27, pitch: 0.04, hours: 9 }],
    ["9-southwest-plains", { x: -1100000, z: 300000, yaw: 1.3, pitch: 0.03, hours: 17 }],
    ["10-everest-evening-shadow", { x: 393776, z: -171304, yaw: 4.712, pitch: 0.1, hours: 17.5 }],
    ["14-cloudwall-at-dawn", { fly: true, y: 2000, x: 1500000, z: 0, yaw: 1.5708, pitch: 0.06, hours: 6.6 }],
    ["15-clouds-overhead", { x: -905738, z: 522928, yaw: 1.05, pitch: 0.55, hours: 13 }],
    ["16-night-sky", { x: -905738, z: 522928, yaw: 2.5, pitch: 0.5, hours: 23 }],
    ["17-range-from-the-west", { x: -900000, z: -150000, yaw: 1.5708, pitch: 0.12, hours: 10 }],
    // the Great Canyon, its bridge city and natural sea wall; rivers, shores and lava
    ["18-bridge-city-street", { x: 1099230, z: -11387, y: 1180, yaw: 2.958, pitch: 0.02, hours: 10 }],
    ["19-bridge-from-the-rim", { fly: true, y: 1700, x: 1111471, z: -22148, yaw: -2.35, pitch: -0.06, hours: 16 }],
    ["20-canyon-floor-looking-up", { fly: true, y: -44200, x: 1040148, z: -1216, yaw: 1.419, pitch: 0.5, hours: 12 }],
    ["21-river-valley", { fly: true, y: 140, x: -1058754, z: 33900, yaw: -1.79, pitch: -0.12, hours: 11 }],
    ["22-northeast-cliffs-and-sea-stacks", { fly: true, y: 250, x: 901755, z: -1339053, yaw: -2.384, pitch: 0.0, hours: 15 }],
    ["23-southwest-beach-surf", { x: -1218486, z: 1022431, yaw: -2.269, pitch: -0.08, hours: 16 }],
    ["24-lava-from-st-helens", { fly: true, y: 4600, x: 431571, z: -109229, yaw: -2.585, pitch: -0.02, hours: 19 }],
    ["25-sea-wall-from-the-sea", { fly: true, y: 6000, x: 1735574, z: 9051, yaw: -1.758, pitch: -0.1, hours: 9 }],
  ];
  for (const [name, p] of scenes) {
    const data = JSON.stringify({ game: "WorldShard", v: 4, day: 2, visited: [], playSec: 0, savedAt: 0, ...scaled(p) });
    // a scene change is not a crash: clear the start-up flag so the page
    // doesn't drop to lite quality
    await page.evaluate((d) => { localStorage.setItem("worldshard-save-v1", d); sessionStorage.removeItem("worldshard-booting"); }, data);
    await page.reload({ waitUntil: "load" });
    try {
      await page.waitForFunction(() => !document.getElementById("loading"), { timeout: 120000, polling: 500 });
    } catch {
      ok = false;
      note(`TIMEOUT loading ${name}`);
    }
    await new Promise((r) => setTimeout(r, 8000));
    await page.screenshot({ path: `${out}/${name}.png` });
    note(`screenshot ${name}.png`);
  }
  // reloading isn't a crash, and the last session's log is kept
  {
    const c = await page.evaluate(() => ({ crashed: window.wsDebug.prevCrashed, kept: (window.wsDebug.prev?.lines || []).length, errors: window.wsDebug.errors }));
    note(`problem log after reloads: last session's log kept (${c.kept} lines), crash flagged: ${c.crashed}, errors this session: ${c.errors}`);
    if (!c.kept || c.crashed) ok = false;
  }

  // the map (zoomed out to the Cloudwall and in on the Bridge City), fast
  // travel to a place, and the settings sliders
  try {
    await page.waitForFunction(() => !!window.wsPlaces && !!window.wsMapInfo, { timeout: 300000, polling: 500 });
    await page.evaluate(() => { window.wsMapWant = "waiting"; });
    await page.click("#map-btn");
    const t11 = Date.now();
    await new Promise((r) => setTimeout(r, 1500));
    // (the island as it first opens, once its tiles are drawn)
    await page.waitForFunction(() => !(window.wsMapWant || "").length, { timeout: 180000, polling: 500 })
      .catch(() => note(`11-map: tiles still coming after ${Math.round((Date.now() - t11) / 1000)} s`));
    await page.screenshot({ path: `${out}/11-map.png` });
    note(`screenshot 11-map.png (${await page.evaluate(() => window.wsMapView)}, ${Math.round((Date.now() - t11) / 1000)} s)`);
    // zoomed: the whole world out to the Cloudwall, then close on the Bridge City (2.5 km across), each once its
    // tiles are drawn (the view's fifth number counts the tiles the page has)
    const mapShot = async (name, x, z, across) => {
      // (the list left over from the last view may already be empty: mark it, so the wait below only ends once the
      // page has redrawn at the new view and has every tile it asks for)
      await page.evaluate((a) => { window.wsMapWant = "waiting"; window.wsMapGoto(a.x, a.z, a.across); }, { x, z, across });
      const t0 = Date.now();
      await new Promise((r) => setTimeout(r, 1500));
      await page.waitForFunction(() => !(window.wsMapWant || "").length, { timeout: 240000, polling: 500 })
        .catch(() => note(`${name}: tiles still coming after ${Math.round((Date.now() - t0) / 1000)} s`));
      await new Promise((r) => setTimeout(r, 1000));
      await page.screenshot({ path: `${out}/${name}.png` });
      note(`screenshot ${name}.png (${await page.evaluate(() => window.wsMapView)}, ${Math.round((Date.now() - t0) / 1000)} s)`);
    };
    const bridgeAt = await page.evaluate(() => JSON.parse(window.wsPlaces).places.find((q) => q.name === "The Bridge City"));
    await mapShot("11b-map-whole-world", 0, 0, 12000000);
    if (bridgeAt) await mapShot("11c-map-bridge-city", bridgeAt.x, bridgeAt.z, 2500);
    await page.click("#map-all");
    const target = await page.evaluate(() => {
      const p = JSON.parse(window.wsPlaces).places.find((q) => q.name === "Northeast");
      [...document.querySelectorAll("#map-places .place")].find((b) => b.textContent.startsWith("Northeast")).click();
      return p;
    });
    await page.waitForFunction((t) => {
      const me = (window.wsPlayer || "").split(",").map(Number);
      return Math.hypot(me[0] - t.x, me[1] - t.z) < 2000;
    }, { timeout: 180000, polling: 250 }, target);
    note(`travelled to the Northeast (${target.x}, ${target.z})`);
    await new Promise((r) => setTimeout(r, 12000));
    await page.screenshot({ path: `${out}/12-after-travel-northeast.png` });
    note("screenshot 12-after-travel-northeast.png");
    await page.click("#settings-btn");
    await new Promise((r) => setTimeout(r, 800));
    await page.screenshot({ path: `${out}/13-settings.png` });
    const before = await page.evaluate(() => JSON.parse(window.wsSettings).view);
    await page.evaluate(() => {
      const el = document.getElementById("s-view");
      el.value = 3000;
      el.dispatchEvent(new Event("input"));
    });
    // (software rendering can take several seconds a frame here)
    await page.waitForFunction(() => JSON.parse(window.wsSettings).view === 3000, { timeout: 90000, polling: 250 });
    note(`settings: land view distance ${before} km -> 3000 km applied`);
    // put it back, and close the panels
    await page.evaluate((v) => {
      const el = document.getElementById("s-view");
      el.value = v;
      el.dispatchEvent(new Event("input"));
      document.getElementById("settings-panel").hidden = true;
      document.getElementById("map-panel").hidden = true;
    }, before);
  } catch (e) {
    ok = false;
    note(`map/travel/settings: ${e.message}`);
  }

  // more views without reloading the page: jump there with the travel
  // request (which can also set the view), as fast travel does. These also
  // check that each region's models load as you arrive and are let go
  // after you leave.
  const jumps = [
    ["26-st-helens-ash-fields", { x: 345496, z: 47240, fly: 1, y: 17100, yaw: -2.498, pitch: 0.12, hours: 15 }],
    ["27-northeast-badlands", { x: 927386, z: -557230, yaw: 2.4, pitch: 0.0, hours: 17 }],
    ["28-oasis", { x: 1182661, z: -251187, yaw: -1.571, pitch: -0.08, hours: 11 }, ["Northeast"], ["Southwest", "Northwest"]],
    ["29-south-stream", { x: 21247, z: 951890, fly: 1, y: 808, yaw: -3.022, pitch: -0.15, hours: 13 }],
    ["30-south-clearing", { x: -126106, z: 897290, yaw: 0.0, pitch: 0.0, hours: 14 }],
    // the Southwest's landforms (src/worldgen/features.rs): the waterfall off the scarp from the bench below, the
    // Flower Basin's lake and meadow, the standing stones below the Three Sisters; and the Windcut Arch
    ["30b-plateau-fall", { x: -905527, z: 523845, yaw: 1.047, pitch: 0.22, hours: 11 }, ["Southwest"]],
    ["30c-flower-basin", { x: -1234444, z: 550251, fly: 1, y: 128, yaw: -1.399, pitch: -0.08, hours: 10 }, ["Southwest"]],
    ["30d-standing-stones", { x: -867284, z: 590228, yaw: -0.938, pitch: -0.02, hours: 16 }, ["Southwest"]],
    ["30e-windcut-arch", { x: 1096739, z: -761521, fly: 1, y: 2138, yaw: 0.663, pitch: 0.05, hours: 15 }],
    ["31-southwest-lake", { x: -1077707, z: 369851, yaw: 1.571, pitch: -0.08, hours: 16 }, ["Southwest"], ["Northeast"]],
    ["32-southeast-valley-fields", { x: 643759, z: 493973, fly: 1, y: 200, yaw: 1.941, pitch: -0.15, hours: 10 }],
    // the medieval farm in the Southeast fields (src/models/farm.rs), from the track and from above
    // (the farm keeps its real size, so its views are in the game's own metres: 52 m south of the farmhouse, 10 m up,
    // and 40 m south, 48 m up)
    ["32b-southeast-farm", { real: true, x: 204968, z: 118287, fly: 1, y: 23.5, yaw: -0.1, pitch: -0.1, hours: 10 }, ["Southeast"]],
    ["32c-southeast-farm-from-above", { real: true, x: 204978, z: 118275, fly: 1, y: 61.5, yaw: -0.2, pitch: -0.75, hours: 11 }, ["Southeast"]],
    ["33-terrace-lakes-falls", { x: -534510, z: -731526, fly: 1, y: 177, yaw: 0.896, pitch: 0.05, hours: 12 }],
    ["34-terrace-lakes-from-the-top", { x: -534261, z: -731815, yaw: -2.246, pitch: -0.3, hours: 12 }],
    ["35-ruined-outpost", { x: 1101138, z: 3721, yaw: 3.13, pitch: 0.02, hours: 17 }, ["Bridge City"]],
    ["36-the-needles", { x: 279997, z: 1428115, yaw: -1.571, pitch: 0.12, hours: 18 }],
    ["37-north-pass", { x: 395148, z: -698385, fly: 1, y: 4630, yaw: 0.515, pitch: -0.12, hours: 11 }],
    ["38-headland-cliffs", { x: -575013, z: 1595389, fly: 1, y: 90, yaw: 0.75, pitch: 0.0, hours: 16 }],
    ["39-tableland-escarpment", { x: -572326, z: 806442, yaw: 1.571, pitch: 0.06, hours: 15 }],
    // the islands out in the Rim Sea (src/worldgen/isles.rs), from just off their shore on the side facing the main island
    ["40a-isle-frostholm", { real: true, x: -23993, z: -687081, fly: 1, y: 150, yaw: -0.035, pitch: 0.03, hours: 11 }],
    ["40b-isle-ember-isle", { real: true, x: 488370, z: -305167, fly: 1, y: 200, yaw: 1.012, pitch: 0.03, hours: 11 }],
    ["40c-isle-hammerfall", { real: true, x: 604159, z: 196303, fly: 1, y: 120, yaw: 1.885, pitch: 0.03, hours: 11 }],
    ["40d-isle-sunreef", { real: true, x: -122270, z: 693428, fly: 1, y: 50, yaw: -2.967, pitch: 0.03, hours: 11 }],
    ["40e-isle-mistwood", { real: true, x: -550163, z: -385228, fly: 1, y: 150, yaw: -0.96, pitch: 0.03, hours: 11 }],
  ];
  for (const [name, v0, mustHave, mustNot] of jumps) {
    const v = scaled(v0);
    try {
      const req = `${Date.now()};${v.x};${v.z};${v.yaw};${v.pitch};${v.hours};${v.fly ? 1 : 0};${v.y ?? 0}`;
      await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), req);
      await page.waitForFunction((x, z) => {
        const p = (window.wsPlayer || "").split(",").map(Number);
        return Math.abs(p[0] - x) < 60 && Math.abs(p[1] - z) < 60;
      }, { timeout: 180000, polling: 500 }, v.x, v.z);
      await new Promise((r) => setTimeout(r, 14000));
      let plants = "";
      if (name.includes("farm")) {
        // the farm is a lot of new models at once: wait till every near cell is in and a few frames have been drawn
        // since (wsPlants: "near cells in/wanted, frames")
        const t0 = Date.now();
        const f0 = await page.evaluate(() => Number((window.wsPlants || "0/0 0").split(" ")[1]));
        await page.waitForFunction((f0) => {
          const [cells, f] = (window.wsPlants || "0/1 0").split(" ");
          const [a, b] = cells.split("/").map(Number);
          return a === b && Number(f) >= f0 + 3;
        }, { timeout: 300000, polling: 1000 }, f0).catch(() => note(`${name}: plants still coming after ${Math.round((Date.now() - t0) / 1000)} s`));
        plants = `, plants ${await page.evaluate(() => window.wsPlants || "")} after ${Math.round((Date.now() - t0) / 1000)} s more`;
        // and every terrain chunk built, with none of the old ones left (wsChunks: "have/want built, n in view,
        // kept"). After a long jump the coarse land from the last place stays up until all the land replacing it
        // is built; it covers the farm's levelled ground (the first farm pictures showed only that).
        const t1 = Date.now();
        await page.waitForFunction(() => {
          const m = /^(\d+)\/(\d+) built, \d+ in view, (\d+) kept/.exec(window.wsChunks || "");
          return m && m[1] === m[2] && m[3] === m[2];
        }, { timeout: 900000, polling: 2000 }).catch(() => note(`${name}: terrain still coming after ${Math.round((Date.now() - t1) / 1000)} s`));
        plants += `, terrain ${await page.evaluate(() => window.wsChunks || "")} after ${Math.round((Date.now() - t1) / 1000)} s more`;
      }
      await page.screenshot({ path: `${out}/${name}.png` });
      const loaded = await page.evaluate(() => window.wsLoaded || "");
      note(`screenshot ${name}.png (models loaded: ${loaded}${plants})`);
      const have = loaded.split(",");
      for (const want of mustHave || []) {
        if (!have.includes(want)) { ok = false; note(`PROBLEM: ${want} models not loaded at ${name}`); }
      }
      for (const gone of mustNot || []) {
        if (have.includes(gone)) { ok = false; note(`PROBLEM: ${gone} models still loaded at ${name}`); }
      }
    } catch (e) {
      ok = false;
      note(`${name}: ${e.message}`);
    }
  }

  // breaking a tree with the voxel engine: back in the South's dark forest, the game faces the nearest tree
  // and strikes its trunk until it falls (the page key "worldshard-break-test" asks for it)
  try {
    // (1.2 km south of the South clearing on the full-size map: on the smaller island the clearing has only one
    // tree near, and the gathering test needs another)
    const v = scaled({ x: -126106, z: 898490, yaw: 0.0, pitch: 0.0, hours: 13 });
    const req = `${Date.now()};${v.x};${v.z};${v.yaw};${v.pitch};${v.hours};0;0`;
    await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), req);
    await page.waitForFunction((x, z) => {
      const p = (window.wsPlayer || "").split(",").map(Number);
      return Math.abs(p[0] - x) < 60 && Math.abs(p[1] - z) < 60;
    }, { timeout: 180000, polling: 500 }, v.x, v.z);
    await new Promise((r) => setTimeout(r, 14000));
    await page.evaluate(() => { window.wsBreak = ""; localStorage.setItem("worldshard-break-test", String(Date.now())); });
    await page.waitForFunction(() => !!window.wsBreak, { timeout: 180000, polling: 500 });
    const rep = JSON.parse(await page.evaluate(() => window.wsBreak));
    await new Promise((r) => setTimeout(r, 1200));
    await page.screenshot({ path: `${out}/39b-break-a-tree.png` });
    await new Promise((r) => setTimeout(r, 5000));
    await page.screenshot({ path: `${out}/39c-the-tree-fell.png` });
    const good = rep.tree && rep.hit && rep.fell > 0;
    if (!good) ok = false;
    note(`break a tree: ${good ? "ok" : "PROBLEM"} ${JSON.stringify(rep)}; screenshots 39b-break-a-tree.png, 39c-the-tree-fell.png`);
  } catch (e) {
    ok = false;
    note(`break a tree: ${e.message}`);
  }

  // digging: the game digs four times at a spot 3 m ahead (the page key "worldshard-dig-test")
  try {
    await page.evaluate(() => { window.wsDig = ""; localStorage.setItem("worldshard-dig-test", String(Date.now())); });
    await page.waitForFunction(() => !!window.wsDig, { timeout: 120000, polling: 500 });
    const rep = JSON.parse(await page.evaluate(() => window.wsDig));
    await new Promise((r) => setTimeout(r, 3000));
    await page.screenshot({ path: `${out}/39d-a-dug-hole.png` });
    const good = rep.dug === 4 && rep.depth > 0.5;
    if (!good) ok = false;
    note(`dig a hole: ${good ? "ok" : "PROBLEM"} ${JSON.stringify(rep)}; screenshot 39d-a-dug-hole.png`);
  } catch (e) {
    ok = false;
    note(`dig a hole: ${e.message}`);
  }

  // gathering: with the shovel, the game digs out the foot of the nearest standing tree so it topples, then
  // walks along it, picking up the pieces (the page key "worldshard-gather-test")
  try {
    await page.evaluate(() => { window.wsGather = ""; localStorage.setItem("worldshard-gather-test", String(Date.now())); });
    await new Promise((r) => setTimeout(r, 7000));
    await page.screenshot({ path: `${out}/39g-a-tree-toppling.png` });
    await page.waitForFunction(() => !!window.wsGather, { timeout: 240000, polling: 1000 });
    const rep = JSON.parse(await page.evaluate(() => window.wsGather));
    await page.screenshot({ path: `${out}/39h-gathered.png` });
    const good = rep.tree && rep.toppled && rep.wood > 0;
    if (!good) ok = false;
    note(`gather: ${good ? "ok" : "PROBLEM"} ${JSON.stringify(rep)}; screenshots 39g-a-tree-toppling.png, 39h-gathered.png`);
  } catch (e) {
    ok = false;
    note(`gather: ${e.message}`);
  }

  // water (the voxel engine's): on a Southwest beach ten metres from the sea, the waves come in; then the game
  // digs a trench from the player's feet to the sea (the page key "worldshard-water-test") and the sea runs in
  try {
    // (at a quarter size the beach is narrower: the spot is set in game metres, 14 m up the beach from the sea)
    const v = scaled({ real: true, x: -304617, z: 255613, yaw: 3.927, pitch: -0.2, hours: 11 });
    const req = `${Date.now()};${v.x};${v.z};${v.yaw};${v.pitch};${v.hours};0;0`;
    await page.evaluate((r) => localStorage.setItem("worldshard-travel", r), req);
    await page.waitForFunction((x, z) => {
      const p = (window.wsPlayer || "").split(",").map(Number);
      return Math.abs(p[0] - x) < 60 && Math.abs(p[1] - z) < 60;
    }, { timeout: 180000, polling: 500 }, v.x, v.z);
    await new Promise((r) => setTimeout(r, 14000));
    await page.screenshot({ path: `${out}/39e-the-sea-and-waves.png` });
    await page.evaluate(() => { window.wsWater = ""; localStorage.setItem("worldshard-water-test", String(Date.now())); });
    await page.waitForFunction(() => !!window.wsWater, { timeout: 300000, polling: 1000 });
    const rep = JSON.parse(await page.evaluate(() => window.wsWater));
    await page.screenshot({ path: `${out}/39f-a-trench-to-the-sea.png` });
    const good = rep.water && rep.wet >= 2 && rep.waves;
    if (!good) ok = false;
    note(`water: ${good ? "ok" : "PROBLEM"} ${JSON.stringify(rep)}; screenshots 39e-the-sea-and-waves.png, 39f-a-trench-to-the-sea.png`);
  } catch (e) {
    ok = false;
    note(`water: ${e.message}`);
  }

  // the map again at the end, with the tiles gathered over the run
  try {
    await page.waitForFunction(() => !!window.wsMapInfo, { timeout: 120000, polling: 1000 });
    await page.evaluate(() => { for (const p of document.querySelectorAll(".panel")) p.hidden = true; });
    await page.click("#map-btn");
    await new Promise((r) => setTimeout(r, 2000));
    await page.screenshot({ path: `${out}/40-map-picture.png` });
    note(`screenshot 40-map-picture.png (${await page.evaluate(() => window.wsMapView)})`);
  } catch (e) {
    note(`map at the end: ${e.message}`);
  }

  // the WebGPU build, where this Chrome has WebGPU (it often doesn't with
  // software rendering): does it start and draw?
  try {
    const gp = await browser.newPage();
    gp.on("console", (m) => { if (m.type() === "error") note(`webgpu console.error: ${m.text().slice(0, 300)}`); });
    gp.on("pageerror", (e) => note(`webgpu pageerror: ${e.message}`));
    await gp.setViewport({ width: 1280, height: 720 });
    await gp.goto(urlGpu, { waitUntil: "load" });
    const has = await gp.evaluate(async () => !!navigator.gpu && !!(await navigator.gpu.requestAdapter().catch(() => null)));
    if (!has) {
      note("WebGPU: not available in this Chrome; skipped");
    } else {
      await gp.waitForFunction(() => !document.getElementById("loading"), { timeout: 300000, polling: 1000 });
      await new Promise((r) => setTimeout(r, 8000));
      await gp.screenshot({ path: `${out}/41-webgpu.png` });
      note(`WebGPU: started and drew the world (game using ${await gp.evaluate(() => window.wsGraphics)}); screenshot 41-webgpu.png`);
    }
    await gp.close();
  } catch (e) {
    note(`WebGPU: did not start (${e.message})`);
  }

} catch (e) {
  ok = false;
  note(`ERROR: ${e.stack || e}`);
} finally {
  fs.writeFileSync(`${out}/smoke.log`, log.join("\n") + `\nresult: ${ok ? "ok" : "PROBLEM"}\n`);
  await browser.close();
}

// The demo page: the combined renderer (technique `forest`) on one of the three benchmark
// forests, with a fly camera. The benchmark page (bench.html on the site, index.html under
// tools/serve.py) is the one that measures; this one only shows.
//
//   ?scene=1m|4m|16m   skip the choice and load this forest
//   ?station=N         start at benchmark view N (1 to 6)
//   ?pack=temperate8

import init, { Harness, take_errors, unbrotli } from "./pkg/si_web_harness.js";
import { PackFiles } from "./loader.js";

const q = new URLSearchParams(location.search);
const packName = q.get("pack") ?? "temperate8";
const files = new PackFiles(`packs/${packName}/`, unbrotli);
const TECHNIQUE = "forest";
const START_STATION = 3; // `ridge`: the forest falling away below a hillside

const $ = (id) => document.getElementById(id);
const canvas = $("view");
const body = $("body");
const fmt = (n) => Math.round(n).toLocaleString("en-US");
const mb = (b) => (b >= 1e9 ? `${(b / 1e9).toFixed(2)} GB` : `${Math.round(b / 1e6)} MB`);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

let running = false;
function fail(e, hint = "") {
  console.error(e);
  const text = String(e?.message ?? e);
  $("card").style.display = "block";
  body.innerHTML = `<p class="bad">Something went wrong.</p><p class="note" style="white-space: pre-wrap">${esc(text)}</p>${hint}` +
    `<p class="note">${running ? "A smaller forest may fit: " : ""}<a href="?">start again</a>. Tested only in Edge on Windows with an RTX 5080.</p>`;
}
addEventListener("error", (e) => fail(e.error ?? e.message));
addEventListener("unhandledrejection", (e) => fail(e.reason));

// ------------------------------------------------------------------------------ what can run

// The largest buffer each forest needs: its plant records, 24 bytes a plant (the march and the
// shadow trace bind them whole). The 16 million tree forest needs 386 MB in one binding, which
// many devices refuse (WebGPU's default is 128 MiB; this device's limit is read below).
const needBytes = (scene) => scene.plants * 24;

async function checkDevice() {
  if (!("gpu" in navigator)) return { error: "This browser has no WebGPU." };
  let adapter = null;
  try {
    adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  } catch (e) {
    return { error: `WebGPU is there but gave no graphics adapter (${e}).` };
  }
  if (!adapter) return { error: "WebGPU is there but gave no graphics adapter: it may be turned off, or this GPU is on the browser's block list." };
  if (!adapter.features.has("texture-compression-bc")) {
    return { error: "This GPU has no BC texture compression in WebGPU. The trees' impostor atlases are BC3 and BC5 blocks, as the desktop engine bakes them, so it cannot draw them (phones and some tablets: see the README)." };
  }
  const L = adapter.limits;
  return { limit: Math.min(L.maxStorageBufferBindingSize, L.maxBufferSize), adapter };
}

const COMMON = (pack) => ["plants.bin", ...pack.variants.map((v) => v.atlas), pack.terrain.file];

function startCard(pack, device) {
  const meshes = files.meshFiles(pack);
  const common = files.wireBytes([...COMMON(pack), ...meshes]);
  const rows = pack.scenes.map((s) => {
    const need = needBytes(s);
    const fits = need <= device.limit;
    const wire = common == null ? null : common + files.wireBytes([s.file]);
    return { s, fits, need, wire };
  });
  // the default: the 4 million tree forest (the benchmark's first bar) if this device can take it,
  // else the largest that fits. 16 million is there to choose when the device can take it.
  const fitting = rows.filter((r) => r.fits);
  const def = rows.find((r) => r.s.name === "4m" && r.fits) ?? fitting[fitting.length - 1];
  const asked = rows.find((r) => r.s.name === q.get("scene") && r.fits);
  if (asked) return load(pack, asked.s);
  if (!def) {
    body.innerHTML = `<p class="bad">This device's largest WebGPU buffer is ${mb(device.limit)}; even the smallest forest needs ${mb(rows[0].need)}.</p>`;
    return;
  }
  const about = { "1m": "a 7 km wide forest", "4m": "15 km wide: the benchmark's main forest", "16m": "30 km wide: the stretch goal" };
  body.innerHTML = `
    <p>The forest of the <a href="https://github.com/SamG-Coder/SmartImposter">SmartImposter</a> desktop engine, a hardware
    ray-traced renderer, redrawn in WebGPU without ray tracing: real meshes near you, a depth march through baked
    impostors in the middle distance, compute-rasterised points far away, and every tree's sun shadow traced through a grid.</p>
    <div class="choices">${rows.map((r) => `
      <label class="choice ${r.fits ? "" : "off"}">
        <input type="radio" name="scene" value="${r.s.name}" ${r.s === def.s ? "checked" : ""} ${r.fits ? "" : "disabled"}>
        <span><b>${fmt(r.s.trees)} trees</b> <span class="note">${about[r.s.name] ?? ""}</span></span>
        <span class="size">${r.wire == null ? "" : mb(r.wire)}</span>
        <span class="why">${r.fits ? (r.s.name === "16m" ? "<span class='warn'>Needs a large GPU: about 2.7 GB of graphics memory. Just holds 60 fps on an RTX 5080.</span>" : r.s.name === "4m" ? "About 2 GB of graphics memory. 84 fps or more on an RTX 5080." : "About 1.8 GB of graphics memory.") :
          `Not on this device: it needs one ${mb(r.need)} buffer and this device allows ${mb(device.limit)}.`}</span>
      </label>`).join("")}
    </div>
    <p><button class="go" id="go">Load the forest</button></p>
    <p class="note">The size is the download: the pack's own files, compressed losslessly. It is decoded in the page, so give it a
    minute on a slow link. Tested only in Edge on Windows with an RTX 5080; other browsers and GPUs may differ or fail.
    The <a href="bench.html?scene=4m&technique=forest">benchmark page</a> is the one that measures.</p>`;
  $("go").onclick = () => {
    const name = document.querySelector("input[name=scene]:checked")?.value;
    load(pack, pack.scenes.find((s) => s.name === name));
  };
}

// ------------------------------------------------------------------------------------ loading

function showProgress(title) {
  body.innerHTML = `<p><b>${esc(title)}</b></p><div class="progress"><div id="pbar"></div></div><p class="note" id="ptext">starting...</p>`;
}

async function load(pack, scene) {
  running = true;
  const meshes = files.meshFiles(pack);
  showProgress(`Loading ${fmt(scene.trees)} trees`);
  const setText = (t) => { $("ptext").textContent = t; };
  files.plan([...COMMON(pack), ...meshes, scene.file]);
  files.onProgress = (done, total, what) => {
    $("pbar").style.width = `${(100 * done / Math.max(total, 1)).toFixed(1)}%`;
    setText(`${what}: ${mb(done)} of ${mb(total)}`);
  };
  [canvas.width, canvas.height] = pack.camera.resolution;
  const h = await Harness.create(canvas, pack.camera.fov_y_deg);
  const L = pack.light;
  h.set_light(L.sun_azimuth_deg, L.sun_elevation_deg, L.sun_intensity, L.exposure, L.haze);
  h.load_plants(await files.file("plants.bin", "plants"), TECHNIQUE);
  for (let i = 0; i < pack.variants.length; i++) {
    h.load_atlas(i, await files.file(pack.variants[i].atlas, `impostor atlas ${i + 1} of ${pack.variants.length}`));
  }
  h.load_terrain(await files.file(pack.terrain.file, "terrain"));
  // the meshes first: fetch_sync takes them from here while the technique starts
  await files.preload(meshes, (n) => (n.startsWith("near_") ? "near meshes" : "mesh materials"));
  h.load_scene(await files.file(scene.file, `the forest's ${fmt(scene.plants)} plants`));
  $("pbar").style.width = "100%";
  setText("building the shadow grid, the march's cells and the far field (a few seconds)...");
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  h.start(TECHNIQUE);
  const e = take_errors();
  if (e) throw new Error(`WebGPU: ${e}`);
  $("card").style.display = "none";
  fly(h, pack, scene);
}

// ------------------------------------------------------------------------------------- flying

function fly(h, pack, scene) {
  const stations = pack.stations;
  const start = Math.max(1, Math.min(stations.length, Number(q.get("station") ?? START_STATION)));
  let cam = [...stations[start - 1].cam];
  let playing = -1;
  const keys = new Set();
  const help = $("help"), hud = $("hud"), bar = $("bar");
  help.style.display = hud.style.display = "block";
  bar.style.display = "flex";

  const buttons = stations.map((s, i) => {
    const b = document.createElement("button");
    b.textContent = `${i + 1} ${s.name}`;
    b.title = `benchmark view ${i + 1}: ${s.name}`;
    b.onclick = () => { cam = [...s.cam]; playing = -1; mark(); };
    bar.append(b);
    return b;
  });
  const pathBtn = document.createElement("button");
  pathBtn.textContent = "P fly the path";
  pathBtn.onclick = () => { playing = playing < 0 ? 0 : -1; mark(); };
  const helpBtn = document.createElement("button");
  helpBtn.textContent = "H help";
  helpBtn.onclick = () => { help.style.display = help.style.display === "none" ? "block" : "none"; };
  bar.append(pathBtn, helpBtn);
  const at = () => stations.findIndex((s) => s.cam.every((v, k) => v === cam[k]));
  const mark = () => {
    const i = at();
    buttons.forEach((b, k) => b.classList.toggle("on", k === i && playing < 0));
    pathBtn.classList.toggle("on", playing >= 0);
  };
  mark();

  addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    keys.add(e.code);
    const k = Number(e.key);
    if (k >= 1 && k <= stations.length) { cam = [...stations[k - 1].cam]; playing = -1; mark(); }
    if (e.code === "KeyP") { playing = playing < 0 ? 0 : -1; mark(); }
    if (e.code === "KeyH") helpBtn.onclick();
  });
  addEventListener("keyup", (e) => keys.delete(e.code));
  addEventListener("blur", () => keys.clear());
  canvas.addEventListener("pointerdown", (e) => canvas.setPointerCapture(e.pointerId));
  canvas.addEventListener("pointermove", (e) => {
    if (!(e.buttons & 1)) return;
    if (playing >= 0) { playing = -1; }
    cam[3] = (cam[3] + e.movementX * 0.15 + 360) % 360;
    cam[4] = Math.max(-89, Math.min(89, cam[4] - e.movementY * 0.15));
    mark();
  });

  const title = `<b>${fmt(scene.trees)} trees</b> (${fmt(scene.plants)} plants)  ${canvas.width}x${canvas.height}`;
  let last = performance.now();
  let acc = { n: 0, dt: 0, gpu: 0, gpuN: 0, t: last };
  let shown = "";
  const loop = (now) => {
    const dt = Math.min((now - last) / 1000, 0.1);
    last = now;
    if (playing >= 0) {
      cam = [...pack.path[playing]];
      playing = (playing + 1) % pack.path.length;
    } else {
      const [yaw, pitch] = [cam[3] * Math.PI / 180, cam[4] * Math.PI / 180];
      const fwd = [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), -Math.cos(yaw) * Math.cos(pitch)];
      const right = [Math.cos(yaw), 0, Math.sin(yaw)];
      const speed = (keys.has("ShiftLeft") || keys.has("ShiftRight") ? 400 : 30) * dt;
      const move = (v, s) => { cam[0] += v[0] * s; cam[1] += v[1] * s; cam[2] += v[2] * s; };
      const before = cam.join();
      if (keys.has("KeyW")) move(fwd, speed);
      if (keys.has("KeyS")) move(fwd, -speed);
      if (keys.has("KeyD")) move(right, speed);
      if (keys.has("KeyA")) move(right, -speed);
      if (keys.has("KeyE")) cam[1] += speed;
      if (keys.has("KeyQ")) cam[1] -= speed;
      cam[1] = Math.max(cam[1], h.surface_at(cam[0], cam[2]) + 0.5);
      if (cam.join() !== before) mark();
    }
    h.frame(cam[0], cam[1], cam[2], cam[3], cam[4]);
    const e = take_errors();
    if (e) return fail(new Error(`WebGPU: ${e}`), "<p class='note'>If it ran out of memory, a smaller forest may fit.</p>");
    const names = JSON.parse(h.gpu_span_names());
    const flat = h.take_gpu_samples();
    for (let i = 0; i + 2 + names.length <= flat.length; i += 2 + names.length) { acc.gpu += flat[i + 1]; acc.gpuN++; }
    acc.n++; acc.dt += dt;
    if (now - acc.t > 500) {
      const gpu = acc.gpuN ? `GPU ${(acc.gpu / acc.gpuN).toFixed(1)} ms` : "GPU time n/a in this browser";
      shown = `${(acc.n / acc.dt).toFixed(0)} fps (display-limited)   ${gpu}`;
      acc = { n: 0, dt: 0, gpu: 0, gpuN: 0, t: now };
    }
    const i = at();
    hud.innerHTML = `${title}\n${shown}\n${playing >= 0 ? `camera path, frame ${playing} of ${pack.path.length}` : i >= 0 ? `benchmark view ${i + 1}: ${stations[i].name}` : "flying"}`;
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
}

// -------------------------------------------------------------------------------------- start

async function main() {
  const device = await checkDevice();
  if (device.error) {
    body.innerHTML = `<p class="bad">${esc(device.error)}</p>
      <p>This demo needs WebGPU with BC texture compression: a recent Chrome or Edge on a desktop or laptop
      (Windows, macOS, ChromeOS, or Linux with WebGPU turned on). It was tested only in Edge on Windows with an RTX 5080.</p>
      <p class="note">The <a href="https://github.com/SamG-Coder/SmartImposter-WebGPU">repository</a> has pictures and every measurement.</p>`;
    return;
  }
  await init();
  const pack = await files.open();
  startCard(pack, device);
}

main().catch((e) => fail(e));

// The harness page: loads a pack, starts one technique, then either lets you fly (default) or
// runs the benchmark protocol and posts its results (?bench=1). See HARNESS.md.
//
//   ?pack=temperate8 &scene=1m|4m|16m &technique=baseline
//   &bench=1 &run=<results folder> [&stations=a,b] [&path=0] [&unthrottled=1]
//   &debug=N  a debug view (2 normals, 3 albedo, 4 occlusion, 5 sun visibility, 10 diffuse)
//   &station=N  start the fly camera at station N (1-based)
//   &pathshots=1  after everything timed, fly the camera path once more and save every frame as
//               path/NNNN.png (for a clip; these frames are not timed)
//   &views=x,y,z,yaw,pitch;...  extra cameras, named view1, view2, ...: the benchmark holds and
//               captures them after the stations (select them with &stations=view1,...); the fly
//               camera starts at the first one

import init, { Harness, technique_list, take_errors, unbrotli } from "./pkg/si_web_harness.js";
import { PackFiles } from "./loader.js";

const q = new URLSearchParams(location.search);
const hud = document.getElementById("hud");
const help = document.getElementById("help");
const canvas = document.getElementById("view");
const packName = q.get("pack") ?? "temperate8";
const sceneName = q.get("scene") ?? "1m";
const technique = q.get("technique") ?? "baseline";
const bench = q.get("bench") === "1";
const run = q.get("run") ?? `${technique}_${sceneName}`;
const base = `packs/${packName}/`;
const files = new PackFiles(base, unbrotli);

function fail(e) {
  const text = String(e?.stack ?? e);
  const box = document.getElementById("err");
  box.style.display = "block";
  box.textContent = text;
  console.error(e);
  if (bench) fetch(`/save/${run}/error.txt`, { method: "POST", body: text }).catch(() => {});
}
window.addEventListener("error", (e) => fail(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => fail(e.reason));

async function bytes(file, what) {
  hud.textContent = `loading ${what}...`;
  return await files.file(file, what);
}

const nextFrame = () => new Promise((r) => requestAnimationFrame(r));
// WebGPU reports a bad shader or draw as an uncaptured error, not an exception: stop on it.
function checkGpu() {
  const e = take_errors();
  if (e) throw new Error(`WebGPU error: ${e}`);
}
const fmt = (n) => Math.round(n).toLocaleString("en-US");

function stats(v) {
  if (!v.length) return null;
  const s = [...v].sort((a, b) => a - b);
  const at = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  return { median: at(0.5), mean: v.reduce((a, b) => a + b, 0) / v.length, p95: at(0.95), min: s[0], max: s[s.length - 1], n: v.length };
}

async function main() {
  await init();
  const pack = await files.open();
  (q.get("views") ?? "").split(";").filter(Boolean).forEach((v, i) => {
    const cam = v.split(",").map(Number);
    if (cam.length !== 5 || cam.some((x) => !Number.isFinite(x))) throw new Error(`views: ${v} is not x,y,z,yaw,pitch`);
    pack.stations.push({ name: `view${i + 1}`, view: null, cam });
  });
  const scene = pack.scenes.find((s) => s.name === sceneName);
  if (!scene) throw new Error(`pack ${packName} has no scene ${sceneName} (${pack.scenes.map((s) => s.name).join(", ")})`);
  const names = JSON.parse(technique_list());
  if (!names.some((t) => t.name === technique)) throw new Error(`no technique ${technique} (${names.map((t) => t.name).join(", ")})`);
  [canvas.width, canvas.height] = pack.camera.resolution;
  if (!navigator.gpu) throw new Error("this browser has no WebGPU");

  const h = await Harness.create(canvas, pack.camera.fov_y_deg);
  const L = pack.light;
  h.set_light(L.sun_azimuth_deg, L.sun_elevation_deg, L.sun_intensity, L.exposure, L.haze);
  h.load_plants(await bytes(pack.plants, "plants"), technique);
  for (let i = 0; i < pack.variants.length; i++) h.load_atlas(i, await bytes(pack.variants[i].atlas, `atlas ${i + 1} of ${pack.variants.length}: ${pack.variants[i].name}`));
  h.load_terrain(await bytes(pack.terrain.file, "terrain"));
  h.load_scene(await bytes(scene.file, `scene ${sceneName} (${fmt(scene.plants)} plants)`));
  // (the site's compressed pack only: the files the technique fetches itself while it starts)
  if (technique === "forest" || technique === "near") {
    hud.textContent = "loading meshes...";
    await files.preload(files.meshFiles(pack), (n) => n);
  }
  hud.textContent = "building...";
  await nextFrame();
  h.start(technique);
  h.set_debug(Number(q.get("debug") ?? 0));
  checkGpu();
  const title = `<b>${technique}</b>  scene ${sceneName}: <b>${fmt(scene.trees)} trees</b> (${fmt(scene.plants)} plants)  ${canvas.width}x${canvas.height}`;
  const ctx = { h, pack, scene, title, frame: 0, gpu: new Map(), spanNames: [] };
  if (bench) await runBench(ctx);
  else interactive(ctx);
}

// One frame from a camera [x, y, z, yaw, pitch]; returns { cpu, index }.
function draw(ctx, cam) {
  const cpu = ctx.h.frame(cam[0], cam[1], cam[2], cam[3], cam[4]);
  return { cpu, index: ctx.frame++ };
}

// Pull the GPU times that have come back into ctx.gpu (frame number -> { total, spans }).
function collectGpu(ctx) {
  const names = JSON.parse(ctx.h.gpu_span_names());
  const flat = ctx.h.take_gpu_samples();
  const step = 2 + names.length;
  for (let i = 0; i + step <= flat.length; i += step) {
    const spans = {};
    names.forEach((n, k) => { if (flat[i + 2 + k] >= 0) spans[n] = flat[i + 2 + k]; });
    ctx.gpu.set(flat[i], { total: flat[i + 1], spans });
  }
  for (const n of names) if (!ctx.spanNames.includes(n)) ctx.spanNames.push(n);
}

// ------------------------------------------------------------------------------ interactive

function interactive(ctx) {
  const { h, pack } = ctx;
  const first = q.get("views") ? pack.stations.find((s) => s.name === "view1") : null;
  let cam = [...(first ?? pack.stations[Math.max(0, Math.min(pack.stations.length, Number(q.get("station") ?? 1)) - 1)]).cam];
  const keys = new Set();
  let playing = -1;
  help.innerHTML = `drag: look   W A S D: fly   Q E: down, up   Shift: fast\n1-${pack.stations.length}: stations   P: fly the benchmark path\n` +
    `techniques: ${JSON.parse(technique_list()).map((t) => `<a href="?pack=${packName}&scene=${sceneName}&technique=${t.name}">${t.name}</a>`).join(" ")}\n` +
    `scenes: ${pack.scenes.map((s) => `<a href="?pack=${packName}&scene=${s.name}&technique=${technique}">${s.name}</a>`).join(" ")}`;
  addEventListener("keydown", (e) => {
    keys.add(e.code);
    const k = Number(e.key);
    if (k >= 1 && k <= pack.stations.length) { cam = [...pack.stations[k - 1].cam]; playing = -1; }
    if (e.code === "KeyP") playing = playing < 0 ? 0 : -1;
  });
  addEventListener("keyup", (e) => keys.delete(e.code));
  canvas.addEventListener("pointermove", (e) => {
    if (e.buttons & 1) {
      cam[3] = (cam[3] + e.movementX * 0.15 + 360) % 360;
      cam[4] = Math.max(-89, Math.min(89, cam[4] - e.movementY * 0.15));
    }
  });
  let last = performance.now();
  let acc = { n: 0, cpu: 0, dt: 0, gpu: 0, gpuN: 0, t: last };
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
      const speed = (keys.has("ShiftLeft") ? 400 : 30) * dt;
      const move = (v, s) => { cam[0] += v[0] * s; cam[1] += v[1] * s; cam[2] += v[2] * s; };
      if (keys.has("KeyW")) move(fwd, speed);
      if (keys.has("KeyS")) move(fwd, -speed);
      if (keys.has("KeyD")) move(right, speed);
      if (keys.has("KeyA")) move(right, -speed);
      if (keys.has("KeyE")) cam[1] += speed;
      if (keys.has("KeyQ")) cam[1] -= speed;
      cam[1] = Math.max(cam[1], h.surface_at(cam[0], cam[2]) + 0.5);
    }
    const f = draw(ctx, cam);
    checkGpu();
    collectGpu(ctx);
    for (const g of ctx.gpu.values()) { acc.gpu += g.total; acc.gpuN++; }
    ctx.gpu.clear();
    acc.n++; acc.cpu += f.cpu; acc.dt += dt;
    if (now - acc.t > 500) {
      const gpu = acc.gpuN ? `${(acc.gpu / acc.gpuN).toFixed(2)} ms` : "n/a (no timestamp-query)";
      shown = `${(acc.n / acc.dt).toFixed(0)} fps   GPU ${gpu}   CPU ${(acc.cpu / acc.n).toFixed(2)} ms`;
      acc = { n: 0, cpu: 0, dt: 0, gpu: 0, gpuN: 0, t: now };
    }
    hud.innerHTML = `${ctx.title}\n${shown}\ncamera ${cam.map((v) => v.toFixed(1)).join(", ")}`;
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
}

// -------------------------------------------------------------------------------- benchmark

// Draw `cams` one after another, waiting after each frame until the GPU has finished it, so the
// time from one frame to the next is what the frame took, CPU and GPU together, with nothing
// queued behind it. Returns per frame: cpu ms (inside the harness), that frame time (ms) and the
// harness's frame number (to find its GPU time later).
async function drawAll(ctx, cams, label) {
  const out = { cpu: [], interval: [], index: [] };
  await ctx.h.work_done();
  let prev = performance.now();
  for (let i = 0; i < cams.length; i++) {
    const f = draw(ctx, cams[i]);
    await ctx.h.work_done();
    const t = performance.now();
    out.cpu.push(f.cpu);
    out.index.push(f.index);
    out.interval.push(t - prev);
    prev = t;
    if (i % 20 === 19) {
      checkGpu();
      collectGpu(ctx);
      hud.innerHTML = `${ctx.title}
benchmark: ${label} ${i + 1} / ${cams.length}`;
      // (let the browser show a frame now and then; not part of any frame's time)
      await nextFrame();
      await ctx.h.work_done();
      prev = performance.now();
    }
  }
  checkGpu();
  return out;
}

async function settleGpu(ctx, indices) {
  // the last frames' timestamps come back a few frames later
  for (let k = 0; k < 120 && ctx.h.gpu_timing(); k++) {
    collectGpu(ctx);
    if (ctx.gpu.has(indices[indices.length - 1])) break;
    await new Promise((r) => setTimeout(r, 10));
  }
  collectGpu(ctx);
}

function summarize(ctx, m) {
  const gpu = m.index.map((i) => ctx.gpu.get(i)).filter(Boolean);
  const spans = {};
  for (const n of ctx.spanNames) {
    const v = gpu.map((g) => g.spans[n]).filter((x) => x !== undefined);
    if (v.length) spans[n] = stats(v);
  }
  const interval = stats(m.interval);
  return { frames: m.index.length, gpu_ms: stats(gpu.map((g) => g.total)), gpu_spans_ms: spans, cpu_ms: stats(m.cpu), interval_ms: interval, fps: interval ? 1000 / interval.median : null };
}

async function pngOf(rgba, w, h) {
  const c = new OffscreenCanvas(w, h);
  c.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.length), w, h), 0, 0);
  return await c.convertToBlob({ type: "image/png" });
}

async function save(file, body) {
  const r = await fetch(`/save/${run}/${file}`, { method: "POST", body });
  if (!r.ok) throw new Error(`saving ${file}: HTTP ${r.status}`);
}

async function runBench(ctx) {
  const { h, pack, scene } = ctx;
  const [w, hgt] = pack.camera.resolution;
  const only = (q.get("stations") ?? "").split(",").filter(Boolean);
  const stations = pack.stations.filter((s) => !only.length || only.includes(s.name));
  const warm = Number(q.get("warmup") ?? pack.camera.warmup_frames);
  const held = Number(q.get("frames") ?? pack.camera.station_frames);
  const result = {
    run, date: new Date().toISOString(), technique, pack: packName, scene: sceneName,
    trees: scene.trees, plants: scene.plants, forest_radius: scene.forest_radius,
    resolution: [w, hgt], adapter: JSON.parse(h.adapter_info()), user_agent: navigator.userAgent,
    gpu_timing: h.gpu_timing(), unthrottled: q.get("unthrottled") === "1",
    protocol: { warmup_frames: warm, station_frames: held }, stations: [], path: null,
  };
  // (the first frames compile pipelines and fill caches)
  await drawAll(ctx, Array(20).fill(stations[0]?.cam ?? pack.path[0]), "warming up");
  for (const s of stations) {
    await drawAll(ctx, Array(warm).fill(s.cam), `${s.name}, settling`);
    const m = await drawAll(ctx, Array(held).fill(s.cam), s.name);
    await settleGpu(ctx, m.index);
    // the picture of the last frame drawn, exactly as it was shown
    const px = await h.capture();
    await save(`${s.name}.png`, await pngOf(px, w, hgt));
    result.stations.push({ name: s.name, view: s.view, capture: `${s.name}.png`, ...summarize(ctx, m), stats: JSON.parse(h.stats()) });
  }
  if (q.get("path") !== "0") {
    await drawAll(ctx, Array(warm).fill(pack.path[0]), "path, settling");
    const m = await drawAll(ctx, pack.path, "path");
    await settleGpu(ctx, m.index);
    result.path = { ...summarize(ctx, m), gpu_ms_per_frame: m.index.map((i) => ctx.gpu.get(i)?.total ?? null), interval_ms_per_frame: m.interval, cpu_ms_per_frame: m.cpu };
  }
  const med = (v) => (v.length ? stats(v).median : null);
  const worst = (v) => (v.length ? Math.max(...v) : null);
  const sg = result.stations.map((s) => s.gpu_ms?.median).filter((x) => x != null);
  result.summary = {
    stations_gpu_ms_median: med(sg), stations_gpu_ms_worst: worst(sg),
    stations_fps_median: med(result.stations.map((s) => s.fps).filter(Boolean)),
    stations_fps_worst: result.stations.length ? Math.min(...result.stations.map((s) => s.fps ?? Infinity)) : null,
    path_gpu_ms_median: result.path?.gpu_ms?.median ?? null, path_gpu_ms_p95: result.path?.gpu_ms?.p95 ?? null,
    path_fps: result.path?.fps ?? null,
  };
  result.gpu_span_names = ctx.spanNames;
  if (q.get("pathshots") === "1") {
    await drawAll(ctx, Array(warm).fill(pack.path[0]), "path frames, settling");
    for (let i = 0; i < pack.path.length; i++) {
      draw(ctx, pack.path[i]);
      await h.work_done();
      checkGpu();
      collectGpu(ctx);
      ctx.gpu.clear();
      await save(`path/${String(i).padStart(4, "0")}.png`, await pngOf(await h.capture(), w, hgt));
      if (i % 20 === 19) hud.innerHTML = `${ctx.title}
saving the path's frames: ${i + 1} / ${pack.path.length}`;
    }
  }
  await save("results.json", JSON.stringify(result, null, 1));
  await save("done.txt", "done");
  const S = result.summary;
  hud.innerHTML = `${ctx.title}\nbenchmark done: stations GPU ${S.stations_gpu_ms_median?.toFixed(2)} ms (worst ${S.stations_gpu_ms_worst?.toFixed(2)}), path GPU ${S.path_gpu_ms_median?.toFixed(2)} ms, ${S.path_fps?.toFixed(0)} fps`;
}

main().catch(fail);

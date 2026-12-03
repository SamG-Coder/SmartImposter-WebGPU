// The splats study page: one pack load, then a list of experiments, each a setting of the
// `splats` technique (globalThis.splatCfg, ts_splats.rs Config) at a camera, held still for
// `warm` + `frames` frames: GPU time per pass over the last `frames`, and a capture of the last
// (the running mean of all of them, or a single frame with `acc:0`). Run by
// web/splat-study/run.py, which takes the GPU lock:
//
//   splats.html?pack=temperate8&scene=4m&plan=<file in www/splat-plans>&run=<results folder>
//
// A plan: { "camera": "<station>" | [x, y, z, yaw, pitch], "warm": 8, "frames": 64,
//           "debug": 0, "base": "<settings every item gets>", "items": [{ "name", "so",
//           "camera"?, "frames"?, "warm"? }] }

import init, { Harness, take_errors } from "/pkg/si_web_harness.js";

const q = new URLSearchParams(location.search);
const hud = document.getElementById("hud");
const canvas = document.getElementById("view");
const packName = q.get("pack") ?? "temperate8";
const sceneName = q.get("scene") ?? "4m";
const run = q.get("run") ?? "splats_study";
const base = `/packs/${packName}/`;

function fail(e) {
  const text = String(e?.stack ?? e);
  const box = document.getElementById("err");
  box.style.display = "block";
  box.textContent = text;
  fetch(`/save/${run}/error.txt`, { method: "POST", body: text }).catch(() => {});
}
window.addEventListener("error", (e) => fail(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => fail(e.reason));

async function bytes(file) {
  const r = await fetch(base + file);
  if (!r.ok) throw new Error(`${base + file}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}
const nextFrame = () => new Promise((r) => requestAnimationFrame(r));
function checkGpu() {
  const e = take_errors();
  if (e) throw new Error(`WebGPU error: ${e}`);
}
function stats(v) {
  if (!v.length) return null;
  const s = [...v].sort((a, b) => a - b);
  const at = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  return { median: at(0.5), mean: v.reduce((a, b) => a + b, 0) / v.length, p95: at(0.95), min: s[0], max: s[s.length - 1], n: v.length };
}
async function save(file, body) {
  const r = await fetch(`/save/${run}/${file}`, { method: "POST", body });
  if (!r.ok) throw new Error(`saving ${file}: HTTP ${r.status}`);
}
async function pngOf(rgba, w, h) {
  const c = new OffscreenCanvas(w, h);
  c.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.length), w, h), 0, 0);
  return await c.convertToBlob({ type: "image/png" });
}

async function main() {
  await init();
  const plan = await (await fetch(`/splat-plans/${q.get("plan")}`)).json();
  const pack = await (await fetch(base + "pack.json")).json();
  const scene = pack.scenes.find((s) => s.name === sceneName);
  [canvas.width, canvas.height] = pack.camera.resolution;
  const [w, h] = pack.camera.resolution;
  const first = plan.base + "," + plan.items[0].so;
  globalThis.splatCfg = first;
  // (the technique reads its first settings from the address)
  history.replaceState(null, "", location.pathname + location.search + "&so=" + encodeURIComponent(first) + (plan.debug ? `&debug=${plan.debug}` : ""));
  const H = await Harness.create(canvas, pack.camera.fov_y_deg);
  const L = pack.light;
  H.set_light(L.sun_azimuth_deg, L.sun_elevation_deg, L.sun_intensity, L.exposure, L.haze);
  hud.textContent = "loading the pack...";
  H.load_plants(await bytes(pack.plants), "splats");
  for (let i = 0; i < pack.variants.length; i++) H.load_atlas(i, await bytes(pack.variants[i].atlas));
  H.load_terrain(await bytes(pack.terrain.file));
  H.load_scene(await bytes(scene.file));
  hud.textContent = "building...";
  await nextFrame();
  H.start("splats");
  H.set_debug(Number(plan.debug ?? 0));
  checkGpu();

  const camOf = (c) => (Array.isArray(c) ? c : pack.stations.find((s) => s.name === c).cam);
  const gpu = new Map();
  let spanNames = [];
  const collect = () => {
    const names = JSON.parse(H.gpu_span_names());
    const flat = H.take_gpu_samples();
    const step = 2 + names.length;
    for (let i = 0; i + step <= flat.length; i += step) {
      const spans = {};
      names.forEach((n, k) => { if (flat[i + 2 + k] >= 0) spans[n] = flat[i + 2 + k]; });
      gpu.set(flat[i], { total: flat[i + 1], spans });
    }
    for (const n of names) if (!spanNames.includes(n)) spanNames.push(n);
  };
  let frameNo = 0;
  const out = { run, pack: packName, scene: sceneName, plan: q.get("plan"), adapter: JSON.parse(H.adapter_info()), user_agent: navigator.userAgent, items: [] };
  // warm the pipelines up
  for (let i = 0; i < 10; i++) { const c = camOf(plan.items[0].camera ?? plan.camera); H.frame(c[0], c[1], c[2], c[3], c[4]); frameNo++; await H.work_done(); }
  for (const [k, it] of plan.items.entries()) {
    const cfg = (plan.base ? plan.base + "," : "") + it.so;
    globalThis.splatCfg = cfg;
    const cam = camOf(it.camera ?? plan.camera);
    // (a move away and back, so the camera's still count starts again)
    H.frame(cam[0] + 1, cam[1], cam[2], cam[3], cam[4]); frameNo++;
    await H.work_done();
    const warm = it.warm ?? plan.warm ?? 8;
    const frames = it.frames ?? plan.frames ?? 64;
    const idx = [];
    const cpu = [];
    for (let i = 0; i < warm + frames; i++) {
      const t = H.frame(cam[0], cam[1], cam[2], cam[3], cam[4]);
      if (i >= warm) { idx.push(frameNo); cpu.push(t); }
      frameNo++;
      await H.work_done();
      if (i % 16 === 15) { checkGpu(); collect(); hud.textContent = `${k + 1} / ${plan.items.length}: ${it.name} ${i + 1}`; await nextFrame(); }
    }
    for (let t = 0; t < 100; t++) { collect(); if (gpu.has(idx[idx.length - 1])) break; await new Promise((r) => setTimeout(r, 10)); }
    checkGpu();
    const g = idx.map((i) => gpu.get(i)).filter(Boolean);
    const spans = {};
    for (const n of spanNames) {
      const v = g.map((x) => x.spans[n]).filter((x) => x !== undefined);
      if (v.length) spans[n] = stats(v);
    }
    const px = await H.capture();
    await save(`${it.name}.png`, await pngOf(px, w, h));
    out.items.push({ name: it.name, so: cfg, camera: cam, frames, warm, gpu_ms: stats(g.map((x) => x.total)), gpu_spans_ms: spans, cpu_ms: stats(cpu), stats: JSON.parse(H.stats()) });
  }
  await save("results.json", JSON.stringify(out, null, 1));
  await save("done.txt", "done");
  hud.textContent = "done";
}

main().catch(fail);

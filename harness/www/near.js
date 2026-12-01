// Measurements of the `near` technique that the benchmark protocol (main.js) does not make:
// pictures along a camera move, and the temporal pass against the plain average of its frames.
// Driven by tools/near_bench.py; results go to results/<run>/near.json and a few pictures.
//
//   near.html?pack=temperate8&scene=1m&run=NAME&test=converge|motion
//     &configs=a:1,b:2;a:3      one or more sets of the technique's switches (t5_near.rs Settings),
//                               each measured in turn; the URL's own switches are the start
//   test=converge  &stop=60 &frames=64
//       flies the benchmark path to frame `stop`, stands still, and compares the picture shown
//       after n still frames with the plain average of those n + 1 frames as drawn (read back
//       as 16-bit floats and summed here, in 64-bit floats)
//   test=motion    &move=dolly|pan|path &frames=240 &step=0.02 &hold=64 [&from=station]
//       a slow camera move; per frame the difference from the frame before (flicker and pops),
//       then a hold: the last moving frame against the converged picture of the same camera

import init, { Harness, take_errors, near_set, near_read, near_stats } from "/pkg/si_web_harness.js";

const q = new URLSearchParams(location.search);
const hud = document.getElementById("hud");
const canvas = document.getElementById("view");
const packName = q.get("pack") ?? "temperate8";
const sceneName = q.get("scene") ?? "1m";
const run = q.get("run") ?? `near_${q.get("test")}`;
const base = `/packs/${packName}/`;

function fail(e) {
  const text = String(e?.stack ?? e);
  const box = document.getElementById("err");
  box.style.display = "block";
  box.textContent = text;
  console.error(e);
  fetch(`/save/${run}/error.txt`, { method: "POST", body: text }).catch(() => {});
}
window.addEventListener("error", (e) => fail(e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => fail(e.reason));

async function bytes(file, what) {
  hud.textContent = `loading ${what}...`;
  const r = await fetch(base + file);
  if (!r.ok) throw new Error(`${base + file}: HTTP ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
}
function checkGpu() {
  const e = take_errors();
  if (e) throw new Error(`WebGPU error: ${e}`);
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

// 16-bit float -> number, by table
const HALF = new Float32Array(65536);
for (let i = 0; i < 65536; i++) {
  const s = i & 0x8000 ? -1 : 1, e = (i >> 10) & 31, m = i & 1023;
  HALF[i] = s * (e === 0 ? m * 2 ** -24 : e === 31 ? (m ? NaN : Infinity) : (1 + m / 1024) * 2 ** (e - 15));
}
// The harness's display (common.wgsl): exposure, ACES, gamma 2.2 -> 0..255
function display(v, exposure) {
  const x = v * exposure;
  const a = Math.min(Math.max((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0), 1);
  return 255 * Math.pow(a, 1 / 2.2);
}

async function main() {
  await init();
  const pack = await (await fetch(base + "pack.json")).json();
  const scene = pack.scenes.find((s) => s.name === sceneName);
  [canvas.width, canvas.height] = pack.camera.resolution;
  const h = await Harness.create(canvas, pack.camera.fov_y_deg);
  const L = pack.light;
  h.set_light(L.sun_azimuth_deg, L.sun_elevation_deg, L.sun_intensity, L.exposure, L.haze);
  h.load_plants(await bytes(pack.plants, "plants"), "near");
  for (let i = 0; i < pack.variants.length; i++) h.load_atlas(i, await bytes(pack.variants[i].atlas, `atlas ${i + 1} of ${pack.variants.length}`));
  h.load_terrain(await bytes(pack.terrain.file, "terrain"));
  h.load_scene(await bytes(scene.file, `scene ${sceneName}`));
  hud.textContent = "building...";
  await new Promise((r) => requestAnimationFrame(r));
  h.start("near");
  h.set_debug(Number(q.get("debug") ?? 0));
  checkGpu();
  const ctx = { h, pack, scene, w: canvas.width, hgt: canvas.height };
  const configs = (q.get("configs") ?? "").split(";").map((c) => c.split(",").filter(Boolean).map((kv) => kv.split(":")));
  const out = { run, test: q.get("test"), scene: sceneName, date: new Date().toISOString(), url: location.search, results: [] };
  for (let k = 0; k < configs.length; k++) {
    for (const [name, value] of configs[k]) if (!near_set(name, value)) throw new Error(`no switch ${name}=${value}`);
    near_set("reset", "1");
    const label = configs[k].map((kv) => kv.join("=")).join(" ") || "default";
    const r = q.get("test") === "converge" ? await converge(ctx, label, k) : await motion(ctx, label, k);
    out.results.push({ config: label, ...r });
    checkGpu();
  }
  await save("near.json", JSON.stringify(out, null, 1));
  await save("done.txt", "done");
  hud.textContent = "done";
}

async function frame(ctx, cam) {
  ctx.h.frame(cam[0], cam[1], cam[2], cam[3], cam[4]);
  await ctx.h.work_done();
}

// ---------------------------------------------------------------------------- convergence
async function converge(ctx, label, k) {
  const { h, pack, w, hgt } = ctx;
  const stop = Number(q.get("stop") ?? 60), frames = Number(q.get("frames") ?? 64);
  const exposure = pack.light.exposure;
  // fly to the stop, so the picture carries a moving history when the camera stands
  for (let i = Math.max(0, stop - 40); i < stop; i++) await frame(ctx, pack.path[i]);
  const cam = pack.path[stop];
  const n = w * hgt;
  const sum = new Float64Array(n * 3);
  const checks = [];
  const at = new Set([0, 1, 2, 4, 8, 15, 16, 17, 24, 32, 48, 64, 96, 128, 192, 256, frames - 1]);
  let avgPng = null, shownPng = null, diffMax = 0;
  for (let f = 0; f < frames; f++) {
    await frame(ctx, cam);
    const raw = new Uint16Array((await near_read(0)).buffer);
    for (let i = 0, j = 0; i < n * 4; i += 4, j += 3) { sum[j] += HALF[raw[i]]; sum[j + 1] += HALF[raw[i + 1]]; sum[j + 2] += HALF[raw[i + 2]]; }
    if (!at.has(f)) continue;
    hud.textContent = `${label}: still frame ${f + 1} of ${frames}`;
    const shown = new Uint16Array((await near_read(1)).buffer);
    // linear radiance: mean and largest absolute difference, and relative to the average's mean
    let lin = 0, linMax = 0, lev = 0, levMax = 0, mean = 0, over1 = 0;
    const last = f === frames - 1;
    const a8 = last ? new Uint8Array(n * 4) : null, s8 = last ? new Uint8Array(n * 4) : null;
    for (let i = 0, j = 0; i < n * 4; i += 4, j += 3) {
      for (let c = 0; c < 3; c++) {
        const avg = sum[j + c] / (f + 1), s = HALF[shown[i + c]];
        const d = Math.abs(avg - s);
        lin += d; mean += avg;
        if (d > linMax) linMax = d;
        const da = display(avg, exposure), ds = display(s, exposure);
        const e = Math.abs(da - ds);
        lev += e;
        if (e > levMax) levMax = e;
        if (e > 1) over1++;
        if (last) { a8[i + c] = Math.round(da); s8[i + c] = Math.round(ds); }
      }
      if (last) { a8[i + 3] = 255; s8[i + 3] = 255; }
    }
    checks.push({ still_frames: f + 1, mean_abs_linear: lin / (n * 3), max_abs_linear: linMax, mean_radiance: mean / (n * 3), mean_abs_levels: lev / (n * 3), max_abs_levels: levMax, share_over_1_level: over1 / (n * 3) });
    if (last) { avgPng = await pngOf(a8, w, hgt); shownPng = await pngOf(s8, w, hgt); diffMax = levMax; }
  }
  await save(`converge${k}_average.png`, avgPng);
  await save(`converge${k}_shown.png`, shownPng);
  // and the picture as the harness presents it (8 bits, from the LDR target)
  await save(`converge${k}_capture.png`, await pngOf(await h.capture(), w, hgt));
  return { stop, frames, checks, final_max_levels: diffMax, stats: JSON.parse(near_stats()) };
}

// ---------------------------------------------------------------------------- motion
function moveCams(ctx) {
  const { h, pack } = ctx;
  const move = q.get("move") ?? "dolly", frames = Number(q.get("frames") ?? 240), step = Number(q.get("step") ?? 0.02);
  if (move === "band") {
    // the camera stands; the mesh distance sweeps from lod0 to lod1 (motion() sets it per frame)
    const st = pack.stations.find((s) => s.name === (q.get("from") ?? "floor")) ?? pack.stations[0];
    return Array(frames).fill([...st.cam]);
  }
  if (move === "path") {
    const a = Number(q.get("a") ?? 0);
    return pack.path.slice(a, a + frames);
  }
  const st = pack.stations.find((s) => s.name === (q.get("from") ?? "floor")) ?? pack.stations[0];
  const cam = [...st.cam];
  const above = cam[1] - h.surface_at(cam[0], cam[2]);
  const yaw = cam[3] * Math.PI / 180;
  const cams = [];
  for (let i = 0; i < frames; i++) {
    const c = [...cam];
    if (move === "pan") c[3] = cam[3] + i * step;
    else {
      // straight ahead over the ground, keeping the eye's height above it
      c[0] = cam[0] + Math.sin(yaw) * step * i;
      c[2] = cam[2] - Math.cos(yaw) * step * i;
      c[1] = h.surface_at(c[0], c[2]) + above;
    }
    cams.push(c);
  }
  return cams;
}

async function motion(ctx, label, k) {
  const { h, w, hgt } = ctx;
  const cams = moveCams(ctx);
  const hold = Number(q.get("hold") ?? 64);
  // settle at the first camera, then one moving frame's worth of history
  for (let i = 0; i < 40; i++) await frame(ctx, cams[0]);
  let prev = null;
  const diff = [], changed = [], mesh = [], gather = [], interval = [], tone = [];
  const band = (q.get("move") ?? "dolly") === "band";
  const lod0 = Number(q.get("lod0") ?? 30), lod1 = Number(q.get("lod1") ?? 70);
  // a frame shrunk 16 x 16: what a pop changes and pixel noise does not
  const TW = Math.floor(w / 16), TH = Math.floor(hgt / 16);
  const shrink = (px) => {
    const o = new Float32Array(TW * TH * 3);
    for (let y = 0; y < TH * 16; y++) for (let x = 0; x < TW * 16; x++) {
      const i = (y * w + x) * 4, j = (Math.floor(y / 16) * TW + Math.floor(x / 16)) * 3;
      o[j] += px[i]; o[j + 1] += px[i + 1]; o[j + 2] += px[i + 2];
    }
    for (let j = 0; j < o.length; j++) o[j] /= 256;
    return o;
  };
  let prevT = null;
  let worst = { d: -1 }, t0 = performance.now();
  if (band) { near_set("lod", String(lod0)); for (let i = 0; i < 40; i++) await frame(ctx, cams[0]); }
  for (let f = 0; f < cams.length; f++) {
    if (band) near_set("lod", String(lod0 + (lod1 - lod0) * f / Math.max(cams.length - 1, 1)));
    await frame(ctx, cams[f]);
    const t1 = performance.now();
    interval.push(t1 - t0);
    const px = await h.capture();
    if (prev) {
      let s = 0, c = 0;
      for (let i = 0; i < px.length; i += 4) {
        const d = Math.abs(px[i] - prev[i]) + Math.abs(px[i + 1] - prev[i + 1]) + Math.abs(px[i + 2] - prev[i + 2]);
        s += d;
        if (d > 36) c++;
      }
      const d = s / (w * hgt * 3);
      diff.push(d);
      changed.push(c / (w * hgt));
      if (d > worst.d) worst = { d, f, a: prev, b: px };
    }
    const T = shrink(px);
    if (prevT) {
      let s = 0, m = 0;
      for (let j = 0; j < T.length; j++) { const d = Math.abs(T[j] - prevT[j]); s += d; if (d > m) m = d; }
      tone.push({ mean: s / T.length, max: m });
    }
    prevT = T;
    const st = JSON.parse(near_stats());
    mesh.push(st["mesh triangles"]);
    gather.push(st["gather ms"]);
    prev = px;
    if (f % 20 === 0) hud.textContent = `${label}: frame ${f + 1} of ${cams.length}`;
    t0 = performance.now();
  }
  const moving = prev;
  if (worst.a) {
    await save(`motion${k}_worst_before.png`, await pngOf(worst.a, w, hgt));
    await save(`motion${k}_worst_after.png`, await pngOf(worst.b, w, hgt));
  }
  await save(`motion${k}_last_moving.png`, await pngOf(moving, w, hgt));
  // the same camera, held: what the last moving frame should have been
  let lag = null;
  if (hold > 0) {
    for (let i = 0; i < hold; i++) await frame(ctx, cams[cams.length - 1]);
    const still = await h.capture();
    let s = 0;
    for (let i = 0; i < still.length; i += 4) s += Math.abs(still[i] - moving[i]) + Math.abs(still[i + 1] - moving[i + 1]) + Math.abs(still[i + 2] - moving[i + 2]);
    lag = s / (w * hgt * 3);
    await save(`motion${k}_held.png`, await pngOf(still, w, hgt));
  }
  const sorted = [...diff].sort((a, b) => a - b);
  const pct = (p) => sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))];
  const mean = (v) => v.reduce((a, b) => a + b, 0) / Math.max(v.length, 1);
  return {
    move: q.get("move") ?? "dolly", frames: cams.length, step: Number(q.get("step") ?? 0.02),
    // mean absolute difference between consecutive frames, in 8-bit levels
    frame_diff_median: pct(0.5), frame_diff_p95: pct(0.95), frame_diff_max: sorted[sorted.length - 1], frame_diff_max_at: worst.f,
    // the largest jump over the frames around it: a pop stands out of the move's own change
    pop: Math.max(...diff.map((d, i) => d - (i > 0 && i < diff.length - 1 ? 0.5 * (diff[i - 1] + diff[i + 1]) : d))),
    changed_pixels_median: [...changed].sort((a, b) => a - b)[Math.floor(changed.length / 2)],
    last_moving_frame_against_held: lag,
    mesh_triangles_mean: mean(mesh), mesh_triangles_max: Math.max(...mesh), gather_ms_mean: mean(gather), gather_ms_max: Math.max(...gather),
    // the same between the frames shrunk 16 x 16: mean, and the largest single 16 x 16 block
    tone_diff_median: [...tone.map((t) => t.mean)].sort((a, b) => a - b)[Math.floor(tone.length / 2)],
    tone_diff_max: Math.max(...tone.map((t) => t.mean)),
    block_max_median: [...tone.map((t) => t.max)].sort((a, b) => a - b)[Math.floor(tone.length / 2)],
    block_max: Math.max(...tone.map((t) => t.max)),
    frame_diff: diff, mesh_triangles: mesh, tone_mean: tone.map((t) => t.mean), block_max_per_frame: tone.map((t) => t.max),
  };
}

main().catch(fail);

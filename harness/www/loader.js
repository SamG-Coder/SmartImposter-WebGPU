// Fetching a pack's files, for the benchmark page (main.js) and the demo (demo.js).
//
// Two kinds of pack folder are read alike:
//  - a pack as the export writes it (packs/<name>/pack.json, atlas_00.bin, ...): every file is
//    fetched as it is. This is what tools/serve.py serves, and the benchmark has always read;
//  - the site's pack (tools/build_site.py): the same files, each cut into pieces compressed with
//    brotli, listed in files.json. Each piece is fetched and decoded in WebAssembly (`unbrotli`)
//    and the pieces are put back together: the bytes are the pack's own, so the picture is too.
//
// Files a technique fetches itself, synchronously, while it starts (the near meshes and the mesh
// materials, near/data.rs fetch_sync) are fetched here first and left in globalThis.siFiles,
// where fetch_sync takes them.

export class PackFiles {
  // `base` ends in "/". `unbrotli(bytes, rawSize)` is the harness's decoder.
  constructor(base, unbrotli) {
    this.base = base;
    this.unbrotli = unbrotli;
    this.manifest = null;
    this.onProgress = null; // (bytesDone, bytesTotal, what)
    this.done = 0;
    this.total = 0;
  }

  // Read pack.json and, if there is one, files.json. Returns pack.json.
  async open() {
    const pack = await this.json("pack.json");
    const r = await fetch(this.base + "files.json", { cache: "no-store" });
    if (r.ok) this.manifest = (await r.json()).files;
    return pack;
  }

  async json(name) {
    const r = await fetch(this.base + name);
    if (!r.ok) throw new Error(`${this.base + name}: HTTP ${r.status}. Is the pack there (README, "Getting a pack")?`);
    return await r.json();
  }

  // Bytes on the wire for these files (the compressed size on the site; null if unknown).
  wireBytes(names) {
    if (!this.manifest) return null;
    let n = 0;
    for (const f of names) if (this.manifest[f]) n += this.manifest[f].bytes;
    return n;
  }

  has(name) {
    return !this.manifest || !!this.manifest[name];
  }

  // Count these files into the progress total before loading any of them.
  plan(names) {
    for (const f of names) {
      const m = this.manifest?.[f];
      if (m) this.total += m.bytes;
    }
  }

  tick(n, what) {
    this.done += n;
    this.onProgress?.(this.done, this.total, what);
  }

  async fetchBytes(url, what, counted) {
    const r = await fetch(url);
    if (!r.ok) throw new Error(`${url}: HTTP ${r.status}. Is the pack there (README, "Getting a pack")?`);
    if (!r.body || !counted) {
      const b = new Uint8Array(await r.arrayBuffer());
      if (counted) this.tick(b.length, what);
      return b;
    }
    // (no check against Content-Length: a server that gzips the response, as GitHub Pages does
    // for small files, gives the compressed length while the body arrives decoded; the parts
    // are checked against files.json instead)
    const reader = r.body.getReader();
    const chunks = [];
    let got = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      chunks.push(value);
      got += value.length;
      this.tick(value.length, what);
    }
    const out = new Uint8Array(got);
    let o = 0;
    for (const c of chunks) { out.set(c, o); o += c.length; }
    return out;
  }

  // One whole file, as the pack has it.
  async file(name, what = name) {
    const m = this.manifest?.[name];
    if (!m) return await this.fetchBytes(this.base + name, what, false);
    const out = new Uint8Array(m.size);
    // offsets of the parts in the file
    const at = [];
    let o = 0;
    for (const p of m.parts) { at.push(o); o += p.raw; }
    // fetch up to four parts at once, decode each as it arrives
    let next = 0;
    const worker = async () => {
      while (next < m.parts.length) {
        const k = next++;
        const p = m.parts[k];
        const packed = await this.fetchBytes(this.base + p.file, what, true);
        if (packed.length !== p.bytes && packed.length !== p.raw) {
          throw new Error(`${p.file}: got ${packed.length} bytes, files.json says ${p.bytes}`);
        }
        // (a server that decoded the part itself, mapping some extension to an encoding, sent
        // the raw bytes: take them as they are)
        const raw = packed.length === p.raw && p.raw !== p.bytes ? packed : this.unbrotli(packed, p.raw);
        out.set(raw, at[k]);
      }
    };
    await Promise.all([worker(), worker(), worker(), worker()]);
    return out;
  }

  // Fetch the files a technique will ask fetch_sync for, into globalThis.siFiles. Only for the
  // site's pack: from a pack as exported, fetch_sync fetches them itself, as it always has.
  async preload(names, label) {
    if (!this.manifest) return;
    globalThis.siFiles ??= new Map();
    for (const n of names) {
      if (!this.manifest[n]) continue;
      globalThis.siFiles.set(this.base + n, await this.file(n, label(n)));
    }
  }

  // The near meshes and mesh materials of these variants (techniques `forest` and `near`).
  meshFiles(pack) {
    const out = [];
    pack.variants.forEach((v, i) => out.push(`near_${String(i).padStart(2, "0")}.bin`));
    for (const s of new Set(pack.variants.map((v) => v.species))) out.push(`tex_${s}.bin`);
    return out.filter((n) => this.has(n));
  }
}

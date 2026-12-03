// KTX2 / Basis Universal for the study (src/basis.rs). Encodes images that `assets-study
// basis-dump` wrote, one KTX2 file per image and mode, and transcodes each to what GPUs sample.
//
//   node basis.cjs <encoder dir> <work/basis> <modes, comma separated> <file> [<file> ...]
//
// <encoder dir> holds basis_encoder.js / .wasm (the Basis Universal webgl encoder build; this
// machine has one in another project's vendor folder, used as it is). A <file> is a line of
// work/basis/list.txt: "name width height rgba|rg". Writes work/basis/out/<name>.<mode>.bc3|bc5
// (desktop), .eac (two-channel images, phones), .rgba (four-channel images: the transcoder's own
// decode), and prints a line of sizes and times per file and mode.
const fs = require("fs");
const zlib = require("zlib");
const load = require("./basis_load.cjs");

const MODES = {
  etc1s: (M, e) => { e.setFormatMode(M.basis_tex_format.cETC1S.value); e.setQualityLevel(255); e.setETC1SCompressionLevel(2); },
  uastc: (M, e) => { e.setFormatMode(M.basis_tex_format.cUASTC_LDR_4x4.value); },
  uastc_rdo: (M, e) => { e.setFormatMode(M.basis_tex_format.cUASTC_LDR_4x4.value); e.setRDOUASTC(true); e.setRDOUASTCQualityScalar(1.0); },
  uastc_max: (M, e) => { e.setFormatMode(M.basis_tex_format.cUASTC_LDR_4x4.value); e.setPackUASTCFlags(4); },
  xuastc: (M, e) => { e.setFormatMode(M.basis_tex_format.cXUASTC_LDR_4x4.value); },
};

(async () => {
  const [encDir, work, modeList, ...files] = process.argv.slice(2);
  const M = await load(encDir.endsWith("/") ? encDir : encDir + "/");
  const out = work + "/out/";
  fs.mkdirSync(out, { recursive: true });
  const T = M.transcoder_texture_format;
  for (const line of files) {
    const [name, ws, hs, kind] = line.split(" ");
    const [w, h] = [Number(ws), Number(hs)];
    const img = new Uint8Array(fs.readFileSync(`${work}/in/${name}.rgba`));
    for (const mode of modeList.split(",")) {
      const e = new M.BasisEncoder();
      e.setDebug(false); e.setStatusOutput(false); e.setPrintStats(false); e.setComputeStats(false);
      e.setCreateKTX2File(true); e.setKTX2UASTCSupercompression(true); e.setKTX2AndBasisSRGBTransferFunc(false);
      e.setMipGen(false); e.setPerceptual(false); e.setMipSRGB(false); e.setCheckForAlpha(false); e.setForceAlpha(true);
      e.setSliceSourceImage(0, img, w, h, M.ldr_image_type.cRGBA32.value);
      MODES[mode](M, e);
      const buf = new Uint8Array(w * h * 16 + 1048576);
      let t = performance.now();
      const n = e.encode(buf);
      const encS = (performance.now() - t) / 1000;
      e.delete();
      if (!n) throw new Error(`${name} ${mode}: encode failed`);
      const ktx = buf.subarray(0, n);
      const br = zlib.brotliCompressSync(ktx, { params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11, [zlib.constants.BROTLI_PARAM_LGWIN]: 24, [zlib.constants.BROTLI_PARAM_SIZE_HINT]: n } }).length;
      const k = new M.KTX2File(ktx);
      if (!k.isValid() || !k.startTranscoding()) throw new Error(`${name} ${mode}: bad KTX2`);
      const tr = (fmt, ext) => {
        const d = new Uint8Array(k.getImageTranscodedSizeInBytes(0, 0, 0, fmt));
        const t0 = performance.now();
        if (!k.transcodeImage(d, 0, 0, 0, fmt, 0, -1, -1)) throw new Error(`${name} ${mode}: transcode to ${ext} failed`);
        fs.writeFileSync(`${out}${name}.${mode}.${ext}`, d);
        return (performance.now() - t0) / 1000;
      };
      let trS;
      if (kind === "rg") {
        trS = tr(T.cTFBC5_RG.value, "bc5");
        // (phones: EAC RG11 where the transcoder makes it; otherwise its own decode, r and a)
        try { tr(T.cTFETC2_EAC_RG11.value, "eac"); } catch (err) { try { fs.unlinkSync(`${out}${name}.${mode}.eac`); } catch {} tr(T.cTFRGBA32.value, "rgba"); }
      } else {
        trS = tr(T.cTFBC3_RGBA.value, "bc3");
        tr(T.cTFRGBA32.value, "rgba");
      }
      k.close(); k.delete();
      console.log([name, mode, n, br, encS.toFixed(3), trS.toFixed(4), w * h].join("\t"));
    }
  }
})().catch((e) => { console.error(e); process.exit(1); });

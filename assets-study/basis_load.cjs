// Loads the Basis Universal encoder (emscripten build) from a folder, as CommonJS.
const fs = require("fs");
module.exports = async function loadBasis(dir) {
  const src = fs.readFileSync(dir + "basis_encoder.js", "utf8");
  const mod = { exports: {} };
  new Function("module", "exports", "require", "__dirname", "__filename", src)(mod, mod.exports, require, dir, dir + "basis_encoder.js");
  const M = await mod.exports({ locateFile: (f) => dir + f, wasmBinary: fs.readFileSync(dir + "basis_encoder.wasm") });
  M.initializeBasis();
  return M;
};

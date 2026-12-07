// Browser/Node ES-module wrapper around the raw Angora WASM exports.
//
// Usage:
//   import { loadAngora } from "./angora.js";
//   const engine = await loadAngora();
//   const result = engine.search("startpos FEN", "orthodox", 4);

const DEFAULT_WASM_URL = new URL("./angora.wasm", import.meta.url);

function makeApi(instance) {
  const { exports } = instance;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();

  function writeString(text) {
    if (!text) {
      return { ptr: 0, len: 0 };
    }
    const bytes = encoder.encode(text);
    const ptr = exports.angora_alloc(bytes.length);
    if (!ptr) {
      throw new Error("Angora could not allocate input memory");
    }
    // Memory may have grown during allocation, so take a fresh view.
    new Uint8Array(exports.memory.buffer).set(bytes, ptr);
    return { ptr, len: bytes.length };
  }

  function readResult(ptr) {
    const len = exports.angora_result_len();
    const bytes = new Uint8Array(exports.memory.buffer, ptr, len);
    const result = JSON.parse(decoder.decode(bytes));
    if (result.error) {
      throw new Error(result.error);
    }
    return {
      best: result.best,
      score: result.score,
      depth: result.depth,
      nodes: result.nodes,
      pv: result.pv,
    };
  }

  let disposed = false;

  return {
    search(fen, variant = "orthodox", depth = 6) {
      if (disposed) {
        throw new Error("Angora engine has been disposed");
      }
      const fenInput = writeString(fen);
      const variantInput = writeString(variant);
      try {
        const ptr = exports.angora_search(
          fenInput.ptr,
          fenInput.len,
          variantInput.ptr,
          variantInput.len,
          depth,
        );
        return readResult(ptr);
      } finally {
        exports.angora_free(fenInput.ptr, fenInput.len);
        exports.angora_free(variantInput.ptr, variantInput.len);
      }
    },

    /** Release the retained result buffer and disable this wrapper. */
    dispose() {
      if (!disposed) {
        exports.angora_clear();
        disposed = true;
      }
    },
  };
}

/** Fetch and instantiate `angora.wasm`, returning `{ search(...), dispose() }`. */
export async function loadAngora(wasmUrl = DEFAULT_WASM_URL) {
  const response = await fetch(wasmUrl);
  if (!response.ok) {
    throw new Error(`cannot load Angora WASM (${response.status} ${response.statusText})`);
  }
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  return makeApi(instance);
}


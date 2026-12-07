// End-to-end consumer check for the browser-facing module.
//
// The browser demo imports `loadAngora` from `./angora.js` and lets it fetch
// `./angora.wasm`. Node's ES-module loader resolves the import from disk, so a
// tiny local HTTP server supplies the WASM exactly as a static web server would.

import assert from "node:assert/strict";
import http from "node:http";
import { readFile } from "node:fs/promises";
import { loadAngora } from "./angora.js";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";

const server = http.createServer(async (request, response) => {
  if (request.url !== "/angora.wasm") {
    response.writeHead(404);
    response.end("not found");
    return;
  }
  try {
    const wasm = await readFile(new URL("./angora.wasm", import.meta.url));
    response.writeHead(200, { "content-type": "application/wasm" });
    response.end(wasm);
  } catch (error) {
    response.writeHead(500);
    response.end(String(error));
  }
});

try {
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  const engine = await loadAngora(`http://127.0.0.1:${port}/angora.wasm`);

  const first = engine.search(START, "orthodox", 2);
  assert.ok(first.best, "first search has a best move");
  assert.equal(typeof first.score, "number");
  assert.ok(first.depth >= 2, "first search reached its requested depth");
  assert.ok(first.nodes > 0, "first search visited nodes");
  assert.ok(Array.isArray(first.pv) && first.pv.length > 0, "first search has a PV");

  // Same module, different position: no stale result or reused input memory.
  const second = engine.search(AFTER_E4, "orthodox", 2);
  assert.ok(second.best, "second search has a best move");
  assert.ok(second.nodes > 0, "second search visited nodes");
  assert.ok(Array.isArray(second.pv) && second.pv.length > 0, "second search has a PV");

  // And back to the start position, still on the one initialized module.
  const third = engine.search(START, "orthodox", 3);
  assert.ok(third.best, "third search has a best move");
  assert.ok(third.nodes > first.nodes, "third search did real work");
  assert.ok(Array.isArray(third.pv) && third.pv.length > 0, "third search has a PV");

  engine.dispose();
  assert.throws(
    () => engine.search(START, "orthodox", 1),
    /disposed/,
    "disposed engine rejects further searches",
  );

  console.log(JSON.stringify({ first, second, third, dispose: "ok" }, null, 2));
} finally {
  await new Promise((resolve) => server.close(resolve));
}

"use strict";
const test = require("node:test");
const assert = require("node:assert");
const http = require("http");
const { Lights } = require("../host/lights.js");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// Stands in for desk-lights, on a port of its own.
async function make(t) {
  const said = [];
  const server = http.createServer((req, res) => {
    let b = "";
    req.on("data", (d) => { b += d; });
    req.on("end", () => { said.push(JSON.parse(b)); res.end('{"lights":true}'); });
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  t.after(() => server.close());
  return { said, server, port: server.address().port };
}

test("says what changed, once, and hears that there are lights", async (t) => {
  const { said, port } = await make(t);
  let now = false, times = 0;
  const l = new Lights(() => now, () => times++, false, port);
  l.tell(); l.tell();
  now = { window: "film", paused: false, on: true };
  l.tell(); l.tell();
  now = { window: "film", paused: true, on: true };
  l.tell();
  await wait(200);
  assert.deepStrictEqual(said.map((s) => s.window + (s.paused ? " paused" : "")).sort(), ["", "film", "film paused"]);
  assert.ok(l.here && times === 1);
});

test("without lights nothing happens, and in a dry run nothing is said", async (t) => {
  const { said, server, port } = await make(t);
  new Lights(() => ({ window: "film" }), () => {}, true, port).tell();
  await wait(100);
  assert.strictEqual(said.length, 0);
  await new Promise((r) => server.close(r));
  const l = new Lights(() => ({ window: "film" }), () => assert.fail(), false, port);
  l.tell();
  await wait(200);
  assert.strictEqual(l.here, false);
});

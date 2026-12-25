"use strict";
// Remote against a server that behaves like the real one: ranges only, and a
// refusal for places far ahead until it has been asked a few times.
const test = require("node:test");
const assert = require("node:assert");
const http = require("http"), fs = require("fs"), os = require("os"), path = require("path"), crypto = require("crypto");
const { Remote, BLOCK } = require("../host/media.js");

const SIZE = BLOCK * 9 + 12345;
const body = crypto.randomBytes(SIZE);
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), "mpvb-"));
const listen = (h) => new Promise((ok) => { const s = http.createServer(h).listen(0, "127.0.0.1", () => ok(s)); });

async function setup(refuse) {
  const seen = [];
  let refused = 0;
  const origin = await listen((q, r) => {
    const m = /^bytes=(\d+)-(\d+)$/.exec(q.headers.range || "");
    seen.push(+m[1]);
    if (refuse && refused < refuse) { refused++; r.writeHead(403).end(); return; }
    r.writeHead(206); r.end(body.subarray(+m[1], +m[2] + 1));
  });
  let renewed = 0;
  const src = { url: "http://127.0.0.1:" + origin.address().port + "/", headers: {}, size: SIZE, ext: "webm" };
  const remote = new Remote(tmp(), src, async () => { renewed++; return src; }, () => {});
  const front = await listen((q, r) => remote.serve(q, r));
  const get = async (range) => {
    const r = await fetch("http://127.0.0.1:" + front.address().port + "/", range ? { headers: { range } } : {});
    return { status: r.status, cr: r.headers.get("content-range"), data: Buffer.from(await r.arrayBuffer()) };
  };
  return { seen, remote, get, renewed: () => renewed, close: () => { origin.closeAllConnections(); front.closeAllConnections(); origin.close(); front.close(); } };
}

test("the whole file, a middle, and an open end come back byte for byte", async () => {
  const s = await setup();
  assert.ok((await s.get()).data.equals(body));
  const mid = await s.get("bytes=" + (BLOCK - 5) + "-" + (BLOCK * 3 + 7));
  assert.equal(mid.status, 206);
  assert.ok(mid.data.equals(body.subarray(BLOCK - 5, BLOCK * 3 + 8)));
  assert.ok((await s.get("bytes=" + (SIZE - 100) + "-")).data.equals(body.subarray(SIZE - 100)));
  assert.ok((await s.get("bytes=-10")).data.equals(body.subarray(SIZE - 10)));
  assert.equal((await s.get("bytes=" + SIZE + "-")).status, 416);
  s.close();
});

test("five readers cost one download", async () => {
  const s = await setup();
  const got = await Promise.all(Array.from({ length: 5 }, () => s.get()));
  assert.ok(got.every((g) => g.data.equals(body)));
  assert.equal(new Set(s.seen).size, s.seen.length, "no offset is fetched twice");
  assert.ok(s.remote.complete);
  s.close();
});

test("a link that opens late is waited for, not replaced", async () => {
  // Every new link starts its own wait, so replacing one early never ends.
  let issued = 0;
  const born = new Map();
  const origin = await listen((q, r) => {
    const m = /^bytes=(\d+)-(\d+)$/.exec(q.headers.range);
    if (Date.now() - born.get(q.url) < 2500) { r.writeHead(403).end(); return; }
    r.writeHead(206); r.end(body.subarray(+m[1], +m[2] + 1));
  });
  const link = () => { const p = "/" + ++issued; born.set(p, Date.now()); return { url: "http://127.0.0.1:" + origin.address().port + p, headers: {}, size: SIZE, ext: "webm", at: Date.now() }; };
  const remote = new Remote(tmp(), link(), async () => link(), () => {});
  await remote.need(0);
  assert.ok(remote.have[0]);
  assert.equal(issued, 1);
  origin.closeAllConnections(); origin.close();
});

test("a link that says when it opens is not asked before that", async () => {
  const s = await setup();
  s.remote.src.from = Date.now() + 700;
  const t = Date.now();
  await s.remote.need(0);
  assert.ok(Date.now() - t >= 690);
  assert.equal(s.seen.length, 1);
  s.close();
});

test("one that stays dead is replaced once, for everybody waiting on it", async (t) => {
  Remote.patience = 1500;
  t.after(() => { Remote.patience = 12000; });
  const origin = await listen((q, r) => {
    const m = /^bytes=(\d+)-(\d+)$/.exec(q.headers.range);
    if (q.url === "/old") { r.writeHead(403).end(); return; }
    r.writeHead(206); r.end(body.subarray(+m[1], +m[2] + 1));
  });
  const mk = (p) => ({ url: "http://127.0.0.1:" + origin.address().port + p, headers: {}, size: SIZE, ext: "webm", at: Date.now() - 1e6 });
  let renewed = 0;
  const remote = new Remote(tmp(), mk("/old"), async () => { renewed++; return mk("/new"); }, () => {});
  await Promise.all([remote.need(0), remote.need(8)]);
  assert.equal(renewed, 1);
  origin.closeAllConnections(); origin.close();
});

test("blocks already on disk are not fetched again", async () => {
  const s = await setup();
  await s.get();
  const again = new Remote(s.remote.dir, s.remote.src, null, () => {});
  assert.ok(again.complete);
  s.close();
});

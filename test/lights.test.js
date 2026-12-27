"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { Lights, clip, pace } = require("../host/lights.js");

// Stands in for keys.exe: writes down when it starts and when it has finished
// putting the lights back, which takes a while.
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "lights-"));
const said = path.join(dir, "log");
const fake = path.join(dir, "fake.js");
fs.writeFileSync(fake, `const fs=require("fs"),L=${JSON.stringify(said)},w=process.argv.slice(2).join(" ");let n=0;
fs.appendFileSync(L,"start "+w+"\\n");process.stdin.on("data",d=>n+=d.length);process.stdin.on("end",()=>setTimeout(()=>{fs.appendFileSync(L,"end "+w+" "+n+"\\n");process.exit()},200));`);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const lines = () => fs.readFileSync(said, "utf8").trim().split("\n");
function make() {
  fs.writeFileSync(said, "");
  return new Lights({ here: true, exe: process.execPath, before: [fake], log() {}, title: "film" });
}

test("the next one starts only after the last has put the lights back", async () => {
  const l = make();
  const c = clip(2, 2, 0, Buffer.alloc(16));
  l.show(c);
  l.want("music");
  await wait(400);
  l.want("mpv");
  await wait(700);
  l.want("");
  await wait(500);
  assert.deepStrictEqual(lines(), ["start - music", "end - music 32", "start film", "end film 0"]);
});

test("there and back before it has gone starts it again", async () => {
  const l = make();
  l.want("mpv");
  await wait(300);
  l.want("");
  l.want("mpv");
  await wait(700);
  l.want("");
  await wait(500);
  assert.deepStrictEqual(lines(), ["start film", "end film 0", "start film", "end film 0"]);
});

test("the tempo goes to the one that runs and to the next", async () => {
  const l = make();
  l.beat([184, 208]);
  l.want("music");
  await wait(400);
  l.beat(null);
  l.want("");
  await wait(600);
  assert.deepStrictEqual(lines(), ["start - music", "end - music 32"]);
});

test("a tempo is two numbers the tracker has room for, or none", () => {
  const of = (r) => [0, 4, 8, 12].map((i) => pace(r).readUInt32LE(i));
  assert.deepStrictEqual(of([184.2, 208]), [0, 184200, 208000, 0]);
  for (const r of [null, 7, "ab", [1, 2], [208, 184], [100, 1e9], [NaN, 100], ["x", {}], [100, 120, 140]]) assert.deepStrictEqual(of(r), [0, 0, 0, 0]);
});

test("a clip says how much there is of it", () => {
  const c = clip(2, 3, 30, Buffer.alloc(2 * 3 * 4 * 5 + 7));
  assert.deepStrictEqual([0, 4, 8, 12].map((i) => c.readUInt32LE(i)), [2, 3, 5, 30000]);
  assert.strictEqual(c.length, 16 + 120);
  assert.strictEqual(clip(2, 3, 30, Buffer.alloc(3)), null);
});

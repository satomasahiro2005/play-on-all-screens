"use strict";
// What Chrome starts for each message from the extension. It makes sure the
// server is up, passes the message on, and exits. Everything that has to
// outlive this process belongs to the server.
//
// Framing: 4-byte little-endian length, then UTF-8 JSON, both ways.

const { spawn } = require("child_process");
const fs = require("fs");
const path = require("path");

const DATA = process.env.MPVB_DATA || path.join(process.env.LOCALAPPDATA || __dirname, "mpv-bridge");
const PORT = Number(process.env.MPVB_PORT) || (() => {
  try { return JSON.parse(fs.readFileSync(path.join(__dirname, "config.json"), "utf8")).queuePort; } catch (e) { return 0; }
})() || 8777;
const BASE = "http://127.0.0.1:" + PORT;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function up() {
  try { return (await fetch(BASE + "/api/state", { signal: AbortSignal.timeout(1500) })).ok; } catch (e) { return false; }
}

// Through wscript, which leaves no console window and is not tied to Chrome:
// a child started directly from here goes when this process does.
async function ensureServer() {
  if (await up()) return;
  fs.mkdirSync(DATA, { recursive: true });
  const vbs = path.join(DATA, "server.vbs");
  const q = (s) => '""' + s + '""';
  fs.writeFileSync(vbs, "\ufeff" + 'CreateObject("WScript.Shell").Run "' + q(process.execPath) + " " +
    q(path.join(__dirname, "server.js")) + '", 0, False\r\n', "utf16le");
  spawn("wscript.exe", ["//B", "//Nologo", vbs], { stdio: "ignore", detached: true }).unref();
  for (let i = 0; i < 80; i++) {
    await sleep(75);
    if (await up()) return;
  }
  throw new Error("The server didn't start");
}

async function post(where, body) {
  const r = await fetch(BASE + where, { method: "POST", body: JSON.stringify(body), signal: AbortSignal.timeout(90000) });
  return r.json();
}

async function handle(msg) {
  if (msg.action === "wake") {
    await ensureServer();
    if (msg.url) post("/api/warm", { url: msg.url }).catch(() => {});
    await sleep(30);
    return { ok: true, page: BASE + "/" };
  }
  if (msg.action === "add") {
    await ensureServer();
    return post("/api/add", msg);
  }
  return { ok: false, error: "Reload the extension" };
}

function send(obj) {
  const body = Buffer.from(JSON.stringify(obj), "utf8");
  const head = Buffer.alloc(4);
  head.writeUInt32LE(body.length, 0);
  return new Promise((r) => process.stdout.write(Buffer.concat([head, body]), r));
}

let buf = Buffer.alloc(0);
let done = false;
process.stdin.on("data", async (chunk) => {
  if (done) return;
  buf = Buffer.concat([buf, chunk]);
  if (buf.length < 4 || buf.length < 4 + buf.readUInt32LE(0)) return;
  done = true;
  let reply;
  try { reply = await handle(JSON.parse(buf.subarray(4, 4 + buf.readUInt32LE(0)).toString("utf8"))); }
  catch (e) { reply = { ok: false, error: String((e && e.message) || e) }; }
  await send(reply);
  process.exit(0);
});
process.stdin.on("end", () => { if (!done) process.exit(0); });

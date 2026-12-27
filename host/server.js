// The player and its list, for the extension and for anything on the LAN.
//
//   node server.js
//
// Stays up; a second copy finds the port taken and leaves. The list is this
// process's (store.js), the network is this process's (media.js), and the mpv
// windows only show what they are told to (player.js) - so closing them,
// reopening them or restarting the machine does not touch the list.
"use strict";

const http = require("http");
const { execFile } = require("child_process");
const fs = require("fs");
const net = require("net");
const os = require("os");
const path = require("path");
const { Store } = require("./store.js");
const { Media } = require("./media.js");
const { Player } = require("./player.js");
const { Lights, clip, film } = require("./lights.js");
const qr = require("./qr.js");
const tools = require("./tools.js");

const HERE = __dirname;
const DATA = process.env.MPVB_DATA || path.join(process.env.LOCALAPPDATA || HERE, "mpv-bridge");
const DRY = !!process.env.MPVB_DRY;
const CONFIG = Object.assign(
  { queuePort: 8777 },
  (() => { try { return JSON.parse(fs.readFileSync(path.join(HERE, "config.json"), "utf8")); } catch (e) { return {}; } })());
const EXT = (() => { try { return fs.readFileSync(path.join(HERE, "extension_id.txt"), "utf8").match(/[a-p]{32}/g) || []; } catch (e) { return []; } })();
const PORT = Number(process.env.MPVB_PORT || CONFIG.queuePort);
const LOG = path.join(DATA, "server.log");
const SPOTIFY = "https://xpui.app.spotify.com";

fs.mkdirSync(DATA, { recursive: true });
try { if (fs.statSync(LOG).size > 2e6) fs.renameSync(LOG, LOG + ".old"); } catch (e) {}
function log(...parts) {
  try { fs.appendFileSync(LOG, new Date().toISOString() + " " + parts.filter((x) => x !== "").join(" ") + "\n"); } catch (e) {}
}
process.on("unhandledRejection", (e) => log("UNHANDLED", String((e && e.stack) || e)));

// YouTube refuses some videos without a session, and only the browser can read
// its own cookies. This is the Netscape file yt-dlp takes.
function saveCookies(list) {
  if (!Array.isArray(list) || !list.length) return;
  const lines = ["# Netscape HTTP Cookie File"];
  for (const c of list) {
    if (!c || typeof c.name !== "string" || typeof c.value !== "string" || !c.domain) continue;
    if (/[\t\r\n]/.test(c.name + c.value + c.domain + (c.path || ""))) continue;
    lines.push([c.domain, c.domain.startsWith(".") ? "TRUE" : "FALSE", c.path || "/", c.secure ? "TRUE" : "FALSE",
      Number.isFinite(c.expirationDate) ? Math.floor(c.expirationDate) : 0, c.name, c.value].join("\t"));
  }
  const f = path.join(DATA, "cookies.txt");
  fs.writeFileSync(f + ".tmp", lines.join("\n") + "\n");
  fs.renameSync(f + ".tmp", f);
  media.renewed();
}

// yt-dlp writes back to the file it is given and the rewrite can come back
// short, so it only ever gets a copy.
function cookies() {
  try {
    const dst = path.join(DATA, "jar-" + process.pid + "-" + Date.now() + ".txt");
    fs.copyFileSync(path.join(DATA, "cookies.txt"), dst);
    return dst;
  } catch (e) { return ""; }
}

const store = new Store(path.join(DATA, "list.json"));
const media = new Media({ dir: path.join(DATA, "media"), ytdlp: tools.find("yt-dlp", CONFIG.ytdlp), port: PORT, log, cookies });
const player = new Player({ mpv: tools.find("mpv", CONFIG.mpv), pipe: process.env.MPVB_PIPE || "mpvb", log, dry: DRY });
const lights = new Lights({ log, dry: DRY, title: player.title });

// ------------------------------------------------------------- playing ---

let phase = "closed";            // closed | loading | playing
let gen = 0;                     // whichever play() was asked for last wins
let launching = null;
let muted = false;
let expanding = 0;               // playlists being read
let duration = 0;
let live = false;

async function play(item, at) {
  const mine = ++gen;
  const stale = () => mine !== gen;
  item.error = "";
  phase = "loading";
  duration = 0;
  live = false;
  store.setCurrent(item.key, at || 0);
  push();
  if (!player.running && !launching) {
    launching = player.launch(store.volume, muted).finally(() => { launching = null; });
    launching.catch(() => {});
  }
  let m;
  try {
    // The windows and the link at the same time; neither needs the other.
    m = await media.open(item.url);
  } catch (e) {
    if (!stale()) failed(item, String(e.message || e));
    return;
  }
  try { if (launching) await launching; } catch (e) {
    log("LAUNCH-FAIL", String(e.message || e));
    if (!stale()) { phase = "closed"; item.error = String(e.message || e); store.changed(); push(); }
    return;
  }
  if (stale()) return;
  if (m.title && m.title !== item.title) { item.title = m.title; store.changed(); }
  duration = m.duration;
  live = m.live;
  if (duration && at > duration - 3) at = 0;   // left at the very end: from the top
  media.play(m);
  const ok = await player.load(m, at || 0, item.gain);
  if (stale()) return;
  if (!ok) return failed(item, "Couldn't play this video");
  item.played = true;
  phase = "playing";
  store.changed();
  push();
}

// Asked for at this PC, the player comes to the front. Asked for from a phone it
// stays where it is: somebody may be working in front of it. A player that is
// only now being opened comes to the front by itself.
function start(item, at, here) {
  if (player.running && here) player.show();
  play(item, at);
}

// An entry was asked for. The one that is already on only has to be seen: it is
// what pressing the button twice looks like.
function pick(x, here) {
  const same = x.key === store.current;
  if (!same || phase === "closed") return start(x, same && !store.done ? store.pos : 0, here);
  if (here) player.show();
  if (player.paused) player.send("set_property", "pause", false);
}

// It stays in the list and says why; playback goes on to the next one.
function failed(item, why) {
  log("ITEM-FAIL", item.url, why);
  item.error = why;
  store.changed();
  const next = store.items.slice(store.at + 1).find((x) => !x.error);
  if (next) play(next);
  else finish();
}

function advance(forced) {
  const n = store.after(forced);
  if (n) return play(n);
  finish();
}

// Nothing left. The screens are given back rather than left on a still.
function finish() {
  gen++;
  phase = "closed";
  store.finish();
  push();
  const close = () => player.quit();
  if (launching) launching.then(close, () => {}); else close();
}

player.on("ended", () => { if (phase === "playing") advance(false); });
// Closed by its own key or button is a stop. Anything else is a crash, and gets
// one more go from the same place.
let lastCrash = 0;
player.on("gone", (crashed) => {
  if (phase === "closed") return push();
  const cur = store.get(store.current);
  const again = crashed && cur && Date.now() - lastCrash > 60000;
  log("PLAYER-GONE", crashed ? "unexpected" : "");
  gen++;
  phase = "closed";
  if (again) { lastCrash = Date.now(); play(cur, store.pos); }
  push();
});
player.on("change", () => push());
player.on("layout", (all) => media.fit(Math.max(...all.map((s) => Math.min(s.w, s.h)))));
player.on("volume", (v) => { if (player.running && Math.round(v) !== store.volume) { store.volume = Math.round(v); store.save(); push(); } });
player.on("mute", (v) => { muted = v; push(); });

async function stop() {
  gen++;
  phase = "closed";
  const t = await player.position().catch(() => undefined);
  if (typeof t === "number") store.pos = t;
  store.save();
  push();
  if (launching) await launching.catch(() => {});
  await player.quit();
  push();
}

// The one after this, and no more: YouTube turns away who asks too often. Only
// once a video has been on for a while, so skipping through the list or moving
// it about does not ask for each, and not at all after having been turned away.
const SETTLE = 10000;
let soon = { url: "", timer: null };
function ahead() {
  const n = phase === "playing" ? store.after(false) : null;
  const url = n && n.key !== store.current && !n.error ? n.url : "";
  if (url === soon.url) return;
  clearTimeout(soon.timer);
  soon = { url, timer: url ? setTimeout(async () => {
    if (media.sessionFirst()) return;
    try {
      const m = await media.warm(url);
      if (m.title && m.title !== n.title) { n.title = m.title; store.changed(); push(); }
    } catch (e) { log("AHEAD-FAIL", url, String(e.message || e)); }
  }, SETTLE) : null };
}
setInterval(() => media.sweep(store.items.slice(Math.max(0, store.at), store.at + 3).map((x) => x.url)).catch(() => {}), 10 * 60 * 1000);

// -------------------------------------------------------------- adding ---

// YouTube changes and an old yt-dlp stops working. The copy that setup put
// here is ours to keep current; one the user installed is theirs.
if (media.ytdlp.startsWith(path.resolve(tools.BIN))) {
  const update = () => execFile(media.ytdlp, ["-U"], { windowsHide: true, timeout: 180000 }, (e, out) => log("YT-DLP", String(e ? e.message : out).trim().split(/\r?\n/).pop()));
  setTimeout(update, 60000);
  setInterval(update, 24 * 3600 * 1000);
}

player.layout().then((all) => player.emit("layout", all), (e) => log("LAYOUT-FAIL", String(e.message || e)));

const watch = (id) => "https://www.youtube.com/watch?v=" + id;

// What a link names. `trusted` is the extension, which may hand over any page;
// the LAN gets the two sites this is for.
function parse(raw, trusted) {
  const text = String(raw || "").trim();
  if (/^[\w-]{11}$/.test(text)) return { id: text, url: watch(text) };
  let u;
  // Share sheets put a title in front of the link.
  try { u = new URL((/https?:\/\/\S+/.exec(text) || [text])[0]); } catch (e) { return null; }
  if (!/^https?:$/.test(u.protocol)) return null;
  const host = u.hostname.replace(/^(www|m|music)\./, "");
  if (host === "youtu.be" || host === "youtube.com") {
    const id = host === "youtu.be" ? u.pathname.slice(1).split("/")[0]
      : (u.searchParams.get("v") || (/^\/(?:shorts|embed|live)\/([\w-]{11})/.exec(u.pathname) || [])[1] || "");
    const list = u.searchParams.get("list") || "";
    const listOk = /^[\w-]{2,64}$/.test(list);
    const ok = /^[\w-]{11}$/.test(id);
    if (!ok && !listOk) return null;
    return {
      id: ok ? id : "", url: ok ? watch(id) : "",
      // A mix only exists next to a video; anything else has a page of its own.
      list: !listOk ? "" : /^(RD|UL|LL)/.test(list) && ok ? watch(id) + "&list=" + list
        : "https://www.youtube.com/playlist?list=" + list,
    };
  }
  if (trusted || /(^|\.)nicovideo\.jp$/.test(u.hostname) || host === "nico.ms") return { id: "", url: u.toString() };
  return null;
}

async function name(item) {
  if (item.title || !item.id) return;
  try {
    const r = await fetch("https://www.youtube.com/oembed?format=json&url=" + encodeURIComponent(item.url), { signal: AbortSignal.timeout(5000) });
    const j = await r.json();
    if (j.title && !item.title) { item.title = j.title; store.changed(); push(); }
  } catch (e) { /* the title comes with the link later */ }
}

function put(entries, where, here) {
  const out = store.add(entries, where === "end" ? "end" : "next");
  for (const x of out) x.error = "";
  if (where === "now") pick(out[0], here);
  push();
  out.forEach(name);
  return out;
}

async function add(body, trusted, here) {
  const where = ["now", "next", "end"].includes(body.where) ? body.where : "end";
  const p = parse(body.url, trusted);
  if (!p) return { ok: false, error: "This link can't be played" };
  const first = p.url ? {
    url: p.url, id: p.id,
    title: String(body.title || "").slice(0, 200),
    gain: Number.isFinite(body.gain) ? Math.max(-30, Math.min(0, body.gain)) : null,
  } : null;
  const wantList = p.list && (body.playlist || !first);
  let head = first ? put([first], where, here)[0] : null;
  if (!wantList) return { ok: true, key: head.key, count: 1 };

  const rest = (async () => {
    expanding++; push();
    try {
      let rows = await media.playlist(p.list);
      if (first) rows = rows.slice(rows.findIndex((r) => r.id === p.id) + 1);
      rows = rows.map((r) => ({ url: watch(r.id), id: r.id, title: r.title }));
      if (head) return store.follow(head.key, rows);
      if (!rows.length) throw new Error("The playlist is empty");
      head = put(rows, where, here)[0];
      return rows.length;
    } finally { expanding--; push(); }
  })();
  // With a video in hand it is already in the list; the rest turns up behind it.
  if (first) { rest.catch((e) => log("PLAYLIST-FAIL", String(e.message || e))); return { ok: true, key: head.key, count: 1, more: true }; }
  try { const count = await rest; return { ok: true, key: head.key, count }; }
  catch (e) { return { ok: false, error: String(e.message || e) }; }
}

// ------------------------------------------------------------ controls ---

async function nudge(d) {
  const t = await player.position();
  if (typeof t === "number") { const p = player.seek(t + d); push(); await p; }
}

async function volume(v) {
  store.volume = Math.min(130, Math.max(0, Math.round(v)));
  muted = false;
  store.save();
  await player.send("set_property", "volume", store.volume);
  await player.send("set_property", "mute", false);
}

const COMMANDS = {
  // One button for both: opens the windows where it left off when they are shut.
  async pause(b, here) {
    if (phase === "closed") {
      const { item, pos } = store.resume();
      if (!item) return { ok: false, error: "The queue is empty" };
      start(item, pos, here);
      return;
    }
    await player.send("set_property", "pause", !player.paused);
  },
  next() { if (phase === "closed") return; advance(true); },
  // Back to now, after a pause.
  live() { const cur = store.get(store.current); if (live && cur && phase !== "closed") play(cur); },
  prev() { if (phase === "closed") return; const b = store.before(); if (b) play(b); else player.seek(0); },
  async seek(b) { if (Number.isFinite(b.value)) { const p = player.seek(b.value); push(); await p; } },
  nudge: (b) => nudge(Number(b.value) || 0),
  volume: (b) => Number.isFinite(b.value) && volume(b.value),
  async mute() { muted = !muted; await player.send("set_property", "mute", muted); },
  keys() {
    if (!lights.here) return;
    store.keys = !store.keys;
    store.save();
    player.send("show-text", "Keyboard lights " + (store.keys ? "on" : "off"));
  },
  // The remote says which; the key in the player goes to the next one.
  repeat(b) {
    const to = b.value || { off: "all", all: "one", one: "off" }[store.repeat];
    if (!["off", "all", "one"].includes(to)) return;
    store.repeat = to;
    store.save();
    player.send("show-text", { off: "Repeat off", all: "Repeating all", one: "Repeating one" }[to]);
  },
  shuffle: () => ({ ok: true, count: store.shuffle() }),
  play(b, here) { const x = store.get(b.key); if (!x) return { ok: false, error: "No longer in the queue" }; pick(x, here); },
  next_up(b) { const x = store.get(b.key); if (x) store.at >= 0 && store.index(x.key) <= store.at ? put([{ url: x.url, id: x.id, title: x.title, gain: x.gain }], "next") : store.move(x.key, (store.items[store.at + 1] || {}).key); },
  move: (b) => { store.move(b.key, b.before || null); },
  remove(b) {
    const was = b.key === store.current && phase !== "closed";
    const next = was ? store.after(true) : null;
    if (!store.remove(b.key)) return { ok: false, error: "No longer in the queue" };
    if (was) { if (next && next.key !== b.key) play(next); else stop(); }
  },
  clear: () => ({ ok: true, count: store.clear(phase !== "closed") }),
  undo: () => ({ ok: true, what: store.undo() }),
  stop,
};

async function command(b, here) {
  const f = Object.prototype.hasOwnProperty.call(COMMANDS, b.name) ? COMMANDS[b.name] : null;
  if (!f) return { ok: false, error: "unknown" };
  const r = await f(b, here);
  push();
  return r && r.ok !== undefined ? r : { ok: true };
}
player.on("key", (name) => { if (["next", "prev", "stop", "keys", "repeat"].includes(name)) command({ name }).catch((e) => log("KEY-FAIL", name, String(e))); });

// ------------------------------------------------------------- lights ---

// Spotify, as told by spicetify/lights.js. It is there for as long as the line it
// keeps open is. Between two songs, or while skipping, it may stop for a moment.
const spotify = { line: null, playing: false, stopped: 0, song: 0 };
const ffmpeg = tools.find("ffmpeg");

function light() {
  const music = spotify.line && (spotify.playing || Date.now() - spotify.stopped < 1500);
  const video = player.running && store.keys;
  lights.want(video && !(music && player.paused) ? "mpv" : music ? "music" : "");
}

function heard(b) {
  if (typeof b.cover === "string") {
    spotify.song++;
    const c = clip(128, 128, 0, Buffer.from(b.cover, "base64"));
    if (c) lights.show(c);
  }
  if (b.tempo !== undefined) lights.beat(b.tempo);
  // An extension cannot open the file in Spotify's page, so it is done here.
  if (ffmpeg && /^https:\/\/canvaz\.scdn\.co\/[\w\/.-]+$/.test(b.film)) {
    const mine = spotify.song;
    film(ffmpeg, b.film).then((c) => { if (c && mine === spotify.song) lights.show(c); }, (e) => log("FILM-FAIL", b.film, String(e.message || e)));
  }
  if (typeof b.playing === "boolean" && b.playing !== spotify.playing) {
    spotify.playing = b.playing;
    if (!b.playing) { spotify.stopped = Date.now(); setTimeout(light, 1600); }
  }
  light();
}

// ------------------------------------------------------ what a page sees ---

const listeners = new Set();     // { res, rev }

function list() {
  return {
    rev: store.rev,
    current: store.current,
    items: store.items.map((x) => ({ key: x.key, id: x.id, title: x.title || x.url, played: !!x.played, error: x.error || "" })),
  };
}

let shown = { pos: 0, drops: 0, size: "" };
function state() {
  const cur = store.get(store.current);
  return {
    phase, paused: player.paused, pos: phase === "closed" ? store.pos : shown.pos, duration,
    key: store.current, title: cur ? cur.title || cur.url : "", id: cur ? cur.id : "",
    index: store.at, count: store.items.length,
    volume: store.volume, muted, repeat: store.repeat, expanding, keys: lights.here ? store.keys : null,
    undo: store.undoState ? store.undoState.what : "",
    live, remote: address, screens: player.screens, size: shown.size, drops: shown.drops,
  };
}

// Sent the moment something changes, to every page that is open.
let queued = false;
function push() {
  ahead();
  light();
  if (phase === "playing") player.around(!!store.before(), !!store.after(true));
  if (queued) return;
  queued = true;
  setImmediate(() => {
    queued = false;
    const s = "event: state\ndata: " + JSON.stringify(state()) + "\n\n";
    let l = null;
    for (const c of listeners) {
      if (c.rev !== store.rev) {
        l = l || "event: list\ndata: " + JSON.stringify(list()) + "\n\n";
        c.rev = store.rev;
        c.res.write(l);
      }
      c.res.write(s);
    }
  });
}

let ticks = 0;
setInterval(async () => {
  if (phase !== "playing") return;
  const t = await player.position();
  if (typeof t !== "number" || phase !== "playing") return;
  shown.pos = store.pos = t;
  if (!duration && !live) duration = (await player.get("duration")) || 0;
  if (ticks++ % 5 === 0) {
    store.save();
    const [w, h, d] = await Promise.all(["video-params/w", "video-params/h", "frame-drop-count"].map((x) => player.get(x)));
    shown.size = w ? w + "x" + h : "";
    shown.drops = d || 0;
  }
  if (listeners.size && !player.paused) push();
}, 1000);
setInterval(() => { for (const c of [...listeners, ...(spotify.line ? [{ res: spotify.line }] : [])]) c.res.write(": \n\n"); }, 25000);

// The address a phone can reach. A machine has several - virtual switches, a
// VPN - and the one that leads out is the one on the network with the phone.
// Connecting a UDP socket picks the route without sending anything.
let address = "";
function findAddress() {
  const s = require("dgram").createSocket("udp4");
  s.on("error", () => s.close());
  s.connect(53, "8.8.8.8", () => {
    const a = "http://" + s.address().address + ":" + PORT;
    s.close();
    if (a !== address) { address = a; push(); }
  });
}
findAddress();
setInterval(findAddress, 60000);

// ---------------------------------------------------------------- HTTP ---

function near(a) {
  const ip = String(a || "").replace(/^::ffff:/, "");
  return ip === "127.0.0.1" || ip === "::1" || /^10\./.test(ip) || /^192\.168\./.test(ip) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(ip) || /^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(ip) ||
    /^fe80:/i.test(ip) || /^f[cd]/i.test(ip);
}

// A page somewhere on the web can make this browser send requests here. They
// arrive with that page's origin, or under a name that is not this machine's.
function ours(req) {
  const host = String(req.headers.host || "");
  const h = host.replace(/:\d+$/, "").replace(/^\[|\]$/g, "").toLowerCase();
  if (!net.isIP(h) && h !== "localhost" && h.split(".")[0] !== os.hostname().toLowerCase()) return false;
  return !req.headers.origin || req.headers.origin === "http://" + host || fromExtension(req);
}

function fromExtension(req) { return EXT.some((id) => req.headers.origin === "chrome-extension://" + id); }

function json(res, code, obj) {
  res.writeHead(code, { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" });
  res.end(JSON.stringify(obj));
}

function body(req) {
  return new Promise((resolve) => {
    let b = "";
    req.setEncoding("utf8");
    req.on("data", (d) => { b += d; if (b.length > 262144) req.destroy(); });
    req.on("end", () => { try { resolve(JSON.parse(b) || {}); } catch (e) { resolve({}); } });
    req.on("close", () => resolve({}));
  });
}

// All that Spotify's page may do here.
async function music(req, res) {
  res.setHeader("access-control-allow-origin", SPOTIFY);
  if (req.method === "POST") { heard(await body(req)); return res.writeHead(204).end(); }
  if (req.method !== "GET") return res.writeHead(405).end();
  res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
  res.write(": \n\n");
  spotify.line = res;
  res.on("close", () => { if (spotify.line === res) { spotify.line = null; spotify.playing = false; light(); } });
}

const server = http.createServer(async (req, res) => {
  const local = /^(::ffff:)?127\.0\.0\.1$|^::1$/.test(req.socket.remoteAddress || "");
  const u = new URL(req.url, "http://x");
  if (local && u.pathname === "/api/spotify" && req.headers.origin === SPOTIFY) return music(req, res);
  if (!near(req.socket.remoteAddress) || !ours(req)) { res.writeHead(403).end(); return; }
  try {
    if (u.pathname.startsWith("/media/")) {
      if (!local) { res.writeHead(403).end(); return; }
      return await media.serve(req, res, u.pathname.slice(7));
    }
    if (req.method === "GET" && u.pathname === "/") {
      res.writeHead(200, {
        "content-type": "text/html; charset=utf-8", "cache-control": "no-store",
        "content-security-policy": "frame-ancestors 'self'" + EXT.map((id) => " chrome-extension://" + id).join(""),
      });
      return res.end(fs.readFileSync(path.join(HERE, "remote.html")));
    }
    if (req.method === "GET" && u.pathname === "/qr.svg" && address) {
      res.writeHead(200, { "content-type": "image/svg+xml", "cache-control": "no-store" });
      return res.end(qr.svg(address));
    }
    if (req.method === "GET" && u.pathname === "/remote.js") {
      res.writeHead(200, { "content-type": "text/javascript; charset=utf-8", "cache-control": "no-store" });
      return res.end(fs.readFileSync(path.join(HERE, "remote.js")));
    }
    if (req.method === "GET" && u.pathname === "/api/events") {
      res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store", "x-accel-buffering": "no" });
      const c = { res, rev: -1 };
      listeners.add(c);
      res.on("close", () => listeners.delete(c));
      return push();
    }
    if (req.method === "GET" && u.pathname === "/api/state") {
      return json(res, 200, Object.assign(state(), { list: list() }));
    }
    if (req.method === "POST" && u.pathname === "/api/add") {
      const b = await body(req);
      const trusted = local && (!req.headers.origin || fromExtension(req));
      if (trusted) saveCookies(b.cookies);
      const r = await add(b, trusted, local);
      return json(res, r.ok ? 200 : 400, r);
    }
    // The session, when the extension has been given one to pass on.
    if (req.method === "POST" && u.pathname === "/api/warm" && local && (!req.headers.origin || fromExtension(req))) {
      const b = await body(req);
      saveCookies(b.cookies);
      return json(res, 200, { ok: true });
    }
    if (req.method === "POST" && u.pathname === "/api/cmd") {
      const r = await command(await body(req), local);
      return json(res, r.ok ? 200 : 400, r);
    }
    res.writeHead(404).end();
  } catch (e) {
    log("HTTP-FAIL", u.pathname, String((e && e.stack) || e));
    if (!res.headersSent) json(res, 500, { ok: false, error: String(e.message || e) }); else res.end();
  }
});

server.on("error", (e) => { if (e.code !== "EADDRINUSE") log("SERVER-ERROR", String(e)); process.exit(e.code === "EADDRINUSE" ? 0 : 1); });
server.listen(PORT, DRY ? "127.0.0.1" : "0.0.0.0", async () => {
  log("LISTEN", PORT, "pid=" + process.pid);
  // Still up from before a restart. What it holds is served from here, so the
  // entry is simply opened again where it was.
  if (await player.connect(0)) {
    const cur = store.get(store.current);
    player.screens = 1; player.mirror();
    if (cur && !store.done) play(cur, store.pos); else player.quit();
  }
});

// From a page URL to something every screen can open at once.
//
// One process talks to the network. A video is resolved once, fetched in
// blocks as it is needed, and handed to every mpv over loopback - so playback
// starts on the first block instead of after the whole download, and the
// screens cannot disagree about what the stream contains, which is what made
// them drift when each one fetched for itself.
"use strict";

const { spawn } = require("child_process");
const crypto = require("crypto");
const fs = require("fs");
const fsp = fs.promises;
const path = require("path");

const BLOCK = 2 * 1024 * 1024;
const RUN = 4;                              // blocks per request to the network
const AHEAD = 192 * 1024 * 1024;            // how far past the reader to fill
const HEAD = 3;                             // blocks kept ready for what is next
const CACHE_LIMIT = 6 * 1024 * 1024 * 1024;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// The largest picture, and between equals yt-dlp's own order: AV1, VP9, H.264.
// https before anything else: those can be fetched by range.
const format = (h) => [
  "bv*[height<=H][protocol=https]+ba[protocol=https]",
  "bv*[height<=H]+ba", "b[height<=H]", "b",
].join("/").replace(/H/g, h);

const describe = (h) => [
  "--no-playlist", "-f", format(h),
  "--print", "%(.{title,duration,is_live,protocol,ext,filesize,http_headers,format_id})j",
  "--print", "%(requested_formats)j", "--print", "urls",
];

// One file on somebody else's server, readable from any offset.
class Remote {
  constructor(dir, src, renew, log) {
    this.dir = dir;
    this.src = src;                         // { url, headers, size, ext }
    this.renew = renew;
    this.log = log;
    this.blocks = Math.ceil(src.size / BLOCK);
    this.have = new Uint8Array(this.blocks);
    this.waiting = new Map();
    this.renewing = null;
    this.reader = 0;
    this.filling = false;
    this.goal = 0;
    fs.mkdirSync(dir, { recursive: true });
    for (const f of fs.readdirSync(dir)) if (/^\d+$/.test(f) && +f < this.blocks) this.have[+f] = 1;
  }

  get complete() { return this.have.every(Boolean); }

  need(b) {
    if (this.have[b]) return Promise.resolve();
    if (this.waiting.has(b)) return this.waiting.get(b);
    let n = 1;
    while (n < RUN && b + n < this.blocks && !this.have[b + n] && !this.waiting.has(b + n)) n++;
    const job = this.fetchRun(b, n);
    for (let i = 0; i < n; i++) {
      const p = job.then((done) => done[i]);
      p.catch(() => {});
      this.waiting.set(b + i, p);
      p.finally(() => this.waiting.delete(b + i)).catch(() => {});
    }
    return this.waiting.get(b);
  }

  // Resolves once the request is under way with one promise per block, so a
  // reader waits for its own two megabytes rather than for all eight.
  async fetchRun(first, n) {
    const from = first * BLOCK;
    const to = Math.min(this.src.size, (first + n) * BLOCK) - 1;
    const gates = Array.from({ length: n }, () => {
      const g = {};
      g.p = new Promise((ok, no) => { g.ok = ok; g.no = no; });
      g.p.catch(() => {});
      return g;
    });
    this.pull(first, from, to, gates).catch((e) => gates.forEach((g) => g.no(e)));
    return gates.map((g) => g.p);
  }

  async pull(first, from, to, gates) {
    let at = 0;                             // blocks already written
    let since = 0;                          // when it started failing
    for (;;) {
      // A link can come with a time before which it is refused - as long as the
      // advertisement in front of the video would have run.
      const early = (this.src.from || 0) - Date.now();
      if (early > 0) await sleep(Math.min(early, 30000));
      const start = from + at * BLOCK;
      try {
        const res = await fetch(this.src.url, {
          headers: Object.assign({}, this.src.headers, { range: "bytes=" + start + "-" + to }),
          signal: AbortSignal.timeout(45000),
        });
        if (res.status !== 206) {
          const e = new Error("HTTP " + res.status);
          e.status = res.status;
          try { await res.body.cancel(); } catch (e2) {}
          throw e;
        }
        let parts = [], held = 0;
        const want = () => Math.min(BLOCK, to + 1 - (from + at * BLOCK));
        for await (let chunk of res.body) {
          while (chunk.length) {
            const take = Math.min(chunk.length, want() - held);
            parts.push(chunk.subarray(0, take));
            held += take;
            chunk = chunk.subarray(take);
            if (held === want()) {
              const b = first + at;
              const f = path.join(this.dir, String(b));
              await fsp.writeFile(f + ".tmp", Buffer.concat(parts));
              await fsp.rename(f + ".tmp", f);
              this.have[b] = 1;
              gates[at].ok();
              at++; parts = []; held = 0; since = 0;
              if (at === gates.length) return;
            }
          }
        }
        throw new Error("short read");
      } catch (e) {
        // Too early, or too far ahead of what has been read: both answer 403
        // for a moment and then stop. A new link would start that moment over,
        // so one is only asked for when the old one has had its chance.
        since = since || Date.now();
        const failing = Date.now() - since;
        if (failing > 40000) throw e;
        if (failing > Remote.patience && Date.now() - this.src.at > Remote.patience) await this.renewOnce(e);
        await sleep(failing < 3000 ? 300 : 1000);
      }
    }
  }

  renewOnce(why) {
    if (!this.renewing) {
      this.log("LINK-RENEW", String(why.message || why));
      this.renewing = this.renew()
        .then((s) => { if (s && s.size === this.src.size) this.src = s; this.src.at = Date.now(); })
        .catch(() => { this.src.at = Date.now(); })
        .finally(() => { this.renewing = null; });
    }
    return this.renewing;
  }

  // Keeps going from wherever the reader is until `goal` bytes past it are in.
  async fill(goal) {
    this.goal = goal;
    if (this.filling) return;
    this.filling = true;
    try {
      for (;;) {
        const last = Math.min(this.blocks, this.reader + Math.ceil(this.goal / BLOCK));
        let b = this.reader;
        while (b < last && this.have[b]) b++;
        if (b >= last) return;
        await this.need(b);
      }
    } catch (e) {
      this.log("FILL-FAIL", String(e.message || e));
    } finally { this.filling = false; }
  }

  async serve(req, res) {
    const m = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range || "");
    let from = 0, to = this.src.size - 1;
    if (m && m[1]) { from = +m[1]; if (m[2]) to = Math.min(to, +m[2]); }
    else if (m && m[2]) from = Math.max(0, this.src.size - +m[2]);
    if (from > to) { res.writeHead(416, { "content-range": "bytes */" + this.src.size }).end(); return; }
    res.writeHead(m ? 206 : 200, {
      "content-type": this.src.ext === "webm" ? "video/webm" : "video/mp4",
      "content-length": to - from + 1,
      "accept-ranges": "bytes",
      "content-range": "bytes " + from + "-" + to + "/" + this.src.size,
    });
    if (req.method === "HEAD") return res.end();
    let gone = false;
    res.on("close", () => { gone = true; });
    try {
      for (let at = from; at <= to && !gone;) {
        const b = Math.floor(at / BLOCK);
        await this.need(b);
        if (gone) return;
        this.reader = b;
        if (this.goal) this.fill(this.goal);
        const data = await fsp.readFile(path.join(this.dir, String(b)));
        const off = at - b * BLOCK;
        const slice = data.subarray(off, Math.min(data.length, off + (to - at + 1)));
        at += slice.length;
        if (!res.write(slice)) await new Promise((r) => {
          const go = () => { res.off("drain", go); res.off("close", go); r(); };
          res.on("drain", go); res.on("close", go);
        });
      }
      res.end();
    } catch (e) {
      this.log("SERVE-FAIL", String(e.message || e));
      res.destroy();
    }
  }
}

// YouTube turning away everyone at this address who is not signed in. It lasts
// hours, so until it is likely over the session goes first, not last.
const TURNED_AWAY = /not a bot/i;
const TURNED_AWAY_FOR = 3 * 3600 * 1000;

// How long a link may be refused before it is taken for dead.
Remote.patience = 12000;

class Media {
  // opts: { dir, ytdlp, port, log, cookies() -> path or "" }
  constructor(opts) {
    this.height = 2160;
    Object.assign(this, opts);
    this.remotes = new Map();               // "<hash>/v" -> Remote
    this.known = new Map();                 // page url -> { at, promise }
    this.turnedAway = 0;                    // when a signed-out request last was
    fs.mkdirSync(this.dir, { recursive: true });
    if (this.ytdlp) this.ready();
  }

  // The tallest screen decides how much picture is worth fetching.
  fit(tallest) {
    const h = [720, 1080, 1440, 2160].find((x) => x >= tallest) || 2160;
    if (h === this.height) return;
    this.height = h;
    this.known.clear();
    if (this.spare) { this.spare.p.kill(); this.ready(); }
  }

  // The browser has renewed the session: the one waiting has the old one, or none.
  renewed() {
    if (this.spare && this.sessionFirst()) { this.spare.p.kill(); this.ready(); }
  }

  // Starting yt-dlp costs almost a second and a half before it looks at
  // anything. So one is always already started, waiting to be told what to
  // look up: it reads its links from stdin and does nothing until that closes.
  ready() {
    let out = "", err = "";
    const jar = this.sessionFirst() ? this.cookies() : "";
    const p = spawn(this.ytdlp, [
      "--ignore-config", "--no-warnings", "--encoding", "utf-8", "--js-runtimes", "node:" + process.execPath,
      // Lists of formats that are not used here. HLS is: a live stream has nothing else.
      "--extractor-args", "youtube:skip=dash,translated_subs", ...describe(this.height), ...(jar ? ["--cookies", jar] : []), "--batch-file", "-",
    ], { windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
    p.stdout.setEncoding("utf8").on("data", (d) => { out += d; });
    p.stderr.setEncoding("utf8").on("data", (d) => { err += d; });
    p.stdin.on("error", () => {});
    const end = new Promise((res) => {
      p.on("error", (e) => res({ ok: false, out: "", err: String(e) }));
      p.on("close", (code) => { if (jar) fs.unlink(jar, () => {}); if (this.spare && this.spare.p === p) this.spare = null; res({ ok: code === 0, out, err }); });
    });
    this.spare = { p, end };
  }

  sessionFirst() { return Date.now() - this.turnedAway < TURNED_AWAY_FOR; }
  noteRefusal(err) {
    if (!TURNED_AWAY.test(err) || this.sessionFirst()) return;
    this.turnedAway = Date.now();
    if (this.spare) this.spare.p.kill();
  }

  quick(url) {
    const s = this.spare;
    this.spare = null;
    setTimeout(() => { if (!this.spare) this.ready(); }, 300);
    if (!s) return Promise.resolve({ ok: false, out: "", err: "" });
    s.p.stdin.end(url + "\n");
    const t = setTimeout(() => s.p.kill(), 20000);
    return s.end.finally(() => clearTimeout(t));
  }

  run(args, timeoutMs) {
    return new Promise((resolve) => {
      let out = "", err = "";
      const p = spawn(this.ytdlp, [
        "--no-warnings", "--encoding", "utf-8", "--js-runtimes", "node:" + process.execPath, ...args,
      ], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
      const t = setTimeout(() => p.kill(), timeoutMs || 60000);
      p.stdout.setEncoding("utf8").on("data", (d) => { out += d; });
      p.stderr.setEncoding("utf8").on("data", (d) => { err += d; });
      p.on("error", (e) => { clearTimeout(t); resolve({ ok: false, out: "", err: String(e) }); });
      p.on("close", (code) => { clearTimeout(t); resolve({ ok: code === 0, out, err }); });
    });
  }

  // Signed out first: it is what works for nearly everything and it keeps the
  // session out of it. The session is for what refuses without one - or for
  // everything, while YouTube is refusing everything.
  async ask(url, args) {
    if (!this.ytdlp) throw new Error("yt-dlp is not installed");
    let last = "";
    for (const signedIn of this.sessionFirst() ? [true, false] : [false, true, true]) {
      const jar = signedIn ? this.cookies() : "";
      if (signedIn && !jar) continue;
      const r = await this.run([...(jar ? ["--cookies", jar] : []), ...args, "--", url]);
      if (jar) fs.unlink(jar, () => {});
      if (r.ok && r.out.trim()) return r.out.trim().split(/\r?\n/);
      last = (r.err.split(/\r?\n/).find((l) => /ERROR/.test(l)) || r.err || "").trim();
      this.log("RESOLVE-FAIL", signedIn ? "(signed in)" : "", last.slice(0, 160));
      if (!signedIn) this.noteRefusal(last);
      if (/Private video|removed by the uploader|has been terminated|Unsupported URL/i.test(last)) break;
    }
    throw new Error(last.replace(/^ERROR:\s*(\[[^\]]*\]\s*)?/, "").slice(0, 120) || "Couldn't load this video");
  }

  async resolve(url) {
    const t0 = Date.now();
    const first = this.sessionFirst();
    const q = await this.quick(url);
    if (!q.ok && !first) this.noteRefusal(q.err);
    const lines = q.ok && q.out.trim() ? q.out.trim().split(/\r?\n/) : await this.ask(url, describe(this.height));
    const [head, formats, ...urls] = lines;
    const info = JSON.parse(head);
    let list = [];
    try { list = JSON.parse(formats) || []; } catch (e) { /* "NA": one file with both in it */ }
    if (!list.length) list = [info];
    const src = list.map((f, i) => ({
      url: urls[i], headers: f.http_headers || {}, ext: f.ext, id: f.format_id,
      size: Number(new URL(urls[i]).searchParams.get("clen")) || f.filesize || 0,
      https: f.protocol === "https",
      at: Date.now(), from: (Number(f.available_at) || 0) * 1000,
    }));
    const wait = Math.max(0, ...src.map((x) => x.from)) - Date.now();
    this.log("RESOLVE", Date.now() - t0 + "ms", wait > 0 ? "opens in " + wait + "ms" : "", src.map((s) => s.id).join("+"), String(info.title).slice(0, 60));
    // What it calls the length of a live stream is how long it has been on.
    return { title: info.title || "", duration: info.is_live ? 0 : info.duration || 0, live: !!info.is_live, src };
  }

  // Everything mpv needs to open an entry: { title, duration, video, audio }.
  // Asked for ahead of time for what is coming up, so by the time it is wanted
  // the answer is usually already here.
  open(url) {
    const k = this.known.get(url);
    // The links inside are good for about six hours.
    if (k && (Date.now() - k.at < 5 * 3600 * 1000 || k.pinned)) return k.promise;
    const entry = { at: Date.now() };
    entry.promise = this.prepare(url);
    entry.promise.catch(() => { if (this.known.get(url) === entry) this.known.delete(url); });
    this.known.set(url, entry);
    return entry.promise;
  }

  async prepare(url) {
    const info = await this.resolve(url);
    const out = { title: info.title, duration: info.duration, live: info.live, parts: [] };
    if (info.live) {
      out.video = info.src[0].url;
      out.audio = info.src[1] ? info.src[1].url : "";
      return out;
    }
    if (info.src.every((s) => s.https && s.size > 0)) {
      const names = ["v", "a"];
      info.src.forEach((s, i) => {
        const hash = crypto.createHash("sha1").update(url + "|" + s.id + "|" + s.size).digest("hex").slice(0, 16);
        const id = hash + "/" + names[i];
        if (!this.remotes.has(id)) {
          const renew = async () => (await this.resolve(url)).src[i];
          this.remotes.set(id, new Remote(path.join(this.dir, hash), s, renew, this.log));
        }
        out.parts.push(this.remotes.get(id));
        out[i ? "audio" : "video"] = "http://127.0.0.1:" + this.port + "/media/" + id;
      });
      return out;
    }
    // Segmented sources have no offsets to serve, so those still arrive whole.
    const dst = path.join(this.dir, crypto.createHash("sha1").update(url).digest("hex").slice(0, 16) + ".mkv");
    if (!fs.existsSync(dst)) {
      await this.ask(url, ["--quiet", "--no-simulate", "--print", "after_move:filepath", "--no-playlist",
        "-f", format(this.height), "--merge-output-format", "mkv", "-o", dst]);
    }
    out.video = dst;
    return out;
  }

  // Enough of the front to start on the spot.
  // The link and the first seconds, so that moving on does not wait.
  async warm(url) {
    const m = await this.open(url);
    for (const p of m.parts) if (!p.goal) p.fill(HEAD * BLOCK);
    return m;
  }

  // The one on screen fills ahead of itself; everything else stops.
  play(m) {
    for (const r of this.remotes.values()) if (!m.parts.includes(r)) r.goal = 0;
    for (const p of m.parts) { p.reader = 0; p.fill(AHEAD); }
  }

  serve(req, res, id) {
    const r = this.remotes.get(id);
    if (!r) { res.writeHead(404).end(); return; }
    return r.serve(req, res);
  }

  async playlist(url) {
    const rows = await this.ask(url, ["--flat-playlist", "--playlist-end", "500", "--print", "%(id)s\t%(title)s"]);
    return rows.map((l) => {
      const i = l.indexOf("\t");
      return { id: i < 0 ? l : l.slice(0, i), title: i < 0 ? "" : l.slice(i + 1) };
    }).filter((x) => /^[\w-]{11}$/.test(x.id) && !/^\[(Private|Deleted) video\]$/.test(x.title));
  }

  // Oldest first once the store is over its size, never what is in use.
  async sweep(keep) {
    const busy = new Set();
    for (const url of keep) {
      const k = this.known.get(url);
      const m = k && await Promise.race([k.promise.catch(() => null), sleep(50)]);
      if (m) for (const p of m.parts) busy.add(p.dir);
    }
    const all = [];
    for (const f of await fsp.readdir(this.dir)) {
      const full = path.join(this.dir, f);
      const st = await fsp.stat(full).catch(() => null);
      if (!st) continue;
      let size = st.size, at = st.mtimeMs;
      if (st.isDirectory()) {
        size = 0;
        for (const b of await fsp.readdir(full)) size += (await fsp.stat(path.join(full, b)).catch(() => ({ size: 0 }))).size;
      }
      all.push({ full, size, at });
    }
    let total = all.reduce((n, x) => n + x.size, 0);
    for (const x of all.sort((a, b) => a.at - b.at)) {
      if (total <= CACHE_LIMIT) break;
      if (busy.has(x.full)) continue;
      for (const [id, r] of this.remotes) if (r.dir === x.full) this.remotes.delete(id);
      for (const [url, k] of this.known) {
        const m = await Promise.race([k.promise.catch(() => null), sleep(50)]);
        if (m && m.parts.some((p) => p.dir === x.full)) this.known.delete(url);
      }
      await fsp.rm(x.full, { recursive: true, force: true }).catch(() => {});
      total -= x.size;
    }
  }
}

module.exports = { Media, Remote, BLOCK };

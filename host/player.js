// One mpv, on the best screen, and mirror.exe putting its picture on the rest.
//
// There used to be an mpv per screen and a great deal of code keeping them in
// step. Five of them on one 4K60 video dropped twenty-five frames a second
// each; one of them drops none, and copies made by the compositor cannot drift.
"use strict";

const { spawn, execFile } = require("child_process");
const { EventEmitter } = require("events");
const fs = require("fs");
const net = require("net");
const path = require("path");

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TITLE = "mpv-bridge";

class Player extends EventEmitter {
  // opts: { mpv, pipe, log, dry } - dry is small silent windows, for the tests
  constructor(opts) {
    super();
    Object.assign(this, opts);
    this.title = this.dry ? TITLE + " test" : TITLE;
    this.asked = new Map();
    this.signs = new Map();      // playlist entries that only stand for the ones around
    this.n = 0;
    this.running = false;
    this.loaded = false;
    this.paused = false;
    this.screens = 0;
    this.wanted = null;
    this.on("property-change", (e) => {
      if (e.name === "pause") this.paused = !!e.data;
      if (e.name === "eof-reached" && e.data === true && this.loaded) this.emit("ended");
      if (e.name === "volume" && typeof e.data === "number") this.emit("volume", e.data);
      if (e.name === "mute") this.emit("mute", !!e.data);
      this.emit("change");
    });
    this.on("start-file", (e) => { const k = this.signs.get(e.playlist_entry_id); if (k) this.emit("key", k); });
    this.on("client-message", (e) => { if (e.args && e.args[0] === "mpvb") this.emit("key", e.args[1]); });
  }

  // Largest screen on the same GPU as the desktop's main one. The mirrors are
  // scaled from this picture, so it should be the big one - and not one on a
  // second, slower card.
  async home() {
    const all = await this.layout();
    this.emit("layout", all);
    const main = all.find((s) => s.primary) || all[0];
    return all.filter((s) => s.gpu === main.gpu).sort((a, b) => b.w * b.h - a.w * a.h)[0];
  }

  layout() {
    return new Promise((resolve, reject) => {
      execFile("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
        path.join(__dirname, "..", "scripts", "screens.ps1")], { windowsHide: true, timeout: 20000 }, (e, out) => {
        try {
          const all = JSON.parse(String(out).trim());
          if (!all.length) throw new Error("No screens found");
          resolve(all);
        } catch (e2) { reject(e || e2); }
      });
    });
  }

  async connect(ms) {
    const until = Date.now() + ms;
    for (;;) {
      const s = await new Promise((res) => {
        const c = net.connect("\\\\.\\pipe\\" + this.pipe);
        c.once("connect", () => res(c));
        c.once("error", () => res(null));
      });
      if (s) { this.listen(s); return true; }
      if (Date.now() > until || this.dead) return false;
      await sleep(50);
    }
  }

  listen(sock) {
    this.sock = sock;
    this.running = true;
    let buf = "";
    sock.setEncoding("utf8");
    sock.on("data", (d) => {
      buf += d;
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        let j;
        try { j = JSON.parse(line); } catch (e) { continue; }
        if (j.event) this.emit(j.event, j);
        else if (this.asked.has(j.request_id)) {
          this.asked.get(j.request_id)({ ok: j.error === "success", data: j.data, error: j.error });
          this.asked.delete(j.request_id);
        }
      }
    });
    const down = () => {
      if (this.sock !== sock) return;
      this.sock = null;
      this.running = this.loaded = false;
      this.screens = 0;
      for (const f of this.asked.values()) f({ ok: false, error: "gone" });
      this.asked.clear();
      this.emit("gone", !this.closing);
    };
    sock.on("close", down);
    sock.on("error", down);
    ["pause", "eof-reached", "volume", "mute"].forEach((p, i) => this.send("observe_property", i + 1, p));
  }

  async launch(volume, mute) {
    if (!this.mpv) throw new Error("mpv is not installed");
    const s = await this.home();
    this.closing = this.dead = false;
    const child = spawn(this.mpv, [
      // Nothing from the user's own mpv.conf: it is set up for upscaling and
      // interpolation, and none of that belongs here.
      "--no-config", "--input-conf=" + path.join(__dirname, "mpv-input.conf"),
      "--input-ipc-server=\\\\.\\pipe\\" + this.pipe, "--input-terminal=no",
      "--idle=yes", "--force-window=immediate", "--keep-open=always", "--keep-open-pause=no",
      "--ytdl=no", "--title=" + this.title,
      "--vo=gpu-next", "--gpu-api=d3d11", "--hwdec=auto-safe", ...(s.gpu ? ["--d3d11-adapter=" + s.gpu] : []),
      "--interpolation=no", "--cache=yes", "--demuxer-max-bytes=128MiB",
      // mpv's own buttons for the previous and the next video. See around().
      "--script-opts=osc-deadzonesize=0,osc-title=${media-title}," + ["playlist_prev", "playlist_next", "chapter_prev", "chapter_next"].map((b) =>
        `osc-${b}_mbtn_left_command=script-message mpvb ${b.slice(-4)},osc-${b}_mbtn_mid_command=ignore,osc-${b}_mbtn_right_command=ignore`).join(","),
      "--volume-max=130", "--volume=" + volume, "--mute=" + (mute ? "yes" : "no"),
      ...(this.dry ? ["--screen=" + s.index, "--geometry=320x180+40+40", "--ao=null", "--focus-on=never", "--ontop"]
        // Out of full screen it is half as wide, on the same screen.
        : ["--fs", "--fs-screen=" + s.index, "--screen=" + s.index, "--autofit=50%"]),
    ], { detached: true, stdio: "ignore" });
    child.on("error", (e) => { this.dead = true; this.log("SPAWN-FAIL", String(e)); });
    child.on("exit", () => { this.dead = true; });
    child.unref();
    if (!(await this.connect(10000))) throw new Error("mpv didn't start");
    this.log("LAUNCH", s.w + "x" + s.h, s.gpu);
    this.mirror();
    this.lights();
  }

  mirror() {
    const exe = path.join(__dirname, "mirror.exe");
    if (!fs.existsSync(exe)) { this.log("NO-MIRROR", exe); this.screens = 1; return; }
    const m = spawn(exe, [this.title, this.pipe, ...(this.dry ? ["small"] : [])], { detached: true, stdio: ["ignore", "pipe", "ignore"] });
    m.on("error", (e) => this.log("MIRROR-FAIL", String(e)));
    m.stdout.once("data", (d) => { this.screens = 1 + (parseInt(d, 10) || 0); this.log("MIRROR", this.screens + " screens"); this.emit("change"); m.stdout.destroy(); });
    m.unref();
  }

  // The picture on the keys of a Keychron J9 (keys/). It puts the lights back
  // when its input closes, so it also does when this process goes away.
  lights(on = this.keys) {
    this.keys = on;
    if (this.lit) { this.lit.stdin.end(); this.lit = null; }
    const exe = path.join(__dirname, "keys.exe");
    if (!on || !this.running || !fs.existsSync(exe)) return;
    const k = this.lit = spawn(exe, [this.title, ...(this.dry ? ["test"] : [])], { windowsHide: true, stdio: ["pipe", "ignore", "pipe"] });
    k.stdin.on("error", () => {});
    k.on("error", (e) => this.log("KEYS-FAIL", String(e)));
    k.stderr.on("data", (d) => this.log("KEYS", String(d).trim()));
    k.on("exit", () => { if (this.lit === k) this.lit = null; });
  }

  // Full screen again and over whatever has been opened on top of it since.
  async show() {
    await this.send("set_property", "window-minimized", false);
    if (!this.dry) await this.send("set_property", "fullscreen", true);
    this.raise();
  }

  raise() {
    const exe = path.join(__dirname, "mirror.exe");
    if (fs.existsSync(exe)) execFile(exe, [this.title, "raise"], { windowsHide: true, timeout: 5000 }, () => {});
  }

  send(...command) {
    if (!this.sock) return Promise.resolve({ ok: false, error: "gone" });
    const id = ++this.n;
    return new Promise((res) => {
      const t = setTimeout(() => { this.asked.delete(id); res({ ok: false, error: "timeout" }); }, 5000);
      this.asked.set(id, (v) => { clearTimeout(t); res(v); });
      this.sock.write(JSON.stringify({ command, request_id: id }) + "\n");
    });
  }

  async get(name) {
    const r = await this.send("get_property", name);
    return r.ok ? r.data : undefined;
  }

  // Resolves when there is a picture; false when there will not be one.
  async load(m, at, gain) {
    this.loaded = false;
    this.beside = "";
    this.signs.clear();
    this.wanted = null;
    const options = { "force-media-title": m.title || "", start: String(at > 1 && !m.live ? at : 0), "volume-gain": String(gain || 0) };
    if (m.audio) options["audio-files"] = m.audio;
    // Live comes in pieces of up to five seconds. Three back from the newest is
    // the usual place to start; two is five seconds closer and still never ran
    // dry. Starting on the newest one did.
    if (m.live) options["demuxer-lavf-o"] = "live_start_index=-2";
    const shown = new Promise((res) => {
      let entry = null;
      const done = (v) => {
        clearTimeout(t);
        this.off("start-file", start); this.off("playback-restart", yes); this.off("end-file", end); this.off("gone", no);
        res(v);
      };
      const start = (e) => { entry = e.playlist_entry_id; };
      const yes = () => { if (entry !== null) done(true); };
      const end = (e) => { if (entry !== null && e.playlist_entry_id === entry) done(false); };
      const no = () => done(false);
      const t = setTimeout(no, 25000);
      this.on("start-file", start); this.on("playback-restart", yes); this.on("end-file", end); this.on("gone", no);
    });
    this.send("set_property", "pause", false);
    this.send("loadfile", m.video, "replace", -1, options);
    this.loaded = await shown;
    return this.loaded;
  }

  // mpv has the one video and the list is the server's, so its buttons for the
  // previous and the next would be greyed out. An entry on either side, never
  // opened, is enough for them to know there is one.
  around(prev, next) {
    const want = (prev ? "<" : "") + (next ? ">" : "");
    if (!this.loaded || want === this.beside) return;
    this.beside = want;
    this.signs.clear();
    const put = (k, ...where) => this.send("loadfile", "mpvb://" + k, ...where).then((r) => { if (r.ok && r.data && this.beside === want) this.signs.set(r.data.playlist_entry_id, k); });
    this.send("playlist-clear");   // keeps the one that is playing
    if (prev) put("prev", "insert-at", 0);
    if (next) put("next", "append");
    // The larger pair of buttons is for chapters, and these videos have none. One
    // at the very start turns that pair on, to do the same.
    this.send("set_property", "chapter-list", prev || next ? [{ title: "", time: 0 }] : []);
  }

  // Taps on +10 come faster than a seek lands, so each one counts from where
  // the last one was going.
  async seek(t) {
    if (!this.loaded) return;
    const mine = this.wanted = Math.max(0, t);
    await this.send("seek", mine, "absolute+exact");
    await sleep(400);
    if (this.wanted === mine) this.wanted = null;
  }

  async position() {
    if (this.wanted !== null) return this.wanted;
    return this.loaded ? this.get("time-pos") : undefined;
  }

  async quit() {
    this.closing = true;
    this.loaded = false;
    if (this.sock) await Promise.race([this.send("quit"), sleep(800)]);
  }
}

module.exports = { Player };

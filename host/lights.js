// What the lights show (keys/): mpv's picture, or the cover of what Spotify is
// playing. keys.exe puts them back when its input closes, so it also does when this
// process goes away. The next one starts only after that: it would take the last
// one's colours for the keyboard's own.
"use strict";

const { spawn, execFile } = require("child_process");
const fs = require("fs");
const path = require("path");

const EXE = path.join(__dirname, "keys.exe");

// A clip as keys.exe takes it (keys/src/music.rs): so many pictures of this size,
// four bytes to a pixel: red, green, blue and one that is not used.
function clip(w, h, fps, data) {
  const n = Math.floor(data.length / (w * h * 4));
  if (!n) return null;
  const head = Buffer.alloc(16);
  [w, h, n, Math.round(fps * 1000)].forEach((v, i) => head.writeUInt32LE(v, i * 4));
  return Buffer.concat([head, data.subarray(0, n * w * h * 4)]);
}

// The tempo of a song as keys.exe takes it: between so many beats a minute, or
// wherever it likes.
function pace(range) {
  const ok = Array.isArray(range) && range.length === 2 && range.every((v) => v >= 40 && v <= 240) && range[0] < range[1];
  const word = Buffer.alloc(16);
  if (ok) range.forEach((v, i) => word.writeUInt32LE(Math.round(v * 1000), 4 + i * 4));
  return word;
}

// The film of a song. It is seven seconds or so, upright.
function film(ffmpeg, url) {
  return new Promise((resolve, reject) => {
    execFile(ffmpeg, ["-v", "error", "-i", url, "-t", "12", "-an", "-vf", "fps=30,scale=72:128:flags=area", "-pix_fmt", "rgba", "-f", "rawvideo", "-"],
      { windowsHide: true, timeout: 20000, maxBuffer: 32e6, encoding: "buffer" }, (e, out) => (e ? reject(e) : resolve(clip(72, 128, 30, out))));
  });
}

class Lights {
  // opts: { log, dry, title } - title is that of mpv's window
  constructor(opts) {
    Object.assign(this, { here: fs.existsSync(EXE), exe: EXE, before: [], source: "", child: null, leaving: false, picture: null, tempo: null }, opts);
  }

  // "mpv", "music", or "" for neither
  want(source) {
    if (!this.here || source === this.source) return;
    this.source = source;
    if (this.child) this.leave(); else this.start();
  }

  leave() {
    if (this.leaving) return;
    this.leaving = true;
    const k = this.child;
    k.stdin.end();
    setTimeout(() => { if (this.child === k) k.kill(); }, 8000).unref();
  }

  start() {
    if (!this.source) return;
    const music = this.source === "music";
    const k = this.child = spawn(this.exe, [...this.before, ...(music ? ["-", "music"] : [this.title]), ...(this.dry ? ["test"] : [])], { windowsHide: true, stdio: ["pipe", "ignore", "pipe"] });
    const gone = () => {
      if (this.child !== k) return;
      this.child = null;
      const next = this.leaving;
      this.leaving = false;
      if (next) this.start();
    };
    k.stdin.on("error", () => {});
    k.stderr.on("data", (d) => this.log("KEYS", String(d).trim()));
    k.on("error", (e) => { this.log("KEYS-FAIL", String(e)); gone(); });
    k.on("exit", gone);
    if (music) for (const w of [this.tempo, this.picture]) if (w) k.stdin.write(w);
  }

  show(picture) {
    this.picture = picture;
    if (this.source !== "music") return;
    if (!this.child) this.start();   // it had nothing to light up the last time
    else if (!this.leaving) this.child.stdin.write(picture);
  }

  beat(range) {
    this.tempo = pace(range);
    if (this.source === "music" && this.child && !this.leaving) this.child.stdin.write(this.tempo);
  }
}

module.exports = { Lights, clip, film, pace };

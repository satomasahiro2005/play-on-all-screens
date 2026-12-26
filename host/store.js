// The list. Nothing in here knows about mpv, yt-dlp or HTTP.
//
// It used to live inside mpv, so closing a window, relaunching or picking the
// wrong "add" mode threw it away. Now this file owns it and mpv is only told
// which file to show. Two rules hold for every operation:
//   - adding something never removes anything
//   - whatever is removed or reordered can be put back with undo()
"use strict";

const fs = require("fs");

const KEEP_PLAYED = 50;

class Store {
  constructor(file) {
    this.file = file;
    this.items = [];
    this.current = null;      // key of the entry on screen, or last on screen
    this.pos = 0;             // seconds into it, for picking up again
    this.volume = 100;
    this.repeat = "off";      // off | all | one
    this.keys = true;         // the picture on the keyboard too
    this.done = false;        // the list ran out; the current entry has been seen
    this.rev = 1;             // moves whenever the page has to redraw the list
    this.undoState = null;
    this.seq = 0;
    if (file) this.load();
  }

  load() {
    let s;
    try { s = JSON.parse(fs.readFileSync(this.file, "utf8")); } catch (e) { return; }
    this.items = (Array.isArray(s.items) ? s.items : []).filter((x) => x && x.key && x.url);
    this.current = this.items.some((x) => x.key === s.current) ? s.current : null;
    this.pos = Number(s.pos) > 0 ? Number(s.pos) : 0;
    if (Number.isFinite(s.volume)) this.volume = Math.min(130, Math.max(0, s.volume));
    if (["off", "all", "one"].includes(s.repeat)) this.repeat = s.repeat;
    this.keys = s.keys !== false;
    this.done = !!s.done;
  }

  // Written beside and renamed over, so a power cut leaves the old list rather
  // than half of the new one.
  save() {
    if (!this.file) return;
    const body = JSON.stringify({
      items: this.items, current: this.current, pos: this.pos,
      volume: this.volume, repeat: this.repeat, keys: this.keys, done: this.done,
    }, null, 1);
    fs.writeFileSync(this.file + ".tmp", body);
    fs.renameSync(this.file + ".tmp", this.file);
  }

  newKey() {
    return Date.now().toString(36) + "-" + (++this.seq).toString(36) + Math.random().toString(36).slice(2, 5);
  }

  changed() { this.rev++; this.save(); }
  index(key) { return this.items.findIndex((x) => x.key === key); }
  get(key) { return this.items.find((x) => x.key === key) || null; }
  get at() { return this.current ? this.index(this.current) : -1; }
  upcoming() { return this.items.slice(this.at + 1); }

  // One entry per video. A link that is in the list already gives back that
  // entry: one that has been played, or that is wanted sooner, is moved. The one
  // on screen stays where it is.
  gather(entries, sooner) {
    const out = [], fresh = [];
    for (const e of entries) {
      if (out.some((x) => x.url === e.url)) continue;
      let it = this.items.find((x) => x.url === e.url);
      if (!it) fresh.push(it = Object.assign({ title: "", id: "", gain: null }, e, { key: this.newKey() }));
      else {
        if (typeof e.gain === "number") it.gain = e.gain;
        const i = this.items.indexOf(it);
        if (it.key !== this.current && (sooner || i < this.at)) {
          this.items.splice(i, 1);
          it.played = false;
          fresh.push(it);
        }
      }
      out.push(it);
    }
    return { out, fresh };
  }

  // where: "next" (right after the one on screen) or "end". Returns the entries
  // the caller asked for, whether they were new or not.
  add(entries, where) {
    const { out, fresh } = this.gather(entries, where === "next");
    if (where === "next") this.items.splice(this.at + 1, 0, ...fresh);
    else this.items.push(...fresh);
    this.changed();
    return out;
  }

  // The rest of a playlist, arriving after its first entry is already in place.
  follow(key, entries) {
    const { fresh } = this.gather(entries.filter((e) => e.url !== (this.get(key) || {}).url), false);
    const at = this.index(key);
    this.items.splice(at < 0 ? this.items.length : at + 1, 0, ...fresh);
    this.changed();
    return fresh.length;
  }

  setCurrent(key, pos) {
    this.current = key;
    this.pos = pos || 0;
    this.done = false;
    const extra = this.at - KEEP_PLAYED;
    if (extra > 0) this.items.splice(0, extra);
    this.changed();
  }

  // What follows the one on screen. `forced` is the next button, which leaves a
  // repeat-one; the end of the video does not.
  after(forced) {
    if (this.repeat === "one" && !forced && this.current) return this.get(this.current);
    const n = this.items[this.at + 1];
    if (n) return n;
    return this.repeat === "all" && this.items.length ? this.items[0] : null;
  }

  // The list ran out. Playing again goes on to whatever was added since, or
  // starts the last one over.
  finish() { this.done = true; this.pos = 0; this.changed(); }
  resume() {
    const cur = this.get(this.current);
    if (this.done) return { item: this.items[this.at + 1] || cur, pos: 0 };
    return { item: cur || this.items[0] || null, pos: cur ? this.pos : 0 };
  }

  before() { return this.at > 0 ? this.items[this.at - 1] : null; }

  remember(what) { this.undoState = { what, items: this.items.slice() }; }

  remove(key) {
    const i = this.index(key);
    if (i < 0) return false;
    this.remember("remove");
    this.items.splice(i, 1);
    if (this.current === key) {
      // The place in the list survives the entry: what came before it is still
      // "played", so the next one is the one that followed.
      this.current = i > 0 ? this.items[i - 1].key : null;
      this.pos = 0;
    }
    this.changed();
    return true;
  }

  // Everything but the one on screen, when there is one on screen.
  clear(keepCurrent) {
    const cur = keepCurrent ? this.get(this.current) : null;
    if (this.items.length === (cur ? 1 : 0)) return 0;
    this.remember("clear");
    const n = this.items.length - (cur ? 1 : 0);
    this.items = cur ? [cur] : [];
    if (!cur) { this.current = null; this.pos = 0; }
    this.changed();
    return n;
  }

  // In front of `before`, or at the end when it is null. Never above the entry
  // on screen: up there it would count as already played.
  move(key, before) {
    const from = this.index(key);
    if (from < 0 || key === before || key === this.current) return false;
    const [item] = this.items.splice(from, 1);
    let to = before ? this.index(before) : this.items.length;
    if (to < 0) to = this.items.length;
    to = Math.max(this.at + 1, to);
    this.items.splice(to, 0, item);
    this.changed();
    return true;
  }

  shuffle(random) {
    const rnd = random || Math.random;
    const start = this.at + 1;
    const rest = this.items.slice(start);
    if (rest.length < 2) return 0;
    this.remember("shuffle");
    for (let i = rest.length - 1; i > 0; i--) {
      const j = Math.floor(rnd() * (i + 1));
      [rest[i], rest[j]] = [rest[j], rest[i]];
    }
    this.items.splice(start, rest.length, ...rest);
    this.changed();
    return rest.length;
  }

  // Back to the list as it was, plus anything added in the meantime. Playback
  // is not touched.
  undo() {
    const u = this.undoState;
    if (!u) return "";
    this.undoState = null;
    const old = new Set(u.items.map((x) => x.key));
    this.items = u.items.concat(this.items.filter((x) => !old.has(x.key)));
    this.changed();
    return u.what;
  }
}

module.exports = { Store, KEEP_PLAYED };

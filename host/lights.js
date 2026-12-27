// Lights around the desk that show the picture too, where there are some: this tells
// desk-lights (github.com/satomasahiro2005/desk-lights) which window it is in. It does
// the rest, and what it shows while nothing plays here is its own business.
"use strict";

const http = require("http");

const EVERY = 4000;              // in case it was started after the player

class Lights {
  // now: says { window, paused, on } while the player is open. changed: called when the
  // lights have come or gone.
  constructor(now, changed, dry, port = 8778) {
    Object.assign(this, { now, changed, port, here: false, said: "", at: 0 });
    if (dry) this.tell = () => {}; else setInterval(() => this.tell(), EVERY).unref();
  }

  tell() {
    const now = this.now() || { window: "" };
    const what = JSON.stringify(now);
    if (what === this.said && (!now.window || Date.now() - this.at < EVERY - 100)) return;
    [this.said, this.at] = [what, Date.now()];
    this.ask(what).then((here) => {
      if (here === this.here) return;
      this.here = here;
      this.changed();
    });
  }

  ask(what) {
    return new Promise((resolve) => {
      const req = http.request({ host: "127.0.0.1", port: this.port, path: "/video", method: "POST", timeout: 1500 }, (res) => {
        let b = "";
        res.on("data", (d) => { b += d; });
        res.on("end", () => { try { resolve(JSON.parse(b).lights === true); } catch (e) { resolve(false); } });
      });
      req.on("timeout", () => req.destroy());
      req.on("error", () => resolve(false));
      req.end(what);
    });
  }
}

module.exports = { Lights };

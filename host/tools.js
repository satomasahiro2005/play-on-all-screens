// Where mpv and yt-dlp are on this machine: what setup put next to this
// folder, then whatever the user already has.
"use strict";

const fs = require("fs");
const path = require("path");

const E = process.env;
const BIN = path.join(__dirname, "..", "bin");
const PLACES = {
  mpv: [
    path.join(BIN, "mpv", "mpv.exe"),
    path.join(E.ProgramFiles || "", "MPV Player", "mpv.exe"),
    path.join(E.ProgramFiles || "", "mpv", "mpv.exe"),
    path.join(E.LOCALAPPDATA || "", "Programs", "mpv", "mpv.exe"),
    path.join(E.USERPROFILE || "", "scoop", "apps", "mpv", "current", "mpv.exe"),
  ],
  "yt-dlp": [
    path.join(BIN, "yt-dlp.exe"),
    path.join(E.USERPROFILE || "", "bin", "yt-dlp.exe"),
    path.join(E.USERPROFILE || "", "scoop", "apps", "yt-dlp", "current", "yt-dlp.exe"),
  ],
  ffmpeg: [
    path.join(BIN, "ffmpeg.exe"),
    path.join(E.LOCALAPPDATA || "", "Microsoft", "WinGet", "Links", "ffmpeg.exe"),
  ],
};

function find(name, chosen) {
  const onPath = (E.PATH || E.Path || "").split(path.delimiter).filter(Boolean).map((d) => path.join(d.replace(/"/g, ""), name + ".exe"));
  return [chosen, ...PLACES[name], ...onPath].find((f) => f && fs.existsSync(f)) || "";
}

module.exports = { find, BIN };

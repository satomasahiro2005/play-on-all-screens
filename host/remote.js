"use strict";
const $ = (id) => document.getElementById(id);
const PLAY = "M8 5.5v13l10.5-6.5z", PAUSE = "M8 6v12M16 6v12";
const svg = (d) => '<svg viewBox="0 0 24 24"><path d="' + d + '"/></svg>';
const NEXT = svg("M4 6h11M4 11h8M4 16h6M15 12v7l5.5-3.5z"), BIN = svg("M5 7h14M10 7V4.5h4V7M7 7l.8 12.5h8.4L17 7");
const GRIP = svg("M5 9h14M5 15h14"), BARS = svg("M7 10v8M12 6v12M17 12v6"), GO = svg(PLAY).replace("<svg", "<svg class=\"solid\"");

let state = null;
let list = { items: [], current: null };
let late = null;               // a list that arrived while a finger was on this one
let holding = null;            // seek, vol, drag or swipe
let hush = false;              // the click that ends a gesture
let reach = null;              // a row to bring into view once it is there

document.body.classList.toggle("popup", parent !== window);

/* ---- talking to the server ---- */
async function post(path, body) {
  try {
    const j = await (await fetch(path, { method: "POST", body: JSON.stringify(body) })).json();
    if (!j.ok) toast(j.error || "That didn't work");
    return j;
  } catch (e) { toast("Can't reach the PC"); return { ok: false }; }
}
const cmd = (name, extra) => post("/api/cmd", Object.assign({ name }, extra));
// The popup pauses the video in its tab when this one starts.
const begin = (name, extra) => { if (parent !== window) parent.postMessage({ started: true }, "*"); return cmd(name, extra); };
const toggle = () => (state && state.phase !== "closed" && !state.paused ? cmd : begin)("pause");

let toastT;
function toast(text, undo) {
  $("toast").firstElementChild.textContent = text;
  $("undo").hidden = !undo;
  $("toast").classList.add("on");
  clearTimeout(toastT);
  toastT = setTimeout(() => $("toast").classList.remove("on"), undo ? 7000 : 2500);
}
$("undo").onclick = () => { $("toast").classList.remove("on"); cmd("undo"); };

const playNext = (key) => { reach = key; cmd("next_up", { key }); };
const remove = async (key) => { if ((await cmd("remove", { key })).ok) toast("Removed", true); };

/* ---- drawing ---- */
const clock = (s) => {
  s = Math.max(0, Math.floor(s || 0));
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  return (h ? h + ":" + String(m).padStart(2, "0") : m) + ":" + String(s % 60).padStart(2, "0");
};
const fill = (el) => el.style.setProperty("--v", (el.value / el.max) * 100 + "%");

function render() {
  const s = state;
  if (!s) return;
  $("count").textContent = s.count ? s.index + 1 + " of " + s.count : "";
  $("top").hidden = !s.count;
  // In the popup a play button with nothing on would be taken for the one that
  // plays the tab. The entry itself is what carries on from last time.
  $("bar").hidden = !s.count || (parent !== window && s.phase === "closed");
  $("note").textContent = s.expanding ? "Loading the playlist" : s.count ? "" : "Nothing queued";
  $("note").hidden = !s.expanding && !!s.count;
  if (holding !== "seek") { $("tpos").textContent = s.live ? "LIVE" : clock(s.pos); $("seek").value = s.duration ? (s.pos / s.duration) * 1000 : 0; fill($("seek")); }
  $("tdur").textContent = s.live ? "" : clock(s.duration);
  $("seek").disabled = s.phase === "closed" || s.live;
  $("seek").style.visibility = s.live ? "hidden" : "";
  $("tpos").title = s.live ? "Back to live" : "";
  if (holding !== "vol") { $("vol").value = s.muted ? 0 : s.volume; fill($("vol")); }
  $("waves").setAttribute("d", s.muted ? "M16 10l4 4M20 10l-4 4" : "M15.5 9.5a3.6 3.6 0 0 1 0 5M18 7a7 7 0 0 1 0 10");
  $("playpath").setAttribute("d", s.phase === "loading" || (s.phase === "playing" && !s.paused) ? PAUSE : PLAY);
  $("play").firstElementChild.style.strokeWidth = $("playpath").getAttribute("d") === PAUSE ? 3 : "";
  $("keys").hidden = s.keys === null || s.keys === undefined;
  $("keys").classList.toggle("on", !!s.keys);
  $("repeat").classList.toggle("on", s.repeat !== "off");
  $("one").style.display = s.repeat === "one" ? "" : "none";
  $("repeat").title = { off: "Repeat", all: "Repeating all", one: "Repeating one" }[s.repeat];
  $("stop").style.visibility = s.phase === "closed" ? "hidden" : "";

  // A phone looking at this has already found it.
  const here = /^(127\.0\.0\.1|localhost)$/.test(location.hostname) && s.remote;
  $("here").hidden = !here;
  if (here) {
    const at = s.remote.replace("http://", "");
    $("here").firstElementChild.textContent = $("qr").lastElementChild.textContent = at;
    const src = "/qr.svg?" + at, img = $("qr").querySelector("img");
    if (img.getAttribute("src") !== src) img.src = src;
    // Nothing queued leaves room for it, so it is simply there.
    const roomy = !s.count;
    if ($("qr").classList.contains("inline") !== roomy) {
      $("qr").classList.toggle("inline", roomy);
      $("qr").hidden = !roomy;
      (roomy ? $("note").parentElement : document.body).append($("qr"));
    }
  }
  mark();
  // The extension's popup, which this sits in, has buttons that depend on it.
  if (parent !== window) {
    const no = list.items.find((x) => /sign in|log in|members|confirm your age|needs to be reloaded/i.test(x.error));
    parent.postMessage({ count: s.count, refused: no ? { key: no.key, site: no.id ? "youtube.com" : "nicovideo.jp" } : null }, "*");
  }
}

// Done to the rows that are there; they are only made again when the list changes.
function mark() {
  for (const li of $("list").children) {
    const now = !!state && li.dataset.key === state.key, was = li.classList.contains("now");
    li.classList.toggle("now", now);
    if (now) li.querySelector(".pic svg").outerHTML = state.phase === "closed" || state.paused ? GO : BARS;
    if (now || was) li.querySelector(".s").textContent = now && state.phase === "loading" ? "Loading" : li.dataset.error;
    if (now && !was) show(li);
  }
}

function icon(cls, title, html, click) {
  const b = document.createElement("button");
  b.className = "i " + cls; b.title = title; b.innerHTML = html;
  if (click) b.onclick = click;
  return b;
}

function row(it) {
  const li = document.createElement("li");
  li.dataset.key = it.key;
  li.dataset.error = it.error;
  li.className = (it.played ? "played" : "") + (it.error ? " failed" : "") + (it.key === list.current ? " now" : "");
  const under = document.createElement("div");
  under.className = "under"; under.innerHTML = NEXT + BIN;
  const fg = document.createElement("div"); fg.className = "fg";
  const hit = document.createElement("button"); hit.className = "hit";
  const pic = document.createElement("span"); pic.className = "pic"; pic.innerHTML = BARS;
  if (it.id) {
    const img = document.createElement("img");
    img.loading = "lazy"; img.alt = ""; img.draggable = false;   // before src, or it is too late
    img.src = "https://i.ytimg.com/vi/" + it.id + "/mqdefault.jpg";
    pic.append(img);
  }
  const text = document.createElement("span"); text.style.minWidth = 0;
  const t = document.createElement("span"); t.className = "t"; t.textContent = it.title;
  const s = document.createElement("span"); s.className = "s"; s.textContent = it.error;
  text.append(t, s); hit.append(pic, text);
  hit.onclick = () => {
    if (hush) return;
    if (state && it.key === state.key && state.phase !== "closed") toggle(); else begin("play", { key: it.key });
  };
  const quick = document.createElement("span"); quick.className = "quick";
  quick.append(icon("", "Play next", NEXT, () => playNext(it.key)), icon("", "Remove", BIN, () => remove(it.key)));
  const grip = icon("handle", "Drag to reorder", GRIP);
  fg.append(hit, quick, grip);
  li.append(under, fg);
  swipe(li, fg);
  drag(li, grip);
  return li;
}

function draw() {
  const at = $("scroll").scrollTop;
  $("list").replaceChildren(...list.items.map(row));
  $("scroll").scrollTop = at;
  if (reach) { const r = [...$("list").children].find((x) => x.dataset.key === reach); if (r) { show(r); reach = null; } }
}
function show(li) {
  const a = li.getBoundingClientRect(), b = $("scroll").getBoundingClientRect();
  if (a.top < b.top || a.bottom > b.bottom) $("scroll").scrollTop += a.top - b.top;
}
function setList(l) {
  if (holding === "drag" || holding === "swipe") { late = l; return; }
  list = l; draw(); mark();
}
function release() {
  holding = null; hush = true;
  setTimeout(() => { hush = false; }, 300);
  if (late) { const l = late; late = null; setTimeout(() => setList(l)); }
}

/* ---- swipe a row: right plays it next, left removes it ---- */
function swipe(li, fg) {
  let x, y, dx = 0, on = false;
  const FAR = 90;
  fg.addEventListener("pointerdown", (e) => { if (e.pointerType !== "mouse" && !e.target.closest(".i")) { x = e.clientX; y = e.clientY; dx = 0; on = true; } });
  fg.addEventListener("pointermove", (e) => {
    if (!on) return;
    const mx = e.clientX - x;
    if (holding !== "swipe") {
      if (Math.abs(e.clientY - y) > 10) { on = false; return; }
      if (Math.abs(mx) < 12) return;
      holding = "swipe"; fg.setPointerCapture(e.pointerId);
    }
    dx = mx;
    fg.style.transform = "translateX(" + Math.sign(dx) * Math.min(Math.abs(dx), FAR + (Math.abs(dx) - FAR) * .2) + "px)";
    li.classList.toggle("right", dx > FAR); li.classList.toggle("left", dx < -FAR);
  });
  const end = () => {
    if (!on) return;
    on = false;
    if (holding !== "swipe") return;
    fg.style.transition = "transform .15s"; fg.style.transform = "";
    setTimeout(() => { fg.style.transition = ""; }, 160);
    release();
    if (dx > FAR) playNext(li.dataset.key); else if (dx < -FAR) remove(li.dataset.key);
  };
  fg.addEventListener("pointerup", end); fg.addEventListener("pointercancel", end);
}

/* ---- hold the grip, let go anywhere ---- */
function drag(li, grip) {
  grip.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    const rows = [...$("list").children], box = $("scroll"), r = li.getBoundingClientRect(), dy = e.clientY - r.top;
    const ghost = li.cloneNode(true); ghost.classList.add("ghost");
    ghost.style.cssText = "width:" + r.width + "px;left:" + r.left + "px;list-style:none";
    const line = document.createElement("div"); line.className = "dropline";
    line.style.cssText = "width:" + r.width + "px;left:" + r.left + "px";
    document.body.append(ghost, line);
    li.classList.add("dragging"); holding = "drag"; grip.setPointerCapture(e.pointerId);
    let before = li.dataset.key, last = e.clientY;
    const place = () => {
      ghost.style.top = last - dy + "px";
      const slot = rows.find((x) => { const b = x.getBoundingClientRect(); return last < b.top + b.height / 2; });
      before = slot ? slot.dataset.key : null;
      line.style.top = (slot ? slot.getBoundingClientRect().top : rows[rows.length - 1].getBoundingClientRect().bottom) - 1 + "px";
    };
    // Held near an edge it keeps scrolling, so a long list can be crossed.
    const roll = setInterval(() => {
      const b = box.getBoundingClientRect(), by = last < b.top + 40 ? -9 : last > b.bottom - 40 ? 9 : 0;
      if (by) { box.scrollTop += by; place(); }
    }, 16);
    place();
    const move = (m) => { last = m.clientY; place(); };
    const up = () => {
      clearInterval(roll); ghost.remove(); line.remove(); li.classList.remove("dragging");
      grip.removeEventListener("pointermove", move); grip.removeEventListener("pointerup", up); grip.removeEventListener("pointercancel", up);
      release();
      const after = li.nextElementSibling;
      if (before !== li.dataset.key && before !== (after ? after.dataset.key : null)) cmd("move", { key: li.dataset.key, before });
    };
    grip.addEventListener("pointermove", move); grip.addEventListener("pointerup", up); grip.addEventListener("pointercancel", up);
  });
}

/* ---- controls ---- */
$("play").onclick = toggle;
$("next").onclick = () => cmd("next");
$("prev").onclick = () => cmd("prev");
$("mute").onclick = () => cmd("mute");
$("stop").onclick = () => cmd("stop");
$("tpos").onclick = () => { if (state.live) begin("live"); };
$("shuffle").onclick = async () => { const r = await cmd("shuffle"); if (r.count) toast("Shuffled", true); };
$("keys").onclick = () => cmd("keys");
$("repeat").onclick = () => cmd("repeat", { value: { off: "all", all: "one", one: "off" }[state.repeat] });
$("clear").onclick = async () => { const r = await cmd("clear"); if (r.count) toast(r.count + " removed", true); };
$("showqr").onclick = () => { $("qr").hidden = false; };
$("hideqr").onclick = () => { $("qr").hidden = true; };

for (const [id, send] of [["seek", (v) => cmd("seek", { value: (v / 1000) * state.duration })], ["vol", (v) => cmd("volume", { value: +v })]]) {
  const el = $(id);
  el.addEventListener("pointerdown", () => { holding = id; });
  el.addEventListener("input", () => { holding = id; fill(el); if (id === "seek") $("tpos").textContent = clock((el.value / 1000) * state.duration); });
  el.addEventListener("change", async () => { await send(el.value); holding = null; });
  el.addEventListener("pointerup", () => setTimeout(() => { if (holding === id) holding = null; }, 600));
}

/* ---- adding ---- */
const link = () => ($("url").value.match(/https?:\/\/\S+/) || [$("url").value.trim()])[0];
$("url").addEventListener("input", () => {
  const u = link();
  $("how").hidden = !u;
  $("wholewrap").hidden = !(/[?&]list=/.test(u) && /[?&]v=|youtu\.be\//.test(u));
});
async function add(where) {
  const url = link();
  if (!url) return;
  const playlist = !$("wholewrap").hidden && $("whole").checked;
  $("url").value = ""; $("how").hidden = true; $("url").blur();
  const r = await post("/api/add", { url, where, playlist });
  if (r.ok) { reach = r.key; draw(); mark(); }
}
$("add").addEventListener("submit", (e) => { e.preventDefault(); add("end"); });
document.querySelectorAll("#how button[type=button]").forEach((b) => { b.onclick = () => add(b.dataset.where); });
addEventListener("message", (e) => {
  if (parent !== window && e.source === parent && e.data && typeof e.data.play === "string") begin("play", { key: e.data.play });
});

/* ---- changes arrive as they happen ---- */
(function listen() {
  const es = new EventSource("/api/events");
  es.addEventListener("list", (e) => setList(JSON.parse(e.data)));
  es.addEventListener("state", (e) => { state = JSON.parse(e.data); render(); });
  es.onerror = () => { if (es.readyState === 2) setTimeout(listen, 1500); };
})();

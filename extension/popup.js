const $ = (id) => document.getElementById(id);
const buttons = [...document.querySelectorAll("[data-where]")];
const ask = (msg) => chrome.runtime.sendMessage(msg).catch((e) => ({ ok: false, error: String(e) }));
let tab = null;
let refused = "";              // the entry YouTube wants a signed-in viewer for

$("install").onclick = () => { chrome.tabs.create({ url: "welcome.html" }); window.close(); };
$("signin").onclick = async () => {
  const key = refused;
  if (!(await chrome.permissions.request({ permissions: ["cookies"] }))) return;
  $("signin").hidden = true;
  await ask({ type: "signin" });
  $("remote").contentWindow.postMessage({ play: key }, "*");
};

// The queue below says how much is in it; until it does, go by last time.
function queued(n) { document.querySelector(".where").classList.toggle("first", !n); }
addEventListener("message", (e) => {
  if (e.source !== $("remote").contentWindow) return;
  if (e.data.started && tab) ask({ type: "pause", tab });
  if (typeof e.data.count !== "number") return;
  queued(e.data.count);
  refused = e.data.refused || "";
  $("signin").hidden = !refused || !!chrome.cookies;
  chrome.storage.local.set({ count: e.data.count });
});

async function start() {
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const url = (tab && tab.url) || "";
  const { settings = {}, count = 0 } = await chrome.storage.local.get(["settings", "count"]);
  queued(count);
  for (const id of ["playlist", "ytLoudness"]) {
    $(id).checked = !!settings[id];
    $(id).onchange = async () => {
      const now = (await chrome.storage.local.get("settings")).settings || {};
      now[id] = $(id).checked;
      chrome.storage.local.set({ settings: now });
    };
  }
  const id = (/[?&]v=([\w-]{11})/.exec(url) || /(?:youtu\.be|\/shorts|\/live)\/([\w-]{11})/.exec(url) || [])[1];
  const pic = id ? "https://i.ytimg.com/vi/" + id + "/mqdefault.jpg" : (tab && tab.favIconUrl) || "";
  if (pic) $("thumb").src = pic;
  $("name").textContent = ((tab && tab.title) || "").replace(/^\(\d+\)\s*/, "").replace(/ - YouTube$/, "");
  $("listrow").hidden = !/[?&]list=/.test(url);
  const playable = /^https?:/.test(url);
  for (const b of buttons) b.disabled = !playable;

  // Opening this is a good sign that the video in the tab is about to be asked
  // for, so finding out where it is starts now.
  const r = await ask({ type: "wake", tab });
  if (r && r.ok) $("remote").src = r.page;
  else if (r && /native messaging host/i.test(r.error || "")) {
    document.body.classList.add("missing");
    $("install").hidden = false;
  } else $("error").textContent = (r && r.error) || "No reply from the host";
}

for (const b of buttons) {
  b.onclick = async () => {
    $("error").textContent = "";
    b.disabled = true;
    const r = await ask({ type: "add", where: b.dataset.where, tab });
    b.disabled = false;
    if (!r || !r.ok) $("error").textContent = (r && r.error) || "No reply from the host";
  };
}
start();

const $ = (id) => document.getElementById(id);
const buttons = [...document.querySelectorAll("[data-where]")];
const ask = (msg) => chrome.runtime.sendMessage(msg).catch((e) => ({ ok: false, error: String(e) }));
let tab = null;
let refused = null;            // { key, site }: an entry that needs a signed-in viewer
const NAMES = { "youtube.com": "YouTube", "nicovideo.jp": "Niconico" };
const access = (site) => ({ permissions: ["cookies"], origins: ["*://*." + site + "/*"] });

$("install").onclick = () => { chrome.tabs.create({ url: "welcome.html" }); window.close(); };
$("signin").onclick = async () => {
  const { key, site } = refused;
  if (!(await chrome.permissions.request(access(site)))) return;
  $("signin").hidden = true;
  await ask({ type: "signin", site });
  $("remote").contentWindow.postMessage({ play: key }, "*");
};

// The queue below says how much is in it; until it does, go by last time.
function queued(n) { document.querySelector(".where").classList.toggle("first", !n); }
addEventListener("message", (e) => {
  if (e.source !== $("remote").contentWindow) return;
  if (e.data.started && tab) ask({ type: "pause", tab });
  if (typeof e.data.count !== "number") return;
  queued(e.data.count);
  refused = NAMES[(e.data.refused || {}).site] ? e.data.refused : null;
  if (!refused) $("signin").hidden = true;
  else chrome.permissions.contains(access(refused.site)).then((has) => {
    $("signin").textContent = "Use my " + NAMES[refused.site] + " sign-in";
    $("signin").hidden = has;
  });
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
  // The background does the rest: this window can close while Chrome asks.
  chrome.permissions.contains({ origins: ["*://*.youtube.com/*"] }).then((has) => { $("onYouTube").checked = has && !!settings.onYouTube; });
  $("onYouTube").onchange = async () => {
    const on = $("onYouTube").checked;
    const now = (await chrome.storage.local.get("settings")).settings || {};
    chrome.storage.local.set({ settings: Object.assign(now, { onYouTube: on }) });
    if (on && !(await chrome.permissions.request({ origins: ["*://*.youtube.com/*"] }))) { $("onYouTube").checked = false; return; }
    ask({ type: "youtube", on });
  };
  const id = (/[?&]v=([\w-]{11})/.exec(url) || /(?:youtu\.be|\/shorts|\/live)\/([\w-]{11})/.exec(url) || [])[1];
  const pic = id ? "https://i.ytimg.com/vi/" + id + "/mqdefault.jpg" : (tab && tab.favIconUrl) || "";
  if (pic) $("thumb").src = pic;
  $("name").textContent = ((tab && tab.title) || "").replace(/^\(\d+\)\s*/, "").replace(/ - YouTube$/, "");
  $("listrow").hidden = !/[?&]list=/.test(url);
  const playable = /^https?:/.test(url);
  for (const b of buttons) b.disabled = !playable;

  // Opening this on a video is a good sign that it is about to be asked for, so
  // finding out where it is starts now. Other pages are nobody's business yet.
  const video = /^https:\/\/([\w-]+\.)*(youtube\.com|youtu\.be|nicovideo\.jp)\//.test(url);
  const r = await ask({ type: "wake", tab: video ? tab : null });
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

const HOST = "ai.nemut.mpv_bridge";
const SERVER = "http://127.0.0.1:8777";

// Some videos are only given to a signed-in viewer. Once the user has agreed to
// it, their session for the site being played goes to the app on this PC. An
// explicit list, so that playing from one site never hands over another's.
const COOKIE_DOMAINS = {
  "youtube.com": ["youtube.com"],
  "youtu.be": ["youtube.com"],
  "nicovideo.jp": ["nicovideo.jp"],
};

function cookieDomainsFor(url) {
  let host;
  try {
    host = new URL(url).hostname;
  } catch (e) {
    return [];
  }
  for (const key of Object.keys(COOKIE_DOMAINS)) {
    if (host === key || host.endsWith("." + key)) return COOKIE_DOMAINS[key];
  }
  return [];
}

async function collectCookies(url) {
  if (!chrome.cookies) return [];      // asked for only once a video needs it
  const domains = cookieDomainsFor(url);
  if (!domains.length) return [];
  const out = [];
  for (const d of domains) {
    try {
      const got = await chrome.cookies.getAll({ domain: d });
      for (const c of got) {
        out.push({
          name: c.name,
          value: c.value,
          // chrome.cookies drops the leading dot but keeps hostOnly, and that
          // distinction is what the Netscape file encodes in the domain field.
          domain: c.hostOnly ? c.domain : (c.domain.startsWith(".") ? c.domain : "." + c.domain),
          path: c.path,
          secure: c.secure,
          expirationDate: c.expirationDate,
        });
      }
    } catch (e) {
      /* no permission for that domain: play without it and let yt-dlp complain */
    }
  }
  return out;
}

// YouTube renews part of the session every few minutes while it is open, and
// what was handed over before then stops working. So once the user has agreed to
// share it, the app is told of each renewal - or a video added from the phone
// an hour later would be asked for with a session that is no longer one.
let renewal;
function followSession() {
  if (!chrome.cookies || !chrome.cookies.onChanged || followSession.on) return;
  followSession.on = true;
  chrome.cookies.onChanged.addListener(({ cookie, removed }) => {
    if (removed || !/PSIDTS$/.test(cookie.name) || !/(^|\.)youtube\.com$/.test(cookie.domain)) return;
    clearTimeout(renewal);
    renewal = setTimeout(async () => {
      const cookies = await collectCookies(YOUTUBE);
      fetch(SERVER + "/api/warm", { method: "POST", body: JSON.stringify({ cookies }) }).catch(() => {});
    }, 500);
  });
}

async function host(msg) {
  try {
    return (await chrome.runtime.sendNativeMessage(HOST, msg)) || { ok: false, error: "No reply from the host" };
  } catch (e) {
    return { ok: false, error: String((e && e.message) || e) };
  }
}

// Straight to the server when it is up. Going through the host means Chrome
// starting a process for every press, which is most of a second.
async function deliver(body) {
  try {
    const r = await fetch(SERVER + "/api/add", { method: "POST", body: JSON.stringify(body) });
    return await r.json();
  } catch (e) {
    return host(Object.assign({ action: "add" }, body));
  }
}

function flash(ok) {
  chrome.action.setBadgeBackgroundColor({ color: ok ? "#27ae60" : "#c0392b" });
  chrome.action.setBadgeText({ text: ok ? "OK" : "NG" });
  setTimeout(() => chrome.action.setBadgeText({ text: "" }), 2500);
}

async function pauseTab(tabId) {
  try {
    await chrome.scripting.executeScript({
      target: { tabId },
      func: () => { for (const v of document.querySelectorAll("video")) if (!v.paused) v.pause(); },
    });
  } catch (e) { /* the tab may not allow scripting; it plays in mpv all the same */ }
}

// YouTube does not change the audio: the player turns it down on playback by
// how far the video is over the target. The number is only in the page. Asked
// of the player rather than ytInitialPlayerResponse, which still describes the
// first video of the tab after moving on to another one.
async function readGain(tabId) {
  try {
    const [hit] = await chrome.scripting.executeScript({
      target: { tabId }, world: "MAIN",
      func: () => {
        const p = document.getElementById("movie_player");
        const r = (p && p.getPlayerResponse && p.getPlayerResponse()) || window.ytInitialPlayerResponse;
        const a = r && r.playerConfig && r.playerConfig.audioConfig;
        const v = a && (typeof a.loudnessDb === "number" ? a.loudnessDb : a.perceptualLoudnessDb);
        return typeof v === "number" ? v : null;
      },
    });
    // It only ever turns down.
    return hit && typeof hit.result === "number" ? Math.min(0, -hit.result) : null;
  } catch (e) { return null; }
}

async function add(tab, where) {
  if (!tab || !/^https?:/.test(tab.url || "")) return { ok: false, error: "This page can't be played" };
  const { settings = {} } = await chrome.storage.local.get("settings");
  const [cookies, gain] = await Promise.all([collectCookies(tab.url), settings.ytLoudness ? readGain(tab.id) : null]);
  if (where === "now") pauseTab(tab.id);
  return deliver({
    where, url: tab.url, playlist: !!settings.playlist, gain, cookies,
    title: (tab.title || "").replace(/^\(\d+\)\s*/, "").replace(/ - YouTube$/, ""),
  });
}

// The buttons in YouTube's player. Registered rather than in the manifest, so
// that nobody is asked for access to the site who has not turned them on.
const YOUTUBE = "https://www.youtube.com/*";
async function youtubeButtons(on) {
  await chrome.scripting.unregisterContentScripts({ ids: ["youtube"] }).catch(() => {});
  if (!on || !(await chrome.permissions.contains({ origins: [YOUTUBE] }))) return;
  await chrome.scripting.registerContentScripts([{ id: "youtube", matches: [YOUTUBE], js: ["youtube.js"], runAt: "document_idle" }]);
  for (const t of await chrome.tabs.query({ url: YOUTUBE })) chrome.scripting.executeScript({ target: { tabId: t.id }, files: ["youtube.js"] }).catch(() => {});
}

chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason === "install") chrome.tabs.create({ url: "welcome.html" });
  // An update forgets what was registered.
  const { settings = {} } = await chrome.storage.local.get("settings");
  if (settings.onYouTube) youtubeButtons(true);
});

followSession();
chrome.permissions.onAdded.addListener(async ({ origins = [] }) => {
  followSession();
  if (!origins.some((o) => o.includes("youtube.com"))) return;
  const { settings = {} } = await chrome.storage.local.get("settings");
  if (settings.onYouTube) youtubeButtons(true);
});

chrome.commands.onCommand.addListener(async (cmd) => {
  if (cmd !== "play-in-mpv") return;
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  flash((await add(tab, "now")).ok);
});

chrome.runtime.onMessage.addListener((req, sender, reply) => {
  if (req.type === "add") add(req.tab || sender.tab, req.where).then(reply);
  else if (req.type === "youtube") youtubeButtons(req.on).then(() => reply({ ok: true }), (e) => reply({ ok: false, error: String(e) }));
  else if (req.type === "wake") host({ action: "wake", url: (req.tab && req.tab.url) || "" }).then(reply);
  else if (req.type === "pause") pauseTab(req.tab.id).then(() => reply({ ok: true }));
  else if (req.type === "signin") {
    collectCookies("https://www." + req.site + "/").then((cookies) => fetch(SERVER + "/api/warm", { method: "POST", body: JSON.stringify({ cookies }) }))
      .then(() => reply({ ok: true }), (e) => reply({ ok: false, error: String(e) }));
  } else return false;
  return true;
});

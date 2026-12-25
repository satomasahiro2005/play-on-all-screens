const $ = (id) => document.getElementById(id);
$("download").href = SETUP;

// Setup finishing is noticed from here, so there is nothing to come back and press.
async function look() {
  const r = await chrome.runtime.sendMessage({ type: "wake" }).catch(() => null);
  if (!r || !r.ok) return setTimeout(look, 2000);
  $("app").classList.add("done");
  $("use").classList.remove("off");
}

chrome.runtime.getPlatformInfo().then((p) => {
  if (p.os === "win") return look();
  $("get").hidden = true;
  $("other").hidden = false;
});

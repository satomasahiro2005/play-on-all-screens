// The two buttons in YouTube's own player. Only there once it has been asked
// for in the popup, because it needs access to the site.
(() => {
  document.querySelectorAll(".mpvb-button").forEach((x) => x.remove());   // from before the extension was reloaded
  const NS = "http://www.w3.org/2000/svg";
  const el = (name, at, ...inside) => {
    const e = document.createElementNS(NS, name);
    for (const k in at) e.setAttribute(k, at[k]);
    e.append(...inside);
    return e;
  };
  const note = document.createElement("div");
  note.style.cssText = "position:absolute;right:16px;bottom:72px;z-index:70;padding:8px 14px;border-radius:8px;background:rgba(0,0,0,.8);color:#fff;font:14px sans-serif;pointer-events:none";
  let t;
  const say = (s) => {
    note.textContent = s;
    const p = document.querySelector("#movie_player");
    if (p) p.append(note);
    clearTimeout(t);
    t = setTimeout(() => note.remove(), 3000);
  };
  const make = (title, where, done, ...shapes) => {
    const b = document.createElement("button");
    b.className = "ytp-button mpvb-button";
    b.title = title;
    b.setAttribute("aria-label", title);
    b.style.cssText = "display:inline-flex;align-items:center;justify-content:center;vertical-align:top;color:#fff";
    const svg = el("svg", { viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": 1.8, "stroke-linecap": "round", "stroke-linejoin": "round" }, ...shapes);
    svg.style.cssText = "position:static;width:24px;height:24px;pointer-events:none";
    b.append(svg);
    b.addEventListener("click", async (e) => {
      e.stopPropagation();
      b.disabled = true;
      let r;
      try { r = await chrome.runtime.sendMessage({ type: "add", where }); } catch (e2) { r = { ok: false, error: "Reload this page" }; }
      b.disabled = false;
      say(r && r.ok ? done : (r && r.error) || "No reply from the host");
    });
    return b;
  };
  const buttons = [
    make("Play on all screens", "now", "Playing on all screens", el("path", { d: "M7 4.5h12.5a1.5 1.5 0 0 1 1.5 1.5v9" }), el("rect", { x: 3, y: 8, width: 14, height: 10.5, rx: 1.5 }), el("path", { d: "M8.6 10.9v4.7l3.9-2.35z", fill: "currentColor", stroke: "none" })),
    make("Add to queue", "end", "Added to the queue", el("path", { d: "M4 7h16M4 12h9M4 17h9M18 12v8M14 16h8" })),
  ];
  const place = () => {
    const c = document.querySelector("#movie_player .ytp-right-controls");
    if (c && !c.contains(buttons[0])) (c.querySelector(".ytp-right-controls-left") || c).prepend(...buttons);
  };
  place();
  const id = setInterval(() => { if (!chrome.runtime?.id) { clearInterval(id); buttons.forEach((b) => b.remove()); } else place(); }, 1000);
})();

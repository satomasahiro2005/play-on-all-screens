// The cover of what is playing, or the short film some songs have, on the keyboard
// and the strip of lights, in time with the music. A Spicetify extension: it tells
// the server of Play on all screens (host/server.js), which lights them.
(async function lights() {
  while (!(window.Spicetify && Spicetify.Player && Spicetify.Player.addEventListener && Spicetify.Playbar && Spicetify.LocalStorage && Spicetify.Platform)) {
    await new Promise((r) => setTimeout(r, 200));
  }
  const { Player, LocalStorage, GraphQL } = Spicetify;
  const AT = "http://127.0.0.1:8777/api/spotify";
  const SIDE = 128;
  let on = LocalStorage.get("lights:on") !== "no";
  let line = null, turn = 0;

  const say = (what) => fetch(AT, { method: "POST", mode: "no-cors", body: JSON.stringify(what) }).catch(() => {});

  // The pixels of the cover, or white where there is none.
  async function cover(item) {
    const m = (item && item.metadata) || {};
    const at = String(m.image_xlarge_url || m.image_large_url || m.image_url || "").replace(/^spotify:image:/, "https://i.scdn.co/image/");
    const c = new OffscreenCanvas(SIDE, SIDE), x = c.getContext("2d");
    x.fillStyle = "#fff";
    x.fillRect(0, 0, SIDE, SIDE);
    x.imageSmoothingQuality = "high";
    if (/^https:/.test(at)) {
      try {
        const im = new Image();
        im.crossOrigin = "anonymous";
        im.src = at;
        await im.decode();
        x.drawImage(im, 0, 0, SIDE, SIDE);
      } catch (e) { /* white */ }
    }
    const d = x.getImageData(0, 0, SIDE, SIDE).data;
    let s = "";
    for (let i = 0; i < d.length; i += 8192) s += String.fromCharCode(...d.subarray(i, i + 8192));
    return btoa(s);
  }

  async function film(item) {
    if (!/^spotify:track:/.test((item && item.uri) || "") || !GraphQL || !GraphQL.Definitions || !GraphQL.Definitions.canvas) return "";
    try {
      const r = await GraphQL.Request(GraphQL.Definitions.canvas, { uri: item.uri, trackUri: item.uri });
      return (r.data.trackUnion.canvas || {}).url || "";
    } catch (e) { return ""; }
  }

  // Between how many beats a minute the song is, by Spotify's own analysis of it, or
  // null. A slow one is counted double.
  async function tempo(item) {
    if (!/^spotify:track:/.test((item && item.uri) || "") || !Spicetify.getAudioData) return null;
    try {
      const a = await Promise.race([Spicetify.getAudioData(item.uri), new Promise((_, no) => setTimeout(no, 8000))]);
      const all = a.beats.map((b) => 60 / b.duration).filter((v) => v > 20 && v < 400).sort((x, y) => x - y);
      if (all.length < 16) return null;
      const at = (k) => all[Math.floor(k * (all.length - 1))];
      let by = 1;
      while (at(0.5) * by < 80) by *= 2;
      while (at(0.5) * by > 240) by /= 2;
      const [low, high] = [at(0.05) * by * 0.94, at(0.95) * by * 1.06].map((v) => Math.min(240, Math.max(40, v)));
      return high < low * 1.8 ? [low, high] : null;
    } catch (e) { return null; }
  }

  // The cover at once, the film when there turns out to be one.
  async function song() {
    if (!line) return;
    const mine = ++turn, item = Player.data && Player.data.item;
    if (!item) return;
    const later = film(item);
    tempo(item).then((r) => { if (mine === turn) say({ tempo: r }); });
    const c = await cover(item);
    if (mine !== turn) return;
    await say({ playing: Player.isPlaying(), cover: c });
    const url = await later;
    if (url && mine === turn) say({ film: url });
  }

  // For as long as this is open the server knows that Spotify is there.
  function open() {
    if (!on || line) return;
    const l = line = new EventSource(AT);
    l.onopen = song;
    l.onerror = () => {
      if (l.readyState !== EventSource.CLOSED || line !== l) return; // it tries again by itself
      line = null;
      setTimeout(open, 10000);
    };
  }

  const ja = String(Spicetify.Locale && Spicetify.Locale.getLocale && Spicetify.Locale.getLocale()).startsWith("ja");
  const icon = '<svg role="img" height="16" width="16" viewBox="0 0 16 16" fill="currentColor"><path d="M8 1a5 5 0 0 0-3 9v1.75c0 .4.35.75.75.75h4.5c.4 0 .75-.35.75-.75V10a5 5 0 0 0-3-9zm0 1.5a3.5 3.5 0 0 1 1.8 6.5l-.3.2V11h-3V9.2l-.3-.2A3.5 3.5 0 0 1 8 2.5zM6 13.5h4V14a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1z"/></svg>';
  const name = ja ? "ライト" : "Lights";
  const button = new Spicetify.Playbar.Button(name, icon, (b) => {
    on = !on;
    LocalStorage.set("lights:on", on ? "yes" : "no");
    b.active = on;
    if (on) return open();
    if (line) line.close();
    line = null;
  }, false, on);
  button.element.setAttribute("aria-label", name);

  Player.addEventListener("songchange", song);
  Player.addEventListener("onplaypause", () => { if (line) say({ playing: Player.isPlaying() }); });
  open();
})();

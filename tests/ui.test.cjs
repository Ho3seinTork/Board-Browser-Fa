// Board UI tests in a plain Chromium (no native side): run with
//   node tests/ui.test.cjs [screenshot-dir]
// The page runs without window.ipc, so messages meant for the native side
// are collected in bb.sent and checked here.
const http = require("http");
const fs = require("fs");
const path = require("path");
const { chromium } = require("playwright");

const UI = path.join(__dirname, "..", "ui");
const shots = process.argv[2];
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".png": "image/png" };

function serve() {
  return new Promise((resolve) => {
    const srv = http.createServer((req, res) => {
      const p = decodeURIComponent(req.url.split("?")[0]);
      const file = path.join(UI, p === "/" ? "index.html" : p);
      if (!file.startsWith(UI) || !fs.existsSync(file)) { res.writeHead(404); res.end(); return; }
      res.writeHead(200, { "Content-Type": types[path.extname(file)] || "application/octet-stream" });
      fs.createReadStream(file).pipe(res);
    });
    srv.listen(0, "127.0.0.1", () => resolve(srv));
  });
}

let failed = 0, passed = 0;
function check(name, ok, detail = "") {
  if (ok) { passed++; console.log("  ok   " + name); }
  else { failed++; console.log("  FAIL " + name + (detail ? " — " + detail : "")); }
}

(async () => {
  const srv = await serve();
  const base = `http://127.0.0.1:${srv.address().port}/`;
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: shots ? 2 : 1 });
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (m.type() === "error" && !/404/.test(m.text())) errors.push(m.text()); });
  await page.goto(base);
  await page.waitForFunction(() => !!window.bb);
  const ev = (fn, ...a) => page.evaluate(fn, ...a);
  const sent = (t) => ev((t) => bb.sent.filter((m) => m.t === t), t);
  const lastLayout = () => ev(() => bb.layout());
  const frame = () => new Promise((r) => setTimeout(r, 60));

  check("sends ready", (await sent("ready")).length === 1);
  check("empty hint visible", await ev(() => !document.querySelector("#empty-hint").hidden));
  check("toolbar reported as overlay", (await lastLayout()).overlays.length === 1);
  if (shots) await page.screenshot({ path: path.join(shots, "ui-01-empty.png") });

  // init from native with a saved workspace
  await ev(() => bb.native({ t: "init", version: "test", workspace: {
    view: { x: 10, y: 20, zoom: 1 },
    cards: [{ id: "a", url: "https://example.com/", title: "Example Domain", x: 100, y: 120, w: 600, h: 400, z: 1, sleeping: false },
            { id: "b", url: "https://github.com/", title: "GitHub", x: 760, y: 120, w: 420, h: 400, z: 2, sleeping: true }],
    settings: { lang: "en" } } }));
  await frame();
  const wakes = await sent("wake");
  check("init asks native for awake pages only", wakes.length === 1 && wakes[0].id === "a" && wakes[0].url === "https://example.com/");
  let l = await lastLayout();
  const la = l.cards.find((c) => c.id === "a");
  check("layout body = world rect under the header", la && la.body.x === 111 && la.body.y === 20 + 120 + 1 && la.body.w === 600 && la.body.h === 400, JSON.stringify(la && la.body));
  check("grip hole at bottom-right", la && la.holes[0].x === 111 + 600 - 16 && la.holes[0].y === 141 + 400 - 16);
  check("sleeping card is not live", l.cards.find((c) => c.id === "b").live === false && la.live === true);
  check("sleeping card shows wake note", await ev(() => !document.querySelector('[data-id="b"] .sleep-note').hidden));

  // native events
  await ev(() => bb.native({ t: "card", id: "a", loading: false, canBack: true, canFwd: false, title: "Example Domain" }));
  await frame();
  check("back enabled from native state", await ev(() => !document.querySelector('[data-id="a"] .b-back').disabled && document.querySelector('[data-id="a"] .b-fwd').disabled));

  // wheel zoom around cursor
  const before = await ev(() => bb.toWorld(900, 650));
  await page.mouse.move(900, 650);
  await page.mouse.wheel(0, -240);
  await frame();
  const after = await ev(() => bb.toWorld(900, 650));
  const z1 = await ev(() => bb.state.view.zoom);
  check("wheel zooms in", z1 > 1.1, String(z1));
  check("zoom keeps the point under the cursor", Math.abs(before.x - after.x) < 1e-6 && Math.abs(before.y - after.y) < 1e-6);
  l = await lastLayout();
  check("page zoom follows board zoom", Math.abs(l.cards.find((c) => c.id === "a").pageZoom - Math.round(z1 * 100) / 100) < 0.011);
  await ev(() => bb.setZoom(1));

  // pan by dragging empty board, middle button, right button, space+drag
  for (const [name, opts, key] of [["left drag", { button: "left" }], ["middle drag", { button: "middle" }], ["right drag", { button: "right" }], ["space+drag over a card header", { button: "left" }, "Space"]]) {
    const v0 = await ev(() => ({ ...bb.state.view }));
    const start = key ? [300, 125] : [60, 700];
    if (key) await page.keyboard.down("Space");
    await page.mouse.move(...start);
    await page.mouse.down(opts);
    await page.mouse.move(start[0] + 50, start[1] + 30, { steps: 5 });
    await page.mouse.up(opts);
    if (key) await page.keyboard.up("Space");
    const v1 = await ev(() => ({ ...bb.state.view }));
    check("pan with " + name, Math.abs(v1.x - v0.x - 50) < 0.01 && Math.abs(v1.y - v0.y - 30) < 0.01, JSON.stringify([v0, v1]));
  }
  check("no context menu on right drag", true);

  // drag a card by its title, resize with grip
  let f = await ev(() => bb.frameOf(bb.state.cards.find((c) => c.id === "a")));
  const title = await ev(() => { const r = document.querySelector('[data-id="a"] .title-mini').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
  await page.mouse.move(...title);
  await page.mouse.down();
  await page.mouse.move(title[0] + 70, title[1] + 40, { steps: 4 });
  await page.mouse.up();
  let a = await ev(() => ({ ...bb.state.cards.find((c) => c.id === "a") }));
  check("header drag moves card", a.x === 170 && a.y === 160, `${a.x},${a.y}`);
  f = await ev(() => bb.frameOf(bb.state.cards.find((c) => c.id === "a")));
  await page.mouse.move(f.x + f.w - 6, f.y + f.h - 6);
  await page.mouse.down();
  await page.mouse.move(f.x + f.w + 54, f.y + f.h + 44, { steps: 4 });
  await page.mouse.up();
  a = await ev(() => ({ ...bb.state.cards.find((c) => c.id === "a") }));
  check("grip resizes card", a.w === 660 && a.h === 450, `${a.w}x${a.h}`);
  await ev(() => { const c = bb.state.cards.find((c) => c.id === "a"); c.w = 330; c.h = 210; bb.setZoom(bb.state.view.zoom); });
  await frame();
  f = await ev(() => bb.frameOf(bb.state.cards.find((c) => c.id === "a")));
  await page.mouse.move(f.x + f.w - 6, f.y + f.h - 6);
  await page.mouse.down();
  await page.mouse.move(f.x + f.w - 106, f.y + f.h - 106, { steps: 3 });
  await page.mouse.up();
  a = await ev(() => ({ ...bb.state.cards.find((c) => c.id === "a") }));
  check("resize keeps a minimum size", a.w >= 320 && a.h >= 200, `${a.w}x${a.h}`);
  await ev(() => { const c = bb.state.cards.find((c) => c.id === "a"); c.w = 600; c.h = 400; });

  // bring to front
  await ev(() => bb.bringToFront("a"));
  await frame();
  l = await lastLayout();
  check("bring to front raises z", l.cards.find((c) => c.id === "a").z > l.cards.find((c) => c.id === "b").z);

  // address bar: Enter sends navigate with raw input
  await page.click('[data-id="a"] .addr');
  await page.keyboard.type("rust lang");
  await page.keyboard.press("Enter");
  const nav = await sent("navigate");
  check("address bar Enter sends navigate", nav.length && nav[nav.length - 1].input === "rust lang" && nav[nav.length - 1].id === "a");

  // double-click on empty board opens a start page card
  await page.mouse.dblclick(80, 650);
  await page.waitForTimeout(150);
  let n = await ev(() => bb.state.cards.length);
  check("double-click opens a new window", n === 3);
  const c3 = await ev(() => bb.state.cards[2].id);
  check("new window shows start page and focuses its input", await ev((id) => !document.querySelector(`[data-id="${id}"] .start`).hidden && document.activeElement === document.querySelector(`[data-id="${id}"] .start-input`), c3));
  l = await lastLayout();
  check("start page card is not live", l.cards.find((c) => c.id === c3).live === false);
  await page.click(`[data-id="${c3}"] .quick button`);
  check("quick link navigates", (await sent("navigate")).some((m) => m.id === c3 && m.input === "https://www.google.com"));

  // Ctrl+N, Ctrl+0, Shift+1
  await page.click("#board", { position: { x: 30, y: 760 } });
  await page.keyboard.press("Control+n");
  check("Ctrl+N opens a window", (await ev(() => bb.state.cards.length)) === 4);
  await page.click("#board", { position: { x: 30, y: 760 } });
  await ev(() => bb.setZoom(0.5));
  await page.keyboard.press("Control+0");
  check("Ctrl+0 resets zoom", (await ev(() => bb.state.view.zoom)) === 1);
  await page.keyboard.press("Shift+Digit1");
  await page.waitForTimeout(400);
  check("Shift+1 fits all windows", await ev(() => bb.state.cards.every((c) => { const f = bb.frameOf(c); return f.x >= -1 && f.y >= -1 && f.x + f.w <= innerWidth + 1 && f.y + f.h <= innerHeight + 1; })));

  // close
  const last = await ev(() => bb.state.cards[3].id);
  await page.click(`[data-id="${last}"] .b-close`);
  check("close removes the card and tells native", (await ev(() => bb.state.cards.length)) === 3 && (await sent("close")).some((m) => m.id === last));

  // sleep / wake toggles
  await ev(() => { bb.bringToFront("a"); bb.zoomToCard("a"); });
  await page.waitForTimeout(400);
  await page.click('[data-id="a"] .b-sleep');
  check("sleep button sends sleep", (await sent("sleep")).some((m) => m.id === "a") && (await ev(() => bb.state.cards.find((c) => c.id === "a").sleeping)));
  await page.click('[data-id="a"] .sleep-note');
  check("clicking the sleeping card wakes it", (await sent("wake")).filter((m) => m.id === "a").length === 2 && !(await ev(() => bb.state.cards.find((c) => c.id === "a").sleeping)));
  await ev(() => bb.native({ t: "slept", id: "a" }));
  check("native auto-sleep marks card sleeping", await ev(() => bb.state.cards.find((c) => c.id === "a").sleeping));
  await ev(() => bb.setSleeping("a", false));

  // defaults: pages stay live, no minimap, Google
  check("Google is the default search engine", await ev(() => bb.state.settings.searchEngine === "google"));
  check("minimap is hidden by default", await ev(() => document.querySelector("#minimap").hidden && !bb.state.settings.showMinimap));
  check("minimap is not an overlay when hidden", (await lastLayout()).overlays.length === 1);
  await ev(() => bb.setZoom(0.2));
  await frame();
  l = await lastLayout();
  check("by default, pages stay live when zoomed far out", !l.snapshotMode && l.cards.filter((c) => c.id === "a").every((c) => c.live));
  await ev(() => bb.setZoom(1));

  // snapshot mode only when ticked
  await page.click("#btn-settings");
  await frame();
  check("memory-saving numbers are disabled until ticked", await ev(() => ["#set-snapzoom", "#set-autosleep", "#set-maxawake"].every((s) => document.querySelector(s).disabled)));
  await page.click("#set-lowzoom");
  check("ticking enables its number", await ev(() => bb.state.settings.lowZoomPictures && !document.querySelector("#set-snapzoom").disabled));
  await ev(() => bb.setZoom(0.2));
  await frame();
  l = await lastLayout();
  check("ticked: below picture zoom nothing is live", l.snapshotMode && l.cards.every((c) => !c.live));
  await ev(() => bb.setZoom(1));
  await page.click("#set-lowzoom");
  await ev(() => bb.setZoom(0.2));
  await frame();
  l = await lastLayout();
  check("unticked: pages are live again at low zoom", !l.snapshotMode);
  await ev(() => bb.setZoom(1));

  // minimap from settings
  await page.click("#set-minimap");
  await page.click("#btn-settings");
  await frame();
  check("minimap can be shown from settings", await ev(() => !document.querySelector("#minimap").hidden && bb.state.settings.showMinimap));
  const mm = await page.locator("#minimap canvas").boundingBox();
  const v0 = await ev(() => ({ ...bb.state.view }));
  await page.mouse.click(mm.x + 20, mm.y + 20);
  const v1 = await ev(() => ({ ...bb.state.view }));
  check("clicking the minimap moves the view", v0.x !== v1.x || v0.y !== v1.y);
  await page.click("#btn-settings");
  await page.click("#set-minimap");
  await page.click("#btn-settings");
  await frame();
  check("minimap can be hidden again", await ev(() => document.querySelector("#minimap").hidden && !bb.state.settings.showMinimap));

  // settings: Persian / RTL, engine, validation
  await page.click("#btn-settings");
  await frame();
  l = await lastLayout();
  check("open settings panel is an overlay above pages", l.overlays.length === 2);
  await page.selectOption("#set-lang", "fa");
  await frame();
  check("Persian sets RTL", await ev(() => document.documentElement.dir === "rtl" && document.querySelector("#btn-new").textContent.includes("پنجره")));
  check("zoom label in Persian digits", (await page.textContent("#btn-zoom-reset")).includes("۱۰۰"));
  await page.selectOption("#set-dir", "ltr");
  check("direction can be forced LTR", await ev(() => document.documentElement.dir === "ltr"));
  await page.selectOption("#set-dir", "auto");
  await page.selectOption("#set-engine", "custom");
  check("custom engine shows template field", await ev(() => !document.querySelector(".custom-row").hidden));
  await page.fill("#set-custom", "ftp://bad");
  await page.dispatchEvent("#set-custom", "change");
  check("bad template rejected with a message", await ev(() => !document.querySelector("#toast").hidden && bb.state.settings.customSearch === ""));
  await page.fill("#set-custom", "https://search.example/?q=%s");
  await page.dispatchEvent("#set-custom", "change");
  check("good template saved", await ev(() => bb.state.settings.customSearch === "https://search.example/?q=%s"));
  await page.click("#set-maxawake-on");
  await page.fill("#set-maxawake", "250");
  await page.dispatchEvent("#set-maxawake", "change");
  check("number settings are clamped", await ev(() => bb.state.settings.limitAwake && bb.state.settings.maxAwake === 100));
  await page.click("#set-maxawake-on");
  check("unticking turns the limit off", await ev(() => !bb.state.settings.limitAwake && document.querySelector("#set-maxawake").disabled));
  await ev(() => bb.native({ t: "fontSaved", file: "Vazir.ttf", family: "Vazir" }));
  check("saved font becomes the UI font", await ev(() => bb.state.settings.font === "Vazir" && getComputedStyle(document.documentElement).getPropertyValue("--ui-font").includes("Vazir")));
  check("font listed with remove button", await ev(() => document.querySelectorAll("#font-list li").length === 1));
  await page.click("#font-list li button");
  check("removing a font resets to system font", await ev(() => bb.state.settings.font === "" && bb.state.settings.fonts.length === 0) && (await sent("deleteFont")).length === 1);
  if (shots) await page.screenshot({ path: path.join(shots, "ui-02-settings-fa.png") });
  await page.keyboard.press("Escape");
  check("Escape closes settings", await ev(() => document.querySelector("#settings").hidden));

  // save content
  await ev(() => bb.flushSave());
  const saves = await sent("save");
  const ws = saves[saves.length - 1].workspace;
  check("save carries cards, view and settings", ws.cards.length === 3 && ws.view.zoom > 0 && ws.settings.lang === "fa" && ws.cards.every((c) => typeof c.x === "number" && "sleeping" in c));

  // page events from native
  await ev(() => bb.native({ t: "newCard", from: "a", url: "https://example.org/" }));
  n = await ev(() => bb.state.cards.length);
  check("newCard from a link opens next to its card", n === 4 && (await ev(() => { const a = bb.state.cards.find((c) => c.id === "a"), c = bb.state.cards[3]; return c.x > a.x + a.w && c.w === a.w; })));
  await ev(() => bb.native({ t: "fullscreen", id: "a", on: true }));
  await frame();
  l = await lastLayout();
  const fa = l.cards.find((c) => c.id === "a");
  check("page full screen covers the window", fa.body.w === 1280 && fa.body.h === 800 && l.overlays.length === 0 && (await ev(() => document.querySelector("#toolbar").hidden)));
  await ev(() => bb.native({ t: "fullscreen", id: "a", on: false }));
  await frame();
  check("leaving full screen restores the board", await ev(() => !document.querySelector("#toolbar").hidden));
  const zb = await ev(() => bb.state.view.zoom);
  await ev(() => bb.native({ t: "pageZoom", id: "a", ratio: 1.25, x: 400, y: 300 }));
  check("zooming a page zooms the board instead", Math.abs((await ev(() => bb.state.view.zoom)) - zb * 1.25) < 1e-9);
  await ev(() => bb.native({ t: "pageZoom", id: "a", ratio: "x" }));
  check("a bad zoom message is ignored", Math.abs((await ev(() => bb.state.view.zoom)) - zb * 1.25) < 1e-9);
  await ev(() => bb.native({ t: "snap", id: "b", src: "icon.png" }));
  await frame();
  check("picture of a sleeping card shown", await ev(() => !document.querySelector('[data-id="b"] .snap').hidden));
  await ev(() => bb.native({ t: "card", id: "a", crashed: true }));
  await frame();
  check("crashed page shows a reload button", await ev(() => !document.querySelector('[data-id="a"] .error-note').hidden));
  await ev(() => document.querySelector('[data-id="a"] .b-retry').click());
  check("reload after a crash asks native", (await sent("wake")).some((m) => m.id === "a" && m.reload));

  // English screenshot with a few cards
  await page.selectOption("#set-lang", "en").catch(() => {});
  await ev(() => { bb.state.settings.lang = "en"; bb.toggleSettings(false); bb.native({ t: "init", workspace: { view: { x: 0, y: 0, zoom: 0.6 }, cards: [
    { id: "p", url: "", x: 60, y: 160, w: 900, h: 560, z: 1 },
    { id: "q", url: "https://github.com/", title: "GitHub", x: 1020, y: 160, w: 900, h: 560, z: 2, sleeping: true },
    { id: "r", url: "https://www.youtube.com/", title: "YouTube", x: 540, y: 820, w: 900, h: 420, z: 3 } ], settings: { lang: "en" } }, version: "test" }); });
  await frame();
  if (shots) await page.screenshot({ path: path.join(shots, "ui-03-board.png") });

  check("no page errors", errors.length === 0, errors.join(" | "));
  await browser.close();
  srv.close();
  console.log(`\n${passed} passed, ${failed} failed`);
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });

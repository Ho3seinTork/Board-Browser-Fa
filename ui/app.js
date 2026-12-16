/* BoardBrowser board UI.
 *
 * This page is the bottom layer of the window: dot grid, toolbar, card frames
 * and headers, minimap and settings. Every web page is a native WebView2
 * window that the Rust side places over a card's body. This page tells the
 * native side, once per animation frame, where every card body is and which
 * board UI floats above the cards ("layout"); the native side moves and clips
 * the page windows to match.
 */
(() => {
  "use strict";

  const HEAD_H = 38;
  const GRIP = 16;
  const MIN_W = 320, MIN_H = 200;
  const MIN_ZOOM = 0.1, MAX_ZOOM = 3;
  const DEFAULT_W = 1000, DEFAULT_H = 680;

  // ---------------------------------------------------------------- native
  const hasNative = !!(window.ipc && window.ipc.postMessage);
  const sent = [];
  function send(msg) {
    if (hasNative) window.ipc.postMessage(JSON.stringify(msg));
    else { sent.push(msg); if (sent.length > 2000) sent.splice(0, 1000); }
  }

  // ---------------------------------------------------------------- icons
  const ICONS = {
    plus: '<path d="M12 5v14M5 12h14"/>',
    minus: '<path d="M5 12h14"/>',
    x: '<path d="M18 6 6 18M6 6l12 12"/>',
    back: '<path d="M15 18l-6-6 6-6"/>',
    fwd: '<path d="M9 18l6-6-6-6"/>',
    reload: '<path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/>',
    moon: '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
    fit: '<path d="M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3"/>',
    map: '<path d="M9 4 3 6v14l6-2 6 2 6-2V4l-6 2-6-2z"/><path d="M9 4v14M15 6v14"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
    upload: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12"/>',
    globe: '<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15 15 0 0 1 0 20M12 2a15 15 0 0 0 0 20"/>',
  };
  const icon = (name, flip) =>
    `<span class="ic${flip ? " flip" : ""}"><svg viewBox="0 0 24 24">${ICONS[name] || ""}</svg></span>`;
  function fillIcons(root) {
    root.querySelectorAll("[data-icon]").forEach((el) => {
      el.innerHTML = `<svg viewBox="0 0 24 24">${ICONS[el.dataset.icon] || ""}</svg>`;
    });
  }

  // ---------------------------------------------------------------- i18n
  const STR = {
    en: {
      newWindow: "New window", newWindowTip: "New window (Ctrl+N or double-click the board)",
      zoomIn: "Zoom in (Ctrl+=)", zoomOut: "Zoom out (Ctrl+−)", zoomReset: "Reset to 100% (Ctrl+0)",
      fitAll: "Fit all", fitAllTip: "Show all windows (Shift+1)", minimap: "Minimap", settings: "Settings",
      close: "Close", back: "Back", forward: "Forward", reload: "Reload", stop: "Stop",
      sleep: "Sleep (frees its memory)", wake: "Wake", closeWindow: "Close window",
      addrPlaceholder: "Search or type a web address",
      emptyHint: "Double-click anywhere or press Ctrl+N to open a window",
      sleepingClick: "Sleeping · click to wake", startHint: "Search or type a web address",
      language: "Language", direction: "Layout direction", dirAuto: "Automatic", dirLtr: "Left to right", dirRtl: "Right to left",
      font: "Interface font", systemFont: "System default", loadFont: "Load font file…", removeFont: "Remove",
      searchEngine: "Search engine", customEngine: "Custom…", customTemplate: "Search URL (%s = query)",
      showMinimap: "Show the minimap", saving: "Saving memory",
      savingHint: "With these off, every page stays live.",
      lowZoomPictures: "Freeze pages as pictures below zoom (%)",
      autoSleep: "Sleep unused windows after (minutes)",
      maxAwake: "Most windows awake at once",
      fontSaved: "Font saved: ", fontError: "Could not load the font: ", fontTooBig: "Font files must be under 20 MB",
      badTemplate: "A search URL must start with http(s):// and contain %s",
      crashed: "This page stopped working.", reloadPage: "Reload page",
      loadError: "Could not open this page", newTab: "New window",
    },
    fa: {
      newWindow: "پنجرهٔ تازه", newWindowTip: "پنجرهٔ تازه (Ctrl+N یا دوبار کلیک روی بوم)",
      zoomIn: "بزرگ‌نمایی (Ctrl+=)", zoomOut: "کوچک‌نمایی (Ctrl+−)", zoomReset: "بازگشت به ۱۰۰٪ (Ctrl+0)",
      fitAll: "نمایش همه", fitAllTip: "نمایش همهٔ پنجره‌ها (Shift+1)", minimap: "نقشهٔ کوچک", settings: "تنظیمات",
      close: "بستن", back: "عقب", forward: "جلو", reload: "بارگذاری دوباره", stop: "توقف",
      sleep: "خواباندن (حافظه‌اش آزاد می‌شود)", wake: "بیدار کردن", closeWindow: "بستن پنجره",
      addrPlaceholder: "جست‌وجو کنید یا نشانی وب را بنویسید",
      emptyHint: "برای باز کردن پنجره، جایی را دوبار کلیک کنید یا Ctrl+N را بزنید",
      sleepingClick: "در خواب · برای بیدار کردن کلیک کنید", startHint: "جست‌وجو کنید یا نشانی وب را بنویسید",
      language: "زبان", direction: "جهت چیدمان", dirAuto: "خودکار", dirLtr: "چپ به راست", dirRtl: "راست به چپ",
      font: "قلم رابط", systemFont: "پیش‌فرض سیستم", loadFont: "بارگذاری فایل قلم…", removeFont: "حذف",
      searchEngine: "موتور جست‌وجو", customEngine: "دلخواه…", customTemplate: "نشانی جست‌وجو (‎%s‎ = عبارت)",
      showMinimap: "نمایش نقشهٔ کوچک", saving: "صرفه‌جویی در حافظه",
      savingHint: "وقتی این‌ها خاموش باشند، همهٔ صفحه‌ها همیشه زنده می‌مانند.",
      lowZoomPictures: "تبدیل صفحه‌ها به عکس ثابت در زوم کمتر از (درصد)",
      autoSleep: "خواباندن پنجره‌های بی‌استفاده پس از (دقیقه)",
      maxAwake: "بیشترین پنجرهٔ بیدار هم‌زمان",
      fontSaved: "قلم ذخیره شد: ", fontError: "قلم بارگذاری نشد: ", fontTooBig: "حجم فایل قلم باید کمتر از ۲۰ مگابایت باشد",
      badTemplate: "نشانی جست‌وجو باید با http(s)://‎ شروع شود و ‎%s‎ داشته باشد",
      crashed: "این صفحه از کار افتاد.", reloadPage: "بارگذاری دوبارهٔ صفحه",
      loadError: "این صفحه باز نشد", newTab: "پنجرهٔ تازه",
    },
  };
  const t = (k) => (STR[state.settings.lang] || STR.en)[k] || STR.en[k] || k;
  const fmtPct = (z) => {
    const n = Math.round(z * 100);
    return state.settings.lang === "fa" ? n.toLocaleString("fa-IR") + "٪" : n + "%";
  };

  // ---------------------------------------------------------------- state
  const defaults = () => ({
    lang: "en", dir: "auto", searchEngine: "google", customSearch: "", font: "", fonts: [],
    // Pages stay live unless the user ticks one of these.
    autoSleep: false, autoSleepMinutes: 15, limitAwake: false, maxAwake: 6,
    lowZoomPictures: false, snapshotZoom: 0.35, showMinimap: false, settingsVersion: 2,
  });
  const state = { view: { x: 0, y: 0, zoom: 1 }, cards: [], settings: defaults() };
  // Per-card runtime info that is not saved.
  const rt = new Map(); // id -> {loading, canBack, canFwd, favicon, snap, crashed, error}
  let frontId = null;
  let fullscreenId = null;
  let idCounter = 0;
  const els = new Map(); // id -> card DOM refs

  const $ = (s) => document.querySelector(s);
  const board = $("#board");
  const cardsEl = $("#cards");
  const toolbar = $("#toolbar");
  const minimap = $("#minimap");
  const settingsEl = $("#settings");
  const toastEl = $("#toast");

  function newId() {
    let id;
    do { id = "c" + Date.now().toString(36) + (idCounter++).toString(36); } while (state.cards.some((c) => c.id === id));
    return id;
  }
  const cardById = (id) => state.cards.find((c) => c.id === id);
  const info = (id) => { if (!rt.has(id)) rt.set(id, {}); return rt.get(id); };
  const maxZ = () => state.cards.reduce((m, c) => Math.max(m, c.z || 0), 0);
  const isSnapshotMode = () => !!state.settings.lowZoomPictures && state.view.zoom < (state.settings.snapshotZoom || 0);

  // ---------------------------------------------------------------- geometry
  const toScreen = (x, y) => ({ x: x * state.view.zoom + state.view.x, y: y * state.view.zoom + state.view.y });
  const toWorld = (x, y) => ({ x: (x - state.view.x) / state.view.zoom, y: (y - state.view.y) / state.view.zoom });
  function frameOf(c) {
    const p = toScreen(c.x, c.y);
    const w = c.w * state.view.zoom, h = c.h * state.view.zoom;
    return { x: p.x, y: p.y - HEAD_H, w: w + 2, h: h + HEAD_H + 2 };
  }
  const rectOf = (el) => { const r = el.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; };
  const round2 = (v) => Math.round(v * 100) / 100;

  // ---------------------------------------------------------------- save
  let saveTimer = 0;
  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveNow, 300);
  }
  function saveNow() {
    clearTimeout(saveTimer);
    send({ t: "save", workspace: {
      version: 1,
      view: { ...state.view },
      cards: state.cards.map((c) => ({ id: c.id, url: c.url || "", title: c.title || "", x: c.x, y: c.y, w: c.w, h: c.h, z: c.z, sleeping: !!c.sleeping })),
      settings: state.settings,
    } });
  }

  // ---------------------------------------------------------------- rendering
  let dirty = false;
  function invalidate() {
    if (!dirty) { dirty = true; requestAnimationFrame(frame); }
  }
  function frame() {
    dirty = false;
    renderBoard();
    for (const c of state.cards) renderCard(c);
    drawMinimap();
    syncNative();
  }

  function renderBoard() {
    const z = state.view.zoom;
    let step = 24 * z;
    while (step < 12) step *= 2;
    board.style.backgroundSize = `${step}px ${step}px`;
    board.style.backgroundPosition = `${state.view.x}px ${state.view.y}px`;
    $("#btn-zoom-reset").textContent = fmtPct(z);
    $("#empty-hint").hidden = state.cards.length > 0;
    toolbar.hidden = !!fullscreenId;
    minimap.hidden = !state.settings.showMinimap || !!fullscreenId;
  }

  function createCardDom(c) {
    const el = document.createElement("div");
    el.className = "card";
    el.dataset.id = c.id;
    el.innerHTML = `
      <div class="card-header">
        <div class="nav-group">
          <button class="b-back">${icon("back", true)}</button>
          <button class="b-fwd">${icon("fwd", true)}</button>
          <button class="b-reload">${icon("reload")}</button>
        </div>
        <div class="addr-wrap"><img class="favicon blank" alt=""><input class="addr" dir="ltr" spellcheck="false" autocomplete="off"></div>
        <span class="title-mini" dir="auto"></span>
        <div class="end-group">
          <button class="b-sleep">${icon("moon")}</button>
          <button class="b-close">${icon("x")}</button>
        </div>
      </div>
      <div class="card-body">
        <img class="snap" alt="" hidden>
        <div class="placeholder" hidden><img class="big-fav" alt="" hidden><span class="ph-title"></span></div>
        <div class="start" hidden>
          <img class="start-logo" src="icon.png" alt="">
          <form><input class="start-input" dir="auto" spellcheck="false" autocomplete="off"></form>
          <div class="quick">
            <button data-url="https://www.google.com">Google</button>
            <button data-url="https://www.youtube.com">YouTube</button>
            <button data-url="https://github.com">GitHub</button>
            <button data-url="https://www.wikipedia.org">Wikipedia</button>
          </div>
        </div>
        <div class="error-note" hidden><span class="msg"></span><button class="b-retry"></button></div>
        <div class="sleep-note" hidden><span class="pill">${icon("sun")}<span class="t"></span></span></div>
        <div class="loading-bar"></div>
        <div class="grip"></div>
      </div>`;
    const q = (s) => el.querySelector(s);
    const d = {
      el, header: q(".card-header"), body: q(".card-body"), addr: q(".addr"), favicon: q(".favicon"),
      back: q(".b-back"), fwd: q(".b-fwd"), reload: q(".b-reload"), sleep: q(".b-sleep"), close: q(".b-close"),
      snap: q(".snap"), placeholder: q(".placeholder"), bigFav: q(".big-fav"), phTitle: q(".ph-title"),
      start: q(".start"), startInput: q(".start-input"), startForm: q(".start form"),
      sleepNote: q(".sleep-note"), sleepText: q(".sleep-note .t"), errorNote: q(".error-note"),
      errorMsg: q(".error-note .msg"), retry: q(".b-retry"), grip: q(".grip"), titleMini: q(".title-mini"),
      last: {},
    };
    wireCard(c, d);
    cardsEl.appendChild(el);
    els.set(c.id, d);
    return d;
  }

  function displayUrl(u) {
    if (!u) return "";
    try { return decodeURI(u); } catch { return u; }
  }

  function renderCard(c) {
    const d = els.get(c.id) || createCardDom(c);
    const i = info(c.id);
    const f = fullscreenId === c.id
      ? { x: -1, y: -HEAD_H - 1, w: innerWidth + 2, h: innerHeight + HEAD_H + 2 }
      : frameOf(c);
    const st = d.el.style;
    st.transform = `translate(${f.x}px, ${f.y}px)`;
    st.width = f.w + "px";
    st.height = f.h + "px";
    st.zIndex = String(fullscreenId === c.id ? 999 : c.z);
    st.left = "0"; st.top = "0";
    d.el.hidden = !!fullscreenId && fullscreenId !== c.id;
    d.el.classList.toggle("front", c.id === frontId);
    d.el.classList.toggle("compact", f.w < 330);
    d.el.classList.toggle("tiny", f.w < 120);
    d.el.classList.toggle("sleeping", !!c.sleeping);
    d.el.classList.toggle("loading", !!i.loading && !c.sleeping);

    const snapMode = isSnapshotMode();
    const hasPage = !!c.url;
    const live = hasPage && !c.sleeping && !snapMode && !i.crashed;
    // Body content under (or instead of) the native page.
    const showSnap = hasPage && (c.sleeping || snapMode) && !!i.snap;
    setText(d, "snapSrc", showSnap ? i.snap : "", () => { if (showSnap) d.snap.src = i.snap; });
    d.snap.hidden = !showSnap;
    d.placeholder.hidden = !(hasPage && (c.sleeping || snapMode) && !i.snap);
    d.start.hidden = hasPage;
    d.sleepNote.hidden = !(c.sleeping && !snapMode);
    d.errorNote.hidden = !(i.crashed && !c.sleeping);
    setText(d, "phTitle", c.title || hostOf(c.url), () => { d.phTitle.textContent = c.title || hostOf(c.url); });
    setText(d, "sleepText", t("sleepingClick") + "|" + (c.title || ""), () => {
      d.sleepText.textContent = c.title ? `${c.title} · ${t("sleepingClick")}` : t("sleepingClick");
    });
    setText(d, "titleMini", c.title || hostOf(c.url) || t("newTab"), () => { d.titleMini.textContent = c.title || hostOf(c.url) || t("newTab"); });
    if (i.crashed) {
      setText(d, "err", t("crashed"), () => { d.errorMsg.textContent = t("crashed"); d.retry.textContent = t("reloadPage"); });
    }
    const fav = i.favicon || "";
    setText(d, "fav", fav, () => {
      d.favicon.classList.toggle("blank", !fav);
      if (fav) d.favicon.src = fav; else d.favicon.removeAttribute("src");
      d.bigFav.hidden = !fav;
      if (fav) d.bigFav.src = fav;
    });
    if (document.activeElement !== d.addr) {
      const shown = displayUrl(c.url);
      if (d.addr.value !== shown) d.addr.value = shown;
    }
    d.addr.placeholder = t("addrPlaceholder");
    d.startInput.placeholder = t("startHint");
    d.back.disabled = !live || !i.canBack;
    d.fwd.disabled = !live || !i.canFwd;
    d.reload.disabled = !hasPage || c.sleeping;
    setText(d, "reloadIcon", i.loading ? "stop" : "reload", () => {
      d.reload.innerHTML = i.loading ? icon("x") : icon("reload");
    });
    d.sleep.disabled = !hasPage;
    setText(d, "sleepIcon", c.sleeping ? "sun" : "moon", () => { d.sleep.innerHTML = c.sleeping ? icon("sun") : icon("moon"); });
    setText(d, "titles", state.settings.lang + (c.sleeping ? 1 : 0) + (i.loading ? 1 : 0), () => {
      d.back.title = t("back"); d.fwd.title = t("forward");
      d.reload.title = i.loading ? t("stop") : t("reload");
      d.sleep.title = c.sleeping ? t("wake") : t("sleep");
      d.close.title = t("closeWindow");
    });
    d.header.title = c.title || "";
  }
  // Only touch the DOM when a value changed.
  function setText(d, key, value, apply) {
    if (d.last[key] !== value) { d.last[key] = value; apply(); }
  }
  function hostOf(u) {
    try { return new URL(u).host; } catch { return u || ""; }
  }

  // ---------------------------------------------------------------- native sync
  let lastLayoutJson = "";
  function syncNative() {
    const overlays = [];
    for (const el of document.querySelectorAll(".overlay")) {
      if (el.hidden) continue;
      const r = rectOf(el);
      if (r.w > 0 && r.h > 0) overlays.push(roundRect(r));
    }
    const snapMode = isSnapshotMode();
    const cards = [];
    for (const c of state.cards) {
      const d = els.get(c.id);
      if (!d || d.el.hidden) continue;
      const i = info(c.id);
      const fs = fullscreenId === c.id;
      const frame = fs ? { x: 0, y: 0, w: innerWidth, h: innerHeight } : frameOf(c);
      const body = fs ? frame : { x: frame.x + 1, y: frame.y + 1 + HEAD_H, w: frame.w - 2, h: frame.h - HEAD_H - 2 };
      const holes = fs ? [] : [{ x: body.x + body.w - GRIP, y: body.y + body.h - GRIP, w: GRIP, h: GRIP }];
      cards.push({
        id: c.id,
        frame: roundRect(frame),
        body: roundRect(body),
        holes: holes.map(roundRect),
        z: fs ? 1e9 : c.z,
        live: !!c.url && !c.sleeping && !i.crashed && (fs || !snapMode),
        // The native side draws below 25% with the rasterization scale.
        pageZoom: Math.round(Math.min(5, Math.max(0.05, state.view.zoom)) * 1000) / 1000,
      });
    }
    const msg = {
      t: "layout",
      viewport: { x: 0, y: 0, w: innerWidth, h: innerHeight },
      overlays: fullscreenId ? [] : overlays,
      cards,
      snapshotMode: snapMode,
    };
    const json = JSON.stringify(msg);
    if (json !== lastLayoutJson) {
      lastLayoutJson = json;
      if (hasNative) window.ipc.postMessage(json); else sent.push(msg);
    }
  }
  const roundRect = (r) => ({ x: round2(r.x), y: round2(r.y), w: round2(r.w), h: round2(r.h) });

  // ---------------------------------------------------------------- card actions
  function addCard(opts = {}) {
    const z = state.view.zoom;
    let w = opts.w || DEFAULT_W, h = opts.h || DEFAULT_H;
    // Make a new window fit on screen at the current zoom.
    const fitW = (innerWidth - 80) / z, fitH = (innerHeight - 140) / z;
    if (!opts.w) { w = Math.max(MIN_W, Math.min(w, fitW)); h = Math.max(MIN_H, Math.min(h, fitH)); }
    let x, y;
    if (opts.at) {
      x = opts.at.x - w / 2; y = opts.at.y - h / 2;
      if (opts.clamp) {
        // Keep a window opened by double-click on screen when it fits.
        const tl = toWorld(20, 70 + HEAD_H), br = toWorld(innerWidth - 20, innerHeight - 20);
        if (br.x - tl.x >= w) x = Math.min(Math.max(x, tl.x), br.x - w);
        if (br.y - tl.y >= h) y = Math.min(Math.max(y, tl.y), br.y - h);
      }
    }
    else {
      const center = toWorld(innerWidth / 2, innerHeight / 2 + 20);
      x = center.x - w / 2; y = center.y - h / 2;
      // Cascade so a new window does not hide one exactly under it.
      for (let k = 0; k < 20 && state.cards.some((c) => Math.abs(c.x - x) < 8 && Math.abs(c.y - y) < 8); k++) { x += 32; y += 32; }
    }
    const c = { id: opts.id || newId(), url: "", title: "", x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h), z: maxZ() + 1, sleeping: false };
    state.cards.push(c);
    frontId = c.id;
    invalidate();
    if (opts.url) navigate(c.id, opts.url);
    else requestAnimationFrame(() => { const d = els.get(c.id); if (d) d.startInput.focus(); });
    scheduleSave();
    return c;
  }

  function navigate(id, input) {
    const c = cardById(id);
    if (!c || !String(input || "").trim()) return;
    if (c.sleeping) c.sleeping = false;
    const i = info(id);
    i.crashed = false;
    i.loading = true;
    send({ t: "navigate", id, input: String(input).trim() });
    bringToFront(id);
    invalidate();
    scheduleSave();
  }

  function bringToFront(id) {
    const c = cardById(id);
    if (!c) return;
    frontId = id;
    if (c.z !== maxZ()) {
      c.z = maxZ() + 1;
      // Keep z small.
      state.cards.slice().sort((a, b) => a.z - b.z).forEach((k, n) => (k.z = n + 1));
      scheduleSave();
    }
    send({ t: "active", id });
    invalidate();
  }

  function closeCard(id) {
    const idx = state.cards.findIndex((c) => c.id === id);
    if (idx < 0) return;
    state.cards.splice(idx, 1);
    const d = els.get(id);
    if (d) d.el.remove();
    els.delete(id);
    rt.delete(id);
    if (fullscreenId === id) fullscreenId = null;
    if (frontId === id) {
      const top = state.cards.slice().sort((a, b) => b.z - a.z)[0];
      frontId = top ? top.id : null;
    }
    send({ t: "close", id });
    invalidate();
    scheduleSave();
  }

  function setSleeping(id, sleeping) {
    const c = cardById(id);
    if (!c || !c.url || !!c.sleeping === sleeping) return;
    c.sleeping = sleeping;
    const i = info(id);
    if (sleeping) { i.loading = false; send({ t: "sleep", id }); }
    else { i.crashed = false; send({ t: "wake", id, url: c.url }); bringToFront(id); }
    invalidate();
    scheduleSave();
  }

  function wireCard(c, d) {
    const id = c.id;
    d.el.addEventListener("pointerdown", (e) => {
      if (e.button === 0 && !spaceDown) bringToFront(id);
    }, true);
    d.header.addEventListener("pointerdown", (e) => {
      if (spaceDown || e.button !== 0) return;
      if (e.target.closest("button, input")) return;
      startDrag(e, id, "move");
    });
    d.grip.addEventListener("pointerdown", (e) => {
      if (spaceDown || e.button !== 0) return;
      e.stopPropagation();
      startDrag(e, id, "resize");
    });
    d.back.onclick = () => send({ t: "back", id });
    d.fwd.onclick = () => send({ t: "forward", id });
    d.reload.onclick = () => {
      const i = info(id);
      if (i.loading) send({ t: "stop", id }); else send({ t: "reload", id });
    };
    d.sleep.onclick = () => { const k = cardById(id); if (k) setSleeping(id, !k.sleeping); };
    d.close.onclick = () => closeCard(id);
    d.snap.onerror = () => { const i = info(id); if (i.snap) { i.snap = null; d.last.snapSrc = null; invalidate(); } };
    d.sleepNote.onclick = () => setSleeping(id, false);
    d.retry.onclick = () => { const k = cardById(id); if (k) { info(id).crashed = false; send({ t: "wake", id, url: k.url, reload: true }); invalidate(); } };
    d.addr.addEventListener("focus", () => { d.addr.select(); bringToFront(id); });
    d.addr.addEventListener("keydown", (e) => {
      if (e.key === "Enter") { e.preventDefault(); navigate(id, d.addr.value); d.addr.blur(); }
      else if (e.key === "Escape") { const k = cardById(id); d.addr.value = displayUrl(k && k.url); d.addr.blur(); }
    });
    d.addr.addEventListener("blur", () => { d.last = { ...d.last }; invalidate(); });
    d.startForm.addEventListener("submit", (e) => { e.preventDefault(); navigate(id, d.startInput.value); });
    d.start.querySelectorAll(".quick button").forEach((b) => (b.onclick = () => navigate(id, b.dataset.url)));
    d.body.addEventListener("click", (e) => {
      // At low zoom a click on a page picture zooms to that window.
      const k = cardById(id);
      if (k && k.url && isSnapshotMode() && !e.target.closest(".grip")) zoomToCard(id);
    });
  }

  // ---------------------------------------------------------------- dragging
  let drag = null;
  function startDrag(e, id, mode) {
    const c = cardById(id);
    if (!c) return;
    e.preventDefault();
    drag = { id, mode, sx: e.clientX, sy: e.clientY, x: c.x, y: c.y, w: c.w, h: c.h, pointer: e.pointerId, el: e.currentTarget };
    try { e.currentTarget.setPointerCapture(e.pointerId); } catch {}
    document.body.classList.add("dragging-card");
    bringToFront(id);
  }
  window.addEventListener("pointermove", (e) => {
    if (drag && e.pointerId === drag.pointer) {
      const c = cardById(drag.id);
      if (!c) { drag = null; return; }
      const dx = (e.clientX - drag.sx) / state.view.zoom, dy = (e.clientY - drag.sy) / state.view.zoom;
      if (drag.mode === "move") { c.x = Math.round(drag.x + dx); c.y = Math.round(drag.y + dy); }
      else { c.w = Math.round(Math.max(MIN_W, drag.w + dx)); c.h = Math.round(Math.max(MIN_H, drag.h + dy)); }
      invalidate();
    } else if (pan && e.pointerId === pan.pointer) {
      state.view.x = pan.vx + (e.clientX - pan.sx);
      state.view.y = pan.vy + (e.clientY - pan.sy);
      invalidate();
    }
  });
  function endPointer(e) {
    if (drag && e.pointerId === drag.pointer) {
      try { drag.el.releasePointerCapture(e.pointerId); } catch {}
      drag = null;
      document.body.classList.remove("dragging-card");
      scheduleSave();
    }
    if (pan && e.pointerId === pan.pointer) {
      try { board.releasePointerCapture(e.pointerId); } catch {}
      pan = null;
      document.body.classList.remove("dragging-pan");
      board.classList.remove("panning");
      scheduleSave();
    }
  }
  window.addEventListener("pointerup", endPointer);
  window.addEventListener("pointercancel", endPointer);

  // ---------------------------------------------------------------- panning
  let pan = null;
  let spaceDown = false;
  function startPan(e) {
    e.preventDefault();
    pan = { sx: e.clientX, sy: e.clientY, vx: state.view.x, vy: state.view.y, pointer: e.pointerId };
    try { board.setPointerCapture(e.pointerId); } catch {}
    document.body.classList.add("dragging-pan");
    board.classList.add("panning");
  }
  // Capture phase: Space+drag and middle/right drag pan from anywhere,
  // including over card headers.
  document.addEventListener("pointerdown", (e) => {
    if (e.target.closest("#toolbar, #settings, #minimap")) return;
    const onBoard = e.target === board || e.target === cardsEl;
    if ((e.button === 0 && spaceDown) || e.button === 1 || e.button === 2) {
      if (e.button === 0 || !e.target.closest("input")) { e.stopPropagation(); startPan(e); }
      return;
    }
    if (e.button === 0 && onBoard) {
      if (document.activeElement && document.activeElement !== document.body) document.activeElement.blur();
      startPan(e);
    }
  }, true);
  document.addEventListener("contextmenu", (e) => { if (!e.target.closest("input")) e.preventDefault(); });
  document.addEventListener("auxclick", (e) => { if (e.button === 1) e.preventDefault(); });

  board.addEventListener("dblclick", (e) => {
    if (e.target !== board && e.target !== cardsEl) return;
    addCard({ at: toWorld(e.clientX, e.clientY), clamp: true });
  });

  // ---------------------------------------------------------------- zoom
  function setZoom(z, cx = innerWidth / 2, cy = innerHeight / 2) {
    z = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));
    const w = toWorld(cx, cy);
    state.view.zoom = z;
    state.view.x = cx - w.x * z;
    state.view.y = cy - w.y * z;
    invalidate();
    scheduleSave();
  }
  function zoomBy(factor, cx, cy) { setZoom(state.view.zoom * factor, cx, cy); }

  let anim = 0;
  function animateView(target, ms = 260) {
    cancelAnimationFrame(anim);
    const from = { ...state.view };
    const t0 = performance.now();
    const step = (now) => {
      const k = Math.min(1, (now - t0) / ms);
      const e = 1 - Math.pow(1 - k, 3);
      state.view.x = from.x + (target.x - from.x) * e;
      state.view.y = from.y + (target.y - from.y) * e;
      state.view.zoom = from.zoom + (target.zoom - from.zoom) * e;
      invalidate();
      if (k < 1) anim = requestAnimationFrame(step); else scheduleSave();
    };
    anim = requestAnimationFrame(step);
  }
  function viewFor(bounds, maxZoom = 1) {
    const pad = 60, top = 70;
    const aw = Math.max(100, innerWidth - pad * 2), ah = Math.max(100, innerHeight - top - pad);
    const z = Math.min(maxZoom, Math.max(MIN_ZOOM, Math.min(aw / bounds.w, ah / bounds.h)));
    return {
      zoom: z,
      x: pad + (aw - bounds.w * z) / 2 - bounds.x * z,
      y: top + (ah - bounds.h * z) / 2 - bounds.y * z,
    };
  }
  function fitAll() {
    if (!state.cards.length) { animateView({ x: 0, y: 0, zoom: 1 }); return; }
    const head = HEAD_H / Math.max(state.view.zoom, 0.2);
    let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
    for (const c of state.cards) {
      x0 = Math.min(x0, c.x); y0 = Math.min(y0, c.y - head);
      x1 = Math.max(x1, c.x + c.w); y1 = Math.max(y1, c.y + c.h);
    }
    animateView(viewFor({ x: x0, y: y0, w: x1 - x0, h: y1 - y0 }));
  }
  function zoomToCard(id) {
    const c = cardById(id);
    if (!c) return;
    bringToFront(id);
    animateView(viewFor({ x: c.x, y: c.y - HEAD_H, w: c.w, h: c.h + HEAD_H }));
  }

  board.addEventListener("wheel", (e) => {
    e.preventDefault();
    if (e.shiftKey && !e.ctrlKey) {
      state.view.x -= e.deltaY || e.deltaX;
      invalidate(); scheduleSave();
      return;
    }
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? innerHeight : 1;
    const dy = Math.max(-300, Math.min(300, e.deltaY * unit));
    zoomBy(Math.exp(-dy * 0.0015), e.clientX, e.clientY);
  }, { passive: false });
  // Wheel over the toolbar or minimap should not zoom the board twice.
  for (const el of [toolbar, minimap, settingsEl]) el.addEventListener("wheel", (e) => e.stopPropagation(), { passive: true });

  // ---------------------------------------------------------------- keyboard
  function typing(e) {
    const el = e.target;
    return el && (el.tagName === "INPUT" || el.tagName === "SELECT" || el.tagName === "TEXTAREA" || el.isContentEditable);
  }
  function handleShortcut(key, ctrl, shift) {
    if (ctrl && (key === "n" || key === "N" || key === "t" || key === "T")) { addCard(); return true; }
    if (ctrl && key === "0") { setZoom(1); return true; }
    if (ctrl && (key === "=" || key === "+")) { zoomBy(1.2); return true; }
    if (ctrl && (key === "-" || key === "_")) { zoomBy(1 / 1.2); return true; }
    if (ctrl && (key === "l" || key === "L")) {
      const d = frontId && els.get(frontId);
      if (d) { const c = cardById(frontId); (c && c.url ? d.addr : d.startInput).focus(); }
      return true;
    }
    if (shift && !ctrl && key === "!") { fitAll(); return true; }
    return false;
  }
  document.addEventListener("keydown", (e) => {
    if (e.code === "Space" && !typing(e)) {
      e.preventDefault();
      if (!spaceDown) { spaceDown = true; board.classList.add("space"); }
      return;
    }
    if (e.key === "Escape" && !settingsEl.hidden) { toggleSettings(false); return; }
    if (typing(e) && !e.ctrlKey) return;
    const key = e.shiftKey && e.code === "Digit1" ? "!" : e.key;
    if (handleShortcut(key, e.ctrlKey || e.metaKey, e.shiftKey)) e.preventDefault();
  });
  document.addEventListener("keyup", (e) => {
    if (e.code === "Space") { spaceDown = false; board.classList.remove("space"); }
  });
  window.addEventListener("blur", () => { spaceDown = false; board.classList.remove("space"); });

  // ---------------------------------------------------------------- toolbar
  fillIcons(document);
  $("#btn-new").onclick = () => addCard();
  $("#btn-zoom-in").onclick = () => zoomBy(1.2);
  $("#btn-zoom-out").onclick = () => zoomBy(1 / 1.2);
  $("#btn-zoom-reset").onclick = () => setZoom(1);
  $("#btn-fit").onclick = fitAll;
  $("#btn-settings").onclick = () => toggleSettings();
  $("#settings-close").onclick = () => toggleSettings(false);

  // ---------------------------------------------------------------- minimap
  const mm = minimap.querySelector("canvas");
  const mmCtx = mm.getContext("2d");
  let mmMap = null;
  function drawMinimap() {
    if (minimap.hidden) return;
    const dpr = window.devicePixelRatio || 1;
    const W = 220, H = 150;
    if (mm.width !== W * dpr) { mm.width = W * dpr; mm.height = H * dpr; }
    const ctx = mmCtx;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    const vp = { ...toWorld(0, 0) };
    vp.w = innerWidth / state.view.zoom; vp.h = innerHeight / state.view.zoom;
    let x0 = vp.x, y0 = vp.y, x1 = vp.x + vp.w, y1 = vp.y + vp.h;
    for (const c of state.cards) { x0 = Math.min(x0, c.x); y0 = Math.min(y0, c.y); x1 = Math.max(x1, c.x + c.w); y1 = Math.max(y1, c.y + c.h); }
    const pad = 8;
    const s = Math.min((W - pad * 2) / (x1 - x0 || 1), (H - pad * 2) / (y1 - y0 || 1));
    const ox = pad + ((W - pad * 2) - (x1 - x0) * s) / 2 - x0 * s;
    const oy = pad + ((H - pad * 2) - (y1 - y0) * s) / 2 - y0 * s;
    mmMap = { s, ox, oy };
    for (const c of state.cards.slice().sort((a, b) => a.z - b.z)) {
      ctx.fillStyle = c.sleeping ? "#F4F4F5" : c.id === frontId ? "#D4D4D8" : "#E4E4E7";
      ctx.strokeStyle = "#A1A1AA";
      ctx.lineWidth = 1;
      const r = [c.x * s + ox, c.y * s + oy, Math.max(2, c.w * s), Math.max(2, c.h * s)];
      ctx.fillRect(...r);
      ctx.strokeRect(r[0] + 0.5, r[1] + 0.5, r[2] - 1, r[3] - 1);
    }
    ctx.strokeStyle = "#27272A";
    ctx.lineWidth = 1.5;
    ctx.strokeRect(vp.x * s + ox, vp.y * s + oy, vp.w * s, vp.h * s);
  }
  let mmDrag = null;
  function minimapTo(e) {
    if (!mmMap) return;
    const r = mm.getBoundingClientRect();
    const wx = (e.clientX - r.left - mmMap.ox) / mmMap.s;
    const wy = (e.clientY - r.top - mmMap.oy) / mmMap.s;
    const z = state.view.zoom;
    state.view.x = innerWidth / 2 - wx * z;
    state.view.y = innerHeight / 2 - wy * z;
    invalidate();
  }
  mm.addEventListener("pointerdown", (e) => { e.stopPropagation(); mmDrag = e.pointerId; mm.setPointerCapture(e.pointerId); minimapTo(e); });
  mm.addEventListener("pointermove", (e) => { if (mmDrag === e.pointerId) minimapTo(e); });
  mm.addEventListener("pointerup", (e) => { if (mmDrag === e.pointerId) { mmDrag = null; scheduleSave(); } });

  // ---------------------------------------------------------------- settings
  function toggleSettings(open) {
    const show = open === undefined ? settingsEl.hidden : open;
    settingsEl.hidden = !show;
    $("#btn-settings").classList.toggle("on", show);
    if (show) fillSettings();
    invalidate();
  }
  function fillSettings() {
    const s = state.settings;
    $("#set-lang").value = s.lang;
    $("#set-dir").value = s.dir;
    $("#set-engine").value = s.searchEngine;
    $("#set-custom").value = s.customSearch || "";
    $(".custom-row").hidden = s.searchEngine !== "custom";
    $("#set-minimap").checked = !!s.showMinimap;
    $("#set-lowzoom").checked = !!s.lowZoomPictures;
    $("#set-snapzoom").value = Math.round((s.snapshotZoom || 0.35) * 100);
    $("#set-snapzoom").disabled = !s.lowZoomPictures;
    $("#set-autosleep-on").checked = !!s.autoSleep;
    $("#set-autosleep").value = s.autoSleepMinutes;
    $("#set-autosleep").disabled = !s.autoSleep;
    $("#set-maxawake-on").checked = !!s.limitAwake;
    $("#set-maxawake").value = s.maxAwake;
    $("#set-maxawake").disabled = !s.limitAwake;
    const fontSel = $("#set-font");
    const opts = [["", t("systemFont")], ["Segoe UI", "Segoe UI"], ["Tahoma", "Tahoma"], ["Arial", "Arial"]];
    for (const f of s.fonts) opts.push([f.family, f.family]);
    const fkey = state.settings.lang + JSON.stringify(opts);
    if (fontSel.dataset.key !== fkey) {
      fontSel.dataset.key = fkey;
      fontSel.innerHTML = "";
    }
    if (!fontSel.options.length) for (const [v, label] of opts) {
      const o = document.createElement("option");
      o.value = v; o.textContent = label;
      fontSel.appendChild(o);
    }
    fontSel.value = s.font || "";
    const list = $("#font-list");
    // Rebuild only when the list changed, so a click on Remove is not lost
    // when a blur re-fills the panel.
    const key = state.settings.lang + JSON.stringify(s.fonts);
    if (list.dataset.key === key) return;
    list.dataset.key = key;
    list.innerHTML = "";
    for (const f of s.fonts) {
      const li = document.createElement("li");
      const name = document.createElement("span");
      name.textContent = f.family;
      name.style.fontFamily = `"${f.family}"`;
      const rm = document.createElement("button");
      rm.textContent = t("removeFont");
      rm.onclick = () => removeFont(f.file);
      li.append(name, rm);
      list.appendChild(li);
    }
  }
  function onSetting(sel, fn) { $(sel).addEventListener("change", (e) => { fn(e.target.value); applySettings(); scheduleSave(); fillSettings(); }); }
  onSetting("#set-lang", (v) => (state.settings.lang = v === "fa" ? "fa" : "en"));
  onSetting("#set-dir", (v) => (state.settings.dir = v));
  onSetting("#set-font", (v) => (state.settings.font = v));
  onSetting("#set-engine", (v) => (state.settings.searchEngine = v));
  onSetting("#set-custom", (v) => {
    v = v.trim();
    if (v && !/^https?:\/\/\S*%s/.test(v)) { toast(t("badTemplate")); return; }
    state.settings.customSearch = v;
  });
  const clampInt = (v, lo, hi, d) => { const n = parseInt(v, 10); return Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : d; };
  onSetting("#set-autosleep", (v) => (state.settings.autoSleepMinutes = clampInt(v, 1, 1440, 15)));
  onSetting("#set-maxawake", (v) => (state.settings.maxAwake = clampInt(v, 1, 100, 6)));
  onSetting("#set-snapzoom", (v) => (state.settings.snapshotZoom = clampInt(v, 5, 100, 35) / 100));
  function onCheck(sel, key) {
    $(sel).addEventListener("change", (e) => { state.settings[key] = !!e.target.checked; applySettings(); invalidate(); scheduleSave(); fillSettings(); });
  }
  onCheck("#set-minimap", "showMinimap");
  onCheck("#set-lowzoom", "lowZoomPictures");
  onCheck("#set-autosleep-on", "autoSleep");
  onCheck("#set-maxawake-on", "limitAwake");

  $("#font-load").onclick = () => $("#font-file").click();
  $("#font-file").addEventListener("change", async (e) => {
    const file = e.target.files && e.target.files[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 20 * 1024 * 1024) { toast(t("fontTooBig")); return; }
    const buf = new Uint8Array(await file.arrayBuffer());
    let bin = "";
    for (let k = 0; k < buf.length; k += 0x8000) bin += String.fromCharCode.apply(null, buf.subarray(k, k + 0x8000));
    send({ t: "saveFont", name: file.name, data: btoa(bin) });
  });
  function removeFont(file) {
    const f = state.settings.fonts.find((x) => x.file === file);
    state.settings.fonts = state.settings.fonts.filter((x) => x.file !== file);
    if (f && state.settings.font === f.family) state.settings.font = "";
    send({ t: "deleteFont", file });
    applySettings(); scheduleSave(); fillSettings();
  }
  const loadedFaces = new Set();
  function registerFont(f) {
    if (loadedFaces.has(f.file)) return Promise.resolve();
    loadedFaces.add(f.file);
    const face = new FontFace(f.family, `url("fonts/${encodeURIComponent(f.file)}")`);
    return face.load().then((ff) => { document.fonts.add(ff); }).catch(() => { loadedFaces.delete(f.file); });
  }

  function applySettings() {
    const s = state.settings;
    const dir = s.dir === "auto" ? (s.lang === "fa" ? "rtl" : "ltr") : s.dir;
    document.documentElement.dir = dir;
    document.documentElement.lang = s.lang;
    s.fonts.forEach(registerFont);
    const base = '"Segoe UI", system-ui, Tahoma, Arial, sans-serif';
    document.documentElement.style.setProperty("--ui-font", s.font ? `"${s.font.replace(/"/g, "")}", ${base}` : base);
    document.querySelectorAll("[data-i18n]").forEach((el) => (el.textContent = t(el.dataset.i18n)));
    document.querySelectorAll("[data-i18n-title]").forEach((el) => (el.title = t(el.dataset.i18nTitle)));
    for (const d of els.values()) d.last = {};
    invalidate();
  }

  let toastTimer = 0;
  function toast(msg) {
    toastEl.textContent = msg;
    toastEl.hidden = false;
    invalidate();
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { toastEl.hidden = true; invalidate(); }, 3200);
  }

  window.addEventListener("resize", invalidate);

  // ---------------------------------------------------------------- from native
  function onNative(m) {
    switch (m.t) {
      case "init": {
        const w = m.workspace || {};
        state.view = Object.assign({ x: 0, y: 0, zoom: 1 }, w.view || {});
        state.settings = Object.assign(defaults(), w.settings || {});
        state.cards = (w.cards || []).map((c) => ({ ...c }));
        for (const c of state.cards) {
          if (c.sleeping) info(c.id).snap = `snap/${encodeURIComponent(c.id)}.png?v=${Date.now()}`;
        }
        const top = state.cards.slice().sort((a, b) => b.z - a.z)[0];
        frontId = top ? top.id : null;
        $("#app-version").textContent = m.version || "";
        applySettings();
        // Ask the native side for every awake card's page.
        for (const c of state.cards) if (c.url && !c.sleeping) send({ t: "wake", id: c.id, url: c.url });
        invalidate();
        break;
      }
      case "card": {
        const c = cardById(m.id);
        if (!c) break;
        const i = info(m.id);
        if (m.url !== undefined && m.url !== c.url) { c.url = m.url; scheduleSave(); }
        if (m.title !== undefined && m.title !== c.title) { c.title = m.title; scheduleSave(); }
        for (const k of ["loading", "canBack", "canFwd", "favicon", "crashed"]) if (m[k] !== undefined) i[k] = m[k];
        invalidate();
        break;
      }
      case "snap": {
        const i = info(m.id);
        i.snap = m.src;
        const d = els.get(m.id);
        if (d) d.last.snapSrc = null;
        invalidate();
        break;
      }
      case "slept": {
        const c = cardById(m.id);
        if (c && c.url) { c.sleeping = true; info(m.id).loading = false; invalidate(); scheduleSave(); }
        break;
      }
      case "focus": if (cardById(m.id) && frontId !== m.id) bringToFront(m.id); break;
      case "newCard": {
        const from = cardById(m.from);
        const opts = { url: m.url };
        if (from) { opts.at = { x: from.x + from.w + 40 + from.w / 2, y: from.y + from.h / 2 }; opts.w = from.w; opts.h = from.h; }
        addCard(opts);
        break;
      }
      case "accel": {
        if (m.id && cardById(m.id)) frontId = m.id;
        handleShortcut(m.key, true, false);
        break;
      }
      case "pageZoom": {
        const r = Number(m.ratio);
        if (!(r > 0) || !Number.isFinite(r)) break;
        const inside = m.x >= 0 && m.y >= 0 && m.x <= innerWidth && m.y <= innerHeight;
        zoomBy(r, inside ? m.x : innerWidth / 2, inside ? m.y : innerHeight / 2);
        break;
      }
      case "fullscreen": {
        fullscreenId = m.on ? m.id : (fullscreenId === m.id ? null : fullscreenId);
        invalidate();
        break;
      }
      case "fontSaved": {
        const f = { family: m.family, file: m.file };
        state.settings.fonts = state.settings.fonts.filter((x) => x.file !== f.file).concat([f]);
        state.settings.font = f.family;
        applySettings(); scheduleSave(); fillSettings();
        toast(t("fontSaved") + f.family);
        break;
      }
      case "fontError": toast(t("fontError") + (m.msg || "")); break;
      case "toast": toast(m.msg || ""); break;
    }
  }

  // ---------------------------------------------------------------- public API
  window.bb = {
    native: onNative,
    state, rt, sent, frameOf, toWorld, toScreen,
    addCard, closeCard, navigate, bringToFront, setSleeping, setZoom, zoomBy, fitAll, zoomToCard,
    flushSave: saveNow,
    toggleSettings,
    layout: () => JSON.parse(lastLayoutJson || "null"),
  };

  applySettings();
  invalidate();
  send({ t: "ready" });
})();

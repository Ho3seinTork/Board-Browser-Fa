//! `BoardBrowser.exe --selftest <folder> [--phase 1|2]`
//!
//! Drives the real app on Windows the way a person would (real mouse and
//! keyboard input through SendInput, real web sites over the internet) and
//! checks the board, the native page windows and the saved workspace. Writes
//! report.json, report.md and screenshots into <folder>. Phase 1 starts from
//! an empty data folder; phase 2 is a second run on the same folder and
//! checks that everything was restored.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use bb_core::geometry::{to_physical, RectF, RectI};
use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;
use tao::platform::windows::WindowExtWindows;
use windows::Win32::Foundation::HWND;
use wry::WebViewExtWindows;

use crate::app::{App, UserEvent};
use crate::native::{self, Button};

#[derive(Clone, Debug)]
pub struct Options {
    pub out: PathBuf,
    pub phase: u32,
}

impl Options {
    pub fn from_args(args: &[String]) -> Option<Options> {
        let i = args.iter().position(|a| a == "--selftest")?;
        let out = PathBuf::from(
            args.get(i + 1)
                .cloned()
                .unwrap_or_else(|| "selftest-out".into()),
        );
        let phase = args
            .iter()
            .position(|a| a == "--phase")
            .and_then(|j| args.get(j + 1))
            .and_then(|p| p.parse().ok())
            .unwrap_or(1);
        Some(Options { out, phase })
    }
}

pub enum TestReq {
    Eval(String, Sender<String>),
    CardEval(String, String, Sender<String>),
    State(Sender<Value>),
    Shot(PathBuf, Sender<bool>),
    BoardMsg(String),
    Foreground,
    Close,
}

/// Runs on the UI thread.
pub fn handle(app: &mut App, req: TestReq) {
    match req {
        TestReq::Eval(js, tx) => {
            let _ = app.board().evaluate_script_with_callback(&js, move |r| {
                let _ = tx.send(r);
            });
        }
        TestReq::CardEval(id, js, tx) => match app.cards().get(&id) {
            Some(c) => {
                let _ = c.webview.evaluate_script_with_callback(&js, move |r| {
                    let _ = tx.send(r);
                });
            }
            None => {
                let _ = tx.send("null".into());
            }
        },
        TestReq::State(tx) => {
            let parent = HWND(app.window().hwnd() as _);
            let mut cards = serde_json::Map::new();
            for (id, c) in app.cards() {
                let actual = native::rect_in_parent(c.hwnd, parent);
                cards.insert(
                    id.clone(),
                    json!({
                        "shown": c.shown,
                        "placed": c.placed,
                        "actual": actual,
                        "clip": native::clip_rects(c.hwnd),
                        "zoom": c.zoom,
                        "raster": c.raster,
                        "hides": c.hides,
                        "url": c.url,
                        "title": c.title,
                        "navOk": c.nav_ok,
                        "navStatus": c.nav_status,
                        "loads": c.loads,
                        "focused": c.focused,
                        "memoryLow": c.memory_low,
                    }),
                );
            }
            let (mem, procs) = native::webview2_memory();
            let size = app.window().inner_size();
            let _ = tx.send(json!({
                "hwnd": app.window().hwnd() as i64,
                "scale": app.window().scale_factor(),
                "client": [size.width, size.height],
                "cards": cards,
                "webview2Bytes": mem,
                "webview2Processes": procs,
                "boardHwnd": app.board().hwnd().0 as i64,
                "dataDir": app.paths().root,
                "log": app.log,
            }));
        }
        TestReq::Shot(path, tx) => {
            let hwnd = HWND(app.window().hwnd() as _);
            let ok = native::screenshot(hwnd)
                .and_then(|(w, h, px)| native::encode_png(w, h, &px))
                .map(|png| std::fs::write(&path, png).is_ok())
                .unwrap_or(false);
            let _ = tx.send(ok);
        }
        TestReq::BoardMsg(msg) => app.on_board_pub(&msg),
        TestReq::Foreground => {
            native::foreground(HWND(app.window().hwnd() as _));
            app.window().set_focus();
        }
        TestReq::Close => app.request_close(),
    }
}

pub fn start(opts: Options, proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&opts.out);
        let mut t = T {
            proxy: proxy.clone(),
            opts: opts.clone(),
            checks: Vec::new(),
            started: Instant::now(),
            notes: Vec::new(),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match opts.phase {
            2 => phase2(&mut t),
            3 => smoke(&mut t),
            _ => phase1(&mut t),
        }));
        if let Err(e) = result {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "panic".into());
            t.check("test script ran to the end", false, &msg);
        }
        let code = t.write_report();
        if opts.phase == 2 && code == 0 {
            // Leave through the normal close path, which saves the workspace.
            let _ = proxy.send_event(UserEvent::Test(TestReq::Close));
            std::thread::sleep(Duration::from_secs(8));
        }
        let _ = proxy.send_event(UserEvent::TestDone(code));
    });
}

struct Check {
    name: String,
    ok: bool,
    detail: String,
}

struct T {
    proxy: EventLoopProxy<UserEvent>,
    opts: Options,
    checks: Vec<Check>,
    started: Instant,
    notes: Vec<String>,
}

const LONG: Duration = Duration::from_secs(60);

impl T {
    fn check(&mut self, name: &str, ok: bool, detail: &str) -> bool {
        self.checks.push(Check {
            name: name.into(),
            ok,
            detail: detail.into(),
        });
        ok
    }
    fn note(&mut self, s: String) {
        self.notes.push(s);
    }

    fn eval(&self, js: &str) -> Value {
        let (tx, rx) = channel();
        // An expression, or "a; b; c" whose last part is the result.
        let body = if !js.trim_start().starts_with('(') && js.contains("; ") && !js.contains('{') {
            let mut parts: Vec<&str> = js.split("; ").collect();
            let last = parts.pop().unwrap_or("null");
            format!("{}; return ({last});", parts.join("; "))
        } else {
            format!("return ({js});")
        };
        let wrapped = format!(
            "(() => {{ try {{ {body} }} catch (e) {{ return {{ __error: String(e) }}; }} }})()"
        );
        let _ = self
            .proxy
            .send_event(UserEvent::Test(TestReq::Eval(wrapped, tx)));
        let s = rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| "null".into());
        serde_json::from_str(&s).unwrap_or(Value::Null)
    }
    fn card_eval(&self, id: &str, js: &str) -> Value {
        let (tx, rx) = channel();
        let _ = self
            .proxy
            .send_event(UserEvent::Test(TestReq::CardEval(id.into(), js.into(), tx)));
        let s = rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| "null".into());
        serde_json::from_str(&s).unwrap_or(Value::Null)
    }
    fn state(&self) -> Value {
        let (tx, rx) = channel();
        let _ = self.proxy.send_event(UserEvent::Test(TestReq::State(tx)));
        rx.recv_timeout(Duration::from_secs(20))
            .unwrap_or(Value::Null)
    }
    fn shot(&mut self, name: &str) {
        let (tx, rx) = channel();
        let path = self.opts.out.join(format!("{name}.png"));
        let _ = self
            .proxy
            .send_event(UserEvent::Test(TestReq::Shot(path, tx)));
        let ok = rx.recv_timeout(Duration::from_secs(20)).unwrap_or(false);
        if !ok {
            self.note(format!("screenshot {name} failed"));
        }
    }
    fn board_msg(&self, v: Value) {
        let _ = self
            .proxy
            .send_event(UserEvent::Test(TestReq::BoardMsg(v.to_string())));
    }
    fn foreground(&self) {
        let _ = self.proxy.send_event(UserEvent::Test(TestReq::Foreground));
        sleep(400);
    }
    fn wait(&self, timeout: Duration, mut f: impl FnMut(&T) -> bool) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < timeout {
            if f(self) {
                return true;
            }
            sleep(250);
        }
        false
    }
    fn hwnd(&self) -> HWND {
        HWND(self.state()["hwnd"].as_i64().unwrap_or(0) as _)
    }
    fn scale(&self) -> f64 {
        self.state()["scale"].as_f64().unwrap_or(1.0)
    }
    /// Screen point for a board (client, CSS px) point.
    fn screen(&self, x: f64, y: f64) -> (i32, i32) {
        let s = self.scale();
        native::client_to_screen(self.hwnd(), (x * s).round() as i32, (y * s).round() as i32)
    }
    fn click_at(&self, x: f64, y: f64) {
        let (sx, sy) = self.screen(x, y);
        native::mouse_move(sx, sy);
        sleep(60);
        native::mouse_button(Button::Left, true);
        sleep(40);
        native::mouse_button(Button::Left, false);
        sleep(150);
    }
    fn double_click_at(&self, x: f64, y: f64) {
        let (sx, sy) = self.screen(x, y);
        native::mouse_move(sx, sy);
        sleep(60);
        for _ in 0..2 {
            native::mouse_button(Button::Left, true);
            sleep(30);
            native::mouse_button(Button::Left, false);
            sleep(60);
        }
        sleep(300);
    }
    fn drag(&self, b: Button, from: (f64, f64), by: (f64, f64)) {
        let (sx, sy) = self.screen(from.0, from.1);
        let s = self.scale();
        native::mouse_move(sx, sy);
        sleep(80);
        native::mouse_button(b, true);
        sleep(80);
        let steps = 12;
        for k in 1..=steps {
            let f = k as f64 / steps as f64;
            native::mouse_move(
                sx + (by.0 * s * f).round() as i32,
                sy + (by.1 * s * f).round() as i32,
            );
            sleep(25);
        }
        sleep(80);
        native::mouse_button(b, false);
        sleep(400);
    }
    fn ctrl_key(&self, vk: u16) {
        native::key(0x11, true);
        sleep(30);
        native::key(vk, true);
        sleep(30);
        native::key(vk, false);
        sleep(30);
        native::key(0x11, false);
        sleep(400);
    }

    fn cards(&self) -> Vec<Value> {
        self.eval("bb.state.cards.map(c => ({...c, frame: bb.frameOf(c)}))")
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    fn card(&self, id: &str) -> Value {
        self.eval(&format!("(() => {{ const c = bb.state.cards.find(c => c.id === {id:?}); return c ? {{...c, frame: bb.frameOf(c), rt: bb.rt.get(c.id) || {{}}}} : null }})()"))
    }
    fn view(&self) -> Value {
        self.eval("({...bb.state.view})")
    }
    fn native_card(&self, id: &str) -> Value {
        self.state()["cards"][id].clone()
    }
    /// A board point with no card, toolbar or minimap under it.
    fn empty_point(&self) -> Option<(f64, f64)> {
        let v = self.eval(
            "(() => { const cx = innerWidth / 2, cy = innerHeight / 2, pts = []; for (let y = 120; y < innerHeight - 120; y += 17) for (let x = 120; x < innerWidth - 120; x += 23) pts.push([x, y]); pts.sort((a, b) => Math.hypot(a[0] - cx, a[1] - cy) - Math.hypot(b[0] - cx, b[1] - cy)); for (const [x, y] of pts) { const el = document.elementFromPoint(x, y); if (el && (el.id === 'board' || el.id === 'cards')) return [x, y]; } return null; })()",
        );
        Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
    }

    /// Add a card at a world position with a page.
    fn add_card(&self, url: &str, x: f64, y: f64, w: f64, h: f64) -> String {
        let v = self.eval(&format!(
            "bb.addCard({{ url: {url:?}, at: {{ x: {cx}, y: {cy} }}, w: {w}, h: {h} }}).id",
            cx = x + w / 2.0,
            cy = y + h / 2.0
        ));
        v.as_str().unwrap_or("").to_string()
    }

    fn wait_loaded(&self, id: &str, timeout: Duration) -> Value {
        let mut last = Value::Null;
        self.wait(timeout, |t| {
            last = t.native_card(id);
            last["navOk"].as_bool() == Some(true) && last["loads"].as_u64().unwrap_or(0) > 0
        });
        last
    }

    /// Every shown page window must sit exactly on its card body.
    fn check_sync(&mut self, label: &str) -> bool {
        sleep(500);
        let layout = self.eval("bb.layout()");
        let st = self.state();
        let scale = st["scale"].as_f64().unwrap_or(1.0);
        let mut bad = Vec::new();
        let mut n = 0;
        for lc in layout["cards"].as_array().cloned().unwrap_or_default() {
            let id = lc["id"].as_str().unwrap_or("");
            let nc = &st["cards"][id];
            if nc.is_null() || nc["shown"].as_bool() != Some(true) {
                continue;
            }
            n += 1;
            let body: RectF = serde_json::from_value(lc["body"].clone()).unwrap_or_default();
            let want = to_physical(body, scale);
            let got: RectI = serde_json::from_value(nc["actual"].clone()).unwrap_or_default();
            let close = (want.x - got.x).abs() <= 1
                && (want.y - got.y).abs() <= 1
                && (want.w - got.w).abs() <= 1
                && (want.h - got.h).abs() <= 1;
            if !close {
                bad.push(format!("{id}: want {want:?} got {got:?}"));
            }
        }
        let ok = bad.is_empty() && n > 0;
        self.check(
            &format!("page windows sit on card bodies ({label})"),
            ok,
            &format!("{n} shown; {}", bad.join("; ")),
        )
    }

    fn write_report(&mut self) -> i32 {
        let failed = self.checks.iter().filter(|c| !c.ok).count();
        let st = self.state();
        let report = json!({
            "phase": self.opts.phase,
            "seconds": self.started.elapsed().as_secs_f64(),
            "passed": self.checks.len() - failed,
            "failed": failed,
            "checks": self.checks.iter().map(|c| json!({"name": c.name, "ok": c.ok, "detail": c.detail})).collect::<Vec<_>>(),
            "notes": self.notes,
            "nativeLog": st["log"],
        });
        let _ = std::fs::write(
            self.opts
                .out
                .join(format!("report-phase{}.json", self.opts.phase)),
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        );
        let mut md = format!(
            "## Self-test phase {} — {} passed, {} failed ({:.0} s)\n\n",
            self.opts.phase,
            self.checks.len() - failed,
            failed,
            self.started.elapsed().as_secs_f64()
        );
        for c in &self.checks {
            md.push_str(&format!(
                "- {} {}{}\n",
                if c.ok { "✅" } else { "❌" },
                c.name,
                if c.detail.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", c.detail.replace('\n', " "))
                }
            ));
        }
        for n in &self.notes {
            md.push_str(&format!("- note: {n}\n"));
        }
        let _ = std::fs::write(
            self.opts
                .out
                .join(format!("report-phase{}.md", self.opts.phase)),
            md,
        );
        if failed == 0 {
            0
        } else {
            2
        }
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn rects_hit(rects: &[RectI], r: RectI) -> bool {
    rects
        .iter()
        .any(|a| a.x < r.x + r.w && r.x < a.x + a.w && a.y < r.y + r.h && r.y < a.y + a.h)
}

fn board_ready(t: &mut T) -> bool {
    let ok = t.wait(LONG, |t| {
        t.eval("!!(window.bb && document.readyState === 'complete')") == Value::Bool(true)
    });
    t.check("board UI loads", ok, "")
}

// ------------------------------------------------------------------ phase 1

fn phase1(t: &mut T) {
    if !board_ready(t) {
        return;
    }
    t.foreground();
    sleep(800);
    // A fresh start: pages stay live unless a box is ticked, no minimap, Google.
    let d = t.eval("(() => { const s = bb.state.settings; return [s.searchEngine, s.showMinimap, s.lowZoomPictures, s.autoSleep, s.limitAwake, document.querySelector('#minimap').hidden] })()");
    t.check(
        "defaults: Google, no minimap, pages always live",
        d == json!(["google", false, false, false, false, true]),
        &format!("{d}"),
    );
    let hint = t.eval("!document.querySelector('#empty-hint').hidden && !!document.querySelector('#toolbar').getBoundingClientRect().width");
    t.check(
        "empty board shows toolbar and hint",
        hint == Value::Bool(true),
        "",
    );
    t.shot("01-empty-board");

    // --- real double-click on the board opens a window with the start page
    let n0 = t.cards().len();
    t.double_click_at(420.0, 420.0);
    let ok = t.wait(Duration::from_secs(5), |t| t.cards().len() == n0 + 1);
    t.check("double-click on empty board opens a window", ok, "");
    let start_id = t
        .eval("bb.state.cards[bb.state.cards.length-1].id")
        .as_str()
        .unwrap_or("")
        .to_string();
    let start_visible = t.eval(&format!(
        "!document.querySelector('[data-id=\"{start_id}\"] .start').hidden"
    ));
    t.check(
        "new window shows the start page (no web view, no memory)",
        start_visible == Value::Bool(true) && t.native_card(&start_id).is_null(),
        "",
    );

    // --- real Ctrl+N
    let n1 = t.cards().len();
    t.click_at(30.0, 300.0); // focus the board
    t.ctrl_key(0x4E);
    let ok = t.wait(Duration::from_secs(5), |t| t.cards().len() == n1 + 1);
    t.check("Ctrl+N opens a window", ok, "");
    let extra = t
        .eval("bb.state.cards[bb.state.cards.length-1].id")
        .as_str()
        .unwrap_or("")
        .to_string();
    t.eval(&format!(
        "document.querySelector('[data-id=\"{extra}\"] .b-close').click()"
    ));
    sleep(300);
    t.check("close button closes a window", t.cards().len() == n1, "");

    // --- the start page search box loads a site over the internet
    t.eval(&format!("(() => {{ const i = document.querySelector('[data-id=\"{start_id}\"] .start-input'); i.value = 'example.com'; i.form.requestSubmit(); return 1 }})()"));
    let nc = t.wait_loaded(&start_id, LONG);
    let title_ok = t.wait(Duration::from_secs(10), |t| {
        t.card(&start_id)["title"]
            .as_str()
            .unwrap_or("")
            .contains("Example")
    });
    t.check(
        "typing example.com loads https://example.com",
        nc["navOk"] == Value::Bool(true) && title_ok,
        &format!("{}", nc),
    );
    let url = t.card(&start_id)["url"].as_str().unwrap_or("").to_string();
    t.check(
        "address got https:// added",
        url.starts_with("https://example.com"),
        &url,
    );

    // --- arrange: reset view, add real sites
    t.eval("bb.setZoom(1); bb.state.view.x = 0; bb.state.view.y = 0; bb.setZoom(0.5, 0, 0); 1");
    t.eval(&format!("(() => {{ const c = bb.state.cards.find(c => c.id === {start_id:?}); c.x = 140; c.y = 260; c.w = 900; c.h = 600; return 1 }})()"));
    let google = t.add_card("https://www.google.com", 1100.0, 260.0, 900.0, 600.0);
    let youtube = t.add_card("https://www.youtube.com", 140.0, 1000.0, 900.0, 600.0);
    let github = t.add_card("https://github.com", 1100.0, 1000.0, 900.0, 600.0);
    t.eval("bb.setZoom(0.5, 0, 0); 1");
    for (name, id, word) in [
        ("Google", &google, "Google"),
        ("YouTube", &youtube, "YouTube"),
        ("GitHub", &github, "GitHub"),
    ] {
        let nc = t.wait_loaded(id, Duration::from_secs(90));
        let title = t.card(id)["title"].as_str().unwrap_or("").to_string();
        let ok = nc["navOk"] == Value::Bool(true);
        t.check(
            &format!("{name} loads in a card (no iframe limits)"),
            ok,
            &format!("title: {title}; status {}", nc["navStatus"]),
        );
        let titled = t.wait(Duration::from_secs(10), |t| {
            t.card(id)["title"].as_str().unwrap_or("").contains(word)
        });
        t.check(&format!("{name} title reaches the card"), titled, &title);
    }
    sleep(2000);
    t.check_sync("after opening sites");
    let zooms: Vec<f64> = [&google, &youtube, &github]
        .iter()
        .map(|id| t.native_card(id)["zoom"].as_f64().unwrap_or(0.0))
        .collect();
    t.check(
        "page zoom follows board zoom (50%)",
        zooms.iter().all(|z| (z - 0.5).abs() < 0.01),
        &format!("{zooms:?}"),
    );
    t.shot("02-four-sites");

    // --- real middle-button drag pans the board
    t.eval("(() => { bb.setZoom(0.35); bb.state.view.x = innerWidth * 0.1; bb.state.view.y = innerHeight * 0.25; bb.setZoom(0.35); return 1 })()");
    sleep(600);
    if let Some(p) = t.empty_point() {
        let v0 = t.view();
        t.drag(Button::Middle, p, (120.0, 70.0));
        let v1 = t.view();
        let dx = v1["x"].as_f64().unwrap_or(0.0) - v0["x"].as_f64().unwrap_or(0.0);
        let dy = v1["y"].as_f64().unwrap_or(0.0) - v0["y"].as_f64().unwrap_or(0.0);
        t.check(
            "middle-drag pans the board",
            (dx - 120.0).abs() < 3.0 && (dy - 70.0).abs() < 3.0,
            &format!("moved {dx:.1},{dy:.1}"),
        );
        t.check_sync("after middle-drag pan");
    } else {
        t.check("found empty board space for panning", false, "");
    }
    // --- real left drag on empty board pans too
    if let Some(p) = t.empty_point() {
        let v0 = t.view();
        t.drag(Button::Left, p, (-60.0, -30.0));
        let v1 = t.view();
        let dx = v1["x"].as_f64().unwrap_or(0.0) - v0["x"].as_f64().unwrap_or(0.0);
        let dy = v1["y"].as_f64().unwrap_or(0.0) - v0["y"].as_f64().unwrap_or(0.0);
        t.check(
            "left-drag on empty board pans",
            (dx + 60.0).abs() < 3.0 && (dy + 30.0).abs() < 3.0,
            &format!("from {p:?} moved {dx:.1},{dy:.1}"),
        );
    }

    // --- real mouse wheel zooms around the cursor
    if let Some(p) = t.empty_point() {
        let world_before = t.eval(&format!("bb.toWorld({}, {})", p.0, p.1));
        let z0 = t.view()["zoom"].as_f64().unwrap_or(1.0);
        let (sx, sy) = t.screen(p.0, p.1);
        native::mouse_move(sx, sy);
        sleep(100);
        native::wheel(120);
        sleep(500);
        let z1 = t.view()["zoom"].as_f64().unwrap_or(1.0);
        let world_after = t.eval(&format!("bb.toWorld({}, {})", p.0, p.1));
        let drift = (world_before["x"].as_f64().unwrap_or(0.0)
            - world_after["x"].as_f64().unwrap_or(9.0))
        .abs()
            + (world_before["y"].as_f64().unwrap_or(0.0)
                - world_after["y"].as_f64().unwrap_or(9.0))
            .abs();
        t.check(
            "mouse wheel zooms in, centred on the cursor",
            z1 > z0 * 1.1 && drift < 1.0,
            &format!("zoom {z0:.3} -> {z1:.3}, drift {drift:.3}"),
        );
        native::wheel(-120);
        sleep(400);
        t.check_sync("after wheel zoom");
    }
    // --- toolbar buttons
    let z0 = t.view()["zoom"].as_f64().unwrap_or(1.0);
    t.eval("document.querySelector('#btn-zoom-in').click()");
    let z1 = t.view()["zoom"].as_f64().unwrap_or(1.0);
    t.eval("document.querySelector('#btn-zoom-out').click()");
    let z2 = t.view()["zoom"].as_f64().unwrap_or(1.0);
    t.eval("document.querySelector('#btn-zoom-reset').click()");
    let z3 = t.view()["zoom"].as_f64().unwrap_or(1.0);
    t.check(
        "toolbar +, − and 100% work",
        z1 > z0 && (z2 - z0).abs() < 1e-6 && (z3 - 1.0).abs() < 1e-9,
        &format!("{z0:.3} {z1:.3} {z2:.3} {z3:.3}"),
    );
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(800);
    let all_visible = t.eval("bb.state.cards.every(c => { const f = bb.frameOf(c); return f.x >= -1 && f.y >= -1 && f.x + f.w <= innerWidth + 1 && f.y + f.h <= innerHeight + 1 })");
    t.check(
        "Fit all shows every window",
        all_visible == Value::Bool(true),
        "",
    );
    t.check_sync("after Fit all");

    // --- real drag of a card by its header title
    t.eval(&format!("(() => {{ bb.setZoom(0.4); const c = bb.state.cards.find(c => c.id === {google:?}); const w = bb.toWorld(innerWidth * 0.3, innerHeight * 0.3); c.x = w.x; c.y = w.y; bb.bringToFront(c.id); return 1 }})()"));
    sleep(600);
    let c = t.card(&google);
    let f = &c["frame"];
    let zoom = t.view()["zoom"].as_f64().unwrap_or(1.0);
    let title_pt = t.eval(&format!("(() => {{ const r = document.querySelector('[data-id=\"{google}\"] .title-mini').getBoundingClientRect(); return [r.left + r.width/2, r.top + r.height/2] }})()"));
    let (hx, hy) = (
        title_pt[0]
            .as_f64()
            .unwrap_or(f["x"].as_f64().unwrap_or(0.0) + 300.0),
        title_pt[1].as_f64().unwrap_or(0.0),
    );
    let x0 = c["x"].as_f64().unwrap_or(0.0);
    t.drag(Button::Left, (hx, hy), (90.0, 40.0));
    let x1 = t.card(&google)["x"].as_f64().unwrap_or(0.0);
    t.check(
        "dragging the header moves the card",
        ((x1 - x0) * zoom - 90.0).abs() < 4.0,
        &format!("x {x0} -> {x1} at zoom {zoom:.3}"),
    );
    t.check_sync("after card drag");

    // --- real resize with the grip
    let c = t.card(&google);
    let f = &c["frame"];
    let (gx, gy) = (
        f["x"].as_f64().unwrap_or(0.0) + f["w"].as_f64().unwrap_or(0.0) - 6.0,
        f["y"].as_f64().unwrap_or(0.0) + f["h"].as_f64().unwrap_or(0.0) - 6.0,
    );
    let (w0, h0) = (
        c["w"].as_f64().unwrap_or(0.0),
        c["h"].as_f64().unwrap_or(0.0),
    );
    t.drag(Button::Left, (gx, gy), (60.0, 50.0));
    let c1 = t.card(&google);
    let (w1, h1) = (
        c1["w"].as_f64().unwrap_or(0.0),
        c1["h"].as_f64().unwrap_or(0.0),
    );
    t.check(
        "the grip resizes the card",
        ((w1 - w0) * zoom - 60.0).abs() < 4.0 && ((h1 - h0) * zoom - 50.0).abs() < 4.0,
        &format!("{w0}x{h0} -> {w1}x{h1}"),
    );
    t.check_sync("after resize");

    // --- overlap: the card in front hides the one behind it
    t.eval(&format!("(() => {{ const a = bb.state.cards.find(c => c.id === {google:?}), b = bb.state.cards.find(c => c.id === {github:?}); b.x = a.x + 200; b.y = a.y + 150; bb.bringToFront({github:?}); return 1 }})()"));
    sleep(700);
    let st = t.state();
    let scale = st["scale"].as_f64().unwrap_or(1.0);
    let front = t.card(&github);
    let front_frame: RectF = serde_json::from_value(front["frame"].clone()).unwrap_or_default();
    let back = &st["cards"][&google];
    let back_clip: Vec<RectI> = serde_json::from_value(back["clip"].clone()).unwrap_or_default();
    let back_pos: RectI = serde_json::from_value(back["actual"].clone()).unwrap_or_default();
    let fp = to_physical(front_frame, scale);
    let front_rel = RectI {
        x: fp.x - back_pos.x + 2,
        y: fp.y - back_pos.y + 2,
        w: fp.w - 4,
        h: fp.h - 4,
    };
    t.check(
        "the card behind is clipped where the front card covers it",
        !back_clip.is_empty() && !rects_hit(&back_clip, front_rel),
        &format!("{} clip rects", back_clip.len()),
    );
    // A real click on the back card's header brings it to front.
    let back_title = t.eval(&format!("(() => {{ const r = document.querySelector('[data-id=\"{google}\"] .title-mini').getBoundingClientRect(); return [r.left + 8, r.top + r.height/2] }})()"));
    t.click_at(
        back_title[0].as_f64().unwrap_or(0.0),
        back_title[1].as_f64().unwrap_or(0.0),
    );
    sleep(500);
    let zs = t.eval(&format!("[bb.state.cards.find(c => c.id === {google:?}).z, Math.max(...bb.state.cards.map(c => c.z))]"));
    t.check(
        "clicking a card brings it to the front",
        zs[0] == zs[1],
        &format!("{zs}"),
    );
    let st = t.state();
    let gh_clip: Vec<RectI> =
        serde_json::from_value(st["cards"][&github]["clip"].clone()).unwrap_or_default();
    t.check(
        "after that, the other card is the clipped one",
        !gh_clip.is_empty(),
        "",
    );
    t.shot("03-overlap");

    // --- the toolbar stays above pages
    t.eval(&format!("(() => {{ const c = bb.state.cards.find(c => c.id === {google:?}); const tb = document.querySelector('#toolbar').getBoundingClientRect(); const w = bb.toWorld(tb.left + 20, tb.top + 10); c.x = w.x; c.y = w.y; bb.bringToFront(c.id); return 1 }})()"));
    sleep(700);
    let st = t.state();
    let tb = t.eval("(() => { const r = document.querySelector('#toolbar').getBoundingClientRect(); return {x: r.left, y: r.top, w: r.width, h: r.height} })()");
    let tbr: RectF = serde_json::from_value(tb).unwrap_or_default();
    let tbp = to_physical(tbr, st["scale"].as_f64().unwrap_or(1.0));
    let g = &st["cards"][&google];
    let gpos: RectI = serde_json::from_value(g["actual"].clone()).unwrap_or_default();
    let gclip: Vec<RectI> = serde_json::from_value(g["clip"].clone()).unwrap_or_default();
    let tb_rel = RectI {
        x: tbp.x - gpos.x + 1,
        y: tbp.y - gpos.y + 1,
        w: tbp.w - 2,
        h: tbp.h - 2,
    };
    t.check(
        "a page under the toolbar is clipped so the toolbar stays usable",
        !gclip.is_empty() && !rects_hit(&gclip, tb_rel),
        "",
    );
    t.shot("04-under-toolbar");
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(900);

    // --- a real click inside a page focuses it and brings its card forward
    let ex = t.card(&start_id);
    let ef = &ex["frame"];
    let body_pt = (
        ef["x"].as_f64().unwrap_or(0.0) + 80.0,
        ef["y"].as_f64().unwrap_or(0.0) + 38.0 + 80.0,
    );
    t.eval(&format!("bb.bringToFront({github:?})"));
    sleep(300);
    t.eval(&format!(
        "(() => {{ const c = bb.state.cards.find(c => c.id === {start_id:?}); return 1 }})()"
    ));
    t.click_at(body_pt.0, body_pt.1);
    let ok = t.wait(Duration::from_secs(4), |t| {
        t.native_card(&start_id)["focused"] == Value::Bool(true)
    });
    let front_now = t.eval("[...document.querySelectorAll('.card.front')].map(e => e.dataset.id)");
    t.check(
        "clicking inside a page focuses it and brings it forward",
        ok && front_now[0].as_str() == Some(start_id.as_str()),
        &format!("{front_now}"),
    );

    // --- Ctrl+N while a page has focus
    let n = t.cards().len();
    t.ctrl_key(0x4E);
    let ok = t.wait(Duration::from_secs(5), |t| t.cards().len() == n + 1);
    t.check("Ctrl+N works while a web page has focus", ok, "");
    if ok {
        let id = t
            .eval("bb.state.cards[bb.state.cards.length-1].id")
            .as_str()
            .unwrap_or("")
            .to_string();
        t.eval(&format!("bb.closeCard({id:?})"));
    }

    // --- Ctrl+wheel over a page zooms the board
    t.click_at(body_pt.0, body_pt.1);
    let z0 = t.view()["zoom"].as_f64().unwrap_or(1.0);
    let (sx, sy) = t.screen(body_pt.0 + 40.0, body_pt.1 + 40.0);
    native::mouse_move(sx, sy);
    sleep(100);
    native::key(0x11, true);
    sleep(50);
    native::wheel(-120);
    sleep(80);
    native::key(0x11, false);
    let ok = t.wait(Duration::from_secs(3), |t| {
        (t.view()["zoom"].as_f64().unwrap_or(1.0) - z0).abs() > 0.01
    });
    t.check("Ctrl+wheel over a page zooms the board", ok, "");
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(900);

    // --- links that open a new window become a new card
    let n = t.cards().len();
    t.card_eval(&start_id, "(() => { const a = document.createElement('a'); a.href = 'https://example.org/'; a.target = '_blank'; document.body.appendChild(a); a.click(); return 1 })()");
    let ok = t.wait(Duration::from_secs(10), |t| t.cards().len() == n + 1);
    t.check("a link with target=_blank opens a new card", ok, "");
    if ok {
        let id = t
            .eval("bb.state.cards[bb.state.cards.length-1].id")
            .as_str()
            .unwrap_or("")
            .to_string();
        let nc = t.wait_loaded(&id, LONG);
        t.check(
            "the new card loads its page",
            nc["navOk"] == Value::Bool(true),
            &format!("{}", nc["url"]),
        );
        t.eval(&format!("bb.closeCard({id:?})"));
        sleep(300);
    }

    // --- back and forward
    t.eval(&format!(
        "bb.navigate({start_id:?}, 'https://www.iana.org/help/example-domains')"
    ));
    t.wait_loaded(&start_id, LONG);
    let can_back = t.wait(Duration::from_secs(10), |t| {
        t.card(&start_id)["rt"]["canBack"] == Value::Bool(true)
    });
    t.eval(&format!(
        "document.querySelector('[data-id=\"{start_id}\"] .b-back').click()"
    ));
    let back_ok = t.wait(Duration::from_secs(20), |t| {
        t.card(&start_id)["url"]
            .as_str()
            .unwrap_or("")
            .contains("example.com")
    });
    t.check("Back button goes back", can_back && back_ok, "");
    t.eval(&format!(
        "document.querySelector('[data-id=\"{start_id}\"] .b-fwd').click()"
    ));
    let fwd_ok = t.wait(Duration::from_secs(20), |t| {
        t.card(&start_id)["url"]
            .as_str()
            .unwrap_or("")
            .contains("iana.org")
    });
    t.check("Forward button goes forward", fwd_ok, "");
    let loads0 = t.native_card(&start_id)["loads"].as_u64().unwrap_or(0);
    t.eval(&format!(
        "document.querySelector('[data-id=\"{start_id}\"] .b-reload').click()"
    ));
    let ok = t.wait(Duration::from_secs(20), |t| {
        t.native_card(&start_id)["loads"].as_u64().unwrap_or(0) > loads0
    });
    t.check("Reload button reloads", ok, "");

    // --- search from the address bar, then with another engine
    t.eval(&format!("(() => {{ const i = document.querySelector('[data-id=\"{start_id}\"] .addr'); i.focus(); i.value = 'rust programming language'; i.dispatchEvent(new KeyboardEvent('keydown', {{key: 'Enter', bubbles: true}})); return 1 }})()"));
    let ok = t.wait(Duration::from_secs(20), |t| {
        t.card(&start_id)["url"]
            .as_str()
            .unwrap_or("")
            .contains("google.com/search?q=rust")
    });
    t.check(
        "words in the address bar search Google",
        ok,
        t.card(&start_id)["url"].as_str().unwrap_or(""),
    );
    t.eval("(() => { bb.toggleSettings(true); const s = document.querySelector('#set-engine'); s.value = 'duckduckgo'; s.dispatchEvent(new Event('change')); bb.flushSave(); return 1 })()");
    sleep(600);
    t.eval(&format!("bb.navigate({start_id:?}, 'hello world')"));
    let ok = t.wait(Duration::from_secs(20), |t| {
        t.card(&start_id)["url"]
            .as_str()
            .unwrap_or("")
            .contains("duckduckgo.com")
    });
    t.check(
        "the search engine can be changed (DuckDuckGo)",
        ok,
        t.card(&start_id)["url"].as_str().unwrap_or(""),
    );
    t.shot("05-settings-open");
    t.eval("bb.toggleSettings(false)");

    // --- sleep frees the page; a picture stays
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(1500);
    let (mem0, procs0) = {
        let s = t.state();
        (
            s["webview2Bytes"].as_u64().unwrap_or(0),
            s["webview2Processes"].as_u64().unwrap_or(0),
        )
    };
    t.eval(&format!(
        "document.querySelector('[data-id=\"{youtube}\"] .b-sleep').click()"
    ));
    let gone = t.wait(Duration::from_secs(10), |t| {
        t.native_card(&youtube).is_null()
    });
    t.check("Sleep closes the card's web view", gone, "");
    sleep(3000);
    let (mem1, procs1) = {
        let s = t.state();
        (
            s["webview2Bytes"].as_u64().unwrap_or(0),
            s["webview2Processes"].as_u64().unwrap_or(0),
        )
    };
    t.note(format!(
        "WebView2 memory before sleep {} MB in {procs0} processes, after {} MB in {procs1}",
        mem0 / 1_048_576,
        mem1 / 1_048_576
    ));
    t.check(
        "sleeping frees memory",
        mem1 < mem0,
        &format!("{} MB -> {} MB", mem0 / 1_048_576, mem1 / 1_048_576),
    );
    let snap = t.wait(Duration::from_secs(5), |t| {
        t.eval(&format!("(() => {{ const i = document.querySelector('[data-id=\"{youtube}\"] .snap'); return !i.hidden && i.complete && i.naturalWidth > 0 }})()")) == Value::Bool(true)
    });
    t.check("a sleeping card shows a picture of its page", snap, "");
    let snap_file = t.state()["dataDir"].as_str().map(|d| {
        PathBuf::from(d)
            .join("snapshots")
            .join(format!("{youtube}.png"))
    });
    t.check(
        "the picture is saved to disk",
        snap_file.map(|p| p.is_file()).unwrap_or(false),
        "",
    );
    t.shot("06-sleeping-card");
    t.eval(&format!(
        "document.querySelector('[data-id=\"{youtube}\"] .sleep-note').click()"
    ));
    let nc = t.wait_loaded(&youtube, LONG);
    t.check(
        "clicking a sleeping card wakes and reloads it",
        nc["navOk"] == Value::Bool(true),
        "",
    );

    // --- by default, zooming never hides a page or swaps it for a picture
    let hides = |t: &T| -> u64 {
        t.state()["cards"]
            .as_object()
            .map(|m| m.values().map(|c| c["hides"].as_u64().unwrap_or(0)).sum())
            .unwrap_or(0)
    };
    let h0 = hides(t);
    for z in [0.6, 0.35, 0.2, 0.12, 0.2, 0.5, 1.0, 0.2] {
        t.eval(&format!("bb.setZoom({z}); 1"));
        sleep(350);
    }
    if let Some(p) = t.empty_point() {
        let (sx, sy) = t.screen(p.0, p.1);
        native::mouse_move(sx, sy);
        sleep(100);
        for d in [-120, -120, -120, -120, 120, 120, 120, 120] {
            native::wheel(d);
            sleep(120);
        }
    }
    t.eval("bb.setZoom(0.2); 1");
    sleep(1200);
    let st = t.state();
    let live: Vec<String> = t
        .eval("bb.state.cards.filter(c => c.url && !c.sleeping).map(c => c.id)")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let all_shown = !live.is_empty()
        && live
            .iter()
            .all(|id| st["cards"][id]["shown"] == Value::Bool(true));
    t.check(
        "zooming in and out (down to 12%) keeps every page live",
        all_shown && hides(t) == h0,
        &format!("{} live, hides {} -> {}", live.len(), h0, hides(t)),
    );
    t.check_sync("at 20% with live pages");
    // Below WebView2's 25% zoom the page is drawn smaller, not reflowed.
    let gid = live.first().cloned().unwrap_or_default();
    let inner = t
        .card_eval(&gid, "window.innerWidth")
        .as_f64()
        .unwrap_or(0.0);
    let want = t
        .eval(&format!("(() => {{ const l = bb.layout().cards.find(c => c.id === {gid:?}); return l.body.w / bb.state.view.zoom }})()"))
        .as_f64()
        .unwrap_or(1.0);
    t.check(
        "at 20% a page keeps its full-size layout",
        (inner - want).abs() / want < 0.03,
        &format!(
            "page width {inner:.0}, card width {want:.0}, raster {}",
            t.state()["cards"][&gid]["raster"]
        ),
    );
    t.shot("07a-zoomed-out-live");

    // --- low zoom shows pictures instead of live pages, once ticked
    t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-lowzoom').click(); bb.toggleSettings(false); bb.flushSave(); return bb.state.settings.lowZoomPictures })()");
    t.eval("bb.setZoom(1); 1");
    sleep(1500);
    t.eval("bb.setZoom(0.2); 1");
    let ok = t.wait(Duration::from_secs(6), |t| {
        let s = t.state();
        s["cards"]
            .as_object()
            .map(|m| m.values().all(|c| c["shown"] == Value::Bool(false)))
            .unwrap_or(false)
    });
    t.check("below the picture zoom, live pages are hidden", ok, "");
    let pics = t.wait(Duration::from_secs(6), |t| {
        t.eval("[...document.querySelectorAll('.card')].filter(c => bb.state.cards.find(k => k.id === c.dataset.id).url).every(c => { const i = c.querySelector('.snap'); return !i.hidden && i.naturalWidth > 0 })") == Value::Bool(true)
    });
    t.check("…and every card shows a picture", pics, "");
    t.shot("07-zoomed-out-pictures");
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(1200);
    t.check_sync("back from low zoom");
    t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-lowzoom').click(); bb.toggleSettings(false); bb.flushSave(); return 1 })()");

    // --- most-awake cap
    t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-maxawake-on').click(); const s = document.querySelector('#set-maxawake'); s.value = '2'; s.dispatchEvent(new Event('change')); bb.toggleSettings(false); bb.flushSave(); return 1 })()");
    let ok = t.wait(Duration::from_secs(40), |t| {
        t.state()["cards"]
            .as_object()
            .map(|m| m.len() <= 2)
            .unwrap_or(false)
    });
    let slept = t.eval("bb.state.cards.filter(c => c.sleeping).length");
    t.check(
        "with a limit of 2 awake windows, the others go to sleep",
        ok && slept.as_u64().unwrap_or(0) >= 2,
        &format!("sleeping: {slept}"),
    );
    t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-maxawake-on').click(); bb.toggleSettings(false); bb.flushSave(); return 1 })()");

    // --- auto-sleep after idle time (BB_SLEEP_UNIT_SECS makes minutes seconds)
    if std::env::var("BB_SLEEP_UNIT_SECS").is_ok() {
        let awake_id = t
            .eval("(bb.state.cards.find(c => c.url && !c.sleeping) || {}).id")
            .as_str()
            .unwrap_or("")
            .to_string();
        t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-autosleep-on').click(); const s = document.querySelector('#set-autosleep'); s.value = '8'; s.dispatchEvent(new Event('change')); bb.toggleSettings(false); bb.flushSave(); document.querySelector('#board').focus(); return 1 })()");
        t.click_at(30.0, 300.0);
        let ok = t.wait(Duration::from_secs(45), |t| {
            t.card(&awake_id)["sleeping"] == Value::Bool(true)
        });
        t.check("unused windows fall asleep after the set time", ok, "");
        t.eval("(() => { bb.toggleSettings(true); document.querySelector('#set-autosleep-on').click(); bb.toggleSettings(false); bb.flushSave(); return 1 })()");
    }

    // --- Persian, right to left, and a local font
    t.eval("(() => { bb.toggleSettings(true); const s = document.querySelector('#set-lang'); s.value = 'fa'; s.dispatchEvent(new Event('change')); return 1 })()");
    sleep(400);
    let fa = t.eval(
        "[document.documentElement.dir, document.querySelector('#btn-new').textContent.trim()]",
    );
    t.check(
        "Persian switches the UI to right-to-left",
        fa[0] == "rtl" && fa[1].as_str().unwrap_or("").contains("پنجره"),
        &format!("{fa}"),
    );
    let font_path = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()))
        .join("Fonts")
        .join("tahoma.ttf");
    match std::fs::read(&font_path) {
        Ok(bytes) => {
            use base64::Engine as _;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            t.board_msg(json!({ "t": "saveFont", "name": "Tahoma Test.ttf", "data": data }));
            let ok = t.wait(Duration::from_secs(10), |t| {
                t.eval("bb.state.settings.font") == Value::String("Tahoma Test".into())
            });
            t.check("a font file can be loaded and is saved", ok, "");
            let applied = t.wait(Duration::from_secs(10), |t| t.eval("document.fonts.check('12px \"Tahoma Test\"') && getComputedStyle(document.body).fontFamily.includes('Tahoma Test')") == Value::Bool(true));
            t.check("the loaded font is used by the UI", applied, "");
        }
        Err(e) => t.note(format!("no tahoma.ttf to test fonts with: {e}")),
    }
    t.eval("bb.toggleSettings(false)");
    sleep(500);
    t.shot("08-persian-rtl");

    // --- bad input is handled
    t.board_msg(json!({ "t": "saveFont", "name": "evil.exe", "data": "AAAA" }));
    t.board_msg(json!({ "t": "wake", "id": "../../x", "url": "https://example.com" }));
    t.board_msg(json!({ "t": "navigate", "id": "nope", "input": "javascript:alert(1)" }));
    sleep(800);
    t.check(
        "bad messages are ignored",
        t.state()["cards"].get("../../x").is_none(),
        "",
    );

    // --- save the expected state for phase 2
    t.eval("document.querySelector('#btn-fit').click()");
    sleep(900);
    t.eval(&format!("bb.setSleeping({google:?}, false)"));
    t.eval(&format!("bb.setSleeping({start_id:?}, false)"));
    t.wait_loaded(&google, LONG);
    t.wait_loaded(&start_id, LONG);
    t.eval(&format!("bb.setSleeping({youtube:?}, true)"));
    sleep(2500);
    t.eval("bb.flushSave()");
    sleep(800);
    let expected = t.eval("({ view: {...bb.state.view}, cards: bb.state.cards.map(c => ({id: c.id, x: c.x, y: c.y, w: c.w, h: c.h, z: c.z, sleeping: !!c.sleeping, url: c.url})), settings: bb.state.settings })");
    let _ = std::fs::write(
        t.opts.out.join("expected.json"),
        serde_json::to_string_pretty(&expected).unwrap_or_default(),
    );
    let saved = t.state()["dataDir"]
        .as_str()
        .map(|d| PathBuf::from(d).join("workspace.json"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let saved: Value = serde_json::from_str(&saved).unwrap_or(Value::Null);
    let same = saved["cards"].as_array().map(|a| a.len())
        == expected["cards"].as_array().map(|a| a.len())
        && saved["view"]["zoom"]
            .as_f64()
            .map(|z| (z - expected["view"]["zoom"].as_f64().unwrap_or(0.0)).abs() < 1e-9)
            .unwrap_or(false);
    t.check("workspace.json holds the windows and the view", same, "");
}

// ------------------------------------------------------------------ smoke

/// A short run: the board loads and one site opens (used for the GNU build).
fn smoke(t: &mut T) {
    if !board_ready(t) {
        return;
    }
    let id = t.add_card("https://example.com", 0.0, 0.0, 800.0, 500.0);
    let nc = t.wait_loaded(&id, LONG);
    t.check(
        "a site loads in a card",
        nc["navOk"] == Value::Bool(true),
        &format!("{nc}"),
    );
    sleep(1500);
    t.check_sync("smoke");
    t.shot("smoke");
}

// ------------------------------------------------------------------ phase 2

fn phase2(t: &mut T) {
    if !board_ready(t) {
        return;
    }
    t.foreground();
    let expected: Value = std::fs::read_to_string(t.opts.out.join("expected.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    if expected.is_null() {
        t.check("phase 1 left expected.json", false, "");
        return;
    }
    sleep(1500);
    let now = t.eval("({ view: {...bb.state.view}, cards: bb.state.cards.map(c => ({id: c.id, x: c.x, y: c.y, w: c.w, h: c.h, z: c.z, sleeping: !!c.sleeping, url: c.url})), settings: bb.state.settings })");
    let ev = &expected["view"];
    let nv = &now["view"];
    let view_ok = ["x", "y", "zoom"]
        .iter()
        .all(|k| (ev[k].as_f64().unwrap_or(1.0) - nv[k].as_f64().unwrap_or(0.0)).abs() < 1e-6);
    t.check(
        "board pan and zoom are restored",
        view_ok,
        &format!("{ev} vs {nv}"),
    );
    let ec = expected["cards"].as_array().cloned().unwrap_or_default();
    let nc = now["cards"].as_array().cloned().unwrap_or_default();
    t.check(
        "the same windows are restored",
        ec.len() == nc.len() && !ec.is_empty(),
        &format!("{} vs {}", ec.len(), nc.len()),
    );
    let mut pos_ok = true;
    let mut detail = String::new();
    for e in &ec {
        let id = e["id"].as_str().unwrap_or("");
        match nc.iter().find(|c| c["id"].as_str() == Some(id)) {
            Some(c) => {
                for k in ["x", "y", "w", "h"] {
                    if (e[k].as_f64().unwrap_or(0.0) - c[k].as_f64().unwrap_or(1.0)).abs() > 1e-6 {
                        pos_ok = false;
                        detail.push_str(&format!("{id}.{k} "));
                    }
                }
                let host = |v: &Value| {
                    v.as_str()
                        .unwrap_or("")
                        .split('/')
                        .nth(2)
                        .unwrap_or("")
                        .to_string()
                };
                if e["sleeping"] != c["sleeping"] || host(&e["url"]) != host(&c["url"]) {
                    pos_ok = false;
                    detail.push_str(&format!("{id} state "));
                }
            }
            None => {
                pos_ok = false;
                detail.push_str(&format!("{id} missing "));
            }
        }
    }
    t.check(
        "positions, sizes, addresses and sleep states are restored",
        pos_ok,
        &detail,
    );
    t.check(
        "settings are restored (Persian, DuckDuckGo, font)",
        now["settings"]["lang"] == "fa"
            && now["settings"]["searchEngine"] == "duckduckgo"
            && now["settings"] == expected["settings"],
        "",
    );
    t.check(
        "right-to-left is restored",
        t.eval("document.documentElement.dir") == "rtl",
        "",
    );
    // Awake cards load again, sleeping ones show their saved picture.
    for e in &ec {
        let id = e["id"].as_str().unwrap_or("").to_string();
        if e["url"].as_str().unwrap_or("").is_empty() {
            continue;
        }
        if e["sleeping"] == Value::Bool(true) {
            let ok = t.wait(Duration::from_secs(8), |t| {
                t.eval(&format!("(() => {{ const i = document.querySelector('[data-id=\"{id}\"] .snap'); return !!i && !i.hidden && i.complete && i.naturalWidth > 0 }})()")) == Value::Bool(true)
            });
            t.check(
                &format!("sleeping card {id} shows its saved picture"),
                ok,
                "",
            );
            t.check(
                &format!("sleeping card {id} has no web view"),
                t.native_card(&id).is_null(),
                "",
            );
        } else {
            let n = t.wait_loaded(&id, Duration::from_secs(90));
            t.check(
                &format!("awake card {id} loads again"),
                n["navOk"] == Value::Bool(true),
                &format!("{}", n["url"]),
            );
        }
    }
    sleep(1500);
    if ec
        .iter()
        .any(|e| e["sleeping"] == Value::Bool(false) && !e["url"].as_str().unwrap_or("").is_empty())
    {
        t.check_sync("after restore");
    }
    t.eval("(() => { const s = document.querySelector('#set-lang'); s.value = 'en'; s.dispatchEvent(new Event('change')); return 1 })()");
    sleep(600);
    t.shot("09-restored");
}

#[allow(dead_code)]
fn unused(_: &App) {}

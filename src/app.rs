//! The window, the board web view, the cards' web views, and the messages
//! between them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bb_core::geometry::{clip_all, to_physical, CardLayout, RectF, RectI};
use bb_core::sleep::{cards_to_sleep, AwakeCard};
use bb_core::url::{engine_template, normalize_input};
use bb_core::workspace::{safe_font_file_name, Workspace};
use serde::Deserialize;
use serde_json::{json, Value};
use tao::dpi::{LogicalSize, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Icon, Window, WindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::HWND;
use wry::{
    MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use crate::cards::{self, Card, CardEvent};
use crate::native;
use crate::paths::Paths;
use crate::selftest::{self, TestReq};

pub enum UserEvent {
    Board(String),
    Card(String, CardEvent),
    Captured { id: String, bytes: Option<Vec<u8>> },
    Test(TestReq),
    TestDone(i32),
}

#[derive(Deserialize, Default, Clone)]
struct LayoutCard {
    id: String,
    frame: RectF,
    body: RectF,
    #[serde(default)]
    holes: Vec<RectF>,
    z: f64,
    live: bool,
    #[serde(rename = "pageZoom", default = "one")]
    page_zoom: f64,
}
fn one() -> f64 {
    1.0
}

#[derive(Deserialize, Default, Clone)]
struct Layout {
    viewport: RectF,
    #[serde(default)]
    overlays: Vec<RectF>,
    #[serde(default)]
    cards: Vec<LayoutCard>,
    #[serde(rename = "snapshotMode", default)]
    snapshot_mode: bool,
}

/// What happens after a page picture is taken.
#[derive(Clone, Copy, PartialEq)]
enum AfterCapture {
    Nothing,
    Sleep { tell_board: bool },
}

pub struct App {
    window: Window,
    board: WebView,
    env: ICoreWebView2Environment,
    proxy: EventLoopProxy<UserEvent>,
    paths: Paths,
    pub ws: Workspace,
    cards: HashMap<String, Card>,
    layout: Layout,
    snapshot_mode: bool,
    after_capture: HashMap<String, AfterCapture>,
    snap_version: u64,
    stack_key: Vec<String>,
    closing: Option<Instant>,
    close_saved: bool,
    board_ready: bool,
    next_tick: Instant,
    pending_captures: Vec<(Instant, String)>,
    pub log: Vec<String>,
}

const TICK: Duration = Duration::from_secs(5);

fn window_icon() -> Option<Icon> {
    let dec = png::Decoder::new(std::io::Cursor::new(crate::assets::ICON_PNG));
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Icon::from_rgba(buf, info.width, info.height).ok()
}

pub fn run(test: Option<selftest::Options>) -> Result<(), String> {
    let paths = Paths::resolve().map_err(|e| format!("Cannot create the data folder: {e}"))?;
    #[cfg(not(target_env = "msvc"))]
    webview2_com_sys::loader::set_cache_dir(paths.root.join("runtime"));

    let ws = Workspace::load(&paths.workspace);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("BoardBrowser")
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        .with_window_icon(window_icon())
        .with_maximized(true)
        .build(&event_loop)
        .map_err(|e| format!("Cannot open the window: {e}"))?;

    let mut web_context = WebContext::new(Some(paths.webview.clone()));
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let board_proxy = proxy.clone();
    let serve_paths = paths.clone();
    let board = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_id("board")
        .with_url("bb://localhost/index.html")
        .with_custom_protocol("bb".into(), move |_id, req| crate::assets::serve(&serve_paths, req))
        .with_ipc_handler(move |req| {
            let _ = board_proxy.send_event(UserEvent::Board(req.body().clone()));
        })
        .with_bounds(Rect {
            position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
            size: wry::dpi::LogicalSize::new(size.width, size.height).into(),
        })
        .with_background_color((244, 244, 245, 255))
        .with_hotkeys_zoom(false)
        .with_devtools(cfg!(debug_assertions) || std::env::var_os("BB_DEVTOOLS").is_some())
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .build_as_child(&window)
        .map_err(|e| {
            format!(
                "Cannot start Microsoft Edge WebView2: {e}\n\nWebView2 Runtime comes with Windows 10/11. If it is missing, install it from https://go.microsoft.com/fwlink/p/?LinkId=2124703"
            )
        })?;
    native::clip_siblings(board.hwnd());
    let env = board.environment();

    let mut app = App {
        window,
        board,
        env,
        proxy: proxy.clone(),
        paths,
        ws,
        cards: HashMap::new(),
        layout: Layout::default(),
        snapshot_mode: false,
        after_capture: HashMap::new(),
        snap_version: 1,
        stack_key: Vec::new(),
        closing: None,
        close_saved: false,
        board_ready: false,
        next_tick: Instant::now() + TICK,
        pending_captures: Vec::new(),
        log: Vec::new(),
    };

    if let Some(opts) = test {
        selftest::start(opts, proxy.clone());
    }

    let mut web_context = Some(web_context);
    event_loop.run(move |event, _, control_flow| {
        let wake_at = app.next_deadline();
        *control_flow = ControlFlow::WaitUntil(wake_at);
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.on_timer(),
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => app.begin_close(),
                WindowEvent::Resized(size) => app.on_resize(size),
                WindowEvent::ScaleFactorChanged { new_inner_size, .. } => {
                    app.on_resize(*new_inner_size)
                }
                _ => {}
            },
            Event::UserEvent(ev) => match ev {
                UserEvent::Board(msg) => app.on_board(&msg),
                UserEvent::Card(id, ev) => app.on_card(&id, ev),
                UserEvent::Captured { id, bytes } => app.on_captured(&id, bytes),
                UserEvent::Test(req) => selftest::handle(&mut app, req),
                UserEvent::TestDone(code) => {
                    app.save_now();
                    app.shutdown();
                    let _ = web_context.take();
                    std::process::exit(code);
                }
            },
            _ => {}
        }
        if let Some(t) = app.closing {
            if app.close_saved || t.elapsed() > Duration::from_millis(700) {
                app.finish_close(control_flow);
            }
        }
        if *control_flow == ControlFlow::Exit {
            let _ = web_context.take();
        }
    });
}

impl App {
    // ---------------------------------------------------------------- helpers

    pub fn window(&self) -> &Window {
        &self.window
    }
    pub fn board(&self) -> &WebView {
        &self.board
    }
    pub fn cards(&self) -> &HashMap<String, Card> {
        &self.cards
    }
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        if self.log.len() > 500 {
            self.log.drain(0..250);
        }
        self.log.push(s);
    }

    pub fn to_board(&self, msg: Value) {
        if !self.board_ready {
            return;
        }
        let js = format!("window.bb && window.bb.native({msg});");
        let _ = self.board.evaluate_script(&js);
    }

    fn next_deadline(&self) -> Instant {
        let mut t = self.next_tick;
        for (at, _) in &self.pending_captures {
            t = t.min(*at);
        }
        if let Some(c) = self.closing {
            t = t.min(c + Duration::from_millis(750));
        }
        for c in self.cards.values() {
            if let Some(s) = c.capture_started {
                t = t.min(s + Duration::from_millis(4100));
            }
        }
        t.max(Instant::now() + Duration::from_millis(5))
    }

    fn scale(&self) -> f64 {
        self.window.scale_factor()
    }

    // ---------------------------------------------------------------- window

    fn on_resize(&mut self, size: PhysicalSize<u32>) {
        let _ = self.board.set_bounds(Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(size.width, size.height).into(),
        });
        // The board reports a new layout on its resize event; re-apply the
        // old one at the new scale meanwhile.
        for c in self.cards.values_mut() {
            c.placed = None;
            c.clip = None;
        }
        self.apply_layout();
    }

    /// Used by the self-test: close the way the window's X button does.
    pub fn request_close(&mut self) {
        self.begin_close();
    }

    pub fn on_board_pub(&mut self, msg: &str) {
        self.on_board(msg);
    }

    fn begin_close(&mut self) {
        if self.closing.is_some() {
            return;
        }
        self.closing = Some(Instant::now());
        // Ask the board for its latest state; finish when it arrives.
        let _ = self
            .board
            .evaluate_script("window.bb && window.bb.flushSave();");
    }

    fn finish_close(&mut self, control_flow: &mut ControlFlow) {
        self.save_now();
        self.shutdown();
        *control_flow = ControlFlow::Exit;
    }

    pub fn shutdown(&mut self) {
        // Pages go before the board and the window.
        self.cards.clear();
    }

    pub fn save_now(&mut self) {
        if let Err(e) = self.ws.save(&self.paths.workspace) {
            self.note(format!("save failed: {e}"));
        }
    }

    // ---------------------------------------------------------------- timer

    fn on_timer(&mut self) {
        let now = Instant::now();
        // Delayed pictures of pages that finished loading.
        let due: Vec<String> = self
            .pending_captures
            .iter()
            .filter(|(t, _)| *t <= now)
            .map(|(_, id)| id.clone())
            .collect();
        self.pending_captures.retain(|(t, _)| *t > now);
        for id in due {
            match self.cards.get_mut(&id) {
                // A hidden page never paints, so its picture would never come.
                Some(c) if !c.shown => c.want_capture = true,
                Some(_) => self.capture(&id, AfterCapture::Nothing),
                None => {}
            }
        }
        // A picture that never came back must not keep a card awake...
        let stuck: Vec<String> = self
            .cards
            .values()
            .filter(|c| {
                c.capture_started
                    .map(|t| t.elapsed() > Duration::from_secs(4))
                    .unwrap_or(false)
            })
            .map(|c| c.id.clone())
            .collect();
        for id in stuck {
            self.note(format!("picture of {id} timed out"));
            self.on_captured(&id, None);
        }
        // ...nor keep a page on screen.
        let mut relayout = false;
        for c in self.cards.values_mut() {
            if c.hold_for_capture
                && c.capture_started
                    .map(|t| t.elapsed() > Duration::from_millis(1500))
                    .unwrap_or(true)
            {
                c.hold_for_capture = false;
                relayout = true;
            }
        }
        if relayout {
            self.apply_layout();
        }
        if now >= self.next_tick {
            self.next_tick = now + TICK;
            self.enforce_sleep_policy(None);
            // With "pictures when zoomed out" ticked, keep pictures of the pages
            // fresh. Otherwise pages are never swapped for pictures by zoom.
            let refresh = self.ws.settings.low_zoom_pictures;
            let old: Vec<String> = self
                .cards
                .values()
                .filter(|c| refresh && c.shown && c.capture_started.is_none() && c.loads > 0)
                .filter(|c| {
                    c.last_capture
                        .map(|t| t.elapsed() > Duration::from_secs(60))
                        .unwrap_or(true)
                })
                .map(|c| c.id.clone())
                .collect();
            for id in old {
                self.capture(&id, AfterCapture::Nothing);
            }
        }
    }

    // ---------------------------------------------------------------- board messages

    fn on_board(&mut self, msg: &str) {
        let v: Value = match serde_json::from_str(msg) {
            Ok(v) => v,
            Err(_) => return,
        };
        let t = v.get("t").and_then(Value::as_str).unwrap_or("");
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        match t {
            "ready" => {
                self.board_ready = true;
                let msg = json!({ "t": "init", "workspace": self.ws, "version": crate::VERSION });
                self.to_board(msg);
            }
            "layout" => {
                if let Ok(l) = serde_json::from_value::<Layout>(v) {
                    self.layout = l;
                    self.apply_layout();
                }
            }
            "save" => {
                if let Some(w) = v.get("workspace") {
                    if let Ok(mut ws) = serde_json::from_value::<Workspace>(w.clone()) {
                        ws.sanitize();
                        self.ws = ws;
                        self.save_now();
                    }
                }
                if self.closing.is_some() {
                    self.close_saved = true;
                }
            }
            "navigate" => {
                let input = v.get("input").and_then(Value::as_str).unwrap_or("");
                let template = engine_template(
                    &self.ws.settings.search_engine,
                    &self.ws.settings.custom_search,
                );
                if let Some(url) = normalize_input(input, &template) {
                    self.navigate(&id, &url);
                }
            }
            "wake" => {
                let url = v
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let reload = v.get("reload").and_then(Value::as_bool).unwrap_or(false);
                if let Some(c) = self.cards.get(&id) {
                    if reload {
                        let _ = c.webview.reload();
                    }
                } else if is_loadable(&url) {
                    self.open(&id, &url);
                }
            }
            "sleep" => self.sleep_card(&id, false),
            "close" => {
                self.cards.remove(&id);
                self.after_capture.remove(&id);
                self.pending_captures.retain(|(_, c)| *c != id);
                if let Some(p) = self.paths.snapshot(&id) {
                    let _ = std::fs::remove_file(p);
                }
                self.restack();
            }
            "back" | "forward" | "reload" | "stop" => {
                if let Some(c) = self.cards.get_mut(&id) {
                    c.last_active = Instant::now();
                    let core = c.core();
                    unsafe {
                        let _ = match t {
                            "back" => core.GoBack(),
                            "forward" => core.GoForward(),
                            "reload" => core.Reload(),
                            _ => core.Stop(),
                        };
                    }
                }
            }
            "active" => {
                if let Some(c) = self.cards.get_mut(&id) {
                    c.last_active = Instant::now();
                }
            }
            "saveFont" => self.save_font(&v),
            "deleteFont" => {
                let file = v.get("file").and_then(Value::as_str).unwrap_or("");
                if let Some(p) = self.paths.font(file) {
                    let _ = std::fs::remove_file(p);
                }
            }
            _ => {}
        }
    }

    fn save_font(&mut self, v: &Value) {
        let name = v.get("name").and_then(Value::as_str).unwrap_or("");
        let data = v.get("data").and_then(Value::as_str).unwrap_or("");
        let fail = |app: &App, msg: &str| app.to_board(json!({ "t": "fontError", "msg": msg }));
        let Some(file) = safe_font_file_name(name) else {
            return fail(self, "use a .ttf, .otf, .woff or .woff2 file");
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
            return fail(self, "the file could not be read");
        };
        if bytes.len() > 20 * 1024 * 1024 || bytes.len() < 12 {
            return fail(self, "the file is empty or too large");
        }
        let magic = &bytes[0..4];
        let ok = magic == [0, 1, 0, 0]
            || magic == b"OTTO"
            || magic == b"true"
            || magic == b"wOFF"
            || magic == b"wOF2"
            || magic == b"ttcf";
        if !ok {
            return fail(self, "this is not a font file");
        }
        // Do not overwrite a different font that has the same name.
        let mut target = file.clone();
        let mut n = 1;
        while let Some(p) = self.paths.font(&target) {
            match std::fs::read(&p) {
                Ok(existing) if existing != bytes => {
                    n += 1;
                    let (stem, ext) = file.rsplit_once('.').unwrap_or((&file, "ttf"));
                    target = format!("{stem}-{n}.{ext}");
                }
                _ => break,
            }
        }
        let Some(path) = self.paths.font(&target) else {
            return fail(self, "bad file name");
        };
        if let Err(e) = std::fs::write(&path, &bytes) {
            return fail(self, &e.to_string());
        }
        let family = target
            .rsplit_once('.')
            .map(|(s, _)| s)
            .unwrap_or(&target)
            .replace(['_', '-'], " ");
        self.to_board(json!({ "t": "fontSaved", "file": target, "family": family.trim() }));
    }

    // ---------------------------------------------------------------- cards

    fn open(&mut self, id: &str, url: &str) {
        if !bb_core::workspace::is_valid_id(id) || self.cards.contains_key(id) {
            return;
        }
        match cards::create(&self.window, &self.env, &self.proxy, id, url) {
            Ok(card) => {
                self.cards.insert(id.to_string(), card);
                self.restack();
                self.apply_layout();
                self.enforce_sleep_policy(Some(id));
            }
            Err(e) => {
                self.note(format!("cannot create page {id}: {e}"));
                self.to_board(
                    json!({ "t": "toast", "msg": format!("Could not open the page: {e}") }),
                );
            }
        }
    }

    fn navigate(&mut self, id: &str, url: &str) {
        if let Some(c) = self.cards.get_mut(id) {
            c.last_active = Instant::now();
            let _ = c.webview.load_url(url);
        } else {
            self.open(id, url);
        }
        self.to_board(
            json!({ "t": "card", "id": id, "url": url, "loading": true, "crashed": false }),
        );
    }

    /// Put a card to sleep: take a picture if it is on screen, then close its
    /// web view so its memory is freed.
    fn sleep_card(&mut self, id: &str, tell_board: bool) {
        let Some(c) = self.cards.get(id) else { return };
        if c.shown && !self.snapshot_mode {
            self.capture(id, AfterCapture::Sleep { tell_board });
        } else {
            self.drop_card(id, tell_board);
        }
    }

    fn drop_card(&mut self, id: &str, tell_board: bool) {
        if self.cards.remove(id).is_some() {
            self.note(format!("slept {id}"));
            self.restack();
            if tell_board {
                self.to_board(json!({ "t": "slept", "id": id }));
            }
        }
    }

    fn capture(&mut self, id: &str, after: AfterCapture) {
        let Some(c) = self.cards.get_mut(id) else {
            return;
        };
        if !c.shown {
            // A hidden page never paints: keep its last picture.
            c.want_capture = true;
            if let AfterCapture::Sleep { tell_board } = after {
                self.drop_card(id, tell_board);
            }
            return;
        }
        if after != AfterCapture::Nothing {
            self.after_capture.insert(id.to_string(), after);
        }
        if c.capture_started
            .map(|t| t.elapsed() < Duration::from_millis(1500))
            .unwrap_or(false)
        {
            return; // one is on its way
        }
        c.capture_started = Some(Instant::now());
        let proxy = self.proxy.clone();
        let idc = id.to_string();
        native::capture_preview(&c.core(), move |bytes| {
            let _ = proxy.send_event(UserEvent::Captured { id: idc, bytes });
        });
    }

    fn on_captured(&mut self, id: &str, bytes: Option<Vec<u8>>) {
        if bytes.is_none() {
            self.note(format!("no picture of {id}"));
        }
        if let Some(c) = self.cards.get_mut(id) {
            c.capture_started = None;
            c.last_capture = Some(Instant::now());
            c.hold_for_capture = false;
        }
        if let (Some(b), Some(path)) = (bytes.as_ref(), self.paths.snapshot(id)) {
            if b.len() > 100 && std::fs::write(&path, b).is_ok() {
                self.snap_version += 1;
                let src = format!("snap/{id}.png?v={}", self.snap_version);
                self.to_board(json!({ "t": "snap", "id": id, "src": src }));
            }
        }
        match self.after_capture.remove(id) {
            Some(AfterCapture::Sleep { tell_board }) => self.drop_card(id, tell_board),
            _ => self.apply_layout(),
        }
    }

    fn on_card(&mut self, id: &str, ev: CardEvent) {
        let Some(c) = self.cards.get_mut(id) else {
            return;
        };
        match ev {
            CardEvent::Url(u) => {
                c.url = u.clone();
                self.to_board(json!({ "t": "card", "id": id, "url": u }));
            }
            CardEvent::Title(title) => {
                c.title = title.clone();
                self.to_board(json!({ "t": "card", "id": id, "title": title }));
            }
            CardEvent::Loading(on) => {
                let (b, f) = cards::nav_state(&c.core());
                self.to_board(
                    json!({ "t": "card", "id": id, "loading": on, "canBack": b, "canFwd": f }),
                );
            }
            CardEvent::NavDone { ok, status } => {
                c.nav_ok = Some(ok);
                c.nav_status = status;
                c.loads += 1;
                let (b, f) = cards::nav_state(&c.core());
                let id = id.to_string();
                self.to_board(
                    json!({ "t": "card", "id": id, "loading": false, "canBack": b, "canFwd": f }),
                );
                // A picture for the board once the page has painted.
                self.pending_captures.retain(|(_, c)| *c != id);
                self.pending_captures
                    .push((Instant::now() + Duration::from_millis(1500), id));
            }
            CardEvent::History => {
                let (b, f) = cards::nav_state(&c.core());
                self.to_board(json!({ "t": "card", "id": id, "canBack": b, "canFwd": f }));
            }
            CardEvent::Focus(on) => {
                c.focused = on;
                if on {
                    c.last_active = Instant::now();
                    self.to_board(json!({ "t": "focus", "id": id }));
                }
            }
            CardEvent::Accel(key) => {
                if key == "l" {
                    let _ = self.board.focus();
                }
                self.to_board(json!({ "t": "accel", "id": id, "key": key }));
            }
            CardEvent::Favicon(u) => self.to_board(json!({ "t": "card", "id": id, "favicon": u })),
            CardEvent::FullScreen(on) => {
                self.to_board(json!({ "t": "fullscreen", "id": id, "on": on }))
            }
            CardEvent::Crashed => {
                self.cards.remove(id);
                self.restack();
                self.to_board(json!({ "t": "card", "id": id, "crashed": true, "loading": false }));
            }
            CardEvent::NewWindow(url) => {
                if is_loadable(&url) {
                    self.to_board(json!({ "t": "newCard", "from": id, "url": url }));
                }
            }
            CardEvent::Audio(on) => c.playing_audio = on,
            CardEvent::Zoomed(z) => {
                // Each zoom the app sets comes back here once: consume it. Anything
                // else is the user zooming the page (Ctrl+wheel, Ctrl+plus/minus,
                // Ctrl+0): zoom the board around the mouse instead.
                c.zoom_sent
                    .retain(|(_, t)| t.elapsed() < Duration::from_secs(3));
                let ours = c.zoom_sent.iter().position(|(v, _)| (v - z).abs() < 0.002);
                if let Some(i) = ours {
                    c.zoom_sent.remove(i);
                } else if z.is_finite() && z > 0.0 && (z - c.zoom).abs() > 0.005 {
                    let ratio = z / c.zoom;
                    c.zoom = z;
                    let (x, y) = native::cursor_in_client(HWND(self.window.hwnd() as _));
                    let scale = self.window.scale_factor();
                    self.note(format!("page zoom in {id}: x{ratio:.3}"));
                    self.to_board(json!({ "t": "pageZoom", "id": id, "ratio": ratio, "x": x as f64 / scale, "y": y as f64 / scale }));
                }
            }
        }
    }

    fn enforce_sleep_policy(&mut self, just_opened: Option<&str>) {
        let (minutes, max_awake) = (self.ws.auto_sleep_minutes(), self.ws.max_awake());
        if minutes == 0 && max_awake == 0 {
            return;
        }
        // BB_SLEEP_UNIT_SECS=1 makes "minutes" seconds (self-test only).
        let unit = std::env::var("BB_SLEEP_UNIT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v > 0)
            .unwrap_or(60);
        let awake: Vec<AwakeCard> = self
            .cards
            .values()
            .map(|c| AwakeCard {
                id: c.id.clone(),
                idle_secs: c.last_active.elapsed().as_secs() * 60 / unit,
                protected: (c.focused && unit == 60)
                    || just_opened == Some(c.id.as_str())
                    || c.last_active.elapsed() < Duration::from_secs(20.min(unit * 2 / 3 + 1)),
                playing_audio: c.playing_audio,
            })
            .collect();
        for id in cards_to_sleep(&awake, minutes, max_awake) {
            self.sleep_card(&id, true);
        }
    }

    // ---------------------------------------------------------------- layout

    fn restack(&mut self) {
        let mut order: Vec<(f64, &Card)> = self
            .cards
            .values()
            .map(|c| {
                (
                    self.layout
                        .cards
                        .iter()
                        .find(|l| l.id == c.id)
                        .map(|l| l.z)
                        .unwrap_or(0.0),
                    c,
                )
            })
            .collect();
        order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let key: Vec<String> = order.iter().map(|(_, c)| c.id.clone()).collect();
        let hwnds: Vec<_> = order.iter().map(|(_, c)| c.hwnd).collect();
        native::stack(self.board.hwnd(), &hwnds);
        self.stack_key = key;
    }

    pub fn apply_layout(&mut self) {
        let scale = self.scale();
        let entering_snapshot = self.layout.snapshot_mode && !self.snapshot_mode;
        self.snapshot_mode = self.layout.snapshot_mode;
        if entering_snapshot {
            // Take pictures of the live pages before they are hidden.
            let ids: Vec<String> = self
                .cards
                .iter()
                .filter(|(_, c)| c.shown)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                if let Some(c) = self.cards.get_mut(&id) {
                    c.hold_for_capture = true;
                }
                self.capture(&id, AfterCapture::Nothing);
            }
        }

        // Re-stack when the order changed.
        let mut order: Vec<&LayoutCard> = self
            .layout
            .cards
            .iter()
            .filter(|l| self.cards.contains_key(&l.id))
            .collect();
        order.sort_by(|a, b| a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal));
        let key: Vec<String> = order.iter().map(|l| l.id.clone()).collect();
        if key != self.stack_key {
            self.restack();
        }

        let layouts: Vec<CardLayout> = self
            .layout
            .cards
            .iter()
            .map(|l| CardLayout {
                id: l.id.clone(),
                frame: l.frame,
                body: l.body,
                holes: l.holes.clone(),
                z: (l.z * 1.0) as i64,
            })
            .collect();
        let clips = clip_all(&layouts, self.layout.viewport, &self.layout.overlays);
        let mut seen = std::collections::HashSet::new();
        for l in &self.layout.cards {
            let Some(c) = self.cards.get_mut(&l.id) else {
                continue;
            };
            seen.insert(l.id.clone());
            let visible = clips
                .iter()
                .find(|(id, _)| *id == l.id)
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            // A card that is asleep, frozen as a picture or has no page is
            // hidden. A live card that is off screen or covered stays live
            // with an empty clip, so it never blinks when it comes back.
            let keep_live = l.live || (c.hold_for_capture && c.shown);
            if !keep_live {
                hide(c);
                continue;
            }
            let body = to_physical(l.body, scale);
            if body.w <= 0 || body.h <= 0 {
                hide(c);
                continue;
            }
            if c.placed != Some(body) {
                native::place(c.hwnd, &c.webview.controller(), body);
                c.placed = Some(body);
            }
            // Clip relative to the page window.
            let full = visible.len() == 1 && to_physical(visible[0], scale) == body;
            let clip: Option<Vec<RectI>> = if visible.is_empty() {
                Some(Vec::new())
            } else if full {
                None
            } else {
                Some(
                    visible
                        .iter()
                        .map(|r| {
                            let p = to_physical(*r, scale);
                            RectI {
                                x: p.x - body.x,
                                y: p.y - body.y,
                                w: p.w,
                                h: p.h,
                            }
                        })
                        .filter(|r| r.w > 0 && r.h > 0)
                        .collect(),
                )
            };
            if c.clip.as_ref() != Some(&clip) {
                native::set_clip(c.hwnd, clip.as_deref());
                c.clip = Some(clip);
            }
            // WebView2 zoom stops at 25%. Below that, draw the page smaller
            // (rasterization scale) so it keeps its layout instead of reflowing.
            let want = if l.page_zoom.is_finite() && l.page_zoom > 0.0 {
                l.page_zoom
            } else {
                1.0
            };
            let z = want.clamp(0.25, 5.0);
            let raster = scale * (want / z).min(1.0);
            if (raster - c.raster).abs() > 0.0005 {
                native::set_rasterization_scale(&c.webview.controller(), raster);
                c.raster = raster;
            }
            if (z - c.zoom).abs() > 0.004 {
                let _ = c.webview.zoom(z);
                c.zoom = z;
                c.zoom_sent.push((z, Instant::now()));
                if c.zoom_sent.len() > 64 {
                    c.zoom_sent.drain(0..32);
                }
            }
            if !c.shown {
                let _ = c.webview.set_visible(true);
                c.shown = true;
                if c.want_capture {
                    c.want_capture = false;
                    self.pending_captures
                        .push((Instant::now() + Duration::from_millis(900), l.id.clone()));
                }
            }
            if c.memory_low {
                let _ = c.webview.set_memory_usage_level(MemoryUsageLevel::Normal);
                c.memory_low = false;
            }
        }
        for (id, c) in self.cards.iter_mut() {
            if !seen.contains(id) {
                hide(c);
            }
        }
    }
}

fn hide(c: &mut Card) {
    if c.shown {
        let _ = c.webview.set_visible(false);
        c.shown = false;
        c.hides += 1;
    }
    if !c.memory_low {
        let _ = c.webview.set_memory_usage_level(MemoryUsageLevel::Low);
        c.memory_low = true;
    }
}

/// Only these kinds of address are loaded into a page.
fn is_loadable(url: &str) -> bool {
    let l = url.trim_start().to_ascii_lowercase();
    [
        "http://",
        "https://",
        "file:",
        "about:",
        "data:",
        "view-source:",
    ]
    .iter()
    .any(|p| l.starts_with(p))
}

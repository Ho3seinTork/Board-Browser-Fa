//! A card's page: one WebView2 in a native child window, and the events it
//! reports back to the app.

use std::time::Instant;

use bb_core::geometry::RectI;
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Environment, ICoreWebView2_15, ICoreWebView2_8,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE, COREWEBVIEW2_WEB_ERROR_STATUS,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler,
    FaviconChangedEventHandler, FocusChangedEventHandler, HistoryChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, ProcessFailedEventHandler, SourceChangedEventHandler,
    ZoomFactorChangedEventHandler,
};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use crate::app::UserEvent;

/// What a page tells the app.
#[derive(Debug, Clone)]
pub enum CardEvent {
    Url(String),
    Title(String),
    Loading(bool),
    NavDone {
        ok: bool,
        status: i32,
    },
    History,
    Focus(bool),
    Accel(String),
    Favicon(String),
    FullScreen(bool),
    Crashed,
    NewWindow(String),
    Audio(bool),
    /// The user zoomed the page (Ctrl+wheel, Ctrl+plus/minus, Ctrl+0).
    Zoomed(f64),
}

pub struct Card {
    pub id: String,
    pub webview: WebView,
    pub hwnd: HWND,
    pub last_active: Instant,
    pub shown: bool,
    pub placed: Option<RectI>,
    pub clip: Option<Option<Vec<RectI>>>,
    pub zoom: f64,
    /// Rasterization scale last set (0 until the first layout).
    pub raster: f64,
    /// How often the live page was hidden (self-test: zooming must not hide).
    pub hides: u32,
    /// Zoom factors the app set lately; their change events are not the user's.
    pub zoom_sent: Vec<(f64, Instant)>,
    pub focused: bool,
    pub playing_audio: bool,
    pub memory_low: bool,
    /// Keep showing the live page until a picture of it is taken.
    pub hold_for_capture: bool,
    pub capture_started: Option<Instant>,
    pub last_capture: Option<Instant>,
    /// A picture is wanted as soon as the page is on screen.
    pub want_capture: bool,
    pub nav_ok: Option<bool>,
    pub nav_status: i32,
    pub title: String,
    pub url: String,
    pub loads: u32,
}

impl Card {
    pub fn core(&self) -> ICoreWebView2 {
        self.webview.webview()
    }
}

fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _)) };
    s
}

pub fn create(
    window: &Window,
    env: &ICoreWebView2Environment,
    proxy: &EventLoopProxy<UserEvent>,
    id: &str,
    url: &str,
) -> wry::Result<Card> {
    let p = proxy.clone();
    let idc = id.to_string();
    let send = move |ev: CardEvent| {
        let _ = p.send_event(UserEvent::Card(idc.clone(), ev));
    };

    let s2 = send.clone();
    let s3 = send.clone();
    let s4 = send.clone();
    let webview = WebViewBuilder::new()
        .with_id(id)
        .with_url(url)
        .with_visible(false)
        .with_bounds(Rect {
            position: wry::dpi::LogicalPosition::new(0, 0).into(),
            size: wry::dpi::LogicalSize::new(10, 10).into(),
        })
        .with_background_color((255, 255, 255, 255))
        // Page zoom keys stay on: a page zoom becomes a board zoom (see app.rs).
        .with_hotkeys_zoom(true)
        .with_devtools(true)
        .with_clipboard(true)
        .with_environment(env.clone())
        .with_browser_accelerator_keys(true)
        .with_default_context_menus(true)
        .with_document_title_changed_handler(move |title| s2(CardEvent::Title(title)))
        .with_on_page_load_handler(move |ev, _url| {
            s3(CardEvent::Loading(matches!(ev, PageLoadEvent::Started)))
        })
        .with_new_window_req_handler(move |url, features| {
            // Real pop-ups (a size or position was asked for, e.g. a sign-in
            // window) open as pop-ups. Plain links open as a new card.
            if features.size.is_some() || features.position.is_some() {
                NewWindowResponse::Allow
            } else {
                s4(CardEvent::NewWindow(url));
                NewWindowResponse::Deny
            }
        })
        .build_as_child(window)?;

    hook_events(&webview, send);
    let hwnd = webview.hwnd();
    crate::native::clip_siblings(hwnd);
    Ok(Card {
        id: id.to_string(),
        hwnd,
        webview,
        last_active: Instant::now(),
        shown: false,
        placed: None,
        clip: None,
        zoom: 1.0,
        zoom_sent: Vec::new(),
        raster: 0.0,
        hides: 0,
        focused: false,
        playing_audio: false,
        memory_low: false,
        hold_for_capture: false,
        capture_started: None,
        last_capture: None,
        want_capture: false,
        nav_ok: None,
        nav_status: 0,
        title: String::new(),
        url: url.to_string(),
        loads: 0,
    })
}

fn hook_events(webview: &WebView, send: impl Fn(CardEvent) + Clone + 'static) {
    let core = webview.webview();
    let controller = webview.controller();
    let mut token = Default::default();
    unsafe {
        let s = send.clone();
        let _ = core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w) = sender {
                    let mut p = PWSTR::null();
                    if w.Source(&mut p).is_ok() {
                        s(CardEvent::Url(take_pwstr(p)));
                    }
                }
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                s(CardEvent::History);
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, _| {
                s(CardEvent::Loading(true));
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let mut ok = windows::core::BOOL(0);
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                if let Some(a) = args {
                    let _ = a.IsSuccess(&mut ok);
                    let _ = a.WebErrorStatus(&mut status);
                }
                s(CardEvent::NavDone {
                    ok: ok.as_bool(),
                    status: status.0,
                });
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut kind = Default::default();
                    let _ = a.ProcessFailedKind(&mut kind);
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                    {
                        s(CardEvent::Crashed);
                    }
                }
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(w) = sender {
                    let mut on = windows::core::BOOL(0);
                    let _ = w.ContainsFullScreenElement(&mut on);
                    s(CardEvent::FullScreen(on.as_bool()));
                }
                Ok(())
            })),
            &mut token,
        );
        if let Ok(c15) = core.cast::<ICoreWebView2_15>() {
            let s = send.clone();
            let _ = c15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(w) = sender.and_then(|w| w.cast::<ICoreWebView2_15>().ok()) {
                        let mut p = PWSTR::null();
                        if w.FaviconUri(&mut p).is_ok() {
                            s(CardEvent::Favicon(take_pwstr(p)));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        if let Ok(c8) = core.cast::<ICoreWebView2_8>() {
            let s = send.clone();
            let _ = c8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(w) = sender.and_then(|w| w.cast::<ICoreWebView2_8>().ok()) {
                        let mut on = windows::core::BOOL(0);
                        let _ = w.IsDocumentPlayingAudio(&mut on);
                        s(CardEvent::Audio(on.as_bool()));
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
        let s = send.clone();
        let _ = controller.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(c) = sender {
                    let mut z = 1.0f64;
                    if c.ZoomFactor(&mut z).is_ok() {
                        s(CardEvent::Zoomed(z));
                    }
                }
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                s(CardEvent::Focus(true));
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = controller.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                s(CardEvent::Focus(false));
                Ok(())
            })),
            &mut token,
        );
        let s = send.clone();
        let _ = controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut kind = Default::default();
                let _ = a.KeyEventKind(&mut kind);
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                if !ctrl {
                    return Ok(());
                }
                let mut vk = 0u32;
                let _ = a.VirtualKey(&mut vk);
                let key = match vk {
                    0x4E => "n",
                    0x54 => "t",
                    0x4C => "l",
                    _ => return Ok(()),
                };
                let _ = a.SetHandled(true);
                s(CardEvent::Accel(key.to_string()));
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Back/forward state of a page.
pub fn nav_state(core: &ICoreWebView2) -> (bool, bool) {
    let mut b = windows::core::BOOL(0);
    let mut f = windows::core::BOOL(0);
    unsafe {
        let _ = core.CanGoBack(&mut b);
        let _ = core.CanGoForward(&mut f);
    }
    (b.as_bool(), f.as_bool())
}

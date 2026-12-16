//! The board UI is compiled into the exe and served to the board web view
//! through the `bb://` protocol, together with page pictures and fonts.

use std::borrow::Cow;

use wry::http::{header, Request, Response, StatusCode};

use crate::paths::Paths;

const INDEX: &[u8] = include_bytes!("../ui/index.html");
const APP_JS: &[u8] = include_bytes!("../ui/app.js");
const APP_CSS: &[u8] = include_bytes!("../ui/app.css");
const ICON: &[u8] = include_bytes!("../ui/icon.png");

pub const ICON_PNG: &[u8] = ICON;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob: https: http:; font-src 'self' data:; connect-src 'self'";

fn respond(
    status: StatusCode,
    mime: &str,
    body: Cow<'static, [u8]>,
    no_cache: bool,
) -> Response<Cow<'static, [u8]>> {
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header("X-Content-Type-Options", "nosniff");
    if mime.starts_with("text/html") {
        b = b.header("Content-Security-Policy", CSP);
    }
    if no_cache {
        b = b.header(header::CACHE_CONTROL, "no-store");
    }
    b.body(body)
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[])))
}

fn not_found() -> Response<Cow<'static, [u8]>> {
    respond(
        StatusCode::NOT_FOUND,
        "text/plain",
        Cow::Borrowed(b"not found"),
        true,
    )
}

fn font_mime(file: &str) -> &'static str {
    let f = file.to_ascii_lowercase();
    if f.ends_with(".woff2") {
        "font/woff2"
    } else if f.ends_with(".woff") {
        "font/woff"
    } else if f.ends_with(".otf") {
        "font/otf"
    } else {
        "font/ttf"
    }
}

/// Serve one request of the board page.
pub fn serve(paths: &Paths, req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = req.uri().path().to_string();
    let path = path.trim_start_matches('/');
    match path {
        "" | "index.html" => respond(
            StatusCode::OK,
            "text/html; charset=utf-8",
            Cow::Borrowed(INDEX),
            true,
        ),
        "app.js" => respond(
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            Cow::Borrowed(APP_JS),
            true,
        ),
        "app.css" => respond(
            StatusCode::OK,
            "text/css; charset=utf-8",
            Cow::Borrowed(APP_CSS),
            true,
        ),
        "icon.png" => respond(StatusCode::OK, "image/png", Cow::Borrowed(ICON), false),
        _ => {
            if let Some(name) = path.strip_prefix("snap/") {
                let id = name.strip_suffix(".png").unwrap_or("");
                if let Some(p) = paths.snapshot(id) {
                    if let Ok(bytes) = std::fs::read(p) {
                        return respond(StatusCode::OK, "image/png", Cow::Owned(bytes), true);
                    }
                }
                return not_found();
            }
            if let Some(file) = path.strip_prefix("fonts/") {
                let file = percent_decode(file);
                if let Some(p) = paths.font(&file) {
                    if let Ok(bytes) = std::fs::read(p) {
                        return respond(StatusCode::OK, font_mime(&file), Cow::Owned(bytes), false);
                    }
                }
                return not_found();
            }
            not_found()
        }
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

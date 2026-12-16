# BoardBrowser

An infinite-canvas web browser for Windows 10/11. Every web page is a card on
a board you can pan and zoom, like a design canvas. It is one small `.exe`
(about 2 MB) that uses the Microsoft Edge WebView2 Runtime already in Windows.

[فارسی](README_fa.md)

## Using it

| Do this | How |
| --- | --- |
| Open a window | Double-click empty board, **New window**, or `Ctrl+N` |
| Pan | Drag empty board, middle-drag, right-drag, or hold `Space` and drag |
| Zoom | Mouse wheel (zooms where the cursor is), `Ctrl+wheel` over a page, `+` / `−` / `100%` in the toolbar, `Ctrl+=`, `Ctrl+-`, `Ctrl+0` |
| See every window | **Fit all** or `Shift+1`; the minimap (turn it on in Settings; click or drag in it) |
| Move / resize a card | Drag its header (the title area); drag the grip at the bottom-right |
| Go to an address or search | Type in the card's address bar; `Ctrl+L` focuses it. `github.com` becomes `https://github.com`, words become a search |
| Free a card's memory | The moon button puts it to sleep: its page is closed and a picture stays. Click the card to wake it |

Links that open a new tab open as a new card next to their card. Sign-in pop-ups stay pop-ups.

### Settings (gear button)

* Language: English or Persian (فارسی); layout direction automatic, left-to-right or right-to-left.
* Interface font: system font or a font file you load (`.ttf`, `.otf`, `.woff`, `.woff2`). Loaded
  fonts are copied to the data folder and kept.
* Search engine: Google (default), DuckDuckGo, Bing, Brave, Startpage, Yahoo, or your own URL with `%s`.
* Show the minimap (off by default).
* Saving memory. All three are off by default, so every page stays live while you pan and zoom:
  * Freeze pages as pictures below a zoom level (35% when ticked).
  * Sleep cards nobody used for N minutes (15 when ticked; cards playing sound stay awake).
  * Most windows awake at once (6 when ticked): opening more puts the least recently used to sleep.

### Where things are saved

`%LocalAppData%\BoardBrowser\`: `workspace.json` (cards, their addresses, positions, sizes and sleep
state, the board's pan and zoom, settings), `snapshots\` (card pictures), `fonts\`, and `WebView2\`
(cookies, cache and logins of the pages). It is saved as you go, and restored at the next start.

## Building

Install Rust from <https://rustup.rs>, then:

* `run.bat`: run from source.
* `build.bat`: runs the tests and builds `BoardBrowser.exe` here.

The default Rust toolchain on Windows (MSVC) needs Visual Studio Build Tools (the Rust installer
offers to install them). To build **without Visual Studio**, use Rust's GNU toolchain with
MinGW-w64 (one download, no installer wizard):

```
winget install -e --id BrechtSanders.WinLibs.POSIX.MSVCRT
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
build.bat
```

`build.bat` and `run.bat` find MinGW-w64 by themselves (winget's folder, `C:\mingw64`, MSYS2's
`mingw64`). Rust's GNU toolchain alone is not enough: the `windows` crates need `dlltool` and `as`,
and Rust only ships `dlltool`.

Both give a single-file exe (see `vendor/README.md` for how the WebView2 loader is handled).
CI builds both ways on every push and runs the self-test below.

## How it works

* `ui/` is the board: dot grid, toolbar, card frames and headers, minimap and settings. It is compiled
  into the exe and runs in one WebView2 at the bottom of the window.
* Each card's page is its own WebView2 in a native child window (`WS_CHILD`) laid over the card body,
  so every site loads (no iframe, no `X-Frame-Options`/CSP limits). All pages share one WebView2
  environment, so they share the browser and GPU processes.
* Once per frame the board sends the layout (every card body, plus toolbar/minimap/menus that float
  above pages). The native side moves each page window and clips it with a window region so cards in
  front, the toolbar and the resize grip stay visible (`crates/bb-core/src/geometry.rs`).
* The page zoom follows the board zoom. Hidden pages use WebView2's low-memory mode.

| Path | What |
| --- | --- |
| `src/app.rs` | Window, event loop, board messages, layout, sleep and pictures |
| `src/cards.rs` | Creating a card's WebView2 and its events |
| `src/native.rs` | Win32: placing and clipping windows, page pictures, screenshots, input for tests |
| `src/selftest.rs` | The built-in end-to-end test |
| `crates/bb-core` | Logic tested on any OS: address/search, clipping geometry, workspace file, sleep policy |
| `ui/` | The board UI (HTML/CSS/JS) |
| `assets/logo/` | Icon and logo (see its README to replace them) |

## Tests

* `cargo test -p bb-core`: address bar, search engines, clipping geometry, workspace file (corrupt and
  hand-edited files included), sleep policy.
* `node tests/ui.test.cjs`: the board UI in Chromium (Playwright): pan, zoom, drag, resize, shortcuts,
  minimap, settings, Persian/RTL, fonts, saving and every message to the native side.
* `BoardBrowser.exe --selftest <folder> --phase 1`, then `--phase 2`: the real app on Windows with real
  mouse and keyboard input and real sites (Google, YouTube, GitHub, example.com). It checks that page
  windows follow pan, zoom, drag and resize, overlap clipping, the toolbar staying on top, focus,
  `Ctrl+N`/`Ctrl+wheel` inside pages, new-tab links, back/forward/reload, search engines, sleep
  freeing memory, pictures, the awake limit, auto-sleep, Persian/RTL, loading a font, and (phase 2)
  that everything comes back after a restart. `scripts/selftest.ps1` runs both phases.

## License

MIT. The WebView2 loader files in `vendor/` are Microsoft's, redistributable under the WebView2 SDK license.

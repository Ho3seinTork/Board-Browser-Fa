# vendor/webview2-com-sys

A copy of [webview2-com-sys](https://github.com/wravery/webview2-rs) 0.39.1 (MIT), used
through `[patch.crates-io]` in the root `Cargo.toml`. Two changes:

* `build.rs` only keeps the x64 loader and drops the `thiserror` build dependency.
* On non-MSVC targets (the GNU toolchain, no Visual Studio), `src/loader.rs` loads Microsoft's
  `WebView2Loader.dll` at run time from a copy embedded in the exe, instead of linking it. That
  keeps `BoardBrowser.exe` a single file with either toolchain. The MSVC build links
  `x64/WebView2LoaderStatic.lib` as before.

`x64/WebView2Loader.dll` and `x64/WebView2LoaderStatic.lib` come from the Microsoft WebView2 SDK
and may be redistributed under its license.

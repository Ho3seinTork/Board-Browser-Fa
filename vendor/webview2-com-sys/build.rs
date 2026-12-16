// BoardBrowser patch of webview2-com-sys.
//
// MSVC: link Microsoft's WebView2LoaderStatic.lib (x64), so the exe has no
// extra DLL.
// GNU (no Visual Studio): nothing is linked; src/loader.rs loads an embedded
// copy of WebView2Loader.dll at run time instead.
use std::{env, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    println!("cargo:rerun-if-changed=build.rs");
    if target_os != "windows" {
        return;
    }
    if arch != "x86_64" {
        panic!("BoardBrowser only ships the x64 WebView2 loader (target arch: {arch})");
    }
    if target_env == "msvc" {
        let dir = manifest.join("x64");
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
    println!("cargo:rustc-link-lib=advapi32");
}

//! Run-time WebView2 loader for non-MSVC (GNU) builds.
//!
//! The MSVC build links Microsoft's static loader. The GNU toolchain cannot
//! link that library, so here the official WebView2Loader.dll is embedded in
//! the binary, written once to a cache folder, and its exports are resolved
//! with GetProcAddress. A WebView2Loader.dll placed next to the exe wins.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

static LOADER_DLL: &[u8] = include_bytes!("../x64/WebView2Loader.dll");
static MODULE: OnceLock<Option<isize>> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Optional: choose where the embedded loader is written (defaults to
/// %LOCALAPPDATA%\WebView2LoaderCache). Call before the first WebView.
pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

fn wide(p: &std::path::Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn load_from(path: &std::path::Path) -> Option<HMODULE> {
    let w = wide(path);
    unsafe { LoadLibraryW(PCWSTR(w.as_ptr())).ok() }
}

fn load() -> Option<isize> {
    // 1. A loader shipped next to the exe.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("WebView2Loader.dll");
            if p.is_file() {
                if let Some(m) = load_from(&p) {
                    return Some(m.0 as isize);
                }
            }
        }
    }
    // 2. The embedded copy, written to a cache folder named by its size so a
    //    newer embedded loader never reuses an old file.
    let base = CACHE_DIR.get().cloned().unwrap_or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("WebView2LoaderCache")
    });
    let dir = base.join(format!("x64-{}", LOADER_DLL.len()));
    let path = dir.join("WebView2Loader.dll");
    let ok = std::fs::metadata(&path)
        .map(|m| m.len() as usize == LOADER_DLL.len())
        .unwrap_or(false);
    if !ok {
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("WebView2Loader.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, LOADER_DLL).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
            let _ = std::fs::remove_file(&tmp);
        }
    }
    load_from(&path).map(|m| m.0 as isize)
}

/// Address of an export of WebView2Loader.dll; `name` must end with a NUL.
pub fn proc(name: &str) -> Option<*const c_void> {
    let module = (*MODULE.get_or_init(load))?;
    let f = unsafe {
        GetProcAddress(
            HMODULE(module as *mut c_void),
            windows::core::PCSTR(name.as_ptr()),
        )
    }?;
    Some(f as *const c_void)
}

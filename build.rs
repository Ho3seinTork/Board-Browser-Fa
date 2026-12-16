//! Puts assets/logo/app.ico into the exe as its icon.
//!
//! The .res file is written here in plain Rust, so no resource compiler is
//! needed. The MSVC linker takes the .res as it is. The GNU linker needs a
//! COFF object: `windres` makes one when it is installed; otherwise the
//! prebuilt assets/logo/app-res.o is used (it matches the app.ico that ships
//! in the repository; see assets/logo/README.md after changing the icon).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_EN_US: u16 = 0x0409;

fn main() {
    println!("cargo:rerun-if-changed=assets/logo/app.ico");
    println!("cargo:rerun-if-changed=assets/logo/app-res.o");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico_path = manifest.join("assets/logo/app.ico");
    let ico = match fs::read(&ico_path) {
        Ok(b) => b,
        Err(e) => {
            println!(
                "cargo:warning=no icon embedded: cannot read {}: {e}",
                ico_path.display()
            );
            return;
        }
    };
    let res = match ico_to_res(&ico) {
        Ok(r) => r,
        Err(e) => {
            println!("cargo:warning=no icon embedded: app.ico is not a valid .ico file ({e})");
            return;
        }
    };
    let res_path = out.join("app.res");
    fs::write(&res_path, &res).unwrap();

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
        return;
    }
    // GNU toolchain.
    let obj = out.join("app-res.o");
    if run_windres(&res_path, &obj) {
        println!("cargo:rustc-link-arg-bins={}", obj.display());
        return;
    }
    let prebuilt = manifest.join("assets/logo/app-res.o");
    if prebuilt.is_file() {
        println!("cargo:rustc-link-arg-bins={}", prebuilt.display());
    } else {
        println!("cargo:warning=no icon embedded: windres not found and assets/logo/app-res.o is missing");
    }
}

fn run_windres(res: &Path, obj: &Path) -> bool {
    let candidates = ["windres", "x86_64-w64-mingw32-windres"];
    for exe in candidates {
        let ok = Command::new(exe)
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(res)
            .arg("-o")
            .arg(obj)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return true;
        }
    }
    false
}

fn u16_at(b: &[u8], i: usize) -> Result<u16, String> {
    b.get(i..i + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| "truncated".into())
}
fn u32_at(b: &[u8], i: usize) -> Result<u32, String> {
    b.get(i..i + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "truncated".into())
}

/// One resource entry with numeric type and name.
fn push_resource(out: &mut Vec<u8>, rtype: u16, name: u16, flags: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&rtype.to_le_bytes());
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&LANG_EN_US.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

/// An .ico file as a .res file: one RT_ICON per image and group icon 1.
fn ico_to_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    if u16_at(ico, 0)? != 0 || u16_at(ico, 2)? != 1 {
        return Err("bad header".into());
    }
    let count = u16_at(ico, 4)? as usize;
    if count == 0 {
        return Err("no images".into());
    }
    let mut res = Vec::new();
    // The empty first entry every .res file starts with.
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend_from_slice(&[0u8; 16]);

    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let e = 6 + i * 16;
        let entry = ico.get(e..e + 16).ok_or("truncated directory")?;
        let size = u32_at(ico, e + 8)? as usize;
        let offset = u32_at(ico, e + 12)? as usize;
        let data = ico.get(offset..offset + size).ok_or("image out of range")?;
        let id = (i + 1) as u16;
        push_resource(&mut res, RT_ICON, id, 0x1010, data);
        group.extend_from_slice(&entry[0..12]); // w, h, colors, reserved, planes, bpp, size
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    Ok(res)
}

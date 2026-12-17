//! Gives `offcut-helper.exe` its icon, its name and version as Windows shows
//! them (Explorer, Task Manager, the SmartScreen box), and its manifest:
//! runs as the user (never asks for admin), sharp on scaled displays, long
//! paths allowed (plan H13).
//!
//! No tool is needed: the resource file is written here, byte by byte, in
//! the format Microsoft's linker reads (`.res`), from `assets/offcut-helper.ico`
//! and the crate's version. Only the Microsoft toolchain is supported, as
//! for the rest of the helper.

use std::path::Path;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const LANG_EN_US: u16 = 0x0409;
const CODEPAGE_UNICODE: u16 = 0x04B0;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/offcut-helper.ico");
    println!("cargo:rerun-if-changed=assets/offcut-helper.manifest");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.ends_with("windows-msvc") {
        return;
    }
    let (Ok(out_dir), Ok(version)) = (std::env::var("OUT_DIR"), std::env::var("CARGO_PKG_VERSION"))
    else {
        fail("Cargo did not give OUT_DIR and CARGO_PKG_VERSION");
    };
    let ico = match std::fs::read("assets/offcut-helper.ico") {
        Ok(bytes) => bytes,
        Err(e) => fail(&format!("assets/offcut-helper.ico: {e}")),
    };
    let Some(images) = ico_images(&ico) else {
        fail("assets/offcut-helper.ico is not an icon file");
    };
    let Some(numbers) = version_numbers(&version) else {
        fail("the version is not three numbers");
    };

    let mut res = Vec::new();
    // The format's opening entry: an empty resource.
    resource(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    push16(&mut group, 0);
    push16(&mut group, 1);
    push16(&mut group, images.len() as u16);
    for (i, image) in images.iter().enumerate() {
        let id = (i + 1) as u16;
        resource(&mut res, RT_ICON, id, LANG_EN_US, image.data);
        group.extend_from_slice(image.entry);
        push32(&mut group, image.data.len() as u32);
        push16(&mut group, id);
    }
    resource(&mut res, RT_GROUP_ICON, 1, LANG_EN_US, &group);
    resource(
        &mut res,
        RT_VERSION,
        1,
        LANG_EN_US,
        &version_info(numbers, &version),
    );

    let res_path = Path::new(&out_dir).join("offcut-helper.res");
    if let Err(e) = std::fs::write(&res_path, &res) {
        fail(&format!("{}: {e}", res_path.display()));
    }
    let manifest = match std::fs::canonicalize("assets/offcut-helper.manifest") {
        Ok(p) => p,
        Err(e) => fail(&format!("assets/offcut-helper.manifest: {e}")),
    };
    // `\\?\C:\…` → `C:\…`: the linker's manifest tool refuses the long form.
    let manifest = manifest.display().to_string();
    let manifest = manifest.strip_prefix(r"\\?\").unwrap_or(&manifest);
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{manifest}");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
}

fn fail(why: &str) -> ! {
    eprintln!("helper-app build: {why}");
    std::process::exit(1);
}

fn push16(v: &mut Vec<u8>, n: u16) {
    v.extend_from_slice(&n.to_le_bytes());
}

fn push32(v: &mut Vec<u8>, n: u32) {
    v.extend_from_slice(&n.to_le_bytes());
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// One entry of a `.res` file: a numbered type and name, then the data.
fn resource(res: &mut Vec<u8>, kind: u16, id: u16, language: u16, data: &[u8]) {
    push32(res, data.len() as u32);
    push32(res, 32);
    push16(res, 0xFFFF);
    push16(res, kind);
    push16(res, 0xFFFF);
    push16(res, id);
    push32(res, 0); // data version
    push16(res, 0x0030); // memory flags: moveable, pure
    push16(res, language);
    push32(res, 0); // version
    push32(res, 0); // characteristics
    res.extend_from_slice(data);
    pad4(res);
}

struct Image<'a> {
    /// Width, height, colours, reserved, planes, bit count: 8 bytes.
    entry: &'a [u8],
    data: &'a [u8],
}

/// The images of an `.ico` file.
fn ico_images(ico: &[u8]) -> Option<Vec<Image<'_>>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let mut images = Vec::new();
    for i in 0..usize::from(u16_at(4)?) {
        let at = 6 + i * 16;
        let size = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        images.push(Image {
            entry: ico.get(at..at + 8)?,
            data: ico.get(offset..offset.checked_add(size)?)?,
        });
    }
    (!images.is_empty()).then_some(images)
}

fn version_numbers(version: &str) -> Option<[u16; 4]> {
    let mut parts = version.split('.').map(|p| p.parse::<u16>().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??, 0];
    parts.next().is_none().then_some(numbers)
}

fn wide(v: &mut Vec<u8>, text: &str) {
    for unit in text.encode_utf16().chain(std::iter::once(0)) {
        push16(v, unit);
    }
}

/// One block of the version resource: length, value length, type, key,
/// then the value and the children, each aligned to four bytes.
fn block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    push16(&mut b, 0); // the length, set below
    push16(&mut b, value_len);
    push16(&mut b, u16::from(text));
    wide(&mut b, key);
    pad4(&mut b);
    b.extend_from_slice(value);
    for child in children {
        pad4(&mut b);
        b.extend_from_slice(child);
    }
    let len = (b.len() as u16).to_le_bytes();
    b[0] = len[0];
    b[1] = len[1];
    b
}

fn string(key: &str, value: &str) -> Vec<u8> {
    let mut v = Vec::new();
    wide(&mut v, value);
    block(key, &v, (v.len() / 2) as u16, true, &[])
}

fn version_info(n: [u16; 4], version: &str) -> Vec<u8> {
    let mut fixed = Vec::new();
    push32(&mut fixed, 0xFEEF_04BD); // signature
    push32(&mut fixed, 0x0001_0000); // structure version
    for _ in 0..2 {
        // file version, then product version
        push32(&mut fixed, (u32::from(n[0]) << 16) | u32::from(n[1]));
        push32(&mut fixed, (u32::from(n[2]) << 16) | u32::from(n[3]));
    }
    push32(&mut fixed, 0x3F); // flags mask
    push32(&mut fixed, 0); // flags
    push32(&mut fixed, 0x0004_0004); // made for Windows NT
    push32(&mut fixed, 1); // an application
    push32(&mut fixed, 0); // subtype
    push32(&mut fixed, 0); // date, high
    push32(&mut fixed, 0); // date, low

    let strings = [
        string("CompanyName", "Offcut"),
        string("FileDescription", "Offcut Helper"),
        string("FileVersion", version),
        string("InternalName", "offcut-helper"),
        string("OriginalFilename", "offcut-helper.exe"),
        string("ProductName", "Offcut Helper"),
        string("ProductVersion", version),
    ];
    let table = block("040904B0", &[], 0, true, &strings);
    let string_info = block("StringFileInfo", &[], 0, true, &[table]);
    let mut translation = Vec::new();
    push16(&mut translation, LANG_EN_US);
    push16(&mut translation, CODEPAGE_UNICODE);
    let var = block("Translation", &translation, 4, false, &[]);
    let var_info = block("VarFileInfo", &[], 0, true, &[var]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &[string_info, var_info],
    )
}

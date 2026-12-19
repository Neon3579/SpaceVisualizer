use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/space_visualizer.ico");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_abi = env::var("CARGO_CFG_TARGET_ABI").unwrap_or_default();
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    // 1. Copy missing pure Win32 DLL import stubs for x86_64-pc-windows-gnullvm
    if target_os == "windows" && target_env == "gnu" && target_abi == "llvm" {
        if let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).output() {
            if output.status.success() {
                let sysroot = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let gnu_self_contained = PathBuf::from(sysroot)
                    .join("lib")
                    .join("rustlib")
                    .join("x86_64-pc-windows-gnu")
                    .join("lib")
                    .join("self-contained");

                if gnu_self_contained.is_dir() {
                    let win32_stubs = [
                        "libopengl32.a",
                        "libshell32.a",
                        "libgdi32.a",
                        "libadvapi32.a",
                        "libmsimg32.a",
                        "libwinspool.a",
                    ];
                    let mut copied_any = false;
                    for lib in win32_stubs {
                        let src = gnu_self_contained.join(lib);
                        if src.is_file() {
                            let dst = out_dir.join(lib);
                            if fs::copy(&src, &dst).is_ok() {
                                copied_any = true;
                            }
                        }
                    }
                    if copied_any {
                        println!("cargo:rustc-link-search=native={}", out_dir.display());
                    }
                }
            }
        }
    }

    // 2. Embed Windows EXE icon (RT_ICON + RT_GROUP_ICON) and Version Info (RT_VERSION)
    //    using a pure-Rust Win32 .res generator (zero dependency on rc.exe or windres.exe).
    if target_os == "windows" {
        let ico_path = Path::new("assets/space_visualizer.ico");
        if ico_path.is_file() {
            let ico_bytes = fs::read(ico_path).expect("failed to read assets/space_visualizer.ico");
            let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.3.0".to_string());
            let res_bytes = build_win32_res(&ico_bytes, &pkg_version);
            let res_path = out_dir.join("space_visualizer.res");
            fs::write(&res_path, &res_bytes).expect("failed to write space_visualizer.res");
            println!(
                "cargo:rustc-link-arg-bin=space_visualizer={}",
                res_path.display()
            );
        }
    }
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn pad4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn write_res_entry(buf: &mut Vec<u8>, res_type: u16, res_name: u16, mem_flags: u16, data: &[u8]) {
    pad4(buf);
    push_u32(buf, data.len() as u32); // DataSize
    push_u32(buf, 32);                // HeaderSize (ordinal type + ordinal name)
    push_u16(buf, 0xFFFF);
    push_u16(buf, res_type);
    push_u16(buf, 0xFFFF);
    push_u16(buf, res_name);
    push_u32(buf, 0);                 // DataVersion
    push_u16(buf, mem_flags);         // MemoryFlags
    push_u16(buf, 0x0409);            // LanguageId (en-US)
    push_u32(buf, 0);                 // Version
    push_u32(buf, 0);                 // Characteristics
    buf.extend_from_slice(data);
    pad4(buf);
}

fn build_win32_res(ico: &[u8], pkg_version: &str) -> Vec<u8> {
    let mut res = Vec::with_capacity(ico.len() + 2048);

    // Mandatory 32-byte empty 32-bit .res header
    push_u32(&mut res, 0);
    push_u32(&mut res, 32);
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0x0000);
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0x0000);
    push_u32(&mut res, 0);
    push_u16(&mut res, 0);
    push_u16(&mut res, 0);
    push_u32(&mut res, 0);
    push_u32(&mut res, 0);

    // Parse ICO directory and emit RT_ICON (3) + RT_GROUP_ICON (14)
    assert!(ico.len() >= 6, "invalid ICO file");
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    assert_eq!(ico_type, 1, "ICO header type must be 1");
    assert!(ico.len() >= 6 + count * 16, "truncated ICO directory");

    let mut group_icon = Vec::with_capacity(6 + count * 14);
    push_u16(&mut group_icon, 0);
    push_u16(&mut group_icon, 1);
    push_u16(&mut group_icon, count as u16);

    for i in 0..count {
        let off = 6 + i * 16;
        let width = ico[off];
        let height = ico[off + 1];
        let color_count = ico[off + 2];
        let reserved = ico[off + 3];
        let planes = u16::from_le_bytes([ico[off + 4], ico[off + 5]]);
        let bit_count = u16::from_le_bytes([ico[off + 6], ico[off + 7]]);
        let bytes_in_res =
            u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]])
                as usize;
        let image_offset =
            u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]])
                as usize;

        let img = &ico[image_offset..image_offset + bytes_in_res];
        let icon_id = (i + 1) as u16;
        write_res_entry(&mut res, 3, icon_id, 0x1010, img);

        group_icon.push(width);
        group_icon.push(height);
        group_icon.push(color_count);
        group_icon.push(reserved);
        push_u16(&mut group_icon, planes);
        push_u16(&mut group_icon, bit_count);
        push_u32(&mut group_icon, bytes_in_res as u32);
        push_u16(&mut group_icon, icon_id);
    }

    write_res_entry(&mut res, 14, 1, 0x1030, &group_icon);

    // Emit RT_VERSION (16) so Explorer Properties -> Details shows clean app metadata
    let version_blob = build_version_info(pkg_version);
    write_res_entry(&mut res, 16, 1, 0x0030, &version_blob);

    res
}

fn encode_utf16_nul(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for u in s.encode_utf16() {
        push_u16(&mut out, u);
    }
    push_u16(&mut out, 0);
    out
}

fn build_ver_block(
    key: &str,
    w_type: u16,
    value_bytes: &[u8],
    value_len_field: u16,
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut blk = Vec::new();
    push_u16(&mut blk, 0);               // placeholder for wLength
    push_u16(&mut blk, value_len_field); // wValueLength
    push_u16(&mut blk, w_type);          // wType (0 = binary, 1 = text)
    blk.extend_from_slice(&encode_utf16_nul(key));

    if !value_bytes.is_empty() || !children.is_empty() {
        pad4(&mut blk);
    }
    blk.extend_from_slice(value_bytes);

    if !children.is_empty() {
        for (idx, child) in children.iter().enumerate() {
            pad4(&mut blk);
            blk.extend_from_slice(child);
            if idx + 1 < children.len() {
                pad4(&mut blk);
            }
        }
    }

    let len = blk.len() as u16;
    blk[0..2].copy_from_slice(&len.to_le_bytes());
    blk
}

fn build_ver_string(key: &str, val: &str) -> Vec<u8> {
    let utf16 = encode_utf16_nul(val);
    let words = (utf16.len() / 2) as u16;
    build_ver_block(key, 1, &utf16, words, &[])
}

fn build_version_info(pkg_version: &str) -> Vec<u8> {
    let mut parts = pkg_version.split('.').filter_map(|p| p.parse::<u16>().ok());
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(1);
    let patch = parts.next().unwrap_or(0);
    let build = 0u16;

    let ver_ms = ((major as u32) << 16) | (minor as u32);
    let ver_ls = ((patch as u32) << 16) | (build as u32);

    // VS_FIXEDFILEINFO (52 bytes)
    let mut fixed = Vec::with_capacity(52);
    push_u32(&mut fixed, 0xFEEF_04BD); // dwSignature
    push_u32(&mut fixed, 0x0001_0000); // dwStrucVersion
    push_u32(&mut fixed, ver_ms);      // dwFileVersionMS
    push_u32(&mut fixed, ver_ls);      // dwFileVersionLS
    push_u32(&mut fixed, ver_ms);      // dwProductVersionMS
    push_u32(&mut fixed, ver_ls);      // dwProductVersionLS
    push_u32(&mut fixed, 0x0000_003F); // dwFileFlagsMask
    push_u32(&mut fixed, 0);           // dwFileFlags
    push_u32(&mut fixed, 0x0004_0004); // dwFileOS (VOS_NT_WINDOWS32)
    push_u32(&mut fixed, 0x0000_0001); // dwFileType (VFT_APP)
    push_u32(&mut fixed, 0);           // dwFileSubtype
    push_u32(&mut fixed, 0);           // dwFileDateMS
    push_u32(&mut fixed, 0);           // dwFileDateLS

    let file_ver_str = format!("{major}.{minor}.{patch}.{build}");
    let string_entries = vec![
        build_ver_string("FileDescription", "SpaceVisualizer — Disk Space Analyzer"),
        build_ver_string("FileVersion", &file_ver_str),
        build_ver_string("InternalName", "space_visualizer"),
        build_ver_string("OriginalFilename", "space_visualizer.exe"),
        build_ver_string("ProductName", "SpaceVisualizer"),
        build_ver_string("ProductVersion", pkg_version),
    ];
    let string_table = build_ver_block("040904b0", 1, &[], 0, &string_entries);
    let string_file_info = build_ver_block("StringFileInfo", 1, &[], 0, &[string_table]);

    let mut trans_val = Vec::with_capacity(4);
    push_u16(&mut trans_val, 0x0409); // en-US
    push_u16(&mut trans_val, 0x04B0); // Unicode UTF-16
    let var_translation = build_ver_block("Translation", 0, &trans_val, 4, &[]);
    let var_file_info = build_ver_block("VarFileInfo", 1, &[], 0, &[var_translation]);

    build_ver_block(
        "VS_VERSION_INFO",
        0,
        &fixed,
        fixed.len() as u16,
        &[string_file_info, var_file_info],
    )
}

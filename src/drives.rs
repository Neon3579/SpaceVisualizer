use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub letter: String,
    pub label: String,
    pub fs_name: String,
    pub drive_type: DriveKind,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Remote,
    CdRom,
    RamDisk,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFolderKind {
    Home,
    Downloads,
    Documents,
    Desktop,
    AppData,
    CurrentDir,
}

impl DriveInfo {
    pub fn used_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[cfg(windows)]
pub fn list_drives() -> Vec<DriveInfo> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;
    const DRIVE_CDROM: u32 = 5;
    const DRIVE_RAMDISK: u32 = 6;

    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();

    for bit in 0..26u8 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let ch = (b'A' + bit) as char;
        let root_str = format!("{ch}:\\");
        let wide_root: Vec<u16> = root_str.encode_utf16().chain(std::iter::once(0)).collect();

        let dtype_raw = unsafe { GetDriveTypeW(wide_root.as_ptr()) };
        let drive_type = match dtype_raw {
            DRIVE_FIXED => DriveKind::Fixed,
            DRIVE_REMOVABLE => DriveKind::Removable,
            DRIVE_REMOTE => DriveKind::Remote,
            DRIVE_CDROM => DriveKind::CdRom,
            DRIVE_RAMDISK => DriveKind::RamDisk,
            _ => DriveKind::Unknown,
        };

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let ok_space = unsafe {
            GetDiskFreeSpaceExW(
                wide_root.as_ptr(),
                &mut free_avail,
                &mut total_bytes,
                &mut total_free,
            )
        };
        if ok_space == 0 || total_bytes == 0 {
            // Skip empty CD-ROM / disconnected drives without capacity
            continue;
        }

        let mut vol_name = [0u16; 261];
        let mut fs_name = [0u16; 261];
        let mut serial = 0u32;
        let mut max_comp = 0u32;
        let mut fs_flags = 0u32;

        let ok_vol = unsafe {
            GetVolumeInformationW(
                wide_root.as_ptr(),
                vol_name.as_mut_ptr(),
                vol_name.len() as u32,
                &mut serial,
                &mut max_comp,
                &mut fs_flags,
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            )
        };

        let (label, fs) = if ok_vol != 0 {
            (utf16_nul_to_string(&vol_name), utf16_nul_to_string(&fs_name))
        } else {
            (String::new(), String::new())
        };

        drives.push(DriveInfo {
            root: PathBuf::from(&root_str),
            letter: format!("{ch}:"),
            label,
            fs_name: fs,
            drive_type,
            total_bytes,
            free_bytes: total_free,
            used_bytes: total_bytes.saturating_sub(total_free),
        });
    }

    drives
}

#[cfg(windows)]
fn utf16_nul_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(not(windows))]
pub fn list_drives() -> Vec<DriveInfo> {
    vec![DriveInfo {
        root: PathBuf::from("/"),
        letter: "/".to_string(),
        label: "Root".to_string(),
        fs_name: String::new(),
        drive_type: DriveKind::Fixed,
        total_bytes: 0,
        free_bytes: 0,
        used_bytes: 0,
    }]
}

/// Quick standard user folder shortcuts on Windows (supports OneDrive Known Folder Move fallback).
pub fn quick_folders() -> Vec<(QuickFolderKind, PathBuf)> {
    let mut out = Vec::new();
    let onedrive = std::env::var("OneDrive")
        .or_else(|_| std::env::var("OneDriveConsumer"))
        .ok()
        .map(PathBuf::from);

    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(&profile);
        if base.exists() {
            out.push((QuickFolderKind::Home, base.clone()));
        }
        for (kind, sub, check_onedrive) in [
            (QuickFolderKind::Downloads, "Downloads", false),
            (QuickFolderKind::Documents, "Documents", true),
            (QuickFolderKind::Desktop, "Desktop", true),
            (QuickFolderKind::AppData, "AppData", false),
        ] {
            let direct = base.join(sub);
            let chosen = if direct.exists() {
                Some(direct)
            } else if check_onedrive {
                onedrive
                    .as_ref()
                    .map(|od| od.join(sub))
                    .filter(|p| p.exists())
            } else {
                None
            };
            if let Some(p) = chosen {
                out.push((kind, p));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push((QuickFolderKind::CurrentDir, cwd));
    }
    out
}

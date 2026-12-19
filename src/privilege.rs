use std::path::Path;

#[derive(Debug, Clone, Copy, Default)]
pub struct PrivilegeStatus {
    pub is_admin: bool,
    pub backup_privilege: bool,
}

/// Checks current elevation status and, when running as Administrator,
/// enables `SeBackupPrivilege` so Win32 `FILE_FLAG_BACKUP_SEMANTICS` directory scans
/// can read protected SYSTEM / TrustedInstaller directories without skipping them.
pub fn init_privileges() -> PrivilegeStatus {
    let is_admin = is_elevated();
    let backup_privilege = if is_admin {
        enable_backup_privilege()
    } else {
        false
    };
    PrivilegeStatus {
        is_admin,
        backup_privilege,
    }
}

/// Returns true if the current process has an elevated Administrator token.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::mem::size_of;
        use std::ptr;
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut ret_len: u32 = 0;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut TOKEN_ELEVATION as *mut c_void,
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Enables `SeBackupPrivilege` on the current process token (only succeeds when elevated).
pub fn enable_backup_privilege() -> bool {
    #[cfg(windows)]
    {
        use std::mem::size_of;
        use std::ptr;
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_SUCCESS, HANDLE, LUID,
        };
        use windows_sys::Win32::Security::{
            AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES,
            SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let priv_name: Vec<u16> = "SeBackupPrivilege"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            ) == 0
            {
                return false;
            }

            let mut luid = LUID {
                LowPart: 0,
                HighPart: 0,
            };
            if LookupPrivilegeValueW(ptr::null(), priv_name.as_ptr(), &mut luid) == 0 {
                CloseHandle(token);
                return false;
            }

            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };

            let adjusted = AdjustTokenPrivileges(
                token,
                0,
                &tp,
                size_of::<TOKEN_PRIVILEGES>() as u32,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            let err = GetLastError();
            CloseHandle(token);
            adjusted != 0 && err == ERROR_SUCCESS
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Launches a new elevated instance of the current executable via UAC (`ShellExecuteW("runas")`),
/// forwarding `scan_path` so the elevated window opens directly into the same folder.
pub fn relaunch_as_admin(scan_path: Option<&Path>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ptr;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe = std::env::current_exe().map_err(|e| format!("Executable error: {e}"))?;
        let params = build_relaunch_args(scan_path);

        let verb_w = to_wide("runas");
        let exe_w = to_wide(&exe.to_string_lossy());
        let params_w = to_wide(&params);

        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb_w.as_ptr(),
                exe_w.as_ptr(),
                params_w.as_ptr(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        let code = result as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!("UAC cancelled or failed (code {code})"))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = scan_path;
        Err("Windows only".to_string())
    }
}

/// Quotes a path safely for Windows `CommandLineToArgvW` (escaping trailing backslashes
/// such as `C:\` so `\"` is not misinterpreted as an escaped quote).
pub fn quote_windows_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 4);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

pub fn build_relaunch_args(scan_path: Option<&Path>) -> String {
    match scan_path {
        Some(p) => format!("--no-relaunch {}", quote_windows_arg(&p.to_string_lossy())),
        None => "--no-relaunch".to_string(),
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn quote_windows_arg_handles_drive_roots_and_spaces() {
        assert_eq!(quote_windows_arg(r"C:\"), r#""C:\\""#);
        assert_eq!(quote_windows_arg(r"C:\Program Files"), r#""C:\Program Files""#);
        assert_eq!(
            quote_windows_arg(r"D:\My Folder\"),
            r#""D:\My Folder\\""#
        );
        assert_eq!(
            build_relaunch_args(Some(&PathBuf::from(r"C:\"))),
            r#"--no-relaunch "C:\\""#
        );
        assert_eq!(build_relaunch_args(None), "--no-relaunch");
    }
}

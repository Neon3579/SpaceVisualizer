use std::path::{Path, PathBuf};
use std::process::Command;

use crate::settings::PreferredTerminal;

/// Opens a native OS folder picker dialog.
pub fn pick_folder_dialog(initial_dir: Option<&Path>, title: &str) -> Option<PathBuf> {
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if let Some(dir) = initial_dir {
        if dir.exists() {
            dlg = dlg.set_directory(dir);
        }
    }
    dlg.pick_folder()
}

/// Opens Windows Explorer revealing/selecting the given path.
pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path_str = path.to_string_lossy();
        let res = if path.is_dir() {
            Command::new("explorer.exe").arg(path_str.as_ref()).spawn()
        } else {
            Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{}\"", path_str))
                .spawn()
        };
        res.map(|_| ()).map_err(|e| format!("Explorer error: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Windows only".to_string())
    }
}

/// Opens the user's preferred terminal at the folder containing `path`.
pub fn open_terminal_at(path: &Path, pref: PreferredTerminal) -> Result<(), String> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };

    #[cfg(windows)]
    {
        let dir_str = dir.to_string_lossy();
        let launch_wt = || Command::new("wt.exe").args(["-d", dir_str.as_ref()]).spawn();
        let launch_ps = || {
            let escaped = dir_str.replace('\'', "''");
            Command::new("powershell.exe")
                .args([
                    "-NoExit",
                    "-Command",
                    &format!("Set-Location -LiteralPath '{escaped}'"),
                ])
                .spawn()
        };
        let launch_cmd = || {
            Command::new("cmd.exe")
                .args(["/K", "cd", "/d", dir_str.as_ref()])
                .spawn()
        };

        let res = match pref {
            PreferredTerminal::Auto => launch_wt().or_else(|_| launch_ps()),
            PreferredTerminal::WindowsTerminal => launch_wt().or_else(|_| launch_ps()),
            PreferredTerminal::PowerShell => launch_ps(),
            PreferredTerminal::Cmd => launch_cmd(),
        };
        res.map(|_| ()).map_err(|e| format!("Terminal error: {e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = (dir, pref);
        Err("Windows only".to_string())
    }
}

/// Safely moves one or more files/directories to the Windows Recycle Bin in a single shell operation.
pub fn move_many_to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    trash::delete_all(paths).map_err(|e| format!("Recycle Bin error: {e}"))
}

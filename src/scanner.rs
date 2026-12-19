use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(not(windows))]
use std::time::UNIX_EPOCH;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use rayon::prelude::*;

use crate::model::{FileTree, NodeId};

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub worker_threads: u8, // 0 = auto
    pub live_preview: bool,
    pub include_hidden: bool,
    pub exclude_names_lower: HashSet<String>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            worker_threads: 0,
            live_preview: true,
            include_hidden: true,
            exclude_names_lower: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanStats {
    pub files_scanned: u64,
    pub bytes_scanned: u64,
    pub errors_count: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug)]
pub enum ScanEvent {
    Progress {
        stats: ScanStats,
    },
    Preview {
        tree: Arc<FileTree>,
        stats: ScanStats,
    },
    Finished {
        tree: Arc<FileTree>,
        stats: ScanStats,
        cancelled: bool,
    },
}

pub struct ScanHandle {
    pub rx: Receiver<ScanEvent>,
    cancel_flag: Arc<AtomicBool>,
}

impl ScanHandle {
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }
}

struct RawEntry {
    name: String,
    is_dir: bool,
    child_dir_id: Option<u32>,
    size: u64,
    modified: i64,
}

struct DirBatch {
    dir_id: u32,
    entries: Vec<RawEntry>,
    access_denied: bool,
}

struct SharedCounters {
    files: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    next_dir_id: AtomicU32,
}

pub fn start_scan(root_path: PathBuf, options: ScanOptions, ctx: egui::Context) -> ScanHandle {
    let (event_tx, event_rx) = unbounded::<ScanEvent>();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_for_workers = Arc::clone(&cancel_flag);
    let cancel_for_agg = Arc::clone(&cancel_flag);

    std::thread::Builder::new()
        .name("scan-coordinator".to_string())
        .spawn(move || {
            let start_time = Instant::now();
            let counters = Arc::new(SharedCounters {
                files: AtomicU64::new(0),
                bytes: AtomicU64::new(0),
                errors: AtomicU64::new(0),
                next_dir_id: AtomicU32::new(1),
            });

            let live_preview = options.live_preview;
            let worker_opts = Arc::new(options);

            let (batch_tx, batch_rx) = bounded::<DirBatch>(8192);
            let root_for_workers = root_path.clone();
            let counters_for_workers = Arc::clone(&counters);

            let worker_handle = std::thread::Builder::new()
                .name("scan-workers".to_string())
                .spawn(move || {
                    let num_threads = if worker_opts.worker_threads > 0 {
                        (worker_opts.worker_threads as usize).clamp(1, 32)
                    } else {
                        std::thread::available_parallelism()
                            .map(|n| n.get().clamp(2, 16))
                            .unwrap_or(4)
                    };

                    let pool = rayon::ThreadPoolBuilder::new()
                        .num_threads(num_threads)
                        .thread_name(|i| format!("disk-walk-{i}"))
                        .build();

                    match pool {
                        Ok(pool) => {
                            pool.install(|| {
                                scan_directory_parallel(
                                    0,
                                    root_for_workers,
                                    &batch_tx,
                                    &counters_for_workers,
                                    &worker_opts,
                                    &cancel_for_workers,
                                );
                            });
                        }
                        Err(_) => {
                            scan_directory_parallel(
                                0,
                                root_for_workers,
                                &batch_tx,
                                &counters_for_workers,
                                &worker_opts,
                                &cancel_for_workers,
                            );
                        }
                    }
                });

            let mut tree = FileTree::new(root_path.clone());
            let mut dir_to_node: HashMap<u32, NodeId> = HashMap::with_capacity(4096);
            dir_to_node.insert(0, NodeId::ROOT);
            let mut pending: HashMap<u32, DirBatch> = HashMap::new();

            let mut last_progress = Instant::now();
            let mut last_preview = Instant::now();

            loop {
                match batch_rx.recv_timeout(Duration::from_millis(60)) {
                    Ok(batch) => {
                        ingest_batch(&mut tree, &mut dir_to_node, &mut pending, batch);

                        for _ in 0..512 {
                            match batch_rx.try_recv() {
                                Ok(b) => ingest_batch(&mut tree, &mut dir_to_node, &mut pending, b),
                                Err(_) => break,
                            }
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }

                let now = Instant::now();
                let stats = build_stats(&counters, start_time);

                if live_preview && now.duration_since(last_preview) >= Duration::from_millis(280) {
                    last_preview = now;
                    last_progress = now;
                    let preview = build_preview_tree(&tree, stats.elapsed_ms, stats.errors_count);
                    let _ = event_tx.send(ScanEvent::Preview {
                        tree: Arc::new(preview),
                        stats,
                    });
                    ctx.request_repaint();
                } else if now.duration_since(last_progress) >= Duration::from_millis(90) {
                    last_progress = now;
                    let _ = event_tx.send(ScanEvent::Progress { stats });
                    ctx.request_repaint();
                }
            }

            if let Ok(h) = worker_handle {
                let _ = h.join();
            }

            let remaining: Vec<DirBatch> = pending.into_values().collect();
            for b in remaining {
                if let Some(&parent_node) = dir_to_node.get(&b.dir_id) {
                    apply_batch_to_node(&mut tree, &mut dir_to_node, parent_node, b);
                }
            }

            let cancelled = cancel_for_agg.load(Ordering::Relaxed);
            tree.finalize();
            let elapsed_ms = start_time.elapsed().as_millis() as u64;
            tree.scan_duration_ms = elapsed_ms;
            tree.error_count = counters.errors.load(Ordering::Relaxed);
            tree.is_partial = cancelled;

            let final_stats = ScanStats {
                files_scanned: tree.node(NodeId::ROOT).file_count,
                bytes_scanned: tree.node(NodeId::ROOT).size,
                errors_count: tree.error_count,
                elapsed_ms,
            };

            let _ = event_tx.send(ScanEvent::Finished {
                tree: Arc::new(tree),
                stats: final_stats,
                cancelled,
            });
            ctx.request_repaint();
        })
        .expect("failed to spawn scan coordinator thread");

    ScanHandle {
        rx: event_rx,
        cancel_flag,
    }
}

#[cfg(not(windows))]
fn is_hidden_entry(name: &str, _meta: Option<&std::fs::Metadata>) -> bool {
    name.starts_with('.')
}

#[cfg(windows)]
mod win_enum {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_HANDLE_EOF, ERROR_NO_MORE_FILES, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FileFullDirectoryInfo, GetFileInformationByHandleEx,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
    const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
    const WINDOWS_TO_UNIX_EPOCH_SECS: i64 = 11_644_473_600;

    pub struct WinDirEntry {
        pub name: String,
        pub is_dir: bool,
        pub is_hidden: bool,
        pub size: u64,
        pub modified: i64,
    }

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn to_extended_wide_path(path: &Path) -> Vec<u16> {
        let raw = path.to_string_lossy();
        let extended = if raw.starts_with(r"\\?\") || raw.starts_with(r"\\.\") {
            raw.into_owned()
        } else if let Some(rest) = raw.strip_prefix(r"\\") {
            format!(r"\\?\UNC\{rest}")
        } else if path.is_absolute() {
            format!(r"\\?\{raw}")
        } else {
            raw.into_owned()
        };
        extended.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Enumerates a directory using Win32 `FILE_FLAG_BACKUP_SEMANTICS` + `FileFullDirectoryInfo`.
    /// - When elevated with `SeBackupPrivilege`, reads protected SYSTEM / TrustedInstaller folders
    ///   (e.g., `System Volume Information`, `WindowsApps`, `Windows\CSC`) without Access Denied.
    /// - Reads locked root system files (`pagefile.sys`, `hiberfil.sys`, `swapfile.sys`) cleanly
    ///   without per-file `stat()` calls or sharing violations.
    /// - Handles paths longer than `MAX_PATH` (260 chars) automatically via `\\?\`.
    pub fn enumerate_dir(path: &Path) -> Result<Vec<WinDirEntry>, u32> {
        let wide = to_extended_wide_path(path);
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(unsafe { GetLastError() });
        }
        let _guard = HandleGuard(handle);

        // 64 KiB 8-byte aligned buffer for batched kernel directory queries
        let mut buf = vec![0u64; 8192];
        let buf_bytes = (buf.len() * 8) as u32;
        let mut out = Vec::new();

        loop {
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    handle,
                    FileFullDirectoryInfo,
                    buf.as_mut_ptr() as *mut c_void,
                    buf_bytes,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err == ERROR_NO_MORE_FILES || err == ERROR_HANDLE_EOF {
                    break;
                }
                if out.is_empty() {
                    return Err(err);
                }
                break;
            }

            let base = buf.as_ptr() as *const u8;
            let mut offset = 0usize;
            loop {
                let info = unsafe { &*(base.add(offset) as *const FILE_FULL_DIR_INFO) };
                let name_u16_len = (info.FileNameLength as usize) / 2;
                let name_ptr = ptr::addr_of!(info.FileName) as *const u16;
                let name_slice = unsafe { std::slice::from_raw_parts(name_ptr, name_u16_len) };

                // Skip "." and ".."
                let is_dot = name_slice == [b'.' as u16]
                    || name_slice == [b'.' as u16, b'.' as u16];

                if !is_dot && !name_slice.is_empty() {
                    let attrs = info.FileAttributes;
                    let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
                    let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN) != 0;
                    let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;

                    // When FILE_ATTRIBUTE_REPARSE_POINT is set, Win32 stores the reparse tag in EaSize.
                    // Never follow symlinks, NTFS mount-point junctions, or AppExecLink stubs.
                    let skip_reparse = is_reparse
                        && matches!(
                            info.EaSize,
                            IO_REPARSE_TAG_SYMLINK
                                | IO_REPARSE_TAG_MOUNT_POINT
                                | IO_REPARSE_TAG_APPEXECLINK
                        );

                    if !skip_reparse {
                        let name = OsString::from_wide(name_slice)
                            .to_string_lossy()
                            .into_owned();
                        let size = if is_dir {
                            0
                        } else {
                            info.EndOfFile.max(0) as u64
                        };
                        let modified = if info.LastWriteTime > 0 {
                            (info.LastWriteTime / 10_000_000)
                                .saturating_sub(WINDOWS_TO_UNIX_EPOCH_SECS)
                        } else {
                            0
                        };
                        out.push(WinDirEntry {
                            name,
                            is_dir,
                            is_hidden,
                            size,
                            modified,
                        });
                    }
                }

                if info.NextEntryOffset == 0 {
                    break;
                }
                offset += info.NextEntryOffset as usize;
            }
        }

        Ok(out)
    }
}

fn scan_directory_parallel(
    dir_id: u32,
    path: PathBuf,
    batch_tx: &Sender<DirBatch>,
    counters: &SharedCounters,
    opts: &ScanOptions,
    cancel: &AtomicBool,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    let mut entries = Vec::new();
    let mut subdirs: Vec<(u32, PathBuf)> = Vec::new();
    let mut local_files: u64 = 0;
    let mut local_bytes: u64 = 0;
    #[allow(unused_mut)]
    let mut local_errors: u64 = 0;

    #[cfg(windows)]
    {
        let raw_entries = match win_enum::enumerate_dir(&path) {
            Ok(list) => list,
            Err(_) => {
                counters.errors.fetch_add(1, Ordering::Relaxed);
                let _ = batch_tx.send(DirBatch {
                    dir_id,
                    entries: Vec::new(),
                    access_denied: true,
                });
                return;
            }
        };

        entries.reserve(raw_entries.len());
        for item in raw_entries {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if !opts.include_hidden && item.is_hidden {
                continue;
            }
            if item.is_dir {
                if !opts.exclude_names_lower.is_empty()
                    && opts
                        .exclude_names_lower
                        .contains(&item.name.to_ascii_lowercase())
                {
                    continue;
                }
                let child_dir_id = counters.next_dir_id.fetch_add(1, Ordering::Relaxed);
                let child_path = path.join(&item.name);
                entries.push(RawEntry {
                    name: item.name,
                    is_dir: true,
                    child_dir_id: Some(child_dir_id),
                    size: 0,
                    modified: item.modified,
                });
                subdirs.push((child_dir_id, child_path));
            } else {
                entries.push(RawEntry {
                    name: item.name,
                    is_dir: false,
                    child_dir_id: None,
                    size: item.size,
                    modified: item.modified,
                });
                local_files += 1;
                local_bytes = local_bytes.saturating_add(item.size);
            }
        }
    }

    #[cfg(not(windows))]
    {
        let read_dir = match std::fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(_) => {
                counters.errors.fetch_add(1, Ordering::Relaxed);
                let _ = batch_tx.send(DirBatch {
                    dir_id,
                    entries: Vec::new(),
                    access_denied: true,
                });
                return;
            }
        };

        for entry_res in read_dir {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    local_errors += 1;
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => {
                    local_errors += 1;
                    continue;
                }
            };
            if file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if file_type.is_dir() {
                if !opts.exclude_names_lower.is_empty()
                    && opts
                        .exclude_names_lower
                        .contains(&name.to_ascii_lowercase())
                {
                    continue;
                }
                let meta = entry.metadata().ok();
                if !opts.include_hidden && is_hidden_entry(&name, meta.as_ref()) {
                    continue;
                }
                let child_dir_id = counters.next_dir_id.fetch_add(1, Ordering::Relaxed);
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                entries.push(RawEntry {
                    name,
                    is_dir: true,
                    child_dir_id: Some(child_dir_id),
                    size: 0,
                    modified,
                });
                subdirs.push((child_dir_id, entry.path()));
            } else if file_type.is_file() {
                let (size, modified) = match entry.metadata() {
                    Ok(meta) => {
                        if !opts.include_hidden && is_hidden_entry(&name, Some(&meta)) {
                            continue;
                        }
                        let m = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        (meta.len(), m)
                    }
                    Err(_) => {
                        local_errors += 1;
                        (0, 0)
                    }
                };
                entries.push(RawEntry {
                    name,
                    is_dir: false,
                    child_dir_id: None,
                    size,
                    modified,
                });
                local_files += 1;
                local_bytes = local_bytes.saturating_add(size);
            }
        }
    }

    if local_files > 0 {
        counters.files.fetch_add(local_files, Ordering::Relaxed);
    }
    if local_bytes > 0 {
        counters.bytes.fetch_add(local_bytes, Ordering::Relaxed);
    }
    if local_errors > 0 {
        counters.errors.fetch_add(local_errors, Ordering::Relaxed);
    }

    let _ = batch_tx.send(DirBatch {
        dir_id,
        entries,
        access_denied: false,
    });

    if cancel.load(Ordering::Relaxed) || subdirs.is_empty() {
        return;
    }

    if subdirs.len() == 1 {
        let (cid, cpath) = subdirs.into_iter().next().unwrap();
        scan_directory_parallel(cid, cpath, batch_tx, counters, opts, cancel);
    } else {
        subdirs.into_par_iter().for_each(|(cid, cpath)| {
            scan_directory_parallel(cid, cpath, batch_tx, counters, opts, cancel);
        });
    }
}

fn ingest_batch(
    tree: &mut FileTree,
    dir_to_node: &mut HashMap<u32, NodeId>,
    pending: &mut HashMap<u32, DirBatch>,
    batch: DirBatch,
) {
    if let Some(&parent_node) = dir_to_node.get(&batch.dir_id) {
        let added_dirs = apply_batch_to_node(tree, dir_to_node, parent_node, batch);
        let mut queue = added_dirs;
        while let Some(did) = queue.pop() {
            if let Some(pbatch) = pending.remove(&did) {
                if let Some(&pnode) = dir_to_node.get(&did) {
                    let more = apply_batch_to_node(tree, dir_to_node, pnode, pbatch);
                    queue.extend(more);
                }
            }
        }
    } else {
        pending.insert(batch.dir_id, batch);
    }
}

fn apply_batch_to_node(
    tree: &mut FileTree,
    dir_to_node: &mut HashMap<u32, NodeId>,
    parent_node: NodeId,
    batch: DirBatch,
) -> Vec<u32> {
    if batch.access_denied {
        tree.node_mut(parent_node).access_denied = true;
        return Vec::new();
    }

    let mut delta_bytes: u64 = 0;
    let mut delta_files: u64 = 0;
    let mut delta_dirs: u64 = 0;
    let mut added_dir_ids = Vec::new();

    for entry in batch.entries {
        let cid = tree.add_child(
            parent_node,
            entry.name,
            entry.is_dir,
            entry.size,
            entry.modified,
            false,
        );
        if entry.is_dir {
            delta_dirs += 1;
            if let Some(did) = entry.child_dir_id {
                dir_to_node.insert(did, cid);
                added_dir_ids.push(did);
            }
        } else {
            delta_files += 1;
            delta_bytes = delta_bytes.saturating_add(entry.size);
        }
    }

    if delta_bytes > 0 || delta_files > 0 || delta_dirs > 0 {
        let mut curr = Some(parent_node);
        while let Some(anc_id) = curr {
            let anc = tree.node_mut(anc_id);
            anc.size = anc.size.saturating_add(delta_bytes);
            anc.file_count = anc.file_count.saturating_add(delta_files);
            anc.dir_count = anc.dir_count.saturating_add(delta_dirs);
            curr = anc.parent;
        }
    }

    added_dir_ids
}

fn build_stats(counters: &SharedCounters, start_time: Instant) -> ScanStats {
    ScanStats {
        files_scanned: counters.files.load(Ordering::Relaxed),
        bytes_scanned: counters.bytes.load(Ordering::Relaxed),
        errors_count: counters.errors.load(Ordering::Relaxed),
        elapsed_ms: start_time.elapsed().as_millis() as u64,
    }
}

fn build_preview_tree(src: &FileTree, elapsed_ms: u64, error_count: u64) -> FileTree {
    let mut preview = FileTree::new(src.root_path.clone());
    preview.scan_duration_ms = elapsed_ms;
    preview.error_count = error_count;
    preview.is_partial = true;

    let src_root = src.node(NodeId::ROOT);
    {
        let pr = preview.node_mut(NodeId::ROOT);
        pr.size = src_root.size;
        pr.file_count = src_root.file_count;
        pr.dir_count = src_root.dir_count;
    }

    const MAX_PREVIEW_DEPTH: usize = 3;
    const MAX_CHILDREN_PER_LEVEL: [usize; 4] = [80, 40, 20, 10];

    fn copy_level(
        src: &FileTree,
        dst: &mut FileTree,
        src_id: NodeId,
        dst_id: NodeId,
        depth: usize,
    ) {
        if depth >= MAX_PREVIEW_DEPTH {
            return;
        }
        let limit = MAX_CHILDREN_PER_LEVEL[depth];
        let mut children: Vec<(u64, NodeId)> = src
            .node(src_id)
            .children
            .iter()
            .map(|&cid| (src.node(cid).size, cid))
            .filter(|&(sz, cid)| sz > 0 || src.node(cid).is_dir)
            .collect();

        if children.len() > limit {
            children.select_nth_unstable_by(limit, |a, b| b.0.cmp(&a.0));
            children.truncate(limit);
        }
        children.sort_unstable_by(|a, b| b.0.cmp(&a.0));

        for (_, cid) in children {
            let cn = src.node(cid);
            let new_id = dst.add_child(
                dst_id,
                cn.name.to_string(),
                cn.is_dir,
                cn.size,
                cn.modified,
                cn.access_denied,
            );
            {
                let dn = dst.node_mut(new_id);
                dn.file_count = cn.file_count;
                dn.dir_count = cn.dir_count;
            }
            if cn.is_dir && cn.size > 0 {
                copy_level(src, dst, cid, new_id, depth + 1);
            }
        }
    }

    copy_level(src, &mut preview, NodeId::ROOT, NodeId::ROOT, 0);
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parallel_scan_project_src() {
        let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
        let handle = start_scan(src_dir, ScanOptions::default(), egui::Context::default());
        let mut finished_tree = None;
        for ev in handle.rx.iter() {
            if let ScanEvent::Finished {
                tree, cancelled, ..
            } = ev
            {
                assert!(!cancelled);
                finished_tree = Some(tree);
                break;
            }
        }
        let tree = finished_tree.expect("scan should produce Finished event");
        let root = tree.node(NodeId::ROOT);
        assert!(root.file_count >= 9, "expected >= 9 source files, got {}", root.file_count);
        assert!(root.size > 15_000, "expected > 15 KB of Rust source, got {}", root.size);
        for pair in root.children.windows(2) {
            assert!(tree.node(pair[0]).size >= tree.node(pair[1]).size);
        }
    }
}

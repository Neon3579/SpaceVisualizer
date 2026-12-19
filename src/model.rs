use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::settings::SizeUnit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct NodeId(pub u32);

impl NodeId {
    pub const ROOT: Self = Self(0);

    #[inline]
    pub fn idx(self) -> usize {
        self.0 as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FileCategory {
    Folder = 0,
    Video = 1,
    Image = 2,
    Audio = 3,
    Archive = 4,
    Code = 5,
    Document = 6,
    Executable = 7,
    Data = 8,
    Other = 9,
}

impl FileCategory {
    pub const COUNT: usize = 10;

    pub const ALL_FILE_CATEGORIES: [FileCategory; 9] = [
        FileCategory::Video,
        FileCategory::Image,
        FileCategory::Audio,
        FileCategory::Archive,
        FileCategory::Code,
        FileCategory::Document,
        FileCategory::Executable,
        FileCategory::Data,
        FileCategory::Other,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_extension(ext: &str) -> Self {
        match ext {
            // Video
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "m2ts" | "vob" | "3gp" | "ogv" => FileCategory::Video,

            // Image / Design
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
            | "psd" | "ai" | "heic" | "heif" | "raw" | "cr2" | "nef" | "dng" | "avif" | "exr"
            | "hdr" | "tga" | "dds" => FileCategory::Image,

            // Audio
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "wma" | "m4a" | "opus" | "aiff" | "mid"
            | "midi" => FileCategory::Audio,

            // Archive & Disk Images
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "lz4" | "iso" | "img"
            | "dmg" | "vhd" | "vhdx" | "vmdk" | "cab" | "msi" | "nupkg" | "whl" | "jar" | "war"
            | "apk" | "ipa" => FileCategory::Archive,

            // Code & Dev
            "rs" | "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "cs" | "java" | "kt" | "kts"
            | "py" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "go" | "rb" | "php" | "swift"
            | "scala" | "lua" | "zig" | "nim" | "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd"
            | "html" | "htm" | "css" | "scss" | "sass" | "less" | "vue" | "svelte" | "toml"
            | "yaml" | "yml" | "ini" | "cfg" | "conf" | "gradle" | "cmake" | "dockerfile"
            | "rlib" | "rmeta" | "pdb" | "obj" | "o" | "a" | "lib" | "wasm" | "class" | "pyc" => {
                FileCategory::Code
            }

            // Documents
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "hwp" | "hwpx" | "txt"
            | "md" | "markdown" | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "tex"
            | "pages" | "numbers" | "key" => FileCategory::Document,

            // Executables & System
            "exe" | "dll" | "sys" | "drv" | "ocx" | "cpl" | "scr" | "com" | "so" | "dylib"
            | "bin" | "efi" | "lnk" | "appx" | "msix" | "cat" | "inf" | "mui" | "etl" | "dmp" => {
                FileCategory::Executable
            }

            // Data / Databases / Logs / Models
            "json" | "jsonl" | "xml" | "csv" | "tsv" | "parquet" | "arrow" | "feather" | "sql"
            | "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" | "ldf" | "mdf" | "log" | "bak"
            | "gguf" | "safetensors" | "onnx" | "pt" | "pth" | "ckpt" | "h5" | "hdf5" | "npy"
            | "npz" | "pak" | "vpk" | "unity3d" | "assets" | "uasset" | "umap" | "blend"
            | "fbx" | "glb" | "gltf" => FileCategory::Data,

            _ => FileCategory::Other,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub name: Box<str>,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified: i64,
    pub category: FileCategory,
    pub ext_id: u16,
    pub access_denied: bool,
    pub children: Vec<NodeId>,
}

#[derive(Debug, Clone)]
pub struct FileTree {
    pub root_path: PathBuf,
    pub nodes: Vec<Node>,
    pub extensions: Vec<Box<str>>,
    pub ext_lookup: HashMap<Box<str>, u16>,
    pub scan_duration_ms: u64,
    pub error_count: u64,
    pub is_partial: bool,
}

impl FileTree {
    pub fn new(root_path: PathBuf) -> Self {
        let root_name = display_root_name(&root_path);
        let root_node = Node {
            parent: None,
            name: root_name.into_boxed_str(),
            is_dir: true,
            size: 0,
            file_count: 0,
            dir_count: 0,
            modified: 0,
            category: FileCategory::Folder,
            ext_id: 0,
            access_denied: false,
            children: Vec::new(),
        };

        let mut extensions = Vec::with_capacity(256);
        extensions.push(Box::<str>::from(""));
        let mut ext_lookup = HashMap::with_capacity(256);
        ext_lookup.insert(Box::<str>::from(""), 0);

        Self {
            root_path,
            nodes: vec![root_node],
            extensions,
            ext_lookup,
            scan_duration_ms: 0,
            error_count: 0,
            is_partial: false,
        }
    }

    pub fn intern_ext(&mut self, ext: &str) -> u16 {
        if ext.is_empty() {
            return 0;
        }
        if let Some(&id) = self.ext_lookup.get(ext) {
            return id;
        }
        if self.extensions.len() >= (u16::MAX as usize) {
            return 0;
        }
        let id = self.extensions.len() as u16;
        let boxed: Box<str> = ext.into();
        self.extensions.push(boxed.clone());
        self.ext_lookup.insert(boxed, id);
        id
    }

    #[inline]
    pub fn ext_str(&self, ext_id: u16) -> &str {
        self.extensions
            .get(ext_id as usize)
            .map(|s| s.as_ref())
            .unwrap_or("")
    }

    #[inline]
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.idx())
    }

    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.idx()]
    }

    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.idx()]
    }

    pub fn add_child(
        &mut self,
        parent: NodeId,
        name: String,
        is_dir: bool,
        size: u64,
        modified: i64,
        access_denied: bool,
    ) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let (category, ext_id) = if is_dir {
            (FileCategory::Folder, 0)
        } else {
            let ext_lower = extract_ext_lower(&name);
            let cat = FileCategory::from_extension(&ext_lower);
            let eid = self.intern_ext(&ext_lower);
            (cat, eid)
        };

        let node = Node {
            parent: Some(parent),
            name: name.into_boxed_str(),
            is_dir,
            size,
            file_count: if is_dir { 0 } else { 1 },
            dir_count: 0,
            modified,
            category,
            ext_id,
            access_denied,
            children: Vec::new(),
        };

        self.nodes.push(node);
        self.nodes[parent.idx()].children.push(id);
        id
    }

    /// Recomputes recursive directory sizes, file counts, and dir counts bottom-up,
    /// and sorts every directory's children by size descending.
    pub fn finalize(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        // Iterative post-order traversal to avoid stack overflow on very deep paths.
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![NodeId::ROOT];
        while let Some(id) = stack.pop() {
            order.push(id);
            let children = &self.nodes[id.idx()].children;
            for &c in children {
                if self.nodes[c.idx()].is_dir {
                    stack.push(c);
                }
            }
        }

        for &id in order.iter().rev() {
            if !self.nodes[id.idx()].is_dir {
                continue;
            }
            let mut total_size: u64 = 0;
            let mut total_files: u64 = 0;
            let mut total_dirs: u64 = 0;
            let mut latest_mod: i64 = self.nodes[id.idx()].modified;

            let children = std::mem::take(&mut self.nodes[id.idx()].children);
            for &cid in &children {
                let child = &self.nodes[cid.idx()];
                total_size = total_size.saturating_add(child.size);
                total_files = total_files.saturating_add(child.file_count);
                total_dirs = total_dirs.saturating_add(child.dir_count);
                if child.is_dir {
                    total_dirs = total_dirs.saturating_add(1);
                }
                if child.modified > latest_mod {
                    latest_mod = child.modified;
                }
            }

            let mut sorted_children = children;
            sorted_children.sort_unstable_by(|&a, &b| {
                let na = &self.nodes[a.idx()];
                let nb = &self.nodes[b.idx()];
                nb.size
                    .cmp(&na.size)
                    .then_with(|| nb.is_dir.cmp(&na.is_dir))
                    .then_with(|| na.name.cmp(&nb.name))
            });

            let node = &mut self.nodes[id.idx()];
            node.size = total_size;
            node.file_count = total_files;
            node.dir_count = total_dirs;
            node.modified = latest_mod;
            node.children = sorted_children;
        }
    }

    /// Reconstructs the full filesystem path of a node by walking up the parent chain.
    pub fn full_path(&self, id: NodeId) -> PathBuf {
        if id == NodeId::ROOT {
            return self.root_path.clone();
        }
        let mut parts = Vec::new();
        let mut curr = id;
        while let Some(parent) = self.nodes[curr.idx()].parent {
            parts.push(self.nodes[curr.idx()].name.as_ref());
            curr = parent;
        }
        let mut path = self.root_path.clone();
        for part in parts.into_iter().rev() {
            path.push(part);
        }
        path
    }

    /// Returns NodeId chain from ROOT down to `id`.
    pub fn breadcrumbs(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut curr = Some(id);
        while let Some(nid) = curr {
            chain.push(nid);
            curr = self.nodes[nid.idx()].parent;
        }
        chain.reverse();
        chain
    }

    /// Returns true if `candidate` is `ancestor` or a descendant of `ancestor`.
    pub fn is_descendant_of(&self, candidate: NodeId, ancestor: NodeId) -> bool {
        let mut curr = Some(candidate);
        while let Some(nid) = curr {
            if nid == ancestor {
                return true;
            }
            curr = self.nodes[nid.idx()].parent;
        }
        false
    }

    /// Removes a deleted node from its parent and updates sizes/counts up to ROOT.
    pub fn remove_node(&mut self, id: NodeId) -> bool {
        if id == NodeId::ROOT || id.idx() >= self.nodes.len() {
            return false;
        }
        let Some(parent_id) = self.nodes[id.idx()].parent else {
            return false;
        };

        let removed_size = self.nodes[id.idx()].size;
        let removed_files = self.nodes[id.idx()].file_count;
        let removed_dirs = self.nodes[id.idx()].dir_count
            + if self.nodes[id.idx()].is_dir { 1 } else { 0 };

        // Detach from parent
        self.nodes[parent_id.idx()].children.retain(|&c| c != id);
        self.nodes[id.idx()].parent = None;

        // Subtract up the ancestor chain & keep sibling order sorted
        let mut curr = Some(parent_id);
        while let Some(anc_id) = curr {
            let anc = &mut self.nodes[anc_id.idx()];
            anc.size = anc.size.saturating_sub(removed_size);
            anc.file_count = anc.file_count.saturating_sub(removed_files);
            anc.dir_count = anc.dir_count.saturating_sub(removed_dirs);

            if let Some(gp_id) = anc.parent {
                // Re-sort grandparent's children because anc's size shrank
                let mut gp_children = std::mem::take(&mut self.nodes[gp_id.idx()].children);
                gp_children.sort_unstable_by(|&a, &b| {
                    self.nodes[b.idx()].size.cmp(&self.nodes[a.idx()].size)
                });
                self.nodes[gp_id.idx()].children = gp_children;
            }
            curr = self.nodes[anc_id.idx()].parent;
        }
        true
    }

    /// Computes category totals, top extensions, and top largest files inside `subtree_root`.
    pub fn compute_analytics(&self, subtree_root: NodeId) -> SubtreeAnalytics {
        let mut cat_bytes = [0u64; FileCategory::COUNT];
        let mut cat_counts = [0u64; FileCategory::COUNT];
        let mut ext_map: HashMap<u16, (u64, u64, FileCategory)> = HashMap::new();
        let mut top_files: Vec<(u64, NodeId)> = Vec::with_capacity(64);
        let mut total_file_bytes: u64 = 0;

        let mut stack = vec![subtree_root];
        while let Some(id) = stack.pop() {
            let n = &self.nodes[id.idx()];
            if n.is_dir {
                for &cid in &n.children {
                    stack.push(cid);
                }
            } else {
                let ci = n.category.index();
                cat_bytes[ci] = cat_bytes[ci].saturating_add(n.size);
                cat_counts[ci] = cat_counts[ci].saturating_add(1);
                total_file_bytes = total_file_bytes.saturating_add(n.size);

                let entry = ext_map.entry(n.ext_id).or_insert((0, 0, n.category));
                entry.0 = entry.0.saturating_add(n.size);
                entry.1 = entry.1.saturating_add(1);

                // Keep top 50 largest files with low overhead
                if top_files.len() < 50 {
                    top_files.push((n.size, id));
                    if top_files.len() == 50 {
                        top_files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                    }
                } else if n.size > top_files[49].0 {
                    top_files[49] = (n.size, id);
                    // Bubble into sorted position
                    let mut i = 49;
                    while i > 0 && top_files[i].0 > top_files[i - 1].0 {
                        top_files.swap(i, i - 1);
                        i -= 1;
                    }
                }
            }
        }

        top_files.sort_unstable_by(|a, b| b.0.cmp(&a.0));

        let mut ext_stats: Vec<ExtensionStat> = ext_map
            .into_iter()
            .map(|(ext_id, (bytes, count, category))| {
                let ext = self.ext_str(ext_id);
                ExtensionStat {
                    raw_ext: ext.to_string(),
                    bytes,
                    count,
                    category,
                }
            })
            .collect();
        ext_stats.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes));
        ext_stats.truncate(20);

        SubtreeAnalytics {
            total_file_bytes,
            cat_bytes,
            cat_counts,
            top_extensions: ext_stats,
            top_files: top_files.into_iter().map(|(_, id)| id).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExtensionStat {
    pub raw_ext: String,
    pub bytes: u64,
    pub count: u64,
    pub category: FileCategory,
}

#[derive(Debug, Clone)]
pub struct SubtreeAnalytics {
    pub total_file_bytes: u64,
    pub cat_bytes: [u64; FileCategory::COUNT],
    pub cat_counts: [u64; FileCategory::COUNT],
    pub top_extensions: Vec<ExtensionStat>,
    pub top_files: Vec<NodeId>,
}

pub fn extract_ext_lower(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 16 => {
            ext.to_ascii_lowercase()
        }
        _ => String::new(),
    }
}

pub fn display_root_name(path: &Path) -> String {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if !name.is_empty() {
            return name.to_string();
        }
    }
    path.to_string_lossy().to_string()
}

pub fn format_bytes_unit(bytes: u64, unit: SizeUnit) -> String {
    let (base, labels): (f64, [&str; 4]) = match unit {
        SizeUnit::BinaryWindows => (1024.0, ["KB", "MB", "GB", "TB"]),
        SizeUnit::BinaryIec => (1024.0, ["KiB", "MiB", "GiB", "TiB"]),
        SizeUnit::DecimalSi => (1000.0, ["KB", "MB", "GB", "TB"]),
    };
    let k = base;
    let m = k * base;
    let g = m * base;
    let t = g * base;

    let b = bytes as f64;
    if b >= t {
        format!("{:.2} {}", b / t, labels[3])
    } else if b >= g {
        format!("{:.2} {}", b / g, labels[2])
    } else if b >= m {
        format!("{:.1} {}", b / m, labels[1])
    } else if b >= k {
        format!("{:.1} {}", b / k, labels[0])
    } else {
        format!("{bytes} B")
    }
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &ch) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch as char);
    }
    out
}

pub fn format_timestamp(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".to_string();
    }
    use chrono::{Local, TimeZone};
    match Local.timestamp_opt(unix_secs, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tree_finalize_remove_and_analytics() {
        let mut tree = FileTree::new(PathBuf::from(r"D:\TestRoot"));
        let dir_a = tree.add_child(NodeId::ROOT, "Alpha".into(), true, 0, 100, false);
        let dir_b = tree.add_child(NodeId::ROOT, "Beta".into(), true, 0, 200, false);
        let f1 = tree.add_child(dir_a, "movie.mp4".into(), false, 5_000, 150, false);
        let _f2 = tree.add_child(dir_a, "code.ts".into(), false, 1_000, 160, false);
        let _f3 = tree.add_child(dir_b, "big.zip".into(), false, 9_000, 250, false);

        tree.finalize();

        assert_eq!(tree.node(NodeId::ROOT).size, 15_000);
        assert_eq!(tree.node(NodeId::ROOT).file_count, 3);
        assert_eq!(tree.node(NodeId::ROOT).dir_count, 2);
        // Sorted descending by size: Beta (9000) before Alpha (6000)
        assert_eq!(tree.node(NodeId::ROOT).children, vec![dir_b, dir_a]);
        assert_eq!(tree.node(f1).category, FileCategory::Video);
        assert_eq!(tree.full_path(f1), PathBuf::from(r"D:\TestRoot\Alpha\movie.mp4"));

        let stats = tree.compute_analytics(NodeId::ROOT);
        assert_eq!(stats.total_file_bytes, 15_000);
        assert_eq!(stats.cat_bytes[FileCategory::Archive.index()], 9_000);
        assert_eq!(stats.cat_bytes[FileCategory::Video.index()], 5_000);
        assert_eq!(stats.cat_bytes[FileCategory::Code.index()], 1_000);
        assert_eq!(stats.top_files.len(), 3);

        // Removing f1 updates sizes up the chain immediately
        assert!(tree.remove_node(f1));
        assert_eq!(tree.node(dir_a).size, 1_000);
        assert_eq!(tree.node(NodeId::ROOT).size, 10_000);
        assert_eq!(tree.node(NodeId::ROOT).file_count, 2);
    }
}

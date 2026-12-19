use std::collections::HashSet;
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Layout, Margin, Order, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};

use crate::actions;
use crate::anim;
use crate::drives::{self, DriveInfo, QuickFolderKind};
use crate::filter::{FilterMode, FilterSpec};
use crate::i18n;
use crate::model::{
    format_bytes_unit, format_count, format_timestamp, FileCategory, FileTree, NodeId,
    SubtreeAnalytics,
};
use crate::privilege::{self, PrivilegeStatus};
use crate::scanner::{self, ScanEvent, ScanHandle, ScanOptions, ScanStats};
use crate::settings::{AppSettings, CornerStyle, Language, SizeUnit, StartupBehavior, TileDensity};
use crate::settings_ui::{self, SettingsSection};
use crate::theme::{self, ColorMode, Palette};
use crate::treemap::{self, LayoutOptions, TileKind, TreemapLayout, TreemapTile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Folders,
    Categories,
    TopFiles,
}

#[derive(Debug, Clone)]
struct PendingDelete {
    items: Vec<(NodeId, PathBuf, bool)>,
    total_size: u64,
}

#[derive(Debug, Clone)]
struct MarqueeDrag {
    origin: Pos2,
    current: Pos2,
    active: bool,
    additive: bool,
    base_selected: HashSet<NodeId>,
    base_order: Vec<NodeId>,
}

#[derive(Debug, Clone)]
enum DeferredAction {
    ZoomTo(NodeId),
    OpenExplorer(NodeId),
    OpenTerminal(NodeId),
    CopyPath(NodeId),
    CopySelectedPaths,
    ScanSubfolder(NodeId),
    RequestDelete(NodeId),
    RequestDeleteNodes(Vec<NodeId>),
    SelectAll,
    ClearSelection,
    ElevateAdmin,
    GoUp,
    ToggleCategoryFilter(FileCategory),
    ToggleExtFilter(String),
}

#[derive(Debug, Clone)]
struct TreemapMorph {
    started_at: Instant,
    duration: f32,
    src_bounds: Rect,
}

struct AnimState {
    home_entered_at: Instant,
    donut_entered_at: Instant,
    folder_bars_at: Instant,
    treemap_morph: Option<TreemapMorph>,
    last_canvas_rect: Option<Rect>,
    hover_ring_rect: Option<Rect>,
    hover_ring_alpha: f32,
    select_ring_rect: Option<Rect>,
    select_ring_alpha: f32,
    tooltip_pos: Option<Pos2>,
    tooltip_alpha: f32,
    popover_opened_at: Option<Instant>,
    dock_opened_at: Option<Instant>,
    modal_opened_at: Option<Instant>,
}

impl Default for AnimState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            home_entered_at: now,
            donut_entered_at: now,
            folder_bars_at: now,
            treemap_morph: None,
            last_canvas_rect: None,
            hover_ring_rect: None,
            hover_ring_alpha: 0.0,
            select_ring_rect: None,
            select_ring_alpha: 0.0,
            tooltip_pos: None,
            tooltip_alpha: 0.0,
            popover_opened_at: None,
            dock_opened_at: None,
            modal_opened_at: None,
        }
    }
}

pub struct SpaceVisualizerApp {
    // Persistent User Settings
    settings: AppSettings,
    priv_status: PrivilegeStatus,

    // Motion & Transitions
    anim: AnimState,

    // Active view states
    show_home: bool,
    show_settings: bool,
    settings_section: SettingsSection,
    exclude_input: String,
    show_sidebar: bool,
    sidebar_tab: SidebarTab,
    show_display_popover: bool,
    focus_search_next: bool,

    // Drives & shortcuts
    drives: Vec<DriveInfo>,
    quick_folders: Vec<(QuickFolderKind, PathBuf)>,
    path_input: String,

    // Active scan state
    active_scan: Option<ScanHandle>,
    scan_stats: ScanStats,
    scanning_path: Option<PathBuf>,

    // Tree, navigation & multi-selection
    tree: Option<Arc<FileTree>>,
    tree_revision: u64,
    zoom_root: NodeId,
    history_back: Vec<NodeId>,
    history_forward: Vec<NodeId>,
    selected_nodes: HashSet<NodeId>,
    selection_order: Vec<NodeId>,
    selection_anchor: Option<NodeId>,
    selection_focus: Option<NodeId>,
    last_visible_list: Vec<NodeId>,
    marquee: Option<MarqueeDrag>,
    hovered: Option<NodeId>,
    expanded_dirs: HashSet<NodeId>,

    // Filtering
    filter_query: String,
    filter_category: Option<FileCategory>,
    filter_ext: Option<String>,
    parsed_filter: FilterSpec,
    filter_revision: u64,

    // Caches
    cached_layout: TreemapLayout,
    cached_layout_key: Option<(u64, NodeId, u64, u8, FilterMode, TileDensity, [i32; 4])>,
    cached_analytics: Option<SubtreeAnalytics>,
    cached_analytics_key: Option<(u64, NodeId)>,

    // Modals & toast
    pending_delete: Option<PendingDelete>,
    toast: Option<(String, bool, Instant)>,

    // Debug-only screenshot capture for visual QA (compiled out in release)
    #[cfg(debug_assertions)]
    capture_bmp: Option<PathBuf>,
    #[cfg(debug_assertions)]
    capture_frames: u32,
    #[cfg(debug_assertions)]
    capture_requested: bool,
    #[cfg(debug_assertions)]
    demo_multiselect: bool,
    #[cfg(debug_assertions)]
    demo_multiselect_applied: bool,
}

impl SpaceVisualizerApp {
    pub fn new(
        ctx: &egui::Context,
        initial_path: Option<PathBuf>,
        priv_status: PrivilegeStatus,
    ) -> Self {
        let settings = AppSettings::load();
        theme::configure_cjk_fonts(ctx, settings.language);
        theme::apply_theme(ctx, settings.dark_mode);

        let show_sidebar = settings.show_sidebar_default;
        let startup_last = if initial_path.is_none()
            && settings.startup == StartupBehavior::LastScannedFolder
        {
            settings
                .last_scanned_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
        } else {
            None
        };

        let mut app = Self {
            settings,
            priv_status,
            anim: AnimState::default(),
            show_home: true,
            show_settings: false,
            settings_section: SettingsSection::General,
            exclude_input: String::new(),
            show_sidebar,
            sidebar_tab: SidebarTab::Folders,
            show_display_popover: false,
            focus_search_next: false,

            drives: drives::list_drives(),
            quick_folders: drives::quick_folders(),
            path_input: String::new(),

            active_scan: None,
            scan_stats: ScanStats::default(),
            scanning_path: None,

            tree: None,
            tree_revision: 0,
            zoom_root: NodeId::ROOT,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            selected_nodes: HashSet::new(),
            selection_order: Vec::new(),
            selection_anchor: None,
            selection_focus: None,
            last_visible_list: Vec::new(),
            marquee: None,
            hovered: None,
            expanded_dirs: HashSet::new(),

            filter_query: String::new(),
            filter_category: None,
            filter_ext: None,
            parsed_filter: FilterSpec::default(),
            filter_revision: 0,

            cached_layout: TreemapLayout::default(),
            cached_layout_key: None,
            cached_analytics: None,
            cached_analytics_key: None,

            pending_delete: None,
            toast: None,

            #[cfg(debug_assertions)]
            capture_bmp: None,
            #[cfg(debug_assertions)]
            capture_frames: 0,
            #[cfg(debug_assertions)]
            capture_requested: false,
            #[cfg(debug_assertions)]
            demo_multiselect: false,
            #[cfg(debug_assertions)]
            demo_multiselect_applied: false,
        };

        if let Some(path) = initial_path.or(startup_last) {
            if path.exists() {
                app.begin_scan(path, ctx);
            }
        }
        app
    }

    #[cfg(debug_assertions)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_debug_capture(
        &mut self,
        ctx: &egui::Context,
        bmp: Option<PathBuf>,
        tab: Option<SidebarTab>,
        open_settings: bool,
        settings_sec: Option<SettingsSection>,
        override_lang: Option<Language>,
        demo_multiselect: bool,
        force_light: bool,
    ) {
        self.capture_bmp = bmp;
        self.demo_multiselect = demo_multiselect;
        if let Some(t) = tab {
            self.sidebar_tab = t;
        }
        if open_settings {
            self.show_settings = true;
        }
        if let Some(sec) = settings_sec {
            self.settings_section = sec;
        }
        if let Some(l) = override_lang {
            self.settings.language = l;
            theme::configure_cjk_fonts(ctx, l);
        }
        if force_light {
            self.settings.dark_mode = false;
            theme::apply_theme(ctx, false);
        }
    }

    #[inline]
    fn lang(&self) -> Language {
        self.settings.language
    }

    #[inline]
    fn unit(&self) -> SizeUnit {
        self.settings.size_unit
    }

    #[inline]
    fn fmt_bytes(&self, bytes: u64) -> String {
        format_bytes_unit(bytes, self.settings.size_unit)
    }

    #[inline]
    fn color_mode(&self) -> ColorMode {
        self.settings.color_mode.into()
    }

    #[inline]
    fn filter_mode(&self) -> FilterMode {
        self.settings.filter_mode.into()
    }

    fn palette(&self) -> Palette {
        if self.settings.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    fn save_settings_quietly(&self) {
        let _ = self.settings.save();
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error, Instant::now()));
    }

    fn rebuild_filter(&mut self) {
        self.parsed_filter = FilterSpec::parse(
            &self.filter_query,
            self.filter_category,
            self.filter_ext.clone(),
        );
        self.filter_revision = self.filter_revision.wrapping_add(1);
    }

    fn build_scan_options(&self) -> ScanOptions {
        ScanOptions {
            worker_threads: self.settings.worker_threads,
            live_preview: self.settings.live_preview,
            include_hidden: self.settings.include_hidden,
            exclude_names_lower: self
                .settings
                .exclude_patterns
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect(),
        }
    }

    #[inline]
    fn is_selected(&self, id: NodeId) -> bool {
        self.selected_nodes.contains(&id)
    }

    #[inline]
    fn selection_count(&self) -> usize {
        self.selected_nodes.len()
    }

    #[inline]
    fn primary_selected(&self) -> Option<NodeId> {
        self.selection_order
            .last()
            .copied()
            .filter(|id| self.selected_nodes.contains(id))
    }

    fn clear_selection(&mut self) {
        self.selected_nodes.clear();
        self.selection_order.clear();
        self.selection_anchor = None;
        self.selection_focus = None;
        self.marquee = None;
        self.anim.dock_opened_at = None;
        self.anim.select_ring_alpha = 0.0;
    }

    fn select_single(&mut self, id: NodeId) {
        let already_exact = self.selected_nodes.len() == 1 && self.selected_nodes.contains(&id);
        let was_empty = self.selected_nodes.is_empty();
        self.selected_nodes.clear();
        self.selection_order.clear();
        self.selected_nodes.insert(id);
        self.selection_order.push(id);
        self.selection_anchor = Some(id);
        self.selection_focus = Some(id);
        if was_empty || !already_exact {
            self.anim.dock_opened_at = Some(Instant::now());
        }
    }

    fn toggle_select(&mut self, id: NodeId) {
        if self.selected_nodes.remove(&id) {
            self.selection_order.retain(|&x| x != id);
            if self.selection_anchor == Some(id) {
                self.selection_anchor = self.selection_order.last().copied();
            }
            if self.selection_focus == Some(id) {
                self.selection_focus = self.selection_order.last().copied();
            }
            if self.selected_nodes.is_empty() {
                self.anim.dock_opened_at = None;
            }
        } else {
            let was_empty = self.selected_nodes.is_empty();
            self.selected_nodes.insert(id);
            self.selection_order.push(id);
            self.selection_anchor = Some(id);
            self.selection_focus = Some(id);
            if was_empty {
                self.anim.dock_opened_at = Some(Instant::now());
            }
        }
    }

    fn select_range_in_list(&mut self, target: NodeId, additive: bool) {
        let Some(anchor) = self.selection_anchor else {
            self.select_single(target);
            return;
        };
        let Some(range_ids) = range_select_ids(&self.last_visible_list, anchor, target) else {
            self.select_single(target);
            return;
        };
        let was_empty = self.selected_nodes.is_empty();
        if !additive {
            self.selected_nodes.clear();
            self.selection_order.clear();
        }
        for nid in range_ids {
            if self.selected_nodes.insert(nid) {
                self.selection_order.push(nid);
            }
        }
        self.selection_focus = Some(target);
        if was_empty && !self.selected_nodes.is_empty() {
            self.anim.dock_opened_at = Some(Instant::now());
        }
    }

    fn select_treemap_range(&mut self, tree: &FileTree, target: NodeId, additive: bool) {
        let Some(anchor) = self.selection_anchor else {
            self.select_single(target);
            return;
        };
        let anchor_rect = self
            .cached_layout
            .tiles
            .iter()
            .find(|t| t.node_id == anchor && !matches!(t.kind, TileKind::OtherBucket { .. }))
            .map(|t| t.rect);
        let target_rect = self
            .cached_layout
            .tiles
            .iter()
            .find(|t| t.node_id == target && !matches!(t.kind, TileKind::OtherBucket { .. }))
            .map(|t| t.rect);

        let (Some(ar), Some(tr)) = (anchor_rect, target_rect) else {
            self.select_single(target);
            return;
        };

        let union_r = ar.union(tr);
        let mut hits = marquee_hit_nodes(tree, &self.cached_layout, union_r);
        if !hits.contains(&anchor) {
            hits.insert(0, anchor);
        }
        if !hits.contains(&target) {
            hits.push(target);
        }

        let was_empty = self.selected_nodes.is_empty();
        if !additive {
            self.selected_nodes.clear();
            self.selection_order.clear();
        }
        for nid in hits {
            if self.selected_nodes.insert(nid) {
                self.selection_order.push(nid);
            }
        }
        self.selection_focus = Some(target);
        if was_empty && !self.selected_nodes.is_empty() {
            self.anim.dock_opened_at = Some(Instant::now());
        }
    }

    fn select_all_current(&mut self) {
        let Some(ref tree) = self.tree else {
            return;
        };
        let was_empty = self.selected_nodes.is_empty();
        let candidates: Vec<NodeId> =
            if self.show_sidebar && self.sidebar_tab == SidebarTab::TopFiles && !self.last_visible_list.is_empty() {
                self.last_visible_list.clone()
            } else {
                let filter_only =
                    self.parsed_filter.is_active() && self.filter_mode() == FilterMode::FilterOnly;
                let parent = tree.node(self.zoom_root);
                parent
                    .children
                    .iter()
                    .copied()
                    .filter(|&cid| {
                        let cn = tree.node(cid);
                        !filter_only || cn.is_dir || self.parsed_filter.matches_node(tree, cn)
                    })
                    .collect()
            };

        if candidates.is_empty() {
            return;
        }
        self.selected_nodes.clear();
        self.selection_order.clear();
        for nid in candidates {
            if self.selected_nodes.insert(nid) {
                self.selection_order.push(nid);
            }
        }
        self.selection_anchor = self.selection_order.first().copied();
        self.selection_focus = self.selection_order.last().copied();
        if was_empty {
            self.anim.dock_opened_at = Some(Instant::now());
        }
    }

    fn effective_selected_nodes(&self, tree: &FileTree) -> Vec<NodeId> {
        deduplicate_selection(tree, &self.selection_order, &self.selected_nodes)
    }

    fn effective_selected_size(&self, tree: &FileTree) -> u64 {
        self.effective_selected_nodes(tree)
            .into_iter()
            .map(|id| tree.node(id).size)
            .sum()
    }

    fn begin_scan(&mut self, path: PathBuf, ctx: &egui::Context) {
        if let Some(prev) = self.active_scan.take() {
            prev.cancel();
        }
        self.show_home = false;
        self.show_settings = false;
        self.show_display_popover = false;
        self.scanning_path = Some(path.clone());
        self.settings.last_scanned_path = Some(path.to_string_lossy().into_owned());
        self.save_settings_quietly();

        self.scan_stats = ScanStats::default();
        self.tree = None;
        self.tree_revision = self.tree_revision.wrapping_add(1);
        self.zoom_root = NodeId::ROOT;
        self.history_back.clear();
        self.history_forward.clear();
        self.clear_selection();
        self.last_visible_list.clear();
        self.hovered = None;
        self.expanded_dirs.clear();
        self.expanded_dirs.insert(NodeId::ROOT);
        self.cached_layout = TreemapLayout::default();
        self.cached_layout_key = None;
        self.cached_analytics = None;
        self.cached_analytics_key = None;
        self.anim.hover_ring_rect = None;
        self.anim.hover_ring_alpha = 0.0;
        self.anim.select_ring_rect = None;
        self.anim.select_ring_alpha = 0.0;
        self.anim.popover_opened_at = None;
        self.anim.folder_bars_at = Instant::now();
        self.anim.donut_entered_at = Instant::now();

        let opts = self.build_scan_options();
        self.active_scan = Some(scanner::start_scan(path, opts, ctx.clone()));
    }

    fn poll_scan_events(&mut self) {
        let mut finished = false;
        let mut toast_msg: Option<(String, bool)> = None;
        let s = i18n::tr(self.lang());
        let unit = self.unit();

        if let Some(ref handle) = self.active_scan {
            while let Ok(ev) = handle.rx.try_recv() {
                match ev {
                    ScanEvent::Progress { stats } => {
                        self.scan_stats = stats;
                    }
                    ScanEvent::Preview { tree, stats } => {
                        self.scan_stats = stats;
                        self.tree = Some(tree);
                        self.tree_revision = self.tree_revision.wrapping_add(1);
                        self.zoom_root = NodeId::ROOT;
                        self.selected_nodes.clear();
                        self.selection_order.clear();
                        self.selection_anchor = None;
                        self.selection_focus = None;
                        self.marquee = None;
                    }
                    ScanEvent::Finished {
                        tree,
                        stats,
                        cancelled,
                    } => {
                        self.scan_stats = stats.clone();
                        self.tree = Some(tree);
                        self.tree_revision = self.tree_revision.wrapping_add(1);
                        self.zoom_root = NodeId::ROOT;
                        self.history_back.clear();
                        self.history_forward.clear();
                        self.selected_nodes.clear();
                        self.selection_order.clear();
                        self.selection_anchor = None;
                        self.selection_focus = None;
                        self.marquee = None;
                        self.expanded_dirs.clear();
                        self.expanded_dirs.insert(NodeId::ROOT);
                        finished = true;

                        let secs = stats.elapsed_ms as f64 / 1000.0;
                        if cancelled {
                            toast_msg = Some((
                                format!(
                                    "{} · {} {} ({})",
                                    s.toast_scan_stopped,
                                    format_count(stats.files_scanned),
                                    s.files_unit,
                                    format_bytes_unit(stats.bytes_scanned, unit)
                                ),
                                false,
                            ));
                        } else {
                            toast_msg = Some((
                                format!(
                                    "{:.2}{} {} · {}",
                                    secs,
                                    s.secs_unit,
                                    s.toast_scan_done,
                                    format_bytes_unit(stats.bytes_scanned, unit)
                                ),
                                false,
                            ));
                        }
                    }
                }
            }
        }

        if finished {
            self.active_scan = None;
            self.drives = drives::list_drives();
            self.anim.folder_bars_at = Instant::now();
            self.anim.donut_entered_at = Instant::now();
            if self.settings.animations {
                if let Some(cr) = self.anim.last_canvas_rect {
                    self.anim.treemap_morph = Some(TreemapMorph {
                        started_at: Instant::now(),
                        duration: 0.28,
                        src_bounds: anim::scale_rect_around_center(cr, 0.94),
                    });
                }
            }
        }
        if let Some((m, err)) = toast_msg {
            self.set_toast(m, err);
        }
    }

    fn trigger_zoom_morph(&mut self, origin_rect: Option<Rect>, zoom_in: bool) {
        if !self.settings.animations {
            self.anim.treemap_morph = None;
            return;
        }
        let Some(canvas) = self.anim.last_canvas_rect else {
            return;
        };
        let (src_bounds, duration) = if zoom_in {
            let src = origin_rect.unwrap_or_else(|| anim::scale_rect_around_center(canvas, 0.86));
            (src, 0.28)
        } else {
            (anim::scale_rect_around_center(canvas, 1.12), 0.24)
        };
        self.anim.treemap_morph = Some(TreemapMorph {
            started_at: Instant::now(),
            duration,
            src_bounds,
        });
    }

    fn zoom_to(&mut self, target: NodeId) {
        let Some(ref tree) = self.tree else {
            return;
        };
        if target.idx() >= tree.nodes.len() || !tree.node(target).is_dir {
            return;
        }
        if target != self.zoom_root {
            let is_drilling_in = tree.is_descendant_of(target, self.zoom_root);
            let origin_rect = if is_drilling_in {
                self.cached_layout
                    .tiles
                    .iter()
                    .find(|t| t.node_id == target)
                    .map(|t| t.rect)
            } else {
                None
            };
            self.history_back.push(self.zoom_root);
            self.history_forward.clear();
            self.zoom_root = target;
            self.expanded_dirs.insert(target);
            self.hovered = None;
            self.clear_selection();
            self.anim.hover_ring_alpha = 0.0;
            self.anim.folder_bars_at = Instant::now();
            self.anim.donut_entered_at = Instant::now();
            self.trigger_zoom_morph(origin_rect, is_drilling_in);
        }
    }

    fn navigate_up(&mut self) {
        let parent = self
            .tree
            .as_ref()
            .and_then(|t| t.get(self.zoom_root))
            .and_then(|n| n.parent);
        if let Some(p) = parent {
            self.zoom_to(p);
        }
    }

    fn navigate_back(&mut self) {
        if let Some(prev) = self.history_back.pop() {
            let drilling_in = self
                .tree
                .as_ref()
                .filter(|t| prev.idx() < t.nodes.len())
                .map(|t| t.is_descendant_of(prev, self.zoom_root));
            if let Some(drilling_in) = drilling_in {
                self.history_forward.push(self.zoom_root);
                self.zoom_root = prev;
                self.hovered = None;
                self.clear_selection();
                self.anim.folder_bars_at = Instant::now();
                self.anim.donut_entered_at = Instant::now();
                self.trigger_zoom_morph(None, drilling_in);
            }
        }
    }

    fn navigate_forward(&mut self) {
        if let Some(next) = self.history_forward.pop() {
            let drilling_in = self
                .tree
                .as_ref()
                .filter(|t| next.idx() < t.nodes.len())
                .map(|t| t.is_descendant_of(next, self.zoom_root));
            if let Some(drilling_in) = drilling_in {
                self.history_back.push(self.zoom_root);
                self.zoom_root = next;
                self.hovered = None;
                self.clear_selection();
                self.anim.folder_bars_at = Instant::now();
                self.anim.donut_entered_at = Instant::now();
                self.trigger_zoom_morph(None, drilling_in);
            }
        }
    }

    fn execute_actions(&mut self, actions_list: Vec<DeferredAction>, ctx: &egui::Context) {
        let s = i18n::tr(self.lang());
        for act in actions_list {
            match act {
                DeferredAction::ZoomTo(id) => self.zoom_to(id),
                DeferredAction::GoUp => self.navigate_up(),
                DeferredAction::SelectAll => self.select_all_current(),
                DeferredAction::ClearSelection => self.clear_selection(),
                DeferredAction::ElevateAdmin => self.request_admin_relaunch(ctx),
                DeferredAction::OpenExplorer(id) => {
                    if let Some(ref tree) = self.tree {
                        let path = tree.full_path(id);
                        if let Err(e) = actions::open_in_explorer(&path) {
                            self.set_toast(e, true);
                        }
                    }
                }
                DeferredAction::OpenTerminal(id) => {
                    if let Some(ref tree) = self.tree {
                        let path = tree.full_path(id);
                        if let Err(e) =
                            actions::open_terminal_at(&path, self.settings.preferred_terminal)
                        {
                            self.set_toast(e, true);
                        }
                    }
                }
                DeferredAction::CopyPath(id) => {
                    if let Some(ref tree) = self.tree {
                        let path = tree.full_path(id);
                        ctx.copy_text(path.to_string_lossy().into_owned());
                        self.set_toast(s.toast_path_copied, false);
                    }
                }
                DeferredAction::CopySelectedPaths => {
                    if let Some(ref tree) = self.tree {
                        let eff = self.effective_selected_nodes(tree);
                        if eff.len() == 1 {
                            let path = tree.full_path(eff[0]);
                            ctx.copy_text(path.to_string_lossy().into_owned());
                            self.set_toast(s.toast_path_copied, false);
                        } else if eff.len() >= 2 {
                            let joined = eff
                                .iter()
                                .map(|&id| tree.full_path(id).to_string_lossy().into_owned())
                                .collect::<Vec<_>>()
                                .join("\r\n");
                            ctx.copy_text(joined);
                            self.set_toast(
                                format!("{}{}", eff.len(), s.toast_paths_copied_suffix),
                                false,
                            );
                        }
                    }
                }
                DeferredAction::ScanSubfolder(id) => {
                    if let Some(ref tree) = self.tree {
                        let path = tree.full_path(id);
                        let target = if path.is_dir() {
                            path
                        } else {
                            path.parent().map(PathBuf::from).unwrap_or(path)
                        };
                        self.begin_scan(target, ctx);
                    }
                }
                DeferredAction::RequestDelete(id) => {
                    self.queue_delete_nodes(vec![id]);
                }
                DeferredAction::RequestDeleteNodes(ids) => {
                    self.queue_delete_nodes(ids);
                }
                DeferredAction::ToggleCategoryFilter(cat) => {
                    if self.filter_category == Some(cat) {
                        self.filter_category = None;
                    } else {
                        self.filter_category = Some(cat);
                        self.filter_ext = None;
                    }
                    self.rebuild_filter();
                }
                DeferredAction::ToggleExtFilter(ext) => {
                    if self.filter_ext.as_deref() == Some(ext.as_str()) {
                        self.filter_ext = None;
                    } else {
                        self.filter_ext = Some(ext);
                        self.filter_category = None;
                    }
                    self.rebuild_filter();
                }
            }
        }
    }

    fn request_admin_relaunch(&mut self, ctx: &egui::Context) {
        if self.priv_status.is_admin {
            return;
        }
        let s = i18n::tr(self.lang());
        let cur_path = self
            .tree
            .as_ref()
            .map(|t| t.root_path.clone())
            .or_else(|| self.scanning_path.clone());
        match privilege::relaunch_as_admin(cur_path.as_deref()) {
            Ok(()) => {
                if let Some(prev) = self.active_scan.take() {
                    prev.cancel();
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(_) => {
                self.set_toast(s.admin_uac_cancelled, true);
            }
        }
    }

    fn queue_delete_nodes(&mut self, raw_ids: Vec<NodeId>) {
        let s = i18n::tr(self.lang());
        if self.active_scan.is_some() {
            self.set_toast(s.toast_no_delete_scanning, true);
            return;
        }
        let Some(ref tree) = self.tree else {
            return;
        };
        let mut had_root = false;
        let mut unique_set = HashSet::new();
        let mut unique_order = Vec::new();
        for id in raw_ids {
            if id == NodeId::ROOT {
                had_root = true;
                continue;
            }
            if id.idx() < tree.nodes.len() && unique_set.insert(id) {
                unique_order.push(id);
            }
        }
        let eff = deduplicate_selection(tree, &unique_order, &unique_set);
        if eff.is_empty() {
            if had_root {
                self.set_toast(s.toast_no_delete_root, true);
            }
            return;
        }
        let mut items = Vec::with_capacity(eff.len());
        let mut total_size = 0u64;
        for id in eff {
            let node = tree.node(id);
            let path = tree.full_path(id);
            total_size = total_size.saturating_add(node.size);
            items.push((id, path, node.is_dir));
        }
        let del = PendingDelete { items, total_size };
        if self.settings.confirm_before_delete {
            self.pending_delete = Some(del);
            self.anim.modal_opened_at = Some(Instant::now());
        } else {
            self.perform_confirmed_delete(del);
        }
    }

    fn perform_confirmed_delete(&mut self, del: PendingDelete) {
        let s = i18n::tr(self.lang());
        let paths: Vec<PathBuf> = del.items.iter().map(|(_, p, _)| p.clone()).collect();
        match actions::move_many_to_recycle_bin(&paths) {
            Ok(()) => {
                let count = del.items.len();
                if let Some(ref mut arc_tree) = self.tree {
                    let tree = Arc::make_mut(arc_tree);
                    for (nid, _, _) in &del.items {
                        if nid.idx() < tree.nodes.len() {
                            if tree.is_descendant_of(self.zoom_root, *nid) {
                                self.zoom_root =
                                    tree.node(*nid).parent.unwrap_or(NodeId::ROOT);
                            }
                            tree.remove_node(*nid);
                        }
                    }
                    self.tree_revision = self.tree_revision.wrapping_add(1);
                }
                self.clear_selection();
                self.hovered = None;
                self.drives = drives::list_drives();
                let msg = if count == 1 {
                    format!(
                        "{} · {} {}",
                        s.toast_trashed,
                        self.fmt_bytes(del.total_size),
                        s.modal_reclaim_suffix
                    )
                } else {
                    format!(
                        "{} ({}) · {} {}",
                        s.toast_trashed,
                        count,
                        self.fmt_bytes(del.total_size),
                        s.modal_reclaim_suffix
                    )
                };
                self.set_toast(msg, false);
            }
            Err(e) => self.set_toast(e, true),
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, deferred: &mut Vec<DeferredAction>) {
        if self.pending_delete.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pending_delete = None;
            }
            return;
        }

        // Ctrl + , works globally to toggle Settings
        let (toggle_settings, focus_search) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && i.key_pressed(egui::Key::Comma),
                cmd && i.key_pressed(egui::Key::F),
            )
        });
        if toggle_settings {
            self.show_settings = !self.show_settings;
            self.show_display_popover = false;
            return;
        }
        if focus_search && !self.show_home && !self.show_settings {
            self.focus_search_next = true;
            return;
        }

        if ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(Id::new("spotlight_search_input")));
            }
            return;
        }

        let (
            go_back,
            go_fwd,
            go_up,
            refresh,
            clear_esc,
            select_all,
            copy_sel,
            delete_key,
            enter_key,
            arrow_down,
            arrow_up,
            arrow_left,
            arrow_right,
            shift_held,
        ) = ctx.input(|i| {
            let alt = i.modifiers.alt;
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            let back = (alt && i.key_pressed(egui::Key::ArrowLeft))
                || i.pointer.button_clicked(egui::PointerButton::Extra1);
            let fwd = (alt && i.key_pressed(egui::Key::ArrowRight))
                || i.pointer.button_clicked(egui::PointerButton::Extra2);
            let up = i.key_pressed(egui::Key::Backspace)
                || (alt && i.key_pressed(egui::Key::ArrowUp));
            let f5 = i.key_pressed(egui::Key::F5);
            let esc = i.key_pressed(egui::Key::Escape);
            let sel_all = cmd && i.key_pressed(egui::Key::A);
            let copy = cmd && i.key_pressed(egui::Key::C);
            let del = i.key_pressed(egui::Key::Delete);
            let enter = i.key_pressed(egui::Key::Enter);
            let down = !alt && !cmd && i.key_pressed(egui::Key::ArrowDown);
            let up_k = !alt && !cmd && i.key_pressed(egui::Key::ArrowUp);
            let left = !alt && !cmd && i.key_pressed(egui::Key::ArrowLeft);
            let right = !alt && !cmd && i.key_pressed(egui::Key::ArrowRight);
            (
                back, fwd, up, f5, esc, sel_all, copy, del, enter, down, up_k, left, right, shift,
            )
        });

        if clear_esc {
            if self.marquee.is_some() {
                self.marquee = None;
            } else if self.show_settings {
                self.show_settings = false;
            } else if self.show_display_popover {
                self.show_display_popover = false;
            } else if self.parsed_filter.is_active() {
                self.filter_query.clear();
                self.filter_category = None;
                self.filter_ext = None;
                self.rebuild_filter();
            } else {
                self.clear_selection();
            }
            return;
        }

        if self.show_settings {
            return;
        }

        if go_back {
            self.navigate_back();
            return;
        }
        if go_fwd {
            self.navigate_forward();
            return;
        }
        if self.show_home {
            return;
        }

        if go_up {
            self.navigate_up();
        } else if refresh {
            if let Some(path) = self
                .tree
                .as_ref()
                .map(|t| t.root_path.clone())
                .or_else(|| self.scanning_path.clone())
            {
                self.begin_scan(path, ctx);
            }
        } else if select_all {
            deferred.push(DeferredAction::SelectAll);
        } else if copy_sel && !self.selected_nodes.is_empty() {
            deferred.push(DeferredAction::CopySelectedPaths);
        } else if delete_key && !self.selected_nodes.is_empty() {
            if let Some(ref tree) = self.tree {
                let eff = self.effective_selected_nodes(tree);
                if !eff.is_empty() {
                    deferred.push(DeferredAction::RequestDeleteNodes(eff));
                }
            }
        } else if enter_key {
            if let Some(ref tree) = self.tree {
                let eff = self.effective_selected_nodes(tree);
                if eff.len() == 1 {
                    let nid = eff[0];
                    if tree.node(nid).is_dir {
                        deferred.push(DeferredAction::ZoomTo(nid));
                    } else {
                        deferred.push(DeferredAction::OpenExplorer(nid));
                    }
                }
            }
        } else if (arrow_down || arrow_up) && !self.last_visible_list.is_empty() {
            let len = self.last_visible_list.len();
            let cur_id = self.selection_focus.or_else(|| self.primary_selected());
            let next_idx = match cur_id.and_then(|cid| {
                self.last_visible_list.iter().position(|&x| x == cid)
            }) {
                Some(idx) => {
                    if arrow_down {
                        (idx + 1).min(len - 1)
                    } else {
                        idx.saturating_sub(1)
                    }
                }
                None => {
                    if arrow_down {
                        0
                    } else {
                        len - 1
                    }
                }
            };
            let target = self.last_visible_list[next_idx];
            if shift_held {
                self.select_range_in_list(target, false);
            } else {
                self.select_single(target);
            }
        } else if (arrow_right || arrow_left) && self.sidebar_tab == SidebarTab::Folders {
            if let (Some(ref tree), Some(nid)) = (&self.tree, self.primary_selected()) {
                let node = tree.node(nid);
                if arrow_right {
                    if node.is_dir && !node.children.is_empty() {
                        self.expanded_dirs.insert(nid);
                    }
                } else if node.is_dir && self.expanded_dirs.contains(&nid) {
                    self.expanded_dirs.remove(&nid);
                } else if let Some(pid) = node.parent {
                    if pid != self.zoom_root && self.last_visible_list.contains(&pid) {
                        self.select_single(pid);
                    }
                }
            }
        }
    }

    fn ensure_analytics_cached(&mut self) {
        let Some(ref tree) = self.tree else {
            self.cached_analytics = None;
            self.cached_analytics_key = None;
            return;
        };
        let key = (self.tree_revision, self.zoom_root);
        if self.cached_analytics_key != Some(key) {
            self.cached_analytics = Some(tree.compute_analytics(self.zoom_root));
            self.cached_analytics_key = Some(key);
        }
    }
}

impl eframe::App for SpaceVisualizerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scan_events();
        let mut deferred = Vec::<DeferredAction>::new();
        self.handle_shortcuts(ctx, &mut deferred);

        // Handle OS folder/file Drag-and-Drop onto window
        let dropped_target = ctx.input(|i| {
            i.raw.dropped_files.iter().find_map(|f| {
                f.path.as_ref().filter(|p| p.exists()).map(|p| {
                    if p.is_dir() {
                        p.clone()
                    } else {
                        p.parent().map(PathBuf::from).unwrap_or_else(|| p.clone())
                    }
                })
            })
        });
        if let Some(target) = dropped_target {
            self.begin_scan(target, ctx);
        }
        let is_dragging_files_over = ctx.input(|i| !i.raw.hovered_files.is_empty());

        if self.active_scan.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if let Some((_, _, t0)) = self.toast {
            if t0.elapsed() > Duration::from_secs(3) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        let pal = self.palette();

        // 1. Single Sleek Unified Top Bar (50px)
        self.render_header(ctx, &pal, &mut deferred);

        if self.show_settings {
            let prev_lang = self.settings.language;
            let outcome = settings_ui::render_settings_page(
                ctx,
                &mut self.settings,
                &mut self.settings_section,
                &mut self.exclude_input,
                self.priv_status,
                &pal,
            );
            if outcome.elevate_requested {
                deferred.push(DeferredAction::ElevateAdmin);
            }
            if outcome.reset_requested {
                let keep_last = self.settings.last_scanned_path.clone();
                self.settings = AppSettings::default();
                self.settings.last_scanned_path = keep_last;
                theme::configure_cjk_fonts(ctx, self.settings.language);
                theme::apply_theme(ctx, self.settings.dark_mode);
                self.show_sidebar = self.settings.show_sidebar_default;
                self.cached_layout_key = None;
                self.save_settings_quietly();
                let s = i18n::tr(self.lang());
                self.set_toast(s.toast_settings_reset, false);
            } else {
                if self.settings.language != prev_lang {
                    theme::configure_cjk_fonts(ctx, self.settings.language);
                }
                if outcome.theme_changed {
                    theme::apply_theme(ctx, self.settings.dark_mode);
                }
                if outcome.layout_invalidated {
                    self.cached_layout_key = None;
                }
                if outcome.sidebar_default_changed {
                    self.show_sidebar = self.settings.show_sidebar_default;
                }
                if outcome.changed {
                    self.save_settings_quietly();
                }
            }
            if outcome.close_settings {
                self.show_settings = false;
            }
        } else if self.show_home {
            self.render_home(ctx, &pal);
        } else {
            self.render_footer(ctx, &pal, &mut deferred);

            if self.show_sidebar {
                if self.sidebar_tab != SidebarTab::Folders {
                    self.ensure_analytics_cached();
                }
                egui::SidePanel::left("unified_rail")
                    .resizable(true)
                    .default_width(308.0)
                    .min_width(245.0)
                    .max_width(480.0)
                    .frame(
                        Frame::NONE
                            .fill(pal.bg_surface)
                            .inner_margin(Margin::symmetric(14, 14)),
                    )
                    .show(ctx, |ui| {
                        let r = ui.max_rect();
                        ui.painter().line_segment(
                            [
                                Pos2::new(r.max.x + 14.0, r.min.y - 14.0),
                                Pos2::new(r.max.x + 14.0, r.max.y + 14.0),
                            ],
                            Stroke::new(1.0_f32, pal.border_hairline),
                        );
                        self.render_sidebar_rail(ui, &pal, &mut deferred);
                    });
            }

            egui::CentralPanel::default()
                .frame(Frame::NONE.fill(pal.bg_void).inner_margin(Margin::same(10)))
                .show(ctx, |ui| {
                    self.render_treemap_canvas(ui, &pal, &mut deferred);
                });

            if self.show_display_popover {
                self.render_display_popover(ctx, &pal);
            }
        }

        if is_dragging_files_over {
            self.render_drop_overlay(ctx, &pal);
        }

        self.render_delete_modal(ctx, &pal);
        self.render_toast(ctx, &pal);

        if !deferred.is_empty() {
            self.execute_actions(deferred, ctx);
        }

        #[cfg(debug_assertions)]
        self.handle_debug_capture(ctx);
    }
}

impl SpaceVisualizerApp {
    /// Single 50px sleek header bar
    fn render_header(
        &mut self,
        ctx: &egui::Context,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let s = i18n::tr(self.lang());

        egui::TopBottomPanel::top("sleek_header")
            .exact_height(50.0)
            .frame(
                Frame::NONE
                    .fill(pal.bg_surface)
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                let full_r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(full_r.min.x - 16.0, full_r.max.y + 8.0),
                        Pos2::new(full_r.max.x + 16.0, full_r.max.y + 8.0),
                    ],
                    Stroke::new(1.0_f32, pal.border_hairline),
                );

                let mut filter_changed = false;

                ui.horizontal_centered(|ui| {
                    // Brand Logo Mark + Wordmark (click -> Home Dashboard)
                    let logo_resp = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (icon_r, r1) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            paint_brand_mark(ui.painter(), icon_r, pal);
                            let r2 = ui.add(
                                egui::Label::new(
                                    RichText::new("SpaceVisualizer")
                                        .strong()
                                        .size(14.5)
                                        .color(pal.text_primary),
                                )
                                .sense(Sense::click()),
                            );
                            r1.union(r2)
                        })
                        .inner;
                    if logo_resp.on_hover_text(s.home_tooltip).clicked() {
                        self.show_home = true;
                        self.show_settings = false;
                        self.show_display_popover = false;
                        self.drives = drives::list_drives();
                        self.anim.home_entered_at = Instant::now();
                    }

                    // On Home or Settings screen: minimal right controls (Theme + Settings Gear)
                    if self.show_home || self.show_settings {
                        if self.show_settings {
                            ui.add_space(6.0);
                            paint_v_divider(ui, pal);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(s.settings_title)
                                    .size(13.0)
                                    .color(pal.text_secondary),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if gear_icon_button(ui, self.show_settings, pal)
                                .on_hover_text(s.settings_tip)
                                .clicked()
                            {
                                self.show_settings = !self.show_settings;
                                self.show_display_popover = false;
                            }
                            let theme_tip = if self.settings.dark_mode {
                                s.light_label
                            } else {
                                s.dark_label
                            };
                            if theme_icon_button(ui, self.settings.dark_mode, pal)
                                .on_hover_text(theme_tip)
                                .clicked()
                            {
                                self.settings.dark_mode = !self.settings.dark_mode;
                                theme::apply_theme(ctx, self.settings.dark_mode);
                                self.save_settings_quietly();
                            }
                            let admin_tip = if self.priv_status.is_admin {
                                s.admin_tip_active
                            } else {
                                s.admin_tip_elevate
                            };
                            if admin_shield_button(
                                ui,
                                self.priv_status.is_admin,
                                s.admin_badge,
                                pal,
                            )
                            .on_hover_text(admin_tip)
                            .clicked()
                                && !self.priv_status.is_admin
                            {
                                deferred.push(DeferredAction::ElevateAdmin);
                            }
                        });
                        return;
                    }

                    // Analyzer View Header
                    ui.add_space(6.0);
                    paint_v_divider(ui, pal);
                    ui.add_space(4.0);

                    let back_ok = !self.history_back.is_empty();
                    let fwd_ok = !self.history_forward.is_empty();
                    let up_ok = self
                        .tree
                        .as_ref()
                        .and_then(|t| t.get(self.zoom_root))
                        .and_then(|n| n.parent)
                        .is_some();

                    if icon_ghost_btn(ui, "←", back_ok, pal)
                        .on_hover_text(s.nav_back_tip)
                        .clicked()
                    {
                        self.navigate_back();
                    }
                    if icon_ghost_btn(ui, "→", fwd_ok, pal)
                        .on_hover_text(s.nav_fwd_tip)
                        .clicked()
                    {
                        self.navigate_forward();
                    }
                    if icon_ghost_btn(ui, "↑", up_ok, pal)
                        .on_hover_text(s.nav_up_tip)
                        .clicked()
                    {
                        deferred.push(DeferredAction::GoUp);
                    }

                    ui.add_space(4.0);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;

                        // Primary CTA: Stop or + Open
                        if let Some(ref handle) = self.active_scan {
                            let stop = egui::Button::new(
                                RichText::new(s.stop).strong().size(12.5).color(Color32::WHITE),
                            )
                            .fill(pal.danger)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::new(66.0, 28.0));
                            if ui.add(stop).clicked() {
                                handle.cancel();
                            }
                        } else {
                            let open = egui::Button::new(
                                RichText::new(s.open_btn)
                                    .strong()
                                    .size(12.5)
                                    .color(Color32::WHITE),
                            )
                            .fill(pal.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::new(70.0, 28.0));
                            if ui.add(open).on_hover_text(s.open_btn_tip).clicked() {
                                let init = self
                                    .tree
                                    .as_ref()
                                    .map(|t| t.root_path.as_path())
                                    .or(self.scanning_path.as_deref());
                                if let Some(picked) =
                                    actions::pick_folder_dialog(init, s.pick_folder_btn)
                                {
                                    self.begin_scan(picked, ctx);
                                }
                            }
                        }

                        // Settings Gear Icon Button
                        if gear_icon_button(ui, self.show_settings, pal)
                            .on_hover_text(s.settings_tip)
                            .clicked()
                        {
                            self.show_settings = true;
                            self.show_display_popover = false;
                        }

                        // Admin Shield Status / 1-Click Elevate Button
                        let admin_tip = if self.priv_status.is_admin {
                            s.admin_tip_active
                        } else {
                            s.admin_tip_elevate
                        };
                        if admin_shield_button(
                            ui,
                            self.priv_status.is_admin,
                            s.admin_badge,
                            pal,
                        )
                        .on_hover_text(admin_tip)
                        .clicked()
                            && !self.priv_status.is_admin
                        {
                            deferred.push(DeferredAction::ElevateAdmin);
                        }

                        // Sleek Display Options Popover Trigger
                        if display_options_button(ui, s.view_btn, self.show_display_popover, pal)
                            .on_hover_text(s.view_btn_tip)
                            .clicked()
                        {
                            self.show_display_popover = !self.show_display_popover;
                            if self.show_display_popover {
                                self.anim.popover_opened_at = Some(Instant::now());
                            }
                        }

                        // Sidebar Toggle Button
                        if sidebar_toggle_button(ui, self.show_sidebar, pal)
                            .on_hover_text(s.sidebar_tip)
                            .clicked()
                        {
                            self.show_sidebar = !self.show_sidebar;
                        }

                        // Spotlight Search Pill
                        Frame::NONE
                            .fill(pal.bg_pill_track)
                            .corner_radius(CornerRadius::same(16))
                            .stroke(Stroke::new(
                                1.0_f32,
                                if self.parsed_filter.is_active() {
                                    pal.accent
                                } else {
                                    pal.border_hairline
                                },
                            ))
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if self.parsed_filter.is_active() {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("×")
                                                        .strong()
                                                        .size(13.0)
                                                        .color(pal.text_secondary),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text(s.clear_filter_tip)
                                            .clicked()
                                        {
                                            self.filter_query.clear();
                                            self.filter_category = None;
                                            self.filter_ext = None;
                                            filter_changed = true;
                                        }
                                    }
                                    let search_id = Id::new("spotlight_search_input");
                                    let te = egui::TextEdit::singleline(&mut self.filter_query)
                                        .id(search_id)
                                        .frame(false)
                                        .desired_width(168.0)
                                        .font(FontId::proportional(12.2))
                                        .hint_text(
                                            RichText::new(s.search_hint).color(pal.text_muted),
                                        );
                                    let te_resp = ui.add(te);
                                    if self.focus_search_next {
                                        self.focus_search_next = false;
                                        te_resp.request_focus();
                                    }
                                    if te_resp.changed() {
                                        filter_changed = true;
                                    }
                                    let (sr, _) =
                                        ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                    paint_search_icon(ui.painter(), sr.center(), pal.text_muted);
                                });
                            });

                        // Active Filter Chip
                        if let Some(cat) = self.filter_category {
                            let c = pal.category_color(cat);
                            let chip = egui::Button::new(
                                RichText::new(format!(
                                    "{} ×",
                                    i18n::category_label(cat, self.lang())
                                ))
                                .size(11.2)
                                .strong()
                                .color(theme::text_color_on(c)),
                            )
                            .fill(c)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12));
                            if ui.add(chip).clicked() {
                                self.filter_category = None;
                                filter_changed = true;
                            }
                        } else if let Some(ref ext) = self.filter_ext.clone() {
                            let lbl = if ext.is_empty() {
                                format!("{} ×", s.no_ext)
                            } else {
                                format!(".{ext} ×")
                            };
                            let chip = egui::Button::new(
                                RichText::new(lbl).size(11.2).strong().color(Color32::WHITE),
                            )
                            .fill(pal.accent_2)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12));
                            if ui.add(chip).clicked() {
                                self.filter_ext = None;
                                filter_changed = true;
                            }
                        }

                        // Clean Inline Breadcrumbs
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if let Some(ref tree) = self.tree {
                                let crumbs = tree.breadcrumbs(self.zoom_root);
                                let total = crumbs.len();
                                ScrollArea::horizontal()
                                    .id_salt("minimal_breadcrumbs")
                                    .scroll_bar_visibility(
                                        egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                    )
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            for (idx, cid) in crumbs.into_iter().enumerate() {
                                                if idx > 0 {
                                                    ui.label(
                                                        RichText::new("/")
                                                            .size(12.5)
                                                            .color(pal.text_muted),
                                                    );
                                                }
                                                let node = tree.node(cid);
                                                let is_last = idx + 1 == total;
                                                let rt = if is_last {
                                                    RichText::new(node.name.as_ref())
                                                        .strong()
                                                        .size(13.2)
                                                        .color(pal.text_primary)
                                                } else {
                                                    RichText::new(node.name.as_ref())
                                                        .size(12.8)
                                                        .color(pal.text_secondary)
                                                };
                                                if ui.add(egui::Button::new(rt).frame(false)).clicked()
                                                {
                                                    deferred.push(DeferredAction::ZoomTo(cid));
                                                }
                                            }
                                        });
                                    });
                            } else if let Some(ref p) = self.scanning_path {
                                ui.label(
                                    RichText::new(p.to_string_lossy())
                                        .size(12.5)
                                        .color(pal.text_secondary),
                                );
                            }
                        });
                    });
                });

                if filter_changed {
                    self.rebuild_filter();
                }
            });
    }

    /// Floating Glass Quick Display Popover
    fn render_display_popover(&mut self, ctx: &egui::Context, pal: &Palette) {
        let s = i18n::tr(self.lang());
        let mut close_it = false;
        let mut do_rescan = false;
        let mut open_full_settings = false;
        let mut changed = false;

        let pop_t = if self.settings.animations {
            let elapsed = self
                .anim
                .popover_opened_at
                .map_or(1.0, |t0| t0.elapsed().as_secs_f32() / 0.16);
            if elapsed < 1.0 {
                ctx.request_repaint();
            }
            anim::ease_out_cubic(elapsed)
        } else {
            1.0
        };
        let drop_y = anim::lerp(46.0, 56.0, pop_t);

        egui::Area::new(egui::Id::new("display_options_popover"))
            .anchor(Align2::RIGHT_TOP, Vec2::new(-16.0, drop_y))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.multiply_opacity(pop_t);
                Frame::NONE
                    .fill(pal.bg_elevated)
                    .corner_radius(CornerRadius::same(14))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(Margin::same(14))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(
                            0,
                            0,
                            0,
                            if pal.dark { 150 } else { 36 },
                        ),
                    })
                    .show(ui, |ui| {
                        ui.set_width(256.0);

                        // Color Palette
                        ui.label(RichText::new(s.color_palette).size(11.5).color(pal.text_muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if segmented_chip(
                                ui,
                                s.palette_aurora,
                                self.color_mode() == ColorMode::VividFolders,
                                122.0,
                                pal,
                            )
                            .clicked()
                            {
                                self.settings.color_mode = ColorMode::VividFolders.into();
                                changed = true;
                            }
                            if segmented_chip(
                                ui,
                                s.palette_category,
                                self.color_mode() == ColorMode::ByCategory,
                                122.0,
                                pal,
                            )
                            .clicked()
                            {
                                self.settings.color_mode = ColorMode::ByCategory.into();
                                changed = true;
                            }
                        });

                        ui.add_space(10.0);

                        // Nesting Depth
                        ui.label(RichText::new(s.treemap_depth).size(11.5).color(pal.text_muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            for (val, lbl) in [(0u8, s.auto_label), (1, "1"), (2, "2"), (3, "3"), (4, "4")] {
                                if segmented_chip(ui, lbl, self.settings.max_depth == val, 44.0, pal)
                                    .clicked()
                                {
                                    self.settings.max_depth = val;
                                    changed = true;
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // Filter Behavior
                        ui.label(RichText::new(s.filter_behavior).size(11.5).color(pal.text_muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if segmented_chip(
                                ui,
                                s.filter_highlight,
                                self.filter_mode() == FilterMode::Highlight,
                                122.0,
                                pal,
                            )
                            .clicked()
                            {
                                self.settings.filter_mode = FilterMode::Highlight.into();
                                changed = true;
                            }
                            if segmented_chip(
                                ui,
                                s.filter_only,
                                self.filter_mode() == FilterMode::FilterOnly,
                                122.0,
                                pal,
                            )
                            .clicked()
                            {
                                self.settings.filter_mode = FilterMode::FilterOnly.into();
                                changed = true;
                            }
                        });

                        ui.add_space(10.0);

                        // Theme
                        ui.label(RichText::new(s.theme_label).size(11.5).color(pal.text_muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if segmented_chip(ui, s.dark_label, self.settings.dark_mode, 122.0, pal)
                                .clicked()
                                && !self.settings.dark_mode
                            {
                                self.settings.dark_mode = true;
                                theme::apply_theme(ctx, true);
                                changed = true;
                            }
                            if segmented_chip(
                                ui,
                                s.light_label,
                                !self.settings.dark_mode,
                                122.0,
                                pal,
                            )
                            .clicked()
                                && self.settings.dark_mode
                            {
                                self.settings.dark_mode = false;
                                theme::apply_theme(ctx, false);
                                changed = true;
                            }
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);

                        if icon_label_button(ui, s.rescan_folder, 252.0, pal, |p, c, col| {
                            paint_refresh_icon(p, c, col);
                        })
                        .clicked()
                        {
                            do_rescan = true;
                            close_it = true;
                        }

                        ui.add_space(4.0);

                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(s.open_all_settings)
                                            .size(12.0)
                                            .color(pal.accent),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                open_full_settings = true;
                                close_it = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(s.close)
                                                .size(12.0)
                                                .color(pal.text_muted),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    close_it = true;
                                }
                            });
                        });
                    });
            });

        if changed {
            self.save_settings_quietly();
        }
        if do_rescan {
            if let Some(p) = self
                .tree
                .as_ref()
                .map(|t| t.root_path.clone())
                .or_else(|| self.scanning_path.clone())
            {
                self.begin_scan(p, ctx);
            }
        }
        if open_full_settings {
            self.show_settings = true;
        }
        if close_it {
            self.show_display_popover = false;
        }
    }

    /// Data-First Visual Storage Dashboard (zero marketing prose)
    fn render_home(&mut self, ctx: &egui::Context, pal: &Palette) {
        let mut scan_target: Option<PathBuf> = None;
        let lang = self.lang();
        let unit = self.unit();
        let s = i18n::tr(lang);

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(pal.bg_void))
            .show(ctx, |ui| {
                if pal.dark {
                    let sr = ui.max_rect();
                    let p = ui.painter();
                    let (dx1, dy1, dx2, dy2) = if self.settings.animations {
                        let t = ctx.input(|i| i.time) as f32;
                        ctx.request_repaint_after(Duration::from_millis(33));
                        (
                            (t * 0.42).sin() * 32.0,
                            (t * 0.31).cos() * 18.0,
                            (t * 0.36).cos() * 28.0,
                            (t * 0.48).sin() * 20.0,
                        )
                    } else {
                        (0.0, 0.0, 0.0, 0.0)
                    };
                    theme::paint_ambient_glow(
                        p,
                        Pos2::new(sr.center().x - 240.0 + dx1, sr.min.y + 70.0 + dy1),
                        420.0,
                        235.0,
                        theme::with_alpha(pal.accent, 21),
                    );
                    theme::paint_ambient_glow(
                        p,
                        Pos2::new(sr.center().x + 260.0 + dx2, sr.min.y + 100.0 + dy2),
                        400.0,
                        245.0,
                        theme::with_alpha(pal.accent_2, 19),
                    );
                }

                ScrollArea::vertical().show(ui, |ui| {
                    let avail_w = ui.available_width();
                    let content_w = avail_w.min(900.0).max(580.0);
                    let side_pad = ((avail_w - content_w) * 0.5).max(20.0);

                    let drives_snap = self.drives.clone();
                    let home_elapsed = self.anim.home_entered_at.elapsed().as_secs_f32();
                    let anim_on = self.settings.animations;
                    let mut any_animating = false;

                    let bar_progress = if anim_on {
                        let raw = (home_elapsed / 0.62).clamp(0.0, 1.0);
                        if raw < 1.0 {
                            any_animating = true;
                        }
                        anim::ease_out_expo(raw)
                    } else {
                        1.0
                    };

                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.vertical(|ui| {
                            ui.set_width(content_w);

                            // 1. Visual Aggregate Multi-Drive Storage Telemetry Card
                            if !drives_snap.is_empty() {
                                let (clicked_seg, refresh_clicked) = render_storage_overview_card(
                                    ui,
                                    &drives_snap,
                                    content_w,
                                    pal,
                                    lang,
                                    unit,
                                    bar_progress,
                                );
                                if let Some(path) = clicked_seg {
                                    scan_target = Some(path);
                                }
                                if refresh_clicked {
                                    self.drives = drives::list_drives();
                                    self.anim.home_entered_at = Instant::now();
                                }
                                ui.add_space(16.0);
                            }

                            // 2. Minimal Tactile Path & Folder Command Bar
                            Frame::NONE
                                .fill(pal.bg_card)
                                .corner_radius(CornerRadius::same(13))
                                .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(content_w - 26.0, 32.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 10.0;
                                            let (sr, _) = ui.allocate_exact_size(
                                                Vec2::splat(16.0),
                                                Sense::hover(),
                                            );
                                            paint_search_icon(
                                                ui.painter(),
                                                sr.center(),
                                                pal.text_muted,
                                            );

                                            let input_w = (content_w - 236.0).max(200.0);
                                            let te = egui::TextEdit::singleline(&mut self.path_input)
                                                .frame(false)
                                                .desired_width(input_w)
                                                .font(FontId::monospace(13.0))
                                                .hint_text(
                                                    RichText::new(s.path_input_hint)
                                                        .color(pal.text_muted),
                                                );
                                            let resp = ui.add(te);
                                            let enter_pressed = resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                                            let go_clicked = ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(s.scan_btn)
                                                            .size(12.4)
                                                            .color(pal.text_primary),
                                                    )
                                                    .fill(pal.bg_card_hover)
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        pal.border_hairline,
                                                    ))
                                                    .corner_radius(CornerRadius::same(9))
                                                    .min_size(Vec2::new(62.0, 32.0)),
                                                )
                                                .clicked();

                                            if enter_pressed || go_clicked {
                                                let trimmed =
                                                    self.path_input.trim().trim_matches('"');
                                                if !trimmed.is_empty() {
                                                    let pb = PathBuf::from(trimmed);
                                                    if pb.exists() {
                                                        scan_target = Some(pb);
                                                    } else {
                                                        self.set_toast(
                                                            format!(
                                                                "{}: {trimmed}",
                                                                s.path_not_found
                                                            ),
                                                            true,
                                                        );
                                                    }
                                                }
                                            }

                                            if folder_cta_button(ui, s.pick_folder_btn, pal)
                                                .clicked()
                                            {
                                                if let Some(p) = actions::pick_folder_dialog(
                                                    None,
                                                    s.pick_folder_btn,
                                                ) {
                                                    scan_target = Some(p);
                                                }
                                            }
                                        },
                                    );
                                });

                            ui.add_space(22.0);

                            // 3. 2-Column Tactile Drive Cards with Staggered Animated Donut Gauges
                            let gap = 14.0;
                            let card_w = (content_w - gap) * 0.5;

                            for (row_idx, pair) in drives_snap.chunks(2).enumerate() {
                                ui.horizontal(|ui| {
                                    for (j, drv) in pair.iter().enumerate() {
                                        if j > 0 {
                                            ui.add_space(gap);
                                        }
                                        let card_idx = row_idx * 2 + j;
                                        let ring_progress = if anim_on {
                                            let delay = card_idx as f32 * 0.06;
                                            let raw = ((home_elapsed - delay) / 0.68).clamp(0.0, 1.0);
                                            if raw < 1.0 {
                                                any_animating = true;
                                            }
                                            anim::ease_out_expo(raw)
                                        } else {
                                            1.0
                                        };
                                        if render_donut_drive_card(
                                            ui,
                                            drv,
                                            card_idx,
                                            card_w,
                                            pal,
                                            lang,
                                            unit,
                                            ring_progress,
                                            anim_on,
                                        ) {
                                            scan_target = Some(drv.root.clone());
                                        }
                                    }
                                });
                                ui.add_space(gap);
                            }
                            if any_animating {
                                ctx.request_repaint();
                            }

                            ui.add_space(10.0);

                            // 4. Icon-Led Quick Access Dock + Visual Drop Cue
                            if !self.quick_folders.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                    for (kind, path) in &self.quick_folders {
                                        let label = i18n::quick_folder_label(*kind, lang);
                                        if quick_folder_pill(ui, *kind, label, pal)
                                            .on_hover_text(path.to_string_lossy())
                                            .clicked()
                                        {
                                            scan_target = Some(path.clone());
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        paint_drop_cue_badge(ui, s.drop_hint_short, pal);
                                    });
                                });
                            }

                            ui.add_space(28.0);
                        });
                    });
                });
            });

        if let Some(target) = scan_target {
            self.begin_scan(target, ctx);
        }
    }

    /// Unified Left Sidebar Rail
    fn render_sidebar_rail(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let s = i18n::tr(self.lang());

        let Some(tree) = self.tree.clone() else {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.label(RichText::new(s.scanning_short).color(pal.text_muted));
                });
            });
            return;
        };

        let znode = tree.node(self.zoom_root);

        ui.label(
            RichText::new(truncate_chars(&znode.name, 26))
                .size(13.5)
                .color(pal.text_secondary),
        );
        ui.add_space(1.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.fmt_bytes(znode.size))
                    .size(25.0)
                    .strong()
                    .color(pal.text_primary),
            );
            if self.zoom_root != NodeId::ROOT {
                let root_sz = tree.node(NodeId::ROOT).size.max(1);
                let pct = (znode.size as f64 / root_sz as f64) * 100.0;
                ui.add_space(4.0);
                Frame::NONE
                    .fill(pal.accent_soft)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{pct:.1}%"))
                                .size(11.0)
                                .strong()
                                .color(pal.accent),
                        );
                    });
            }
        });
        ui.label(
            RichText::new(format!(
                "{} {} · {} {} · {:.2}{}",
                format_count(znode.file_count),
                s.files_unit,
                format_count(znode.dir_count),
                s.folders_unit,
                tree.scan_duration_ms as f64 / 1000.0,
                s.secs_unit
            ))
            .size(11.5)
            .color(pal.text_muted),
        );

        ui.add_space(12.0);

        // Sleek Recessed 3-Tab Switcher with Smooth Gliding Pill Indicator!
        let rail_w = ui.available_width();
        let tab_h = 26.0;
        let tab_gap = 3.0;
        let tabs = [
            (SidebarTab::Folders, s.tab_folders),
            (SidebarTab::Categories, s.tab_types),
            (SidebarTab::TopFiles, s.tab_top_files),
        ];
        let active_tab_idx = tabs
            .iter()
            .position(|(t, _)| *t == self.sidebar_tab)
            .unwrap_or(0);
        let tab_slide = ui.ctx().animate_value_with_time(
            Id::new("rail_tab_slide"),
            active_tab_idx as f32,
            if self.settings.animations { 0.17 } else { 0.0 },
        );

        Frame::NONE
            .fill(pal.bg_pill_track)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, pal.border_hairline))
            .inner_margin(Margin::same(3))
            .show(ui, |ui| {
                let inner_w = (rail_w - 8.0).max(160.0);
                let tab_w = ((inner_w - tab_gap * 2.0) / 3.0).max(52.0);
                let (track_rect, _) =
                    ui.allocate_exact_size(Vec2::new(inner_w, tab_h), Sense::hover());

                // Gliding elevated active pill
                let pill_x = track_rect.min.x + tab_slide * (tab_w + tab_gap);
                let pill_rect =
                    Rect::from_min_size(Pos2::new(pill_x, track_rect.min.y), Vec2::new(tab_w, tab_h));
                let p = ui.painter();
                p.rect(
                    pill_rect,
                    CornerRadius::same(7),
                    pal.bg_card_hover,
                    Stroke::new(1.0_f32, pal.border_subtle),
                    StrokeKind::Inside,
                );

                // Interactive hit zones & labels
                for (i, (tab, lbl)) in tabs.into_iter().enumerate() {
                    let r = Rect::from_min_size(
                        Pos2::new(track_rect.min.x + i as f32 * (tab_w + tab_gap), track_rect.min.y),
                        Vec2::new(tab_w, tab_h),
                    );
                    let resp = ui.interact(r, Id::new(("rail_tab_btn", i)), Sense::click());
                    let active = self.sidebar_tab == tab;
                    let text_col = if active {
                        pal.text_primary
                    } else if resp.hovered() {
                        pal.text_secondary
                    } else {
                        pal.text_muted
                    };
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::proportional(12.0),
                        text_col,
                    );
                    if resp.clicked() && self.sidebar_tab != tab {
                        self.sidebar_tab = tab;
                        if tab == SidebarTab::Categories {
                            self.anim.donut_entered_at = Instant::now();
                            self.ensure_analytics_cached();
                        } else if tab == SidebarTab::TopFiles {
                            self.ensure_analytics_cached();
                        } else {
                            self.anim.folder_bars_at = Instant::now();
                        }
                    }
                }
            });

        ui.add_space(10.0);

        match self.sidebar_tab {
            SidebarTab::Folders => self.render_rail_folders(ui, &tree, pal, deferred),
            SidebarTab::Categories => self.render_rail_categories(ui, &tree, pal, deferred),
            SidebarTab::TopFiles => self.render_rail_top_files(ui, &tree, pal, deferred),
        }
    }

    fn render_rail_folders(
        &mut self,
        ui: &mut egui::Ui,
        tree: &FileTree,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let lang = self.lang();
        let unit = self.unit();
        let s = i18n::tr(lang);
        let root_size = tree.node(self.zoom_root).size.max(1);
        let filter_active = self.parsed_filter.is_active();
        let filter_only = filter_active && self.filter_mode() == FilterMode::FilterOnly;
        let color_mode = self.color_mode();

        struct TreeRow {
            node_id: NodeId,
            parent_size: u64,
            depth: usize,
            branch_idx: usize,
            overflow: Option<usize>,
        }

        let mut rows: Vec<TreeRow> = Vec::with_capacity(256);

        #[allow(clippy::too_many_arguments)]
        fn push_rows(
            tree: &FileTree,
            parent_id: NodeId,
            depth: usize,
            parent_branch: usize,
            expanded: &HashSet<NodeId>,
            filter: &FilterSpec,
            filter_only: bool,
            rows: &mut Vec<TreeRow>,
        ) {
            let parent = tree.node(parent_id);
            let psize = parent.size.max(1);
            let limit = if depth == 0 { 220 } else { 80 };
            let mut shown = 0usize;
            let mut hidden = 0usize;

            for (i, &cid) in parent.children.iter().enumerate() {
                let cn = tree.node(cid);
                if filter_only && !cn.is_dir && !filter.matches_node(tree, cn) {
                    continue;
                }
                if shown >= limit {
                    hidden += 1;
                    continue;
                }
                let branch = if depth == 0 { i } else { parent_branch };
                shown += 1;
                rows.push(TreeRow {
                    node_id: cid,
                    parent_size: psize,
                    depth,
                    branch_idx: branch,
                    overflow: None,
                });
                if cn.is_dir && expanded.contains(&cid) && depth < 10 {
                    push_rows(tree, cid, depth + 1, branch, expanded, filter, filter_only, rows);
                }
            }
            if hidden > 0 {
                rows.push(TreeRow {
                    node_id: parent_id,
                    parent_size: psize,
                    depth,
                    branch_idx: parent_branch,
                    overflow: Some(hidden),
                });
            }
        }

        push_rows(
            tree,
            self.zoom_root,
            0,
            0,
            &self.expanded_dirs,
            &self.parsed_filter,
            filter_only,
            &mut rows,
        );

        self.last_visible_list.clear();
        for r in &rows {
            if r.overflow.is_none() {
                self.last_visible_list.push(r.node_id);
            }
        }

        let bar_anim = if self.settings.animations {
            let raw = (self.anim.folder_bars_at.elapsed().as_secs_f32() / 0.34).clamp(0.0, 1.0);
            if raw < 1.0 {
                ui.ctx().request_repaint();
            }
            anim::ease_out_cubic(raw)
        } else {
            1.0
        };
        let chevron_dur = if self.settings.animations { 0.15 } else { 0.0 };

        let row_h = 28.0;
        ScrollArea::vertical()
            .id_salt("rail_folders_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 2.0;

                for idx in range {
                    let row = &rows[idx];
                    if let Some(cnt) = row.overflow {
                        ui.horizontal(|ui| {
                            ui.add_space((row.depth as f32) * 14.0 + 22.0);
                            ui.label(
                                RichText::new(format!(
                                    "+ {}{}",
                                    format_count(cnt as u64),
                                    s.more_small_items
                                ))
                                .size(11.2)
                                .color(pal.text_muted),
                            );
                        });
                        continue;
                    }

                    let node = tree.node(row.node_id);
                    let ratio_parent =
                        (node.size as f64 / row.parent_size as f64).clamp(0.0, 1.0) as f32;
                    let pct_zoom = (node.size as f64 / root_size as f64) * 100.0;

                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), row_h),
                        Sense::click(),
                    );

                    let is_sel = self.is_selected(row.node_id);
                    let is_hov = resp.hovered() || self.hovered == Some(row.node_id);
                    if resp.hovered() {
                        self.hovered = Some(row.node_id);
                    }

                    let painter = ui.painter();

                    let accent_hue = match color_mode {
                        ColorMode::VividFolders => pal.branch_color(row.branch_idx),
                        ColorMode::ByCategory => {
                            if node.is_dir {
                                pal.accent
                            } else {
                                pal.category_color(node.category)
                            }
                        }
                    };

                    if is_sel {
                        painter.rect_filled(rect, CornerRadius::same(7), pal.row_selected);
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(7),
                            Stroke::new(1.0_f32, theme::with_alpha(pal.accent, 110)),
                            StrokeKind::Inside,
                        );
                    } else if is_hov {
                        painter.rect_filled(rect, CornerRadius::same(7), pal.row_hover);
                    }

                    let bar_w = (rect.width() * ratio_parent * bar_anim)
                        .max(if node.size > 0 { 3.0 } else { 0.0 });
                    if bar_w > 0.0 {
                        let bar_rect = Rect::from_min_max(
                            Pos2::new(rect.min.x, rect.min.y + 3.0),
                            Pos2::new(rect.min.x + bar_w, rect.max.y - 3.0),
                        );
                        painter.rect_filled(
                            bar_rect,
                            CornerRadius::same(6),
                            theme::with_alpha(accent_hue, if pal.dark { 34 } else { 32 }),
                        );
                    }

                    let mut x = rect.min.x + (row.depth as f32) * 14.0 + 4.0;
                    let cy = rect.center().y;

                    // Smoothly rotating 90-degree vector chevron!
                    let chev_r =
                        Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(15.0, row_h));
                    if node.is_dir && !node.children.is_empty() {
                        let open = self.expanded_dirs.contains(&row.node_id);
                        let rot_t = ui.ctx().animate_bool_with_time(
                            Id::new(("dir_chev", row.node_id.0)),
                            open,
                            chevron_dur,
                        );
                        let angle = anim::ease_out_cubic(rot_t) * (TAU * 0.25);
                        let (sa, ca) = angle.sin_cos();
                        let c = chev_r.center();
                        let base_pts = [
                            Vec2::new(-1.8, -3.5),
                            Vec2::new(2.8, 0.0),
                            Vec2::new(-1.8, 3.5),
                        ];
                        let pts: Vec<Pos2> = base_pts
                            .iter()
                            .map(|v| Pos2::new(c.x + v.x * ca - v.y * sa, c.y + v.x * sa + v.y * ca))
                            .collect();
                        painter.add(egui::Shape::convex_polygon(
                            pts,
                            pal.text_muted,
                            Stroke::NONE,
                        ));
                    }
                    x += 15.0;

                    painter.circle_filled(Pos2::new(x + 4.0, cy), 3.6, accent_hue);
                    x += 13.0;

                    let size_g = painter.layout_no_wrap(
                        format_bytes_unit(node.size, unit),
                        FontId::proportional(11.8),
                        pal.text_primary,
                    );
                    let pct_str = if pct_zoom >= 1.0 {
                        format!("{pct_zoom:.0}%")
                    } else if pct_zoom >= 0.1 {
                        format!("{pct_zoom:.1}%")
                    } else {
                        String::new()
                    };
                    let pct_g = if !pct_str.is_empty() {
                        Some(painter.layout_no_wrap(
                            pct_str,
                            FontId::proportional(10.8),
                            pal.text_secondary,
                        ))
                    } else {
                        None
                    };
                    let pct_w = pct_g.as_ref().map_or(0.0, |g| g.size().x + 8.0);
                    let right_total = size_g.size().x + pct_w + 10.0;
                    let size_x = (rect.max.x - right_total + 4.0).max(x + 28.0);

                    let name_max_w = (size_x - x - 6.0).max(16.0);
                    let font = FontId::proportional(12.4);
                    let fitted = fit_label_to_width(painter, node.name.as_ref(), &font, name_max_w);
                    let matches = !filter_active || self.parsed_filter.matches_node(tree, node);
                    let name_col = if !matches {
                        pal.text_muted
                    } else if node.is_dir {
                        pal.text_primary
                    } else {
                        pal.text_secondary
                    };
                    painter.text(Pos2::new(x, cy), Align2::LEFT_CENTER, fitted, font, name_col);

                    painter.galley(
                        Pos2::new(size_x, cy - size_g.size().y * 0.5),
                        size_g,
                        pal.text_primary,
                    );
                    if let Some(pg) = pct_g {
                        painter.galley(
                            Pos2::new(rect.max.x - pg.size().x - 7.0, cy - pg.size().y * 0.5),
                            pg,
                            pal.text_secondary,
                        );
                    }

                    let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
                    if resp.double_clicked() {
                        if node.is_dir {
                            deferred.push(DeferredAction::ZoomTo(row.node_id));
                        } else {
                            deferred.push(DeferredAction::OpenExplorer(row.node_id));
                        }
                    } else if resp.clicked() {
                        let clicked_chev = node.is_dir
                            && !node.children.is_empty()
                            && resp.interact_pointer_pos().map_or(false, |p| chev_r.contains(p));
                        if clicked_chev {
                            if !self.expanded_dirs.remove(&row.node_id) {
                                self.expanded_dirs.insert(row.node_id);
                            }
                        } else if shift {
                            self.select_range_in_list(row.node_id, ctrl);
                        } else if ctrl {
                            self.toggle_select(row.node_id);
                        } else {
                            self.select_single(row.node_id);
                        }
                    }

                    let nid = row.node_id;
                    let is_dir = node.is_dir;
                    if resp.secondary_clicked() && !self.is_selected(nid) {
                        self.select_single(nid);
                    }
                    let batch_eff = if self.selection_count() >= 2 && self.is_selected(nid) {
                        Some(self.effective_selected_nodes(tree))
                    } else {
                        None
                    };
                    resp.context_menu(|ui| {
                        if let Some(ref eff) = batch_eff {
                            if eff.len() >= 2 {
                                render_batch_context_menu(ui, eff, lang, deferred);
                                return;
                            }
                        }
                        render_node_context_menu(ui, nid, is_dir, lang, deferred);
                    });
                }
            });
    }

    fn render_rail_categories(
        &self,
        ui: &mut egui::Ui,
        tree: &FileTree,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let lang = self.lang();
        let unit = self.unit();
        let s = i18n::tr(lang);

        let Some(ref stats) = self.cached_analytics else {
            return;
        };
        let total = stats.total_file_bytes.max(1);

        let mut cats: Vec<(FileCategory, u64, u64)> = FileCategory::ALL_FILE_CATEGORIES
            .iter()
            .map(|&c| (c, stats.cat_bytes[c.index()], stats.cat_counts[c.index()]))
            .filter(|&(_, b, _)| b > 0)
            .collect();
        cats.sort_unstable_by(|a, b| b.1.cmp(&a.1));

        let donut_h = 166.0;
        let (donut_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), donut_h), Sense::hover());
        let center = donut_rect.center();
        let radius = 62.0;
        let thickness = 16.0;
        let painter = ui.painter();

        theme::paint_ring_arc(
            painter,
            center,
            radius,
            thickness,
            0.0,
            1.0,
            if pal.dark {
                Color32::from_rgb(24, 30, 44)
            } else {
                Color32::from_rgb(228, 234, 244)
            },
        );

        let donut_sweep = if self.settings.animations {
            let raw = (self.anim.donut_entered_at.elapsed().as_secs_f32() / 0.54).clamp(0.0, 1.0);
            if raw < 1.0 {
                ui.ctx().request_repaint();
            }
            anim::ease_out_expo(raw)
        } else {
            1.0
        };

        let gap_frac = if cats.len() > 1 { 0.008 } else { 0.0 };
        let mut cursor = 0.0_f32;
        for &(cat, bytes, _) in &cats {
            let frac = (bytes as f64 / total as f64) as f32;
            let seg_start = cursor * donut_sweep;
            let draw_span = ((frac - gap_frac).max(0.004)) * donut_sweep;
            let seg_end = (seg_start + draw_span).min(1.0);
            let mut col = pal.category_color(cat);
            if let Some(fc) = self.filter_category {
                if fc != cat {
                    col = theme::with_alpha(col, 65);
                }
            }
            if seg_end > seg_start + 0.001 {
                theme::paint_ring_arc(painter, center, radius, thickness, seg_start, seg_end, col);
            }
            cursor = (cursor + frac).min(1.0);
        }

        let (center_val, center_sub) = if let Some(fc) = self.filter_category {
            let b = stats.cat_bytes[fc.index()];
            (
                format_bytes_unit(b, unit),
                i18n::category_label(fc, lang).to_string(),
            )
        } else {
            (
                format_bytes_unit(tree.node(self.zoom_root).size, unit),
                format!("{} {}", cats.len(), s.types_unit),
            )
        };
        painter.text(
            Pos2::new(center.x, center.y - 7.0),
            Align2::CENTER_CENTER,
            center_val,
            FontId::proportional(15.5),
            pal.text_primary,
        );
        painter.text(
            Pos2::new(center.x, center.y + 11.0),
            Align2::CENTER_CENTER,
            center_sub,
            FontId::proportional(11.0),
            pal.text_muted,
        );

        ui.add_space(6.0);

        ScrollArea::vertical()
            .id_salt("rail_categories_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new(s.types_section_title).size(11.0).color(pal.text_muted));
                ui.add_space(4.0);

                for &(cat, bytes, cnt) in &cats {
                    let pct = (bytes as f64 / total as f64) * 100.0;
                    let active = self.filter_category == Some(cat);
                    let (r, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 27.0),
                        Sense::click(),
                    );
                    if active {
                        ui.painter().rect_filled(r, CornerRadius::same(7), pal.row_selected);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(7), pal.row_hover);
                    }
                    let c = pal.category_color(cat);
                    let cy = r.center().y;
                    ui.painter()
                        .circle_filled(Pos2::new(r.min.x + 10.0, cy), 4.2, c);
                    ui.painter().text(
                        Pos2::new(r.min.x + 22.0, cy),
                        Align2::LEFT_CENTER,
                        i18n::category_label(cat, lang),
                        FontId::proportional(12.2),
                        pal.text_primary,
                    );
                    ui.painter().text(
                        Pos2::new(r.max.x - 6.0, cy),
                        Align2::RIGHT_CENTER,
                        format!("{}  {:.0}%", format_bytes_unit(bytes, unit), pct),
                        FontId::proportional(11.6),
                        pal.text_secondary,
                    );
                    if resp
                        .on_hover_text(format!("{}{}", format_count(cnt), s.click_to_filter_files))
                        .clicked()
                    {
                        deferred.push(DeferredAction::ToggleCategoryFilter(cat));
                    }
                }

                ui.add_space(12.0);
                ui.label(RichText::new(s.top_extensions).size(11.0).color(pal.text_muted));
                ui.add_space(4.0);

                for ext in stats.top_extensions.iter().take(12) {
                    let frac = (ext.bytes as f64 / total as f64).clamp(0.0, 1.0) as f32;
                    let active = self.filter_ext.as_deref() == Some(ext.raw_ext.as_str());
                    let (r, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 26.0),
                        Sense::click(),
                    );
                    if active {
                        ui.painter().rect_filled(r, CornerRadius::same(7), pal.row_selected);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(7), pal.row_hover);
                    }
                    let c = pal.category_color(ext.category);
                    let bw = (r.width() * frac).max(3.0);
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            Pos2::new(r.min.x, r.min.y + 3.0),
                            Pos2::new(r.min.x + bw, r.max.y - 3.0),
                        ),
                        CornerRadius::same(6),
                        theme::with_alpha(c, 32),
                    );
                    let cy = r.center().y;
                    let ext_lbl = if ext.raw_ext.is_empty() {
                        s.no_ext.to_string()
                    } else {
                        format!(".{}", ext.raw_ext)
                    };
                    ui.painter().text(
                        Pos2::new(r.min.x + 8.0, cy),
                        Align2::LEFT_CENTER,
                        ext_lbl,
                        FontId::monospace(11.8),
                        pal.text_primary,
                    );
                    ui.painter().text(
                        Pos2::new(r.max.x - 6.0, cy),
                        Align2::RIGHT_CENTER,
                        format!(
                            "{} · {}",
                            format_bytes_unit(ext.bytes, unit),
                            format_count(ext.count)
                        ),
                        FontId::proportional(11.2),
                        pal.text_secondary,
                    );
                    if resp.clicked() {
                        deferred.push(DeferredAction::ToggleExtFilter(ext.raw_ext.clone()));
                    }
                }
            });
    }

    fn render_rail_top_files(
        &mut self,
        ui: &mut egui::Ui,
        tree: &FileTree,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let lang = self.lang();
        let unit = self.unit();
        let s = i18n::tr(lang);

        let top_files = match self.cached_analytics {
            Some(ref stats) => stats.top_files.clone(),
            None => return,
        };
        if top_files.is_empty() {
            self.last_visible_list.clear();
            ui.label(RichText::new(s.no_files).color(pal.text_muted));
            return;
        }
        self.last_visible_list = top_files.clone();

        let max_file_size = top_files
            .first()
            .map(|&id| tree.node(id).size.max(1))
            .unwrap_or(1);

        ScrollArea::vertical()
            .id_salt("rail_top_files_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;

                for &fid in &top_files {
                    let node = tree.node(fid);
                    let full_path = tree.full_path(fid);
                    let parent_str = full_path
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let ratio = (node.size as f64 / max_file_size as f64).clamp(0.0, 1.0) as f32;
                    let is_sel = self.is_selected(fid);

                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 44.0),
                        Sense::click(),
                    );
                    let is_hov = resp.hovered() || self.hovered == Some(fid);
                    if resp.hovered() {
                        self.hovered = Some(fid);
                    }

                    let painter = ui.painter();
                    let bg = if is_sel {
                        pal.row_selected
                    } else if is_hov {
                        pal.row_hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    painter.rect_filled(rect, CornerRadius::same(8), bg);
                    if is_sel {
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0_f32, theme::with_alpha(pal.accent, 110)),
                            StrokeKind::Inside,
                        );
                    }

                    let c = pal.category_color(node.category);
                    let line_w = ((rect.width() - 16.0) * ratio).max(4.0);
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(rect.min.x + 8.0, rect.max.y - 3.0),
                            Vec2::new(line_w, 2.0),
                        ),
                        CornerRadius::same(1),
                        theme::with_alpha(c, 130),
                    );

                    let top_y = rect.min.y + 13.0;
                    painter.circle_filled(Pos2::new(rect.min.x + 12.0, top_y), 3.5, c);

                    let sz_g = painter.layout_no_wrap(
                        format_bytes_unit(node.size, unit),
                        FontId::proportional(11.8),
                        pal.accent,
                    );
                    let sz_x = rect.max.x - sz_g.size().x - 8.0;
                    let name_max_w = (sz_x - (rect.min.x + 22.0) - 6.0).max(20.0);
                    let nfont = FontId::proportional(12.2);
                    let fitted_name = fit_label_to_width(painter, &node.name, &nfont, name_max_w);
                    painter.text(
                        Pos2::new(rect.min.x + 22.0, top_y),
                        Align2::LEFT_CENTER,
                        fitted_name,
                        nfont,
                        pal.text_primary,
                    );
                    painter.galley(
                        Pos2::new(sz_x, top_y - sz_g.size().y * 0.5),
                        sz_g,
                        pal.accent,
                    );

                    let bot_y = rect.min.y + 30.0;
                    let pfont = FontId::proportional(10.5);
                    let tail = truncate_path_tail(&parent_str, 34);
                    painter.text(
                        Pos2::new(rect.min.x + 22.0, bot_y),
                        Align2::LEFT_CENTER,
                        tail,
                        pfont,
                        pal.text_muted,
                    );

                    let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
                    if resp.double_clicked() {
                        deferred.push(DeferredAction::OpenExplorer(fid));
                    } else if resp.clicked() {
                        if shift {
                            self.select_range_in_list(fid, ctrl);
                        } else if ctrl {
                            self.toggle_select(fid);
                        } else {
                            self.select_single(fid);
                        }
                    }

                    if resp.secondary_clicked() && !self.is_selected(fid) {
                        self.select_single(fid);
                    }
                    let batch_eff = if self.selection_count() >= 2 && self.is_selected(fid) {
                        Some(self.effective_selected_nodes(tree))
                    } else {
                        None
                    };
                    resp.context_menu(|ui| {
                        if let Some(ref eff) = batch_eff {
                            if eff.len() >= 2 {
                                render_batch_context_menu(ui, eff, lang, deferred);
                                return;
                            }
                        }
                        render_node_context_menu(ui, fid, false, lang, deferred);
                    });
                }
            });
    }

    fn render_treemap_canvas(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let lang = self.lang();
        let unit = self.unit();
        let s = i18n::tr(lang);

        let Some(tree) = self.tree.clone() else {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(s.scanning_short)
                            .size(13.0)
                            .color(pal.text_muted),
                    );
                });
            });
            return;
        };

        let avail = ui.available_size();
        if avail.x < 24.0 || avail.y < 24.0 {
            return;
        }
        let (canvas_rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        self.anim.last_canvas_rect = Some(canvas_rect);

        let filter_mode = self.filter_mode();
        let rect_key = [
            canvas_rect.min.x.round() as i32,
            canvas_rect.min.y.round() as i32,
            canvas_rect.max.x.round() as i32,
            canvas_rect.max.y.round() as i32,
        ];
        let layout_key = (
            self.tree_revision,
            self.zoom_root,
            self.filter_revision,
            self.settings.max_depth,
            filter_mode,
            self.settings.tile_density,
            rect_key,
        );
        if self.cached_layout_key != Some(layout_key) {
            self.cached_layout = treemap::build_treemap_layout(
                &tree,
                self.zoom_root,
                canvas_rect,
                &self.parsed_filter,
                LayoutOptions {
                    max_depth: self.settings.max_depth,
                    filter_mode,
                    tile_density: self.settings.tile_density,
                },
            );
            self.cached_layout_key = Some(layout_key);
        }

        let (ctrl_mod, shift_mod, primary_down, interact_pos) = ui.input(|i| {
            (
                i.modifiers.command,
                i.modifiers.shift,
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
            )
        });

        // Rubber-band marquee multi-selection lifecycle
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(orig) = response.interact_pointer_pos().or(interact_pos) {
                self.show_display_popover = false;
                self.marquee = Some(MarqueeDrag {
                    origin: orig,
                    current: orig,
                    active: false,
                    additive: ctrl_mod || shift_mod,
                    base_selected: self.selected_nodes.clone(),
                    base_order: self.selection_order.clone(),
                });
            }
        }

        let mut marquee_just_finished = false;
        if let Some(mut md) = self.marquee.take() {
            if primary_down {
                if let Some(cur) = interact_pos {
                    md.current = cur;
                }
                if !md.active && (md.current - md.origin).length() >= 5.0 {
                    md.active = true;
                }
                if md.active {
                    let mrect = Rect::from_two_pos(md.origin, md.current).intersect(canvas_rect);
                    let hits = marquee_hit_nodes(&tree, &self.cached_layout, mrect);
                    if md.additive {
                        self.selected_nodes = md.base_selected.clone();
                        self.selection_order = md.base_order.clone();
                    } else {
                        self.selected_nodes.clear();
                        self.selection_order.clear();
                    }
                    for nid in hits {
                        if self.selected_nodes.insert(nid) {
                            self.selection_order.push(nid);
                        }
                    }
                    self.selection_anchor = self.selection_order.first().copied();
                    self.selection_focus = self.selection_order.last().copied();
                }
                self.marquee = Some(md);
            } else if md.active {
                marquee_just_finished = true;
                if !self.selected_nodes.is_empty() {
                    self.anim.dock_opened_at = Some(Instant::now());
                } else {
                    self.anim.dock_opened_at = None;
                }
            }
        }
        let marquee_active = self.marquee.as_ref().map_or(false, |m| m.active);

        let pointer_pos = response.hover_pos();
        let hovered_tile_idx = if marquee_active {
            None
        } else {
            pointer_pos.and_then(|p| self.cached_layout.hit_test(p))
        };
        let hovered_node_from_map = hovered_tile_idx.map(|i| self.cached_layout.tiles[i].node_id);

        if marquee_active {
            self.hovered = None;
        } else if response.hovered() {
            self.hovered = hovered_node_from_map;
        } else if self.hovered.is_some() && !ui.ctx().is_pointer_over_area() {
            self.hovered = None;
        }

        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, CornerRadius::same(10), pal.bg_void);

        if self.cached_layout.tiles.is_empty() {
            let msg = if self.parsed_filter.is_active() {
                s.empty_filter.to_string()
            } else {
                format!("{} (0 B)", s.empty_folder)
            };
            painter.text(
                canvas_rect.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(14.5),
                pal.text_muted,
            );
            return;
        }

        let zoom_total = self.cached_layout.total_weight.max(1);
        let filter_active = self.parsed_filter.is_active();
        let highlight_mode = filter_active && filter_mode == FilterMode::Highlight;
        let color_mode = self.color_mode();
        let rounded = self.settings.corner_style == CornerStyle::Rounded;
        let show_pct = self.settings.show_tile_percentages;
        let anim_on = self.settings.animations;
        let dt = ui.ctx().input(|i| i.stable_dt);

        // Compute active spatial treemap morph progress (Zoom-In / Zoom-Out / Scan Reveal)
        let (morph_src, morph_t) = if anim_on {
            if let Some(ref m) = self.anim.treemap_morph {
                let raw = (m.started_at.elapsed().as_secs_f32() / m.duration).clamp(0.0, 1.0);
                if raw < 1.0 {
                    ui.ctx().request_repaint();
                    (Some(m.src_bounds), anim::ease_out_quint(raw))
                } else {
                    self.anim.treemap_morph = None;
                    (None, 1.0)
                }
            } else {
                (None, 1.0)
            }
        } else {
            self.anim.treemap_morph = None;
            (None, 1.0)
        };

        let is_multi_sel = self.selection_count() >= 2;
        let mut selected_rect_overlay: Option<Rect> = None;
        let mut multi_sel_rects: Vec<Rect> = Vec::new();
        let mut hovered_rect_overlay: Option<Rect> = None;

        for (i, tile) in self.cached_layout.tiles.iter().enumerate() {
            let is_hov = !marquee_active
                && (hovered_tile_idx == Some(i)
                    || (hovered_tile_idx.is_none()
                        && self.hovered == Some(tile.node_id)
                        && !matches!(tile.kind, TileKind::OtherBucket { .. })));
            let is_sel = self.is_selected(tile.node_id)
                && !matches!(tile.kind, TileKind::OtherBucket { .. });

            // Apply silky spatial morph interpolation when transitioning
            let draw_tile_owned;
            let draw_tile: &TreemapTile = if let Some(src_b) = morph_src {
                let start_r = anim::remap_rect(tile.rect, canvas_rect, src_b);
                let cur_r = anim::lerp_rect(start_r, tile.rect, morph_t);
                let cur_h = tile.header_rect.map(|hr| {
                    let sh = anim::remap_rect(hr, canvas_rect, src_b);
                    anim::lerp_rect(sh, hr, morph_t)
                });
                let mut cloned = tile.clone();
                cloned.rect = cur_r;
                cloned.header_rect = cur_h;
                draw_tile_owned = cloned;
                &draw_tile_owned
            } else {
                tile
            };

            if is_sel {
                if is_multi_sel {
                    multi_sel_rects.push(draw_tile.rect);
                } else {
                    selected_rect_overlay = Some(draw_tile.rect);
                }
            }
            if is_hov {
                hovered_rect_overlay = Some(draw_tile.rect);
            }

            paint_luminous_tile(
                &painter,
                &tree,
                draw_tile,
                zoom_total,
                pal,
                color_mode,
                highlight_mode,
                is_hov,
                rounded,
                show_pct,
                morph_t,
                lang,
                unit,
            );
        }

        // Gliding Luminous Hover Spotlight Ring & Electric-Cyan Selection Overlay
        let ring_r = if rounded { 6 } else { 0 };
        let mut rings_animating = false;

        // Paint multi-selection translucent cyan wash + crisp borders + corner checkmarks
        for r in &multi_sel_rects {
            let rr = r.shrink(1.4);
            if rr.width() < 2.0 || rr.height() < 2.0 {
                continue;
            }
            painter.rect_filled(
                rr,
                CornerRadius::same(ring_r),
                theme::with_alpha(pal.accent, if pal.dark { 42 } else { 32 }),
            );
            painter.rect_stroke(
                rr,
                CornerRadius::same(ring_r),
                Stroke::new(2.0_f32, pal.accent),
                StrokeKind::Inside,
            );
            if rr.width() >= 28.0 && rr.height() >= 24.0 {
                let c = Pos2::new(rr.max.x - 11.0, rr.min.y + 11.0);
                painter.circle_filled(c, 7.2, pal.accent);
                painter.circle_stroke(
                    c,
                    7.2,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 195)),
                );
                painter.line_segment(
                    [Pos2::new(c.x - 3.0, c.y + 0.1), Pos2::new(c.x - 0.8, c.y + 2.4)],
                    Stroke::new(1.7_f32, Color32::WHITE),
                );
                painter.line_segment(
                    [Pos2::new(c.x - 0.8, c.y + 2.4), Pos2::new(c.x + 3.3, c.y - 2.3)],
                    Stroke::new(1.7_f32, Color32::WHITE),
                );
            }
        }

        if anim_on {
            if let Some(target_h) = hovered_rect_overlay {
                let cur = self.anim.hover_ring_rect.unwrap_or(target_h);
                let (next_r, a1) = anim::smooth_rect(cur, target_h, 24.0, dt);
                let (next_a, a2) = anim::smooth_f32(self.anim.hover_ring_alpha, 1.0, 20.0, dt);
                self.anim.hover_ring_rect = Some(next_r);
                self.anim.hover_ring_alpha = next_a;
                rings_animating |= a1 || a2;
            } else {
                let (next_a, a2) = anim::smooth_f32(self.anim.hover_ring_alpha, 0.0, 18.0, dt);
                self.anim.hover_ring_alpha = next_a;
                if next_a <= 0.01 {
                    self.anim.hover_ring_rect = None;
                }
                rings_animating |= a2;
            }

            if let Some(target_s) = selected_rect_overlay {
                let cur = self.anim.select_ring_rect.unwrap_or(target_s);
                let (next_r, a1) = anim::smooth_rect(cur, target_s, 22.0, dt);
                let (next_a, a2) = anim::smooth_f32(self.anim.select_ring_alpha, 1.0, 18.0, dt);
                self.anim.select_ring_rect = Some(next_r);
                self.anim.select_ring_alpha = next_a;
                rings_animating |= a1 || a2;
            } else {
                let (next_a, a2) = anim::smooth_f32(self.anim.select_ring_alpha, 0.0, 18.0, dt);
                self.anim.select_ring_alpha = next_a;
                if next_a <= 0.01 {
                    self.anim.select_ring_rect = None;
                }
                rings_animating |= a2;
            }
        } else {
            self.anim.hover_ring_rect = hovered_rect_overlay;
            self.anim.hover_ring_alpha = if hovered_rect_overlay.is_some() { 1.0 } else { 0.0 };
            self.anim.select_ring_rect = selected_rect_overlay;
            self.anim.select_ring_alpha = if selected_rect_overlay.is_some() { 1.0 } else { 0.0 };
        }

        if let Some(hrect) = self.anim.hover_ring_rect {
            if self.anim.hover_ring_alpha > 0.02 {
                let a = (215.0 * self.anim.hover_ring_alpha) as u8;
                painter.rect_stroke(
                    hrect.shrink(1.2),
                    CornerRadius::same(ring_r),
                    Stroke::new(1.8_f32, Color32::from_rgba_unmultiplied(255, 255, 255, a)),
                    StrokeKind::Inside,
                );
            }
        }
        if let Some(srect) = self.anim.select_ring_rect {
            if self.anim.select_ring_alpha > 0.02 {
                let a = (255.0 * self.anim.select_ring_alpha) as u8;
                painter.rect_stroke(
                    srect.shrink(1.0),
                    CornerRadius::same(ring_r),
                    Stroke::new(2.2_f32, theme::with_alpha(pal.accent, a)),
                    StrokeKind::Inside,
                );
            }
        }
        if rings_animating {
            ui.ctx().request_repaint();
        }

        // Paint live marquee rubber-band rectangle & counter badge
        if let Some(ref md) = self.marquee {
            if md.active {
                let mrect = Rect::from_two_pos(md.origin, md.current).intersect(canvas_rect);
                painter.rect_filled(
                    mrect,
                    CornerRadius::same(4),
                    theme::with_alpha(pal.accent, 34),
                );
                painter.rect_stroke(
                    mrect,
                    CornerRadius::same(4),
                    Stroke::new(1.5_f32, theme::with_alpha(pal.accent, 235)),
                    StrokeKind::Inside,
                );
                let eff = self.effective_selected_nodes(&tree);
                if !eff.is_empty() {
                    let eff_sz: u64 = eff.iter().map(|&id| tree.node(id).size).sum();
                    let badge_txt = format!(
                        "{}{} · {}",
                        eff.len(),
                        s.selected_count_suffix,
                        format_bytes_unit(eff_sz, unit)
                    );
                    let font = FontId::proportional(11.5);
                    let g = painter.layout_no_wrap(badge_txt, font, Color32::WHITE);
                    let bw = g.size().x + 16.0;
                    let bh = 22.0;
                    let max_x = (canvas_rect.max.x - bw - 8.0).max(canvas_rect.min.x + 8.0);
                    let max_y = (canvas_rect.max.y - bh - 8.0).max(canvas_rect.min.y + 8.0);
                    let bx = (md.current.x + 12.0).clamp(canvas_rect.min.x + 8.0, max_x);
                    let by = (md.current.y + 12.0).clamp(canvas_rect.min.y + 8.0, max_y);
                    let brect = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(bw, bh));
                    painter.rect_filled(brect, CornerRadius::same(11), pal.accent);
                    painter.galley(
                        Pos2::new(brect.min.x + 8.0, brect.center().y - g.size().y * 0.5),
                        g,
                        Color32::WHITE,
                    );
                }
            }
        }

        if !marquee_active && !marquee_just_finished {
            if response.double_clicked() {
                if let Some(idx) = hovered_tile_idx {
                    let tile = &self.cached_layout.tiles[idx];
                    match tile.kind {
                        TileKind::OtherBucket { .. } => {
                            deferred.push(DeferredAction::ZoomTo(tile.node_id));
                        }
                        _ => {
                            if tile.is_dir {
                                deferred.push(DeferredAction::ZoomTo(tile.node_id));
                            } else if let Some(pid) = tile.parent_id {
                                if pid != self.zoom_root {
                                    deferred.push(DeferredAction::ZoomTo(pid));
                                } else {
                                    deferred.push(DeferredAction::OpenExplorer(tile.node_id));
                                }
                            }
                        }
                    }
                }
            } else if response.clicked() {
                self.show_display_popover = false;
                if let Some(idx) = hovered_tile_idx {
                    let clicked_id = self.cached_layout.tiles[idx].node_id;
                    if shift_mod {
                        self.select_treemap_range(&tree, clicked_id, ctrl_mod);
                    } else if ctrl_mod {
                        self.toggle_select(clicked_id);
                    } else {
                        self.select_single(clicked_id);
                    }
                } else if !ctrl_mod && !shift_mod {
                    self.clear_selection();
                }
            }
        }

        if response.secondary_clicked() {
            if let Some(idx) = hovered_tile_idx {
                let nid = self.cached_layout.tiles[idx].node_id;
                if !self.is_selected(nid) {
                    self.select_single(nid);
                }
            }
        }

        let eff_for_ctx = self.effective_selected_nodes(&tree);
        response.context_menu(|ui| {
            if eff_for_ctx.len() >= 2 {
                render_batch_context_menu(ui, &eff_for_ctx, lang, deferred);
            } else if let Some(&nid) = eff_for_ctx.first() {
                render_node_context_menu(ui, nid, tree.node(nid).is_dir, lang, deferred);
            } else {
                render_node_context_menu(ui, self.zoom_root, true, lang, deferred);
            }
        });

        // Floating Live Scan Pill
        if self.active_scan.is_some() {
            let secs = (self.scan_stats.elapsed_ms as f64 / 1000.0).max(0.05);
            let rate = (self.scan_stats.files_scanned as f64 / secs) as u64;
            egui::Area::new(egui::Id::new("floating_scan_pill"))
                .fixed_pos(Pos2::new(
                    canvas_rect.center().x - 210.0,
                    canvas_rect.min.y + 12.0,
                ))
                .order(Order::Foreground)
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(theme::with_alpha(pal.bg_elevated, 240))
                        .corner_radius(CornerRadius::same(20))
                        .stroke(Stroke::new(1.0_f32, pal.border_glow))
                        .inner_margin(Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {} · {} {} ({}{})",
                                        s.scanning_pill_prefix,
                                        format_bytes_unit(self.scan_stats.bytes_scanned, unit),
                                        format_count(self.scan_stats.files_scanned),
                                        s.files_unit,
                                        format_count(rate),
                                        s.per_sec
                                    ))
                                    .size(12.2)
                                    .strong()
                                    .color(pal.text_primary),
                                );
                            });
                        });
                });
        }

        // Contextual Floating Selection Dock (Single & Batch Multi-Selection)
        if !self.selected_nodes.is_empty() && !marquee_active {
            let eff = self.effective_selected_nodes(&tree);
            if !eff.is_empty() {
                let mut clear_sel = false;
                let dock_t = if anim_on {
                    let raw = self
                        .anim
                        .dock_opened_at
                        .map_or(1.0, |t0| (t0.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0));
                    if raw < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    anim::ease_out_cubic(raw)
                } else {
                    1.0
                };
                let dock_y = anim::lerp(-20.0, -36.0, dock_t);
                egui::Area::new(egui::Id::new("selection_floating_dock"))
                    .anchor(
                        Align2::CENTER_BOTTOM,
                        Vec2::new(if self.show_sidebar { 150.0 } else { 0.0 }, dock_y),
                    )
                    .order(Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        ui.multiply_opacity(dock_t);
                        Frame::NONE
                            .fill(theme::with_alpha(pal.bg_elevated, 245))
                            .corner_radius(CornerRadius::same(16))
                            .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                            .inner_margin(Margin::symmetric(14, 8))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 10],
                                blur: 24,
                                spread: 0,
                                color: Color32::from_rgba_unmultiplied(
                                    0,
                                    0,
                                    0,
                                    if pal.dark { 160 } else { 36 },
                                ),
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if eff.len() == 1 {
                                        let sel_id = eff[0];
                                        let snode = tree.node(sel_id);
                                        let c = if snode.is_dir {
                                            pal.accent
                                        } else {
                                            pal.category_color(snode.category)
                                        };
                                        let (dr, _) = ui
                                            .allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 4.2, c);

                                        ui.label(
                                            RichText::new(truncate_chars(&snode.name, 26))
                                                .strong()
                                                .size(12.5)
                                                .color(pal.text_primary),
                                        );
                                        ui.label(
                                            RichText::new(format_bytes_unit(snode.size, unit))
                                                .size(12.2)
                                                .strong()
                                                .color(pal.accent),
                                        );

                                        paint_v_divider(ui, pal);

                                        if snode.is_dir && sel_id != self.zoom_root {
                                            if ghost_pill_button(ui, s.dock_zoom, false, pal)
                                                .clicked()
                                            {
                                                deferred.push(DeferredAction::ZoomTo(sel_id));
                                            }
                                        }
                                        if ghost_pill_button(ui, s.dock_explorer, false, pal)
                                            .clicked()
                                        {
                                            deferred.push(DeferredAction::OpenExplorer(sel_id));
                                        }
                                        if ghost_pill_button(ui, s.dock_terminal, false, pal)
                                            .clicked()
                                        {
                                            deferred.push(DeferredAction::OpenTerminal(sel_id));
                                        }
                                        if ghost_pill_button(ui, s.dock_copy, false, pal).clicked()
                                        {
                                            deferred.push(DeferredAction::CopyPath(sel_id));
                                        }
                                        if sel_id != NodeId::ROOT {
                                            let del_btn = egui::Button::new(
                                                RichText::new(s.dock_trash)
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.danger),
                                            )
                                            .fill(theme::with_alpha(pal.danger, 26))
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(12));
                                            if ui.add(del_btn).clicked() {
                                                deferred
                                                    .push(DeferredAction::RequestDelete(sel_id));
                                            }
                                        }
                                    } else {
                                        let total_sz: u64 =
                                            eff.iter().map(|&id| tree.node(id).size).sum();
                                        Frame::NONE
                                            .fill(pal.accent_soft)
                                            .corner_radius(CornerRadius::same(10))
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                theme::with_alpha(pal.accent, 110),
                                            ))
                                            .inner_margin(Margin::symmetric(8, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}{}",
                                                        eff.len(),
                                                        s.selected_count_suffix
                                                    ))
                                                    .strong()
                                                    .size(12.0)
                                                    .color(pal.accent),
                                                );
                                            });
                                        ui.label(
                                            RichText::new(format_bytes_unit(total_sz, unit))
                                                .size(12.5)
                                                .strong()
                                                .color(pal.text_primary),
                                        );

                                        paint_v_divider(ui, pal);

                                        if ghost_pill_button(ui, s.dock_copy, false, pal).clicked()
                                        {
                                            deferred.push(DeferredAction::CopySelectedPaths);
                                        }
                                        let deletable: Vec<NodeId> = eff
                                            .iter()
                                            .copied()
                                            .filter(|&id| id != NodeId::ROOT)
                                            .collect();
                                        if !deletable.is_empty() {
                                            let del_btn = egui::Button::new(
                                                RichText::new(s.dock_trash)
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.danger),
                                            )
                                            .fill(theme::with_alpha(pal.danger, 26))
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(12));
                                            if ui.add(del_btn).clicked() {
                                                deferred.push(DeferredAction::RequestDeleteNodes(
                                                    deletable,
                                                ));
                                            }
                                        }
                                    }

                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×")
                                                    .size(14.0)
                                                    .color(pal.text_muted),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        clear_sel = true;
                                    }
                                });
                            });
                    });
                if clear_sel {
                    self.clear_selection();
                }
            }
        }

        // Smooth Gliding Glass Hover Tooltip
        let show_tip = !marquee_active
            && hovered_tile_idx.is_some()
            && pointer_pos.is_some()
            && !self.show_display_popover
            && !ui.ctx().memory(|m| m.any_popup_open());
        if show_tip {
            let idx = hovered_tile_idx.unwrap();
            let pos = pointer_pos.unwrap();
            let screen = ui.ctx().screen_rect();
            let tip_w = 300.0;
            let tip_h = 128.0;
            let mut tx = pos.x + 18.0;
            let mut ty = pos.y + 18.0;
            if tx + tip_w > screen.max.x - 10.0 {
                tx = (pos.x - tip_w - 14.0).max(screen.min.x + 10.0);
            }
            if ty + tip_h > screen.max.y - 10.0 {
                ty = (pos.y - tip_h - 12.0).max(screen.min.y + 10.0);
            }
            let target_pos = Pos2::new(tx, ty);
            let (draw_pos, alpha) = if anim_on {
                let cur_p = self.anim.tooltip_pos.unwrap_or(target_pos);
                let f = anim::exp_factor(24.0, dt);
                let next_p = anim::lerp_pos(cur_p, target_pos, f);
                let (next_a, a_act) = anim::smooth_f32(self.anim.tooltip_alpha, 1.0, 22.0, dt);
                let p_act = (next_p - target_pos).length() > 0.5;
                self.anim.tooltip_pos = Some(next_p);
                self.anim.tooltip_alpha = next_a;
                if a_act || p_act {
                    ui.ctx().request_repaint();
                }
                (next_p, next_a)
            } else {
                self.anim.tooltip_pos = Some(target_pos);
                self.anim.tooltip_alpha = 1.0;
                (target_pos, 1.0)
            };

            let tile = &self.cached_layout.tiles[idx];
            render_glass_tooltip(
                ui.ctx(),
                &tree,
                tile,
                self.zoom_root,
                draw_pos,
                alpha,
                pal,
                color_mode,
                lang,
                unit,
            );
        } else {
            self.anim.tooltip_pos = None;
            self.anim.tooltip_alpha = 0.0;
        }
    }

    fn render_footer(
        &self,
        ctx: &egui::Context,
        pal: &Palette,
        deferred: &mut Vec<DeferredAction>,
    ) {
        let s = i18n::tr(self.lang());

        egui::TopBottomPanel::bottom("whisper_footer")
            .exact_height(24.0)
            .frame(
                Frame::NONE
                    .fill(pal.bg_surface)
                    .inner_margin(Margin::symmetric(14, 3)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(r.min.x - 14.0, r.min.y - 3.0),
                        Pos2::new(r.max.x + 14.0, r.min.y - 3.0),
                    ],
                    Stroke::new(1.0_f32, pal.border_hairline),
                );
                ui.horizontal_centered(|ui| {
                    if let Some(ref tree) = self.tree {
                        if self.selection_count() >= 2 {
                            let eff = self.effective_selected_nodes(tree);
                            let eff_sz = self.effective_selected_size(tree);
                            ui.label(
                                RichText::new(format!(
                                    "{}{} · {}",
                                    eff.len(),
                                    s.selected_count_suffix,
                                    format_bytes_unit(eff_sz, self.unit())
                                ))
                                .strong()
                                .size(10.8)
                                .color(pal.accent),
                            );
                            if let Some(hid) = self.hovered {
                                ui.label(RichText::new("·").size(10.8).color(pal.text_muted));
                                let path = tree.full_path(hid);
                                ui.label(
                                    RichText::new(truncate_path_tail(&path.to_string_lossy(), 58))
                                        .monospace()
                                        .size(10.6)
                                        .color(pal.text_muted),
                                );
                            }
                        } else {
                            let focus = self
                                .hovered
                                .or_else(|| self.primary_selected())
                                .unwrap_or(self.zoom_root);
                            let path = tree.full_path(focus);
                            ui.label(
                                RichText::new(truncate_path_tail(&path.to_string_lossy(), 86))
                                    .monospace()
                                    .size(10.8)
                                    .color(pal.text_muted),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            paint_footer_kbd(ui, "Ctrl+,", pal);
                            paint_footer_kbd(ui, "Del", pal);
                            paint_footer_kbd(ui, "Ctrl+F", pal);
                            paint_footer_kbd(ui, "Drag", pal);
                            if tree.error_count > 0 {
                                ui.add_space(6.0);
                                if !self.priv_status.is_admin {
                                    let lbl = format!(
                                        "{} {} · {}",
                                        format_count(tree.error_count),
                                        s.access_denied_skipped,
                                        s.admin_relaunch_btn
                                    );
                                    let btn = egui::Button::new(
                                        RichText::new(lbl)
                                            .size(10.3)
                                            .strong()
                                            .color(pal.warning),
                                    )
                                    .fill(theme::with_alpha(pal.warning, 24))
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        theme::with_alpha(pal.warning, 100),
                                    ))
                                    .corner_radius(CornerRadius::same(6));
                                    if ui.add(btn).clicked() {
                                        deferred.push(DeferredAction::ElevateAdmin);
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {}",
                                            format_count(tree.error_count),
                                            s.access_denied_skipped
                                        ))
                                        .size(10.5)
                                        .color(pal.warning),
                                    );
                                }
                            }
                        });
                    }
                });
            });
    }

    fn render_drop_overlay(&self, ctx: &egui::Context, pal: &Palette) {
        let s = i18n::tr(self.lang());
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("folder_drop_overlay"))
            .fixed_pos(screen.min)
            .order(Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                ui.allocate_exact_size(screen.size(), Sense::hover());
                let p = ui.painter();
                p.rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(6, 10, 18, if pal.dark { 190 } else { 150 }),
                );
                let inset = screen.shrink(28.0);
                p.rect(
                    inset,
                    CornerRadius::same(22),
                    theme::with_alpha(pal.accent, 22),
                    Stroke::new(2.2_f32, theme::with_alpha(pal.accent, 220)),
                    StrokeKind::Inside,
                );
                let center = screen.center();
                // Clean vector folder-drop emblem
                let icon_c = Pos2::new(center.x, center.y - 26.0);
                p.circle_filled(icon_c, 28.0, theme::with_alpha(pal.accent, 42));
                p.circle_stroke(icon_c, 28.0, Stroke::new(1.5_f32, pal.accent));
                p.line_segment(
                    [Pos2::new(icon_c.x, icon_c.y - 10.0), Pos2::new(icon_c.x, icon_c.y + 8.0)],
                    Stroke::new(2.4_f32, pal.accent),
                );
                p.line_segment(
                    [Pos2::new(icon_c.x - 7.0, icon_c.y + 2.0), Pos2::new(icon_c.x, icon_c.y + 9.0)],
                    Stroke::new(2.4_f32, pal.accent),
                );
                p.line_segment(
                    [Pos2::new(icon_c.x + 7.0, icon_c.y + 2.0), Pos2::new(icon_c.x, icon_c.y + 9.0)],
                    Stroke::new(2.4_f32, pal.accent),
                );
                p.text(
                    Pos2::new(center.x, center.y + 22.0),
                    Align2::CENTER_CENTER,
                    s.drop_folder_overlay,
                    FontId::proportional(19.0),
                    Color32::WHITE,
                );
            });
    }

    fn render_delete_modal(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(del) = self.pending_delete.clone() else {
            return;
        };
        let s = i18n::tr(self.lang());
        let unit = self.unit();

        let modal_t = if self.settings.animations {
            let raw = self
                .anim
                .modal_opened_at
                .map_or(1.0, |t0| (t0.elapsed().as_secs_f32() / 0.17).clamp(0.0, 1.0));
            if raw < 1.0 {
                ctx.request_repaint();
            }
            anim::ease_out_cubic(raw)
        } else {
            1.0
        };

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("delete_backdrop"))
            .fixed_pos(screen.min)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, (155.0 * modal_t) as u8),
                );
            });

        let mut confirm = false;
        let mut cancel = false;
        let lift_y = anim::lerp(14.0, 0.0, modal_t);

        egui::Window::new("delete_confirm_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::new(0.0, lift_y))
            .min_width(452.0)
            .max_width(452.0)
            .order(Order::Foreground)
            .frame(
                Frame::NONE
                    .fill(theme::with_alpha(pal.bg_elevated, (255.0 * modal_t) as u8))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(
                        1.0_f32,
                        theme::with_alpha(
                            pal.border_subtle,
                            (pal.border_subtle.a() as f32 * modal_t) as u8,
                        ),
                    ))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.multiply_opacity(modal_t);
                let title = if del.items.len() == 1 {
                    if del.items[0].2 {
                        s.modal_delete_dir_q.to_string()
                    } else {
                        s.modal_delete_file_q.to_string()
                    }
                } else {
                    format!(
                        "{}{}{}",
                        s.modal_delete_multi_prefix,
                        del.items.len(),
                        s.modal_delete_multi_suffix
                    )
                };
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(16.0)
                        .color(pal.text_primary),
                );
                ui.add_space(10.0);

                Frame::NONE
                    .fill(pal.bg_pill_track)
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, pal.border_hairline))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(388.0);
                        for (_, path, _) in del.items.iter().take(5) {
                            ui.label(
                                RichText::new(truncate_path_tail(&path.to_string_lossy(), 54))
                                    .monospace()
                                    .size(11.3)
                                    .color(pal.text_secondary),
                            );
                        }
                        if del.items.len() > 5 {
                            ui.label(
                                RichText::new(format!(
                                    "{}{}{}",
                                    s.modal_and_more_prefix,
                                    del.items.len() - 5,
                                    s.modal_and_more_suffix
                                ))
                                .size(11.0)
                                .color(pal.text_muted),
                            );
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                format_bytes_unit(del.total_size, unit),
                                s.modal_reclaim_suffix
                            ))
                            .strong()
                            .size(13.0)
                            .color(pal.warning),
                        );
                    });

                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let del_btn = egui::Button::new(
                        RichText::new(s.modal_move_trash_btn)
                            .strong()
                            .size(12.8)
                            .color(Color32::WHITE),
                    )
                    .fill(pal.danger)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(132.0, 32.0));
                    if ui.add(del_btn).clicked() {
                        confirm = true;
                    }
                    let cancel_btn = egui::Button::new(
                        RichText::new(s.cancel)
                            .size(12.8)
                            .color(pal.text_secondary),
                    )
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border_hairline))
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(72.0, 32.0));
                    if ui.add(cancel_btn).clicked() {
                        cancel = true;
                    }
                });
            });

        if confirm {
            self.pending_delete = None;
            self.perform_confirmed_delete(del);
        } else if cancel {
            self.pending_delete = None;
        }
    }

    fn render_toast(&self, ctx: &egui::Context, pal: &Palette) {
        let Some((ref msg, is_err, started_at)) = self.toast else {
            return;
        };
        let accent = if is_err { pal.danger } else { pal.success };
        let elapsed = started_at.elapsed().as_secs_f32();
        let (slide_x, opacity) = if self.settings.animations {
            let enter = anim::ease_out_cubic((elapsed / 0.20).clamp(0.0, 1.0));
            let exit = if elapsed > 2.65 {
                1.0 - ((elapsed - 2.65) / 0.35).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if elapsed < 0.22 || elapsed > 2.62 {
                ctx.request_repaint();
            }
            (anim::lerp(14.0, -18.0, enter), (enter * exit).clamp(0.0, 1.0))
        } else {
            (-18.0, 1.0)
        };

        egui::Area::new(egui::Id::new("sleek_toast"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(slide_x, -34.0))
            .order(Order::Tooltip)
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                Frame::NONE
                    .fill(theme::with_alpha(pal.bg_elevated, 245))
                    .corner_radius(CornerRadius::same(12))
                    .stroke(Stroke::new(1.0_f32, theme::with_alpha(accent, 140)))
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            let p = ui.painter();
                            let c = r.center();
                            p.circle_filled(c, 7.0, accent);
                            if is_err {
                                p.text(
                                    c,
                                    Align2::CENTER_CENTER,
                                    "!",
                                    FontId::proportional(10.5),
                                    Color32::WHITE,
                                );
                            } else {
                                p.line_segment(
                                    [Pos2::new(c.x - 3.0, c.y), Pos2::new(c.x - 0.7, c.y + 2.5)],
                                    Stroke::new(1.8_f32, Color32::WHITE),
                                );
                                p.line_segment(
                                    [
                                        Pos2::new(c.x - 0.7, c.y + 2.5),
                                        Pos2::new(c.x + 3.4, c.y - 2.4),
                                    ],
                                    Stroke::new(1.8_f32, Color32::WHITE),
                                );
                            }
                            ui.label(RichText::new(msg).size(12.2).color(pal.text_primary));
                        });
                    });
            });
    }

    #[cfg(debug_assertions)]
    fn handle_debug_capture(&mut self, ctx: &egui::Context) {
        if self.demo_multiselect
            && !self.demo_multiselect_applied
            && self.active_scan.is_none()
            && !self.cached_layout.tiles.is_empty()
        {
            let mut picked = Vec::new();
            for t in &self.cached_layout.tiles {
                if matches!(t.kind, TileKind::Leaf) && !picked.contains(&t.node_id) {
                    picked.push(t.node_id);
                    if picked.len() >= 4 {
                        break;
                    }
                }
            }
            if !picked.is_empty() {
                self.selected_nodes.clear();
                self.selection_order.clear();
                for id in picked {
                    if self.selected_nodes.insert(id) {
                        self.selection_order.push(id);
                    }
                }
                self.selection_anchor = self.selection_order.first().copied();
                self.selection_focus = self.selection_order.last().copied();
                self.anim.dock_opened_at = Some(Instant::now() - Duration::from_secs(1));
                self.demo_multiselect_applied = true;
            }
        }

        let Some(out_path) = self.capture_bmp.clone() else {
            return;
        };
        self.capture_frames += 1;
        let ready = self.active_scan.is_none()
            && self.capture_frames >= 16
            && self.anim.home_entered_at.elapsed() >= Duration::from_millis(800)
            && self.anim.donut_entered_at.elapsed() >= Duration::from_millis(650)
            && self.anim.treemap_morph.is_none();
        if !self.capture_requested {
            if ready {
                self.capture_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::UserData::default(),
                ));
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        } else {
            let mut saved = false;
            ctx.input(|i| {
                for ev in &i.raw.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        let _ = save_color_image_bmp(image, &out_path);
                        saved = true;
                    }
                }
            });
            if saved || self.capture_frames > 140 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_storage_overview_card(
    ui: &mut egui::Ui,
    drives: &[DriveInfo],
    width: f32,
    pal: &Palette,
    lang: Language,
    unit: SizeUnit,
    bar_progress: f32,
) -> (Option<PathBuf>, bool) {
    let s = i18n::tr(lang);
    let mut clicked_drive: Option<PathBuf> = None;
    let mut refresh_clicked = false;

    let total_bytes: u64 = drives.iter().map(|d| d.total_bytes).sum();
    let used_bytes: u64 = drives.iter().map(|d| d.used_bytes).sum();
    let free_bytes: u64 = drives.iter().map(|d| d.free_bytes).sum();
    let used_pct = if total_bytes > 0 {
        (used_bytes as f64 / total_bytes as f64) * 100.0
    } else {
        0.0
    };

    Frame::NONE
        .fill(pal.bg_card)
        .corner_radius(CornerRadius::same(16))
        .stroke(Stroke::new(1.0_f32, pal.border_hairline))
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width((width - 38.0).max(240.0));

            // Top Telemetry Numbers Row (vertically centered)
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 32.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(format_bytes_unit(used_bytes, unit))
                            .strong()
                            .size(25.0)
                            .color(pal.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("/ {}", format_bytes_unit(total_bytes, unit)))
                            .size(13.5)
                            .color(pal.text_muted),
                    );
                    let pct_col = if used_pct > 88.0 {
                        pal.danger
                    } else if used_pct > 72.0 {
                        pal.warning
                    } else {
                        pal.accent
                    };
                    Frame::NONE
                        .fill(theme::with_alpha(pct_col, 28))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{used_pct:.0}%"))
                                    .strong()
                                    .size(11.5)
                                    .color(pct_col),
                            );
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if refresh_icon_button(ui, pal)
                            .on_hover_text(s.refresh)
                            .clicked()
                        {
                            refresh_clicked = true;
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                format_bytes_unit(free_bytes, unit),
                                s.free_space
                            ))
                            .size(12.2)
                            .color(pal.text_secondary),
                        );
                    });
                },
            );

            ui.add_space(12.0);

            // Interactive Segmented Multi-Drive Capacity Bar
            let bar_w = ui.available_width();
            let bar_h = 22.0;
            let (bar_rect, bar_resp) =
                ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::click());
            let p = ui.painter();

            // Recessed track representing total pool (unfilled = total free space)
            p.rect(
                bar_rect,
                CornerRadius::same(8),
                pal.bg_pill_track,
                Stroke::new(1.0_f32, pal.border_hairline),
                StrokeKind::Inside,
            );

            let inner = bar_rect.shrink(2.0);
            let hover_pos = bar_resp.hover_pos();
            let mut hovered_tip: Option<String> = None;

            if total_bytes > 0 {
                let mut cur_x = inner.min.x;
                let usable_w = inner.width();
                for (idx, drv) in drives.iter().enumerate() {
                    if drv.used_bytes == 0 {
                        continue;
                    }
                    let frac = (drv.used_bytes as f64 / total_bytes as f64) as f32;
                    let seg_w = (usable_w * frac * bar_progress).max(4.0);
                    let end_x = (cur_x + seg_w).min(inner.max.x);
                    if end_x <= cur_x + 1.0 {
                        continue;
                    }
                    let seg_rect = Rect::from_min_max(
                        Pos2::new(cur_x, inner.min.y),
                        Pos2::new((end_x - 2.0).max(cur_x + 2.0), inner.max.y),
                    );
                    let is_hov = hover_pos.map_or(false, |hp| seg_rect.contains(hp));
                    let mut col = pal.branch_color(idx);
                    if is_hov {
                        col = theme::brighten(col, 0.16);
                        let title = if drv.label.is_empty() {
                            i18n::drive_kind_label(drv.drive_type, lang)
                        } else {
                            drv.label.as_str()
                        };
                        hovered_tip = Some(format!(
                            "{} {} · {} / {} ({:.0}%)",
                            drv.letter,
                            title,
                            format_bytes_unit(drv.used_bytes, unit),
                            format_bytes_unit(drv.total_bytes, unit),
                            drv.used_ratio() * 100.0
                        ));
                    }
                    theme::paint_rounded_gradient_rect(
                        p,
                        seg_rect,
                        5.0,
                        theme::brighten(col, 0.16),
                        col,
                        theme::darken(col, 0.18),
                        theme::darken(col, 0.08),
                    );
                    if seg_rect.width() >= 40.0 {
                        p.text(
                            seg_rect.center(),
                            Align2::CENTER_CENTER,
                            &drv.letter,
                            FontId::proportional(10.8),
                            theme::text_color_on(col),
                        );
                    }
                    if bar_resp.clicked() && is_hov {
                        clicked_drive = Some(drv.root.clone());
                    }
                    cur_x = end_x;
                }
            }
            if let Some(tip) = hovered_tip {
                bar_resp.on_hover_text(tip);
            }

            ui.add_space(10.0);

            // Compact Visual Legend Dots
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(14.0, 4.0);
                for (idx, drv) in drives.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dr.center(), 3.6, pal.branch_color(idx));
                        ui.label(
                            RichText::new(&drv.letter)
                                .strong()
                                .size(11.2)
                                .color(pal.text_primary),
                        );
                        ui.label(
                            RichText::new(format_bytes_unit(drv.used_bytes, unit))
                                .size(11.0)
                                .color(pal.text_muted),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let (dr, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_stroke(
                        dr.center(),
                        3.4,
                        Stroke::new(1.2_f32, pal.text_muted),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} {}",
                            s.free_space,
                            format_bytes_unit(free_bytes, unit)
                        ))
                        .size(11.0)
                        .color(pal.text_muted),
                    );
                });
            });
        });

    (clicked_drive, refresh_clicked)
}

#[allow(clippy::too_many_arguments)]
fn render_donut_drive_card(
    ui: &mut egui::Ui,
    drv: &DriveInfo,
    drive_idx: usize,
    width: f32,
    pal: &Palette,
    lang: Language,
    unit: SizeUnit,
    ring_progress: f32,
    animated: bool,
) -> bool {
    let s = i18n::tr(lang);
    let height = 114.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hov_t = ui.ctx().animate_bool_with_time(
        Id::new(("drive_card_hov", &drv.letter)),
        resp.hovered(),
        if animated { 0.16 } else { 0.0 },
    );
    let hov_e = anim::ease_out_cubic(hov_t);
    let painter = ui.painter();

    let bg = theme::blend(pal.bg_card, pal.bg_card_hover, hov_e);
    let border = theme::blend(pal.border_hairline, pal.border_glow, hov_e);

    painter.rect(
        rect,
        CornerRadius::same(16),
        bg,
        Stroke::new(anim::lerp(1.0_f32, 1.35_f32, hov_e), border),
        StrokeKind::Inside,
    );

    let ratio = drv.used_ratio();
    let shown_ratio = ratio * ring_progress;
    let base_col = pal.branch_color(drive_idx);
    let ring_color = if ratio > 0.88 {
        pal.danger
    } else if ratio > 0.76 {
        pal.warning
    } else {
        base_col
    };

    let ring_center = Pos2::new(rect.min.x + 56.0, rect.center().y);
    if hov_e > 0.02 && pal.dark {
        let glow_r = anim::lerp(36.0, 52.0, hov_e);
        theme::paint_ambient_glow(
            painter,
            ring_center,
            glow_r,
            glow_r,
            theme::with_alpha(ring_color, (38.0 * hov_e) as u8),
        );
    }

    let radius = 31.0;
    let thickness = 8.2;
    theme::paint_ring_arc(
        painter,
        ring_center,
        radius,
        thickness,
        0.0,
        1.0,
        if pal.dark {
            Color32::from_rgb(28, 34, 48)
        } else {
            Color32::from_rgb(228, 234, 244)
        },
    );
    theme::paint_ring_arc(
        painter,
        ring_center,
        radius,
        thickness,
        0.0,
        shown_ratio,
        ring_color,
    );

    painter.text(
        ring_center,
        Align2::CENTER_CENTER,
        format!("{:.0}%", shown_ratio * 100.0),
        FontId::proportional(14.0),
        pal.text_primary,
    );

    let text_x = rect.min.x + 104.0;
    let right_x = rect.max.x - 18.0;

    let title = if drv.label.is_empty() {
        i18n::drive_kind_label(drv.drive_type, lang).to_string()
    } else {
        drv.label.clone()
    };
    let top_y = rect.min.y + 24.0;

    // Color-synced drive dot + title + letter badge
    painter.circle_filled(Pos2::new(text_x + 3.5, top_y), 3.6, base_col);
    let title_x = text_x + 14.0;
    let title_g = painter.layout_no_wrap(
        truncate_chars(&title, 18),
        FontId::proportional(14.5),
        pal.text_primary,
    );
    painter.galley(
        Pos2::new(title_x, top_y - title_g.size().y * 0.5),
        title_g.clone(),
        pal.text_primary,
    );

    let badge_x = title_x + title_g.size().x + 8.0;
    let badge_r = Rect::from_center_size(Pos2::new(badge_x + 15.0, top_y), Vec2::new(30.0, 19.0));
    painter.rect_filled(badge_r, CornerRadius::same(6), theme::with_alpha(base_col, 32));
    painter.text(
        badge_r.center(),
        Align2::CENTER_CENTER,
        &drv.letter,
        FontId::proportional(11.0),
        base_col,
    );

    if !drv.fs_name.is_empty() {
        painter.text(
            Pos2::new(right_x, top_y),
            Align2::RIGHT_CENTER,
            &drv.fs_name,
            FontId::monospace(10.8),
            pal.text_muted,
        );
    }

    let mid_y = rect.center().y + 3.0;
    let used_g = painter.layout_no_wrap(
        format_bytes_unit(drv.used_bytes, unit),
        FontId::proportional(18.5),
        pal.text_primary,
    );
    painter.galley(
        Pos2::new(text_x, mid_y - used_g.size().y * 0.5),
        used_g.clone(),
        pal.text_primary,
    );
    painter.text(
        Pos2::new(text_x + used_g.size().x + 6.0, mid_y + 2.0),
        Align2::LEFT_CENTER,
        format!("/ {}", format_bytes_unit(drv.total_bytes, unit)),
        FontId::proportional(12.2),
        pal.text_muted,
    );

    let bot_y = rect.max.y - 22.0;
    painter.text(
        Pos2::new(text_x, bot_y),
        Align2::LEFT_CENTER,
        format!("{} {}", s.free_space, format_bytes_unit(drv.free_bytes, unit)),
        FontId::proportional(12.0),
        pal.text_secondary,
    );
    // Smooth subtle arrow nudge on hover
    let arrow_x = right_x + anim::lerp(0.0, 4.5, hov_e);
    painter.text(
        Pos2::new(arrow_x, bot_y),
        Align2::RIGHT_CENTER,
        "→",
        FontId::proportional(14.0),
        theme::blend(pal.text_muted, pal.accent, hov_e),
    );

    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn paint_luminous_tile(
    painter: &egui::Painter,
    tree: &FileTree,
    tile: &TreemapTile,
    zoom_total: u64,
    pal: &Palette,
    color_mode: ColorMode,
    highlight_mode: bool,
    is_hovered: bool,
    rounded: bool,
    show_pct: bool,
    morph_t: f32,
    lang: Language,
    unit: SizeUnit,
) {
    let label_alpha = ((morph_t - 0.28) / 0.72).clamp(0.0, 1.0);
    let s = i18n::tr(lang);
    let node = tree.node(tile.node_id);
    let hue = match color_mode {
        ColorMode::VividFolders => pal.branch_color(tile.branch_idx),
        ColorMode::ByCategory => {
            if tile.is_dir {
                pal.branch_color(tile.branch_idx)
            } else {
                pal.category_color(tile.category)
            }
        }
    };

    match tile.kind {
        TileKind::FolderContainer => {
            let r = tile.rect.shrink(1.5);
            let mut bg = if pal.dark {
                theme::blend(pal.bg_surface, hue, 0.14)
            } else {
                theme::blend(pal.bg_surface, hue, 0.10)
            };
            if is_hovered {
                bg = theme::brighten(bg, 0.06);
            }
            let border = theme::with_alpha(hue, if pal.dark { 72 } else { 95 });

            painter.rect(
                r,
                CornerRadius::same(if rounded { 7 } else { 0 }),
                bg,
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );

            if let Some(hrect) = tile.header_rect {
                let cy = hrect.center().y;
                painter.circle_filled(Pos2::new(hrect.min.x + 9.0, cy), 3.4, hue);

                let show_size = hrect.width() >= 130.0;
                let size_w = if show_size {
                    let g = painter.layout_no_wrap(
                        format_bytes_unit(tile.size, unit),
                        FontId::proportional(11.0),
                        pal.text_secondary,
                    );
                    let w = g.size().x + 10.0;
                    painter.galley(
                        Pos2::new(hrect.max.x - w + 2.0, cy - g.size().y * 0.5),
                        g,
                        pal.text_secondary,
                    );
                    w
                } else {
                    4.0
                };

                let name_x = hrect.min.x + 18.0;
                let max_name_w = (hrect.max.x - size_w - name_x - 4.0).max(16.0);
                let font = FontId::proportional(if tile.depth == 0 { 12.2 } else { 11.4 });
                let fitted = fit_label_to_width(painter, node.name.as_ref(), &font, max_name_w);
                painter.text(
                    Pos2::new(name_x, cy),
                    Align2::LEFT_CENTER,
                    fitted,
                    font,
                    pal.text_primary,
                );
            }
        }
        TileKind::OtherBucket { count } => {
            let r = tile.rect.shrink(1.6);
            let mut fill = if pal.dark {
                Color32::from_rgb(20, 25, 36)
            } else {
                Color32::from_rgb(224, 231, 241)
            };
            if is_hovered {
                fill = theme::brighten(fill, 0.08);
            }
            painter.rect(
                r,
                CornerRadius::same(if rounded { 5 } else { 0 }),
                fill,
                Stroke::new(1.0_f32, pal.border_hairline),
                StrokeKind::Inside,
            );
            if r.width() >= 52.0 && r.height() >= 20.0 {
                let lbl = if r.width() >= 118.0 {
                    format!(
                        "{}{}{} · {}",
                        s.other_items_prefix,
                        format_count(count as u64),
                        s.other_items_suffix,
                        format_bytes_unit(tile.size, unit)
                    )
                } else {
                    format!("+ {count}")
                };
                let font = FontId::proportional(10.8);
                let fitted = fit_label_to_width(painter, &lbl, &font, r.width() - 8.0);
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    fitted,
                    font,
                    pal.text_muted,
                );
            }
        }
        TileKind::Leaf => {
            let r = tile.rect.shrink(1.6);
            if r.width() < 2.0 || r.height() < 2.0 {
                return;
            }

            let mut base = match color_mode {
                ColorMode::VividFolders => {
                    let shift = ((tile.name_hash & 0x1F) as f32 / 31.0 - 0.5) * 0.24;
                    let depth_cool = (tile.depth as f32) * 0.06;
                    let c = if shift >= 0.0 {
                        theme::brighten(hue, shift * 0.7)
                    } else {
                        theme::darken(hue, -shift)
                    };
                    theme::darken(c, depth_cool)
                }
                ColorMode::ByCategory => {
                    let c = if tile.is_dir {
                        theme::blend(pal.category_color(FileCategory::Folder), hue, 0.35)
                    } else {
                        pal.category_color(tile.category)
                    };
                    let shift = ((tile.name_hash & 0xF) as f32 / 15.0 - 0.5) * 0.16;
                    if shift >= 0.0 {
                        theme::brighten(c, shift)
                    } else {
                        theme::darken(c, -shift)
                    }
                }
            };

            if highlight_mode && !tile.matches_filter {
                base = theme::blend(base, pal.bg_void, 0.78);
            } else if is_hovered {
                base = theme::brighten(base, 0.16);
            }

            let tl = theme::brighten(base, if pal.dark { 0.16 } else { 0.18 });
            let tr = theme::brighten(base, 0.03);
            let bl = theme::darken(base, 0.06);
            let br = theme::darken(base, if pal.dark { 0.25 } else { 0.14 });
            let corner_r = if !rounded {
                0.0
            } else if r.width() > 48.0 && r.height() > 36.0 {
                6.0
            } else {
                3.5
            };
            theme::paint_rounded_gradient_rect(painter, r, corner_r, tl, tr, br, bl);

            if r.width() >= 24.0 && r.height() >= 18.0 {
                let sheen = Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    if highlight_mode && !tile.matches_filter {
                        10
                    } else if pal.dark {
                        54
                    } else {
                        92
                    },
                );
                let inset = if rounded {
                    corner_r.min(r.width() * 0.25)
                } else {
                    1.0
                };
                painter.line_segment(
                    [
                        Pos2::new(r.min.x + inset, r.min.y + 0.9),
                        Pos2::new(r.max.x - inset, r.min.y + 0.9),
                    ],
                    Stroke::new(1.0_f32, sheen),
                );
            }

            if highlight_mode && tile.matches_filter {
                painter.rect_stroke(
                    r,
                    CornerRadius::same(if rounded { 4 } else { 0 }),
                    Stroke::new(1.5_f32, Color32::from_rgb(255, 245, 180)),
                    StrokeKind::Inside,
                );
            }

            let pad = r.shrink(6.0);
            if label_alpha > 0.05 && pad.width() >= 36.0 && pad.height() >= 18.0 {
                let raw_text_col = if highlight_mode && !tile.matches_filter {
                    pal.text_muted
                } else {
                    theme::text_color_on(base)
                };
                let text_col = theme::with_alpha(raw_text_col, (raw_text_col.a() as f32 * label_alpha) as u8);
                let sub_col = theme::with_alpha(raw_text_col, (200.0 * label_alpha) as u8);

                if pad.width() >= 140.0 && pad.height() >= 64.0 {
                    let tf = FontId::proportional(14.5);
                    let sf = FontId::proportional(11.8);
                    let name = fit_label_to_width(painter, node.name.as_ref(), &tf, pad.width());
                    let sub_raw = if show_pct {
                        let pct = (tile.size as f64 / zoom_total as f64) * 100.0;
                        format!("{}  ·  {:.1}%", format_bytes_unit(tile.size, unit), pct)
                    } else {
                        format_bytes_unit(tile.size, unit)
                    };
                    let sub = fit_label_to_width(painter, &sub_raw, &sf, pad.width());
                    painter.text(
                        Pos2::new(pad.center().x, pad.center().y - 10.0),
                        Align2::CENTER_CENTER,
                        name,
                        tf,
                        text_col,
                    );
                    painter.text(
                        Pos2::new(pad.center().x, pad.center().y + 10.0),
                        Align2::CENTER_CENTER,
                        sub,
                        sf,
                        sub_col,
                    );
                } else if pad.width() >= 84.0 && pad.height() >= 38.0 {
                    let tf = FontId::proportional(12.2);
                    let sf = FontId::proportional(10.6);
                    let name = fit_label_to_width(painter, node.name.as_ref(), &tf, pad.width());
                    let sub = fit_label_to_width(
                        painter,
                        &format_bytes_unit(tile.size, unit),
                        &sf,
                        pad.width(),
                    );
                    painter.text(
                        Pos2::new(pad.center().x, pad.center().y - 7.5),
                        Align2::CENTER_CENTER,
                        name,
                        tf,
                        text_col,
                    );
                    painter.text(
                        Pos2::new(pad.center().x, pad.center().y + 7.5),
                        Align2::CENTER_CENTER,
                        sub,
                        sf,
                        sub_col,
                    );
                } else {
                    let tf = FontId::proportional(10.8);
                    let name = fit_label_to_width(painter, node.name.as_ref(), &tf, pad.width());
                    painter.text(pad.center(), Align2::CENTER_CENTER, name, tf, text_col);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_glass_tooltip(
    ctx: &egui::Context,
    tree: &FileTree,
    tile: &TreemapTile,
    zoom_root: NodeId,
    draw_pos: Pos2,
    alpha: f32,
    pal: &Palette,
    color_mode: ColorMode,
    lang: Language,
    unit: SizeUnit,
) {
    let s = i18n::tr(lang);
    let node = tree.node(tile.node_id);
    let full_path = tree.full_path(tile.node_id);
    let zoom_total = tree.node(zoom_root).size.max(1);
    let pct_zoom = (tile.size as f64 / zoom_total as f64) * 100.0;
    let tip_w = 300.0;

    let accent = match color_mode {
        ColorMode::VividFolders => pal.branch_color(tile.branch_idx),
        ColorMode::ByCategory => {
            if tile.is_dir {
                pal.accent
            } else {
                pal.category_color(tile.category)
            }
        }
    };

    egui::Area::new(egui::Id::new("glass_hover_tooltip"))
        .fixed_pos(draw_pos)
        .order(Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            ui.multiply_opacity(alpha);
            Frame::NONE
                .fill(theme::with_alpha(pal.bg_elevated, 246))
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                .inner_margin(Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(
                        0,
                        0,
                        0,
                        if pal.dark { 150 } else { 32 },
                    ),
                })
                .show(ui, |ui| {
                    ui.set_max_width(tip_w);

                    ui.horizontal(|ui| {
                        let (dr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(dr.center(), 4.2, accent);
                        let title = match tile.kind {
                            TileKind::OtherBucket { count } => {
                                format!(
                                    "{} {}{}{}",
                                    node.name,
                                    s.other_items_prefix,
                                    format_count(count as u64),
                                    s.other_items_suffix
                                )
                            }
                            _ => node.name.to_string(),
                        };
                        ui.label(
                            RichText::new(truncate_chars(&title, 30))
                                .strong()
                                .size(13.2)
                                .color(pal.text_primary),
                        );
                    });

                    ui.add_space(4.0);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format_bytes_unit(tile.size, unit))
                                .strong()
                                .size(16.0)
                                .color(accent),
                        );
                        ui.label(
                            RichText::new(format!("({pct_zoom:.1}%)"))
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                    });

                    let (br, _) =
                        ui.allocate_exact_size(Vec2::new(tip_w - 24.0, 4.0), Sense::hover());
                    ui.painter()
                        .rect_filled(br, CornerRadius::same(2), pal.bg_pill_track);
                    let fw = (br.width() * (pct_zoom as f32 / 100.0).clamp(0.0, 1.0)).max(3.0);
                    ui.painter().rect_filled(
                        Rect::from_min_size(br.min, Vec2::new(fw, br.height())),
                        CornerRadius::same(2),
                        accent,
                    );

                    ui.add_space(5.0);

                    if node.is_dir && !matches!(tile.kind, TileKind::OtherBucket { .. }) {
                        ui.label(
                            RichText::new(format!(
                                "{} {} · {} {} · {}",
                                format_count(node.file_count),
                                s.files_unit,
                                format_count(node.dir_count),
                                s.folders_unit,
                                format_timestamp(node.modified)
                            ))
                            .size(11.0)
                            .color(pal.text_secondary),
                        );
                    } else if !node.is_dir {
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                i18n::category_label(node.category, lang),
                                format_timestamp(node.modified)
                            ))
                            .size(11.0)
                            .color(pal.text_secondary),
                        );
                    }

                    ui.label(
                        RichText::new(truncate_path_tail(&full_path.to_string_lossy(), 46))
                            .monospace()
                            .size(10.2)
                            .color(pal.text_muted),
                    );
                });
        });
}

fn render_node_context_menu(
    ui: &mut egui::Ui,
    node_id: NodeId,
    is_dir: bool,
    lang: Language,
    deferred: &mut Vec<DeferredAction>,
) {
    let s = i18n::tr(lang);
    if is_dir {
        if ui.button(s.ctx_zoom).clicked() {
            deferred.push(DeferredAction::ZoomTo(node_id));
            ui.close_menu();
        }
        if ui.button(s.ctx_rescan_sub).clicked() {
            deferred.push(DeferredAction::ScanSubfolder(node_id));
            ui.close_menu();
        }
        ui.separator();
    }
    if ui.button(s.ctx_explorer).clicked() {
        deferred.push(DeferredAction::OpenExplorer(node_id));
        ui.close_menu();
    }
    if ui.button(s.ctx_terminal).clicked() {
        deferred.push(DeferredAction::OpenTerminal(node_id));
        ui.close_menu();
    }
    if ui.button(s.ctx_copy_path).clicked() {
        deferred.push(DeferredAction::CopyPath(node_id));
        ui.close_menu();
    }
    ui.separator();
    if ui.button(s.ctx_select_all).clicked() {
        deferred.push(DeferredAction::SelectAll);
        ui.close_menu();
    }
    if node_id != NodeId::ROOT {
        ui.separator();
        if ui
            .button(RichText::new(s.ctx_trash).color(Color32::from_rgb(244, 63, 94)))
            .clicked()
        {
            deferred.push(DeferredAction::RequestDelete(node_id));
            ui.close_menu();
        }
    }
}

fn render_batch_context_menu(
    ui: &mut egui::Ui,
    eff_nodes: &[NodeId],
    lang: Language,
    deferred: &mut Vec<DeferredAction>,
) {
    let s = i18n::tr(lang);
    let count = eff_nodes.len();
    if ui
        .button(format!("{}{}", count, s.ctx_copy_paths_suffix))
        .clicked()
    {
        deferred.push(DeferredAction::CopySelectedPaths);
        ui.close_menu();
    }
    ui.separator();
    if ui.button(s.ctx_select_all).clicked() {
        deferred.push(DeferredAction::SelectAll);
        ui.close_menu();
    }
    if ui.button(s.ctx_clear_selection).clicked() {
        deferred.push(DeferredAction::ClearSelection);
        ui.close_menu();
    }
    let deletable: Vec<NodeId> = eff_nodes
        .iter()
        .copied()
        .filter(|&id| id != NodeId::ROOT)
        .collect();
    if !deletable.is_empty() {
        ui.separator();
        if ui
            .button(
                RichText::new(format!("{}{}", deletable.len(), s.ctx_trash_multi_suffix))
                    .color(Color32::from_rgb(244, 63, 94)),
            )
            .clicked()
        {
            deferred.push(DeferredAction::RequestDeleteNodes(deletable));
            ui.close_menu();
        }
    }
}

/// Removes selected descendants whenever an ancestor folder is already selected,
/// preventing double-counted sizes or redundant Recycle Bin delete attempts.
pub(crate) fn deduplicate_selection(
    tree: &FileTree,
    order: &[NodeId],
    selected: &HashSet<NodeId>,
) -> Vec<NodeId> {
    let mut out = Vec::with_capacity(order.len());
    for &id in order {
        if id.idx() >= tree.nodes.len() || !selected.contains(&id) {
            continue;
        }
        let mut covered_by_ancestor = false;
        let mut cur = tree.node(id).parent;
        while let Some(pid) = cur {
            if selected.contains(&pid) {
                covered_by_ancestor = true;
                break;
            }
            cur = tree.node(pid).parent;
        }
        if !covered_by_ancestor {
            out.push(id);
        }
    }
    out
}

/// Returns the inclusive slice of visible list IDs between `anchor` and `target`.
pub(crate) fn range_select_ids(
    list: &[NodeId],
    anchor: NodeId,
    target: NodeId,
) -> Option<Vec<NodeId>> {
    let a = list.iter().position(|&id| id == anchor)?;
    let b = list.iter().position(|&id| id == target)?;
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    Some(list[lo..=hi].to_vec())
}

/// Smart nested marquee hit test:
/// - Leaf tiles match on any intersection with `marquee_rect`.
/// - Folder containers match only when fully enclosed OR when their header bar intersects,
///   so dragging across files inside a folder selects those files without grabbing the parent folder.
/// - Results are ancestor-deduplicated to avoid overlapping folder+child selection.
pub(crate) fn marquee_hit_nodes(
    tree: &FileTree,
    layout: &TreemapLayout,
    marquee_rect: Rect,
) -> Vec<NodeId> {
    let mut raw_set = HashSet::new();
    let mut raw_order = Vec::new();
    for tile in &layout.tiles {
        let hit = match tile.kind {
            TileKind::OtherBucket { .. } => false,
            TileKind::Leaf => tile.rect.intersects(marquee_rect),
            TileKind::FolderContainer => {
                marquee_rect.contains_rect(tile.rect)
                    || tile.header_rect.map_or(false, |hr| hr.intersects(marquee_rect))
            }
        };
        if hit && raw_set.insert(tile.node_id) {
            raw_order.push(tile.node_id);
        }
    }
    deduplicate_selection(tree, &raw_order, &raw_set)
}

fn paint_brand_mark(painter: &egui::Painter, rect: Rect, pal: &Palette) {
    let g = 2.0;
    let w = rect.width();
    let h = rect.height();
    let x0 = rect.min.x;
    let y0 = rect.min.y;
    let split_x = w * 0.56;
    let split_y = h * 0.56;

    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(x0, y0),
            Pos2::new(x0 + split_x - g * 0.5, y0 + split_y - g * 0.5),
        ),
        CornerRadius::same(3),
        pal.accent,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(x0 + split_x + g * 0.5, y0),
            Pos2::new(x0 + w, y0 + h - g * 0.5),
        ),
        CornerRadius::same(3),
        pal.accent_2,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(x0, y0 + split_y + g * 0.5),
            Pos2::new(x0 + split_x - g * 0.5, y0 + h),
        ),
        CornerRadius::same(3),
        Color32::from_rgb(236, 88, 124),
    );
}

fn paint_v_divider(ui: &mut egui::Ui, pal: &Palette) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(r.center().x, r.min.y), Pos2::new(r.center().x, r.max.y)],
        Stroke::new(1.0_f32, pal.border_hairline),
    );
}

fn ghost_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    pal: &Palette,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(12.2)
            .color(if active { pal.accent } else { pal.text_secondary }),
    )
    .fill(if active {
        pal.accent_soft
    } else {
        Color32::TRANSPARENT
    })
    .stroke(if active {
        Stroke::new(1.0_f32, theme::with_alpha(pal.accent, 110))
    } else {
        Stroke::NONE
    })
    .corner_radius(CornerRadius::same(14))
    .min_size(Vec2::new(0.0, 26.0));
    ui.add(btn)
}

fn icon_ghost_btn(
    ui: &mut egui::Ui,
    glyph: &str,
    enabled: bool,
    pal: &Palette,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(glyph).size(13.5).color(if enabled {
            pal.text_secondary
        } else {
            theme::with_alpha(pal.text_muted, 80)
        }),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(26.0, 26.0));
    ui.add_enabled(enabled, btn)
}

/// Custom-painted crisp 6-tooth mechanical cog icon button (distinct from Sun icon)
fn gear_icon_button(ui: &mut egui::Ui, active: bool, pal: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    let p = ui.painter();
    if active || resp.hovered() {
        p.rect_filled(
            rect,
            CornerRadius::same(8),
            if active { pal.accent_soft } else { pal.row_hover },
        );
    }
    let col = if active {
        pal.accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    let c = rect.center();
    // Double-ring mechanical cog: outer casing + hollow center axle + 6 chunky flat teeth
    p.circle_stroke(c, 4.9, Stroke::new(1.7_f32, col));
    p.circle_stroke(c, 1.9, Stroke::new(1.15_f32, col));
    for i in 0..6 {
        let a = (i as f32 / 6.0) * TAU + (TAU / 12.0);
        let (sa, ca) = a.sin_cos();
        p.line_segment(
            [
                Pos2::new(c.x + ca * 4.8, c.y + sa * 4.8),
                Pos2::new(c.x + ca * 6.8, c.y + sa * 6.8),
            ],
            Stroke::new(2.3_f32, col),
        );
    }
    resp
}

/// Custom-painted Shield button: emerald `Admin` pill when elevated,
/// or subtle shield trigger to elevate via UAC when running standard.
fn admin_shield_button(
    ui: &mut egui::Ui,
    is_admin: bool,
    badge_label: &str,
    pal: &Palette,
) -> egui::Response {
    if is_admin {
        let g = ui
            .painter()
            .layout_no_wrap(badge_label.to_string(), FontId::monospace(10.5), pal.success);
        let w = g.size().x + 28.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(12),
            theme::with_alpha(pal.success, 24),
            Stroke::new(1.0_f32, theme::with_alpha(pal.success, 100)),
            StrokeKind::Inside,
        );
        paint_shield_icon(p, Pos2::new(rect.min.x + 12.0, rect.center().y), pal.success, true);
        p.galley(
            Pos2::new(rect.min.x + 21.0, rect.center().y - g.size().y * 0.5),
            g,
            pal.success,
        );
        resp
    } else {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, CornerRadius::same(8), theme::with_alpha(pal.warning, 26));
        }
        let col = if resp.hovered() {
            pal.warning
        } else {
            pal.text_secondary
        };
        paint_shield_icon(p, rect.center(), col, false);
        resp
    }
}

fn paint_shield_icon(p: &egui::Painter, c: Pos2, col: Color32, checked: bool) {
    let pts = vec![
        Pos2::new(c.x, c.y - 6.2),
        Pos2::new(c.x + 5.2, c.y - 4.0),
        Pos2::new(c.x + 4.8, c.y + 1.0),
        Pos2::new(c.x, c.y + 6.2),
        Pos2::new(c.x - 4.8, c.y + 1.0),
        Pos2::new(c.x - 5.2, c.y - 4.0),
    ];
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.35_f32, col)));
    if checked {
        p.line_segment(
            [Pos2::new(c.x - 2.2, c.y + 0.1), Pos2::new(c.x - 0.5, c.y + 1.9)],
            Stroke::new(1.4_f32, col),
        );
        p.line_segment(
            [Pos2::new(c.x - 0.5, c.y + 1.9), Pos2::new(c.x + 2.4, c.y - 1.6)],
            Stroke::new(1.4_f32, col),
        );
    }
}

/// Custom-painted Sun / Solid Crescent Moon toggle button (unmistakably distinct from Gear)
fn theme_icon_button(ui: &mut egui::Ui, is_dark: bool, pal: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    let p = ui.painter();
    let c = rect.center();

    if is_dark {
        // Warm solid-disc Sun icon (switches Dark -> Light)
        if resp.hovered() {
            p.rect_filled(
                rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(251, 191, 36, 26),
            );
        }
        let sun_col = if resp.hovered() {
            Color32::from_rgb(252, 211, 77)
        } else {
            Color32::from_rgb(240, 198, 108)
        };
        // Solid bright sun core + clearly detached 8 radiating rays
        p.circle_filled(c, 3.6, sun_col);
        for i in 0..8 {
            let a = (i as f32 / 8.0) * TAU;
            let (sa, ca) = a.sin_cos();
            p.line_segment(
                [
                    Pos2::new(c.x + ca * 5.6, c.y + sa * 5.6),
                    Pos2::new(c.x + ca * 7.5, c.y + sa * 7.5),
                ],
                Stroke::new(1.35_f32, sun_col),
            );
        }
    } else {
        // Pure GPU-filled Crescent Moon (switches Light -> Dark)
        if resp.hovered() {
            p.rect_filled(
                rect,
                CornerRadius::same(8),
                theme::with_alpha(pal.accent_2, 24),
            );
        }
        let moon_col = if resp.hovered() {
            pal.accent_2
        } else {
            Color32::from_rgb(76, 86, 120)
        };
        paint_crescent_moon(p, c, moon_col);
    }
    resp
}

/// Renders a mathematically exact filled Crescent Moon via a GPU triangle-strip Mesh.
fn paint_crescent_moon(p: &egui::Painter, c: Pos2, col: Color32) {
    let r_out = 6.6_f32;
    let r_cut = 5.3_f32;
    let dx = 3.1_f32;
    let dy = -2.2_f32;
    let d = (dx * dx + dy * dy).sqrt();
    let phi = dy.atan2(dx);
    let cos_a = ((r_out * r_out + d * d - r_cut * r_cut) / (2.0 * r_out * d)).clamp(-1.0, 1.0);
    let alpha = cos_a.acos();

    let theta1 = phi + alpha;
    let theta2 = phi - alpha + TAU;

    let pa = Vec2::new(r_out * theta1.cos(), r_out * theta1.sin());
    let pb = Vec2::new(r_out * theta2.cos(), r_out * theta2.sin());

    // Exact inner cutout arc angles aligned around the interior direction (phi + PI)
    let mid = phi + std::f32::consts::PI;
    let wrap_near = |ang: f32, target: f32| -> f32 {
        let mut a = ang;
        while a - target > std::f32::consts::PI {
            a -= TAU;
        }
        while a - target < -std::f32::consts::PI {
            a += TAU;
        }
        a
    };
    let psi1 = wrap_near((pa.y - dy).atan2(pa.x - dx), mid);
    let psi2 = wrap_near((pb.y - dy).atan2(pb.x - dx), mid);

    let steps = 18usize;
    let mut mesh = egui::Mesh::default();
    let uv = egui::epaint::WHITE_UV;

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let th = theta1 + (theta2 - theta1) * t;
        let ps = psi1 + (psi2 - psi1) * t;
        let outer = Pos2::new(c.x + r_out * th.cos(), c.y + r_out * th.sin());
        let inner = Pos2::new(c.x + dx + r_cut * ps.cos(), c.y + dy + r_cut * ps.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: outer,
            uv,
            color: col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: inner,
            uv,
            color: col,
        });
    }
    for i in 0..steps {
        let k = (i * 2) as u32;
        mesh.indices.extend_from_slice(&[k, k + 2, k + 3, k, k + 3, k + 1]);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn paint_search_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let lens_c = Pos2::new(c.x - 1.3, c.y - 1.3);
    p.circle_stroke(lens_c, 4.3, Stroke::new(1.4_f32, col));
    p.line_segment(
        [
            Pos2::new(lens_c.x + 3.1, lens_c.y + 3.1),
            Pos2::new(c.x + 5.2, c.y + 5.2),
        ],
        Stroke::new(1.6_f32, col),
    );
}

fn paint_refresh_icon(p: &egui::Painter, c: Pos2, col: Color32) {
    let r = 5.2;
    let steps = 14;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = -0.35 + (i as f32 / steps as f32) * (TAU * 0.78);
        pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
    }
    p.add(egui::Shape::line(pts, Stroke::new(1.4_f32, col)));
    // Tiny crisp arrowhead at arc start
    let tip = Pos2::new(c.x + (-0.35_f32).cos() * r, c.y + (-0.35_f32).sin() * r);
    p.line_segment(
        [tip, Pos2::new(tip.x - 3.6, tip.y - 0.5)],
        Stroke::new(1.4_f32, col),
    );
    p.line_segment(
        [tip, Pos2::new(tip.x + 0.3, tip.y - 3.6)],
        Stroke::new(1.4_f32, col),
    );
}

fn refresh_icon_button(ui: &mut egui::Ui, pal: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), pal.row_hover);
    }
    let col = if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_muted
    };
    paint_refresh_icon(p, rect.center(), col);
    resp
}

fn icon_label_button(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    pal: &Palette,
    paint_icon: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        if resp.hovered() { pal.bg_card_hover } else { pal.bg_card },
        Stroke::new(1.0_f32, pal.border_hairline),
        StrokeKind::Inside,
    );
    let fg = pal.text_primary;
    let g = p.layout_no_wrap(label.to_string(), FontId::proportional(12.0), fg);
    let total_w = 18.0 + g.size().x;
    let start_x = rect.center().x - total_w * 0.5;
    paint_icon(p, Pos2::new(start_x + 6.0, rect.center().y), pal.text_secondary);
    p.galley(
        Pos2::new(start_x + 18.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp
}

fn folder_cta_button(ui: &mut egui::Ui, label: &str, pal: &Palette) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(12.6), Color32::WHITE);
    let w = (g.size().x + 42.0).max(96.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    let p = ui.painter();
    let bg = if resp.hovered() {
        theme::brighten(pal.accent, 0.1)
    } else {
        pal.accent
    };
    p.rect_filled(rect, CornerRadius::same(9), bg);
    let ic = Pos2::new(rect.min.x + 18.0, rect.center().y);
    paint_folder_vector(p, ic, Color32::WHITE);
    p.galley(
        Pos2::new(rect.min.x + 31.0, rect.center().y - g.size().y * 0.5),
        g,
        Color32::WHITE,
    );
    resp
}

fn paint_folder_vector(p: &egui::Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.35_f32, col);
    let body = Rect::from_min_max(
        Pos2::new(c.x - 6.0, c.y - 3.2),
        Pos2::new(c.x + 6.0, c.y + 4.8),
    );
    p.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
    p.line_segment(
        [Pos2::new(c.x - 6.0, c.y - 3.0), Pos2::new(c.x - 4.5, c.y - 5.2)],
        st,
    );
    p.line_segment(
        [Pos2::new(c.x - 4.5, c.y - 5.2), Pos2::new(c.x - 0.5, c.y - 5.2)],
        st,
    );
    p.line_segment(
        [Pos2::new(c.x - 0.5, c.y - 5.2), Pos2::new(c.x + 1.0, c.y - 3.2)],
        st,
    );
}

fn quick_folder_pill(
    ui: &mut egui::Ui,
    kind: QuickFolderKind,
    label: &str,
    pal: &Palette,
) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(12.0),
        pal.text_secondary,
    );
    let w = g.size().x + 36.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(15),
        if resp.hovered() { pal.bg_card_hover } else { pal.bg_card },
        Stroke::new(
            1.0_f32,
            if resp.hovered() { pal.border_subtle } else { pal.border_hairline },
        ),
        StrokeKind::Inside,
    );
    let fg = if resp.hovered() { pal.text_primary } else { pal.text_secondary };
    let ic = Pos2::new(rect.min.x + 15.0, rect.center().y);
    let st = Stroke::new(1.3_f32, if resp.hovered() { pal.accent } else { pal.text_muted });
    match kind {
        QuickFolderKind::Home => {
            p.line_segment([Pos2::new(ic.x - 5.2, ic.y + 0.2), Pos2::new(ic.x, ic.y - 4.8)], st);
            p.line_segment([Pos2::new(ic.x, ic.y - 4.8), Pos2::new(ic.x + 5.2, ic.y + 0.2)], st);
            p.rect_stroke(
                Rect::from_min_max(Pos2::new(ic.x - 3.6, ic.y - 0.5), Pos2::new(ic.x + 3.6, ic.y + 4.8)),
                CornerRadius::same(1),
                st,
                StrokeKind::Inside,
            );
        }
        QuickFolderKind::Downloads => {
            p.line_segment([Pos2::new(ic.x, ic.y - 4.8), Pos2::new(ic.x, ic.y + 2.2)], st);
            p.line_segment([Pos2::new(ic.x - 3.0, ic.y - 0.6), Pos2::new(ic.x, ic.y + 2.4)], st);
            p.line_segment([Pos2::new(ic.x + 3.0, ic.y - 0.6), Pos2::new(ic.x, ic.y + 2.4)], st);
            p.line_segment([Pos2::new(ic.x - 4.5, ic.y + 4.6), Pos2::new(ic.x + 4.5, ic.y + 4.6)], st);
        }
        QuickFolderKind::Documents => {
            let doc = Rect::from_center_size(ic, Vec2::new(8.6, 10.6));
            p.rect_stroke(doc, CornerRadius::same(1), st, StrokeKind::Inside);
            p.line_segment([Pos2::new(ic.x - 2.2, ic.y - 1.5), Pos2::new(ic.x + 2.2, ic.y - 1.5)], st);
            p.line_segment([Pos2::new(ic.x - 2.2, ic.y + 1.5), Pos2::new(ic.x + 2.2, ic.y + 1.5)], st);
        }
        QuickFolderKind::Desktop => {
            let mon = Rect::from_min_max(Pos2::new(ic.x - 5.4, ic.y - 4.4), Pos2::new(ic.x + 5.4, ic.y + 2.4));
            p.rect_stroke(mon, CornerRadius::same(1), st, StrokeKind::Inside);
            p.line_segment([Pos2::new(ic.x, ic.y + 2.4), Pos2::new(ic.x, ic.y + 4.8)], st);
            p.line_segment([Pos2::new(ic.x - 3.0, ic.y + 4.8), Pos2::new(ic.x + 3.0, ic.y + 4.8)], st);
        }
        QuickFolderKind::AppData => {
            // Stacked layers glyph
            p.line_segment([Pos2::new(ic.x - 5.0, ic.y - 2.6), Pos2::new(ic.x + 5.0, ic.y - 2.6)], st);
            p.line_segment([Pos2::new(ic.x - 5.0, ic.y + 0.4), Pos2::new(ic.x + 5.0, ic.y + 0.4)], st);
            p.line_segment([Pos2::new(ic.x - 5.0, ic.y + 3.4), Pos2::new(ic.x + 5.0, ic.y + 3.4)], st);
        }
        QuickFolderKind::CurrentDir => {
            paint_folder_vector(p, ic, if resp.hovered() { pal.accent } else { pal.text_muted });
        }
    }
    p.galley(
        Pos2::new(rect.min.x + 26.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp
}

fn paint_drop_cue_badge(ui: &mut egui::Ui, label: &str, pal: &Palette) {
    let g = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(11.0),
        pal.text_muted,
    );
    let w = g.size().x + 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::hover());
    let p = ui.painter();
    p.rect_stroke(
        rect,
        CornerRadius::same(13),
        Stroke::new(1.0_f32, pal.border_hairline),
        StrokeKind::Inside,
    );
    let ic = Pos2::new(rect.min.x + 12.0, rect.center().y);
    let st = Stroke::new(1.2_f32, pal.text_muted);
    p.line_segment([Pos2::new(ic.x, ic.y - 4.0), Pos2::new(ic.x, ic.y + 2.2)], st);
    p.line_segment([Pos2::new(ic.x - 2.6, ic.y - 0.3), Pos2::new(ic.x, ic.y + 2.4)], st);
    p.line_segment([Pos2::new(ic.x + 2.6, ic.y - 0.3), Pos2::new(ic.x, ic.y + 2.4)], st);
    p.galley(
        Pos2::new(rect.min.x + 21.0, rect.center().y - g.size().y * 0.5),
        g,
        pal.text_muted,
    );
}

fn paint_footer_kbd(ui: &mut egui::Ui, key: &str, pal: &Palette) {
    let g = ui
        .painter()
        .layout_no_wrap(key.to_string(), FontId::monospace(9.5), pal.text_muted);
    let w = g.size().x + 10.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 16.0), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(4),
        pal.bg_pill_track,
        Stroke::new(1.0_f32, pal.border_hairline),
        StrokeKind::Inside,
    );
    p.galley(
        Pos2::new(rect.center().x - g.size().x * 0.5, rect.center().y - g.size().y * 0.5),
        g,
        pal.text_muted,
    );
}

fn display_options_button(
    ui: &mut egui::Ui,
    label: &str,
    open: bool,
    pal: &Palette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(66.0, 26.0), Sense::click());
    let p = ui.painter();
    let bg = if open {
        pal.accent_soft
    } else if resp.hovered() {
        pal.row_hover
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if open {
        Stroke::new(1.0_f32, theme::with_alpha(pal.accent, 110))
    } else {
        Stroke::NONE
    };
    p.rect(rect, CornerRadius::same(13), bg, stroke, StrokeKind::Inside);

    let fg = if open {
        pal.accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    p.text(
        Pos2::new(rect.min.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.2),
        fg,
    );

    let cx = rect.max.x - 13.0;
    let cy = rect.center().y + 0.5;
    p.line_segment(
        [Pos2::new(cx - 3.5, cy - 1.5), Pos2::new(cx, cy + 2.0)],
        Stroke::new(1.4_f32, fg),
    );
    p.line_segment(
        [Pos2::new(cx, cy + 2.0), Pos2::new(cx + 3.5, cy - 1.5)],
        Stroke::new(1.4_f32, fg),
    );
    resp
}

fn sidebar_toggle_button(ui: &mut egui::Ui, open: bool, pal: &Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    let p = ui.painter();
    if open || resp.hovered() {
        p.rect_filled(
            rect,
            CornerRadius::same(8),
            if open { pal.accent_soft } else { pal.row_hover },
        );
    }
    let col = if open { pal.accent } else { pal.text_secondary };
    let box_r = Rect::from_center_size(rect.center(), Vec2::new(14.0, 11.0));
    p.rect_stroke(
        box_r,
        CornerRadius::same(2),
        Stroke::new(1.2_f32, col),
        StrokeKind::Inside,
    );
    let split = box_r.min.x + 4.8;
    p.line_segment(
        [
            Pos2::new(split, box_r.min.y + 1.0),
            Pos2::new(split, box_r.max.y - 1.0),
        ],
        Stroke::new(1.2_f32, col),
    );
    resp
}

fn segmented_chip(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    width: f32,
    pal: &Palette,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.8)
            .color(if active { pal.accent } else { pal.text_secondary }),
    )
    .fill(if active {
        pal.accent_soft
    } else {
        pal.bg_pill_track
    })
    .stroke(Stroke::new(
        1.0_f32,
        if active {
            theme::with_alpha(pal.accent, 130)
        } else {
            pal.border_hairline
        },
    ))
    .corner_radius(CornerRadius::same(8))
    .min_size(Vec2::new(width, 26.0));
    ui.add(btn)
}

fn fit_label_to_width(painter: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let full_w = painter
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x;
    if full_w <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 2 {
        return text.to_string();
    }
    let mut lo = 1usize;
    let mut hi = chars.len();
    let mut best = 1usize;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        let w = painter
            .layout_no_wrap(cand, font.clone(), Color32::WHITE)
            .size()
            .x;
        if w <= max_w {
            best = mid;
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..best].iter().collect();
    out.push('…');
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn truncate_path_tail(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    let skip = total.saturating_sub(max_chars.saturating_sub(1));
    let tail: String = s.chars().skip(skip).collect();
    format!("…{tail}")
}

#[cfg(debug_assertions)]
fn save_color_image_bmp(image: &egui::ColorImage, path: &std::path::Path) -> std::io::Result<()> {
    let [w, h] = image.size;
    let row_stride = (w * 3 + 3) & !3;
    let pixel_bytes = row_stride * h;
    let file_size = 54 + pixel_bytes;

    let mut buf = Vec::with_capacity(file_size);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(file_size as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(-(h as i32)).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&24u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    buf.extend_from_slice(&2835i32.to_le_bytes());
    buf.extend_from_slice(&2835i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let pad = row_stride - w * 3;
    for y in 0..h {
        let row_start = y * w;
        for x in 0..w {
            let c = image.pixels[row_start + x];
            buf.push(c.b());
            buf.push(c.g());
            buf.push(c.r());
        }
        for _ in 0..pad {
            buf.push(0);
        }
    }
    std::fs::write(path, buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::treemap::TreemapTile;

    fn make_sample_tree() -> (FileTree, NodeId, NodeId, NodeId, NodeId) {
        let mut tree = FileTree::new(PathBuf::from(r"C:\Sample"));
        let dir_a = tree.add_child(NodeId::ROOT, "FolderA".into(), true, 0, 0, false);
        let file_a1 = tree.add_child(dir_a, "video.mp4".into(), false, 600, 0, false);
        let file_a2 = tree.add_child(dir_a, "photo.png".into(), false, 400, 0, false);
        let file_b = tree.add_child(NodeId::ROOT, "archive.zip".into(), false, 500, 0, false);
        tree.finalize();
        (tree, dir_a, file_a1, file_a2, file_b)
    }

    #[test]
    fn deduplicate_selection_drops_descendants_of_selected_parent() {
        let (tree, dir_a, file_a1, file_a2, file_b) = make_sample_tree();
        let order = vec![dir_a, file_a1, file_a2, file_b];
        let set: HashSet<NodeId> = order.iter().copied().collect();
        let eff = deduplicate_selection(&tree, &order, &set);
        assert_eq!(eff, vec![dir_a, file_b]);
        let total: u64 = eff.iter().map(|&id| tree.node(id).size).sum();
        assert_eq!(total, 1500);
    }

    #[test]
    fn range_select_ids_works_both_directions() {
        let list = vec![NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(5)];
        assert_eq!(
            range_select_ids(&list, NodeId(2), NodeId(4)),
            Some(vec![NodeId(2), NodeId(3), NodeId(4)])
        );
        assert_eq!(
            range_select_ids(&list, NodeId(4), NodeId(2)),
            Some(vec![NodeId(2), NodeId(3), NodeId(4)])
        );
        assert_eq!(range_select_ids(&list, NodeId(99), NodeId(2)), None);
    }

    #[test]
    fn marquee_inside_folder_selects_only_intersected_leaves() {
        let (tree, dir_a, file_a1, file_a2, file_b) = make_sample_tree();
        let layout = TreemapLayout {
            tiles: vec![
                TreemapTile {
                    node_id: dir_a,
                    parent_id: Some(NodeId::ROOT),
                    rect: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(200.0, 200.0)),
                    header_rect: Some(Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(200.0, 22.0))),
                    depth: 0,
                    branch_idx: 0,
                    size: 1000,
                    is_dir: true,
                    category: FileCategory::Folder,
                    name_hash: 1,
                    matches_filter: true,
                    kind: TileKind::FolderContainer,
                },
                TreemapTile {
                    node_id: file_a1,
                    parent_id: Some(dir_a),
                    rect: Rect::from_min_max(Pos2::new(4.0, 26.0), Pos2::new(100.0, 196.0)),
                    header_rect: None,
                    depth: 1,
                    branch_idx: 0,
                    size: 600,
                    is_dir: false,
                    category: FileCategory::Video,
                    name_hash: 2,
                    matches_filter: true,
                    kind: TileKind::Leaf,
                },
                TreemapTile {
                    node_id: file_a2,
                    parent_id: Some(dir_a),
                    rect: Rect::from_min_max(Pos2::new(104.0, 26.0), Pos2::new(196.0, 196.0)),
                    header_rect: None,
                    depth: 1,
                    branch_idx: 0,
                    size: 400,
                    is_dir: false,
                    category: FileCategory::Image,
                    name_hash: 3,
                    matches_filter: true,
                    kind: TileKind::Leaf,
                },
                TreemapTile {
                    node_id: file_b,
                    parent_id: Some(NodeId::ROOT),
                    rect: Rect::from_min_max(Pos2::new(204.0, 0.0), Pos2::new(300.0, 200.0)),
                    header_rect: None,
                    depth: 0,
                    branch_idx: 1,
                    size: 500,
                    is_dir: false,
                    category: FileCategory::Archive,
                    name_hash: 4,
                    matches_filter: true,
                    kind: TileKind::Leaf,
                },
            ],
            total_weight: 1500,
        };

        // Drag strictly inside FolderA over file_a1 only -> selects only file_a1, not FolderA
        let inner_box = Rect::from_min_max(Pos2::new(20.0, 60.0), Pos2::new(80.0, 120.0));
        assert_eq!(marquee_hit_nodes(&tree, &layout, inner_box), vec![file_a1]);

        // Drag across FolderA's header bar -> selects FolderA cleanly without duplicate children
        let header_box = Rect::from_min_max(Pos2::new(10.0, 5.0), Pos2::new(150.0, 90.0));
        assert_eq!(marquee_hit_nodes(&tree, &layout, header_box), vec![dir_a]);

        // Drag across file_a2 and file_b (without touching FolderA header) -> selects both files
        let cross_box = Rect::from_min_max(Pos2::new(150.0, 80.0), Pos2::new(250.0, 140.0));
        assert_eq!(
            marquee_hit_nodes(&tree, &layout, cross_box),
            vec![file_a2, file_b]
        );
    }
}

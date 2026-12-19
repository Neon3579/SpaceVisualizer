use egui::{Pos2, Rect};

use crate::filter::{FilterMode, FilterSpec};
use crate::model::{FileCategory, FileTree, NodeId};
use crate::settings::TileDensity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileKind {
    /// A directory container whose children are recursively drawn inside.
    FolderContainer,
    /// A leaf file or a collapsed folder (too small or at max visual depth).
    Leaf,
    /// Aggregated bucket of many tiny siblings under a parent directory.
    OtherBucket { count: usize },
}

#[derive(Debug, Clone)]
pub struct TreemapTile {
    pub node_id: NodeId,
    pub parent_id: Option<NodeId>,
    pub rect: Rect,
    pub header_rect: Option<Rect>,
    pub depth: u8,
    pub branch_idx: usize,
    pub kind: TileKind,
    pub size: u64,
    pub is_dir: bool,
    pub category: FileCategory,
    pub matches_filter: bool,
    pub name_hash: u64,
}

#[derive(Debug, Clone, Default)]
pub struct TreemapLayout {
    pub tiles: Vec<TreemapTile>,
    pub total_weight: u64,
}

impl TreemapLayout {
    /// Hit-test from deepest child upward (painter reverse order).
    pub fn hit_test(&self, pos: Pos2) -> Option<usize> {
        for (i, tile) in self.tiles.iter().enumerate().rev() {
            if tile.rect.contains(pos) {
                return Some(i);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutOptions {
    pub max_depth: u8, // 0 means Auto (3 levels), 1..=4
    pub filter_mode: FilterMode,
    pub tile_density: TileDensity,
}

/// Computes a clean, breathing nested Squarified Treemap inside `bounds`.
pub fn build_treemap_layout(
    tree: &FileTree,
    root_id: NodeId,
    bounds: Rect,
    filter: &FilterSpec,
    opts: LayoutOptions,
) -> TreemapLayout {
    if bounds.width() < 12.0 || bounds.height() < 12.0 || root_id.idx() >= tree.nodes.len() {
        return TreemapLayout::default();
    }

    let filter_active = filter.is_active();
    let use_filtered_weights = filter_active && opts.filter_mode == FilterMode::FilterOnly;

    let filtered_weights: Option<Vec<u64>> = if use_filtered_weights {
        Some(compute_filtered_weights(tree, root_id, filter))
    } else {
        None
    };

    // Clean modern visual hierarchy: 3 levels with generous minimum area threshold
    // reveals rich folder contents without microscopic visual noise.
    let effective_max_depth: u8 = if opts.max_depth == 0 {
        3
    } else {
        opts.max_depth
    };

    let root_weight = node_weight(tree, root_id, filtered_weights.as_deref());
    let mut tiles = Vec::with_capacity(256);

    layout_children_recursive(
        tree,
        root_id,
        bounds.shrink(4.0),
        0,
        0,
        true,
        effective_max_depth,
        opts.tile_density,
        filter,
        filter_active,
        filtered_weights.as_deref(),
        &mut tiles,
    );

    TreemapLayout {
        tiles,
        total_weight: root_weight,
    }
}

#[inline]
fn node_weight(tree: &FileTree, id: NodeId, filtered: Option<&[u64]>) -> u64 {
    match filtered {
        Some(w) => w.get(id.idx()).copied().unwrap_or(0),
        None => tree.node(id).size,
    }
}

fn compute_filtered_weights(tree: &FileTree, subtree_root: NodeId, filter: &FilterSpec) -> Vec<u64> {
    let mut weights = vec![0u64; tree.nodes.len()];

    let mut order = Vec::new();
    let mut stack = vec![subtree_root];
    while let Some(id) = stack.pop() {
        order.push(id);
        let n = tree.node(id);
        if n.is_dir {
            for &cid in &n.children {
                stack.push(cid);
            }
        }
    }

    for &id in order.iter().rev() {
        let n = tree.node(id);
        if n.is_dir {
            if filter.matches_node(tree, n)
                && filter.category.is_none()
                && filter.ext_exact.is_none()
                && filter.ext_tokens.is_empty()
            {
                weights[id.idx()] = n.size;
            } else {
                let mut sum: u64 = 0;
                for &cid in &n.children {
                    sum = sum.saturating_add(weights[cid.idx()]);
                }
                weights[id.idx()] = sum;
            }
        } else if filter.matches_node(tree, n) {
            weights[id.idx()] = n.size;
        }
    }

    weights
}

#[allow(clippy::too_many_arguments)]
fn layout_children_recursive(
    tree: &FileTree,
    parent_id: NodeId,
    rect: Rect,
    depth: u8,
    parent_branch_idx: usize,
    assign_fresh_hues: bool,
    max_depth: u8,
    tile_density: TileDensity,
    filter: &FilterSpec,
    filter_active: bool,
    filtered_weights: Option<&[u64]>,
    out: &mut Vec<TreemapTile>,
) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }

    let parent = tree.node(parent_id);
    if parent.children.is_empty() {
        return;
    }

    let mut items: Vec<(Option<NodeId>, u64, usize)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for &cid in &parent.children {
        let w = node_weight(tree, cid, filtered_weights);
        if w > 0 {
            items.push((Some(cid), w, 1));
            total_bytes = total_bytes.saturating_add(w);
        }
    }

    if items.is_empty() || total_bytes == 0 {
        return;
    }

    if filtered_weights.is_some() {
        items.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    }

    // Respect user-configured tile density for minimum area & sibling caps
    let container_area = (rect.width() * rect.height()) as f64;
    let (a0, a1) = tile_density.min_areas();
    let (s0, s1) = tile_density.max_siblings();
    let min_tile_area = if depth == 0 { a0 } else { a1 };
    let max_siblings = if depth == 0 { s0 } else { s1 };

    let mut visible_items: Vec<(Option<NodeId>, u64, usize)> = Vec::with_capacity(items.len().min(max_siblings + 1));
    let mut other_bytes: u64 = 0;
    let mut other_count: usize = 0;

    for (cid_opt, w, cnt) in items {
        let est_area = (w as f64 / total_bytes as f64) * container_area;
        if (est_area >= min_tile_area && visible_items.len() < max_siblings) || visible_items.is_empty() {
            visible_items.push((cid_opt, w, cnt));
        } else {
            other_bytes = other_bytes.saturating_add(w);
            other_count += cnt;
        }
    }

    if other_count > 0 && other_bytes > 0 {
        visible_items.push((None, other_bytes, other_count));
    }

    let weights_f64: Vec<f64> = visible_items.iter().map(|it| it.1 as f64).collect();
    let rects = squarify(&weights_f64, rect);
    let single_dominant = visible_items.len() <= 2;

    for (idx, tile_rect) in rects.into_iter().enumerate() {
        if tile_rect.width() < 4.0 || tile_rect.height() < 4.0 {
            continue;
        }
        let (cid_opt, weight, bucket_count) = visible_items[idx];
        let branch_idx = if assign_fresh_hues {
            idx
        } else {
            parent_branch_idx
        };
        let child_fresh_hues = assign_fresh_hues && single_dominant && depth < 2;

        match cid_opt {
            None => {
                out.push(TreemapTile {
                    node_id: parent_id,
                    parent_id: Some(parent_id),
                    rect: tile_rect,
                    header_rect: None,
                    depth,
                    branch_idx,
                    kind: TileKind::OtherBucket { count: bucket_count },
                    size: weight,
                    is_dir: true,
                    category: FileCategory::Other,
                    matches_filter: !filter_active,
                    name_hash: fnv1a_hash(parent.name.as_bytes()),
                });
            }
            Some(cid) => {
                let node = tree.node(cid);
                let name_hash = fnv1a_hash(node.name.as_bytes());
                let matches = if !filter_active || filtered_weights.is_some() {
                    true
                } else {
                    filter.matches_node(tree, node)
                };

                let header_h = if depth == 0 { 26.0 } else { 22.0 };
                let pad = if depth == 0 { 6.0 } else { 4.0 };
                // Also auto-allow 1 extra depth if the container is huge & single-dominant (like `target`)
                let bonus_depth = if depth == 0 && visible_items.len() <= 2 { 1 } else { 0 };
                let can_nest = node.is_dir
                    && depth < max_depth + bonus_depth
                    && !node.children.is_empty()
                    && tile_rect.width() >= 110.0
                    && tile_rect.height() >= (header_h + 48.0);

                if can_nest {
                    let header_rect = Rect::from_min_max(
                        Pos2::new(tile_rect.min.x + 2.0, tile_rect.min.y + 2.0),
                        Pos2::new(
                            tile_rect.max.x - 2.0,
                            (tile_rect.min.y + header_h).min(tile_rect.max.y - 2.0),
                        ),
                    );
                    let inner_rect = Rect::from_min_max(
                        Pos2::new(tile_rect.min.x + pad, tile_rect.min.y + header_h + 2.0),
                        Pos2::new(tile_rect.max.x - pad, tile_rect.max.y - pad),
                    );

                    out.push(TreemapTile {
                        node_id: cid,
                        parent_id: Some(parent_id),
                        rect: tile_rect,
                        header_rect: Some(header_rect),
                        depth,
                        branch_idx,
                        kind: TileKind::FolderContainer,
                        size: weight,
                        is_dir: true,
                        category: FileCategory::Folder,
                        matches_filter: matches,
                        name_hash,
                    });

                    if inner_rect.width() >= 32.0 && inner_rect.height() >= 24.0 {
                        layout_children_recursive(
                            tree,
                            cid,
                            inner_rect,
                            depth + 1,
                            branch_idx,
                            child_fresh_hues,
                            max_depth,
                            tile_density,
                            filter,
                            filter_active,
                            filtered_weights,
                            out,
                        );
                    }
                } else {
                    out.push(TreemapTile {
                        node_id: cid,
                        parent_id: Some(parent_id),
                        rect: tile_rect,
                        header_rect: None,
                        depth,
                        branch_idx,
                        kind: TileKind::Leaf,
                        size: weight,
                        is_dir: node.is_dir,
                        category: node.category,
                        matches_filter: matches,
                        name_hash,
                    });
                }
            }
        }
    }
}

/// Bruls-Huizing-van Wijk Squarified Treemap packing.
pub fn squarify(weights: &[f64], bounds: Rect) -> Vec<Rect> {
    let n = weights.len();
    if n == 0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Vec::new();
    }

    let total_weight: f64 = weights.iter().sum();
    if total_weight <= 0.0 {
        return vec![Rect::NOTHING; n];
    }

    let total_area = (bounds.width() as f64) * (bounds.height() as f64);
    let areas: Vec<f64> = weights
        .iter()
        .map(|&w| (w / total_weight) * total_area)
        .collect();

    let mut result = vec![Rect::NOTHING; n];
    let mut rem = bounds;
    let mut start = 0usize;

    while start < n {
        let w = rem.width() as f64;
        let h = rem.height() as f64;
        if w <= 0.5 || h <= 0.5 {
            break;
        }
        let short_side = w.min(h);

        let mut end = start + 1;
        let mut row_sum = areas[start];
        let mut best_worst = worst_aspect(areas[start], areas[start], row_sum, short_side);

        while end < n {
            let next_area = areas[end];
            let cand_sum = row_sum + next_area;
            let cand_worst = worst_aspect(areas[start], next_area, cand_sum, short_side);
            if cand_worst <= best_worst {
                row_sum = cand_sum;
                best_worst = cand_worst;
                end += 1;
            } else {
                break;
            }
        }

        if w >= h {
            let strip_w = ((row_sum / h) as f32).min(rem.width());
            let mut y = rem.min.y;
            for i in start..end {
                let item_h = if i + 1 == end {
                    (rem.max.y - y).max(0.0)
                } else if strip_w > 0.0 {
                    (areas[i] / (strip_w as f64)) as f32
                } else {
                    0.0
                };
                let next_y = (y + item_h).min(rem.max.y);
                result[i] = Rect::from_min_max(
                    Pos2::new(rem.min.x, y),
                    Pos2::new(rem.min.x + strip_w, next_y),
                );
                y = next_y;
            }
            rem.min.x = (rem.min.x + strip_w).min(rem.max.x);
        } else {
            let strip_h = ((row_sum / w) as f32).min(rem.height());
            let mut x = rem.min.x;
            for i in start..end {
                let item_w = if i + 1 == end {
                    (rem.max.x - x).max(0.0)
                } else if strip_h > 0.0 {
                    (areas[i] / (strip_h as f64)) as f32
                } else {
                    0.0
                };
                let next_x = (x + item_w).min(rem.max.x);
                result[i] = Rect::from_min_max(
                    Pos2::new(x, rem.min.y),
                    Pos2::new(next_x, rem.min.y + strip_h),
                );
                x = next_x;
            }
            rem.min.y = (rem.min.y + strip_h).min(rem.max.y);
        }

        start = end;
    }

    result
}

#[inline]
fn worst_aspect(r_max: f64, r_min: f64, sum: f64, short_side: f64) -> f64 {
    if sum <= 0.0 || r_min <= 0.0 || short_side <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = short_side * short_side;
    let sum2 = sum * sum;
    (s2 * r_max / sum2).max(sum2 / (s2 * r_min))
}

#[inline]
pub fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_squarify_area_conservation() {
        let bounds = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(600.0, 400.0));
        let weights = [600.0, 600.0, 400.0, 300.0, 200.0, 200.0, 100.0];
        let rects = squarify(&weights, bounds);
        assert_eq!(rects.len(), weights.len());

        let total_area: f32 = rects.iter().map(|r| r.width() * r.height()).sum();
        let expected_area = 600.0 * 400.0;
        assert!((total_area - expected_area).abs() < 2.0, "total_area={total_area}");
        for r in &rects {
            assert!(r.width() > 0.0 && r.height() > 0.0);
            assert!(r.min.x >= -0.1 && r.max.x <= 600.1);
            assert!(r.min.y >= -0.1 && r.max.y <= 400.1);
        }
    }
}

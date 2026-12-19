use crate::model::{FileCategory, FileTree, Node};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    /// Non-matching items are dimmed in place while keeping full disk context.
    Highlight,
    /// Only matching items (and folders containing them) are included in the treemap.
    FilterOnly,
}

#[derive(Debug, Clone, Default)]
pub struct FilterSpec {
    pub category: Option<FileCategory>,
    pub ext_exact: Option<String>,
    pub name_tokens: Vec<String>,
    pub ext_tokens: Vec<String>,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
}

impl FilterSpec {
    pub fn parse(raw: &str, category: Option<FileCategory>, ext_exact: Option<String>) -> Self {
        let mut spec = Self {
            category,
            ext_exact,
            ..Default::default()
        };

        for token in raw.split_whitespace() {
            let lower = token.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix(">=") {
                if let Some(sz) = parse_size_expr(rest) {
                    spec.min_bytes = Some(sz);
                    continue;
                }
            } else if let Some(rest) = lower.strip_prefix('>') {
                if let Some(sz) = parse_size_expr(rest) {
                    spec.min_bytes = Some(sz.saturating_add(1));
                    continue;
                }
            } else if let Some(rest) = lower.strip_prefix("<=") {
                if let Some(sz) = parse_size_expr(rest) {
                    spec.max_bytes = Some(sz);
                    continue;
                }
            } else if let Some(rest) = lower.strip_prefix('<') {
                if let Some(sz) = parse_size_expr(rest) {
                    spec.max_bytes = Some(sz.saturating_sub(1));
                    continue;
                }
            } else if let Some(ext) = lower.strip_prefix("*.") {
                if !ext.is_empty() {
                    spec.ext_tokens.push(ext.to_string());
                    continue;
                }
            } else if let Some(ext) = lower.strip_prefix('.') {
                if !ext.is_empty() && !ext.contains('.') {
                    spec.ext_tokens.push(ext.to_string());
                    continue;
                }
            }

            if !lower.is_empty() {
                spec.name_tokens.push(lower);
            }
        }

        spec
    }

    pub fn is_active(&self) -> bool {
        self.category.is_some()
            || self.ext_exact.is_some()
            || !self.name_tokens.is_empty()
            || !self.ext_tokens.is_empty()
            || self.min_bytes.is_some()
            || self.max_bytes.is_some()
    }

    pub fn matches_node(&self, tree: &FileTree, node: &Node) -> bool {
        if !self.is_active() {
            return true;
        }

        if let Some(cat) = self.category {
            if node.is_dir || node.category != cat {
                return false;
            }
        }

        if let Some(ref ext_req) = self.ext_exact {
            if node.is_dir || tree.ext_str(node.ext_id) != ext_req.as_str() {
                return false;
            }
        }

        if let Some(min_b) = self.min_bytes {
            if node.size < min_b {
                return false;
            }
        }

        if let Some(max_b) = self.max_bytes {
            if node.size > max_b {
                return false;
            }
        }

        if !self.ext_tokens.is_empty() {
            if node.is_dir {
                return false;
            }
            let ext = tree.ext_str(node.ext_id);
            if !self.ext_tokens.iter().any(|e| e == ext) {
                return false;
            }
        }

        if !self.name_tokens.is_empty() {
            let name_lower = node.name.to_lowercase();
            for tok in &self.name_tokens {
                if !name_lower.contains(tok.as_str()) {
                    return false;
                }
            }
        }

        true
    }
}

pub fn parse_size_expr(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let split_idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let num_str = &s[..split_idx];
    let unit = s[split_idx..].trim().to_ascii_lowercase();
    let val: f64 = num_str.parse().ok()?;
    if val < 0.0 || !val.is_finite() {
        return None;
    }
    let mult: f64 = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((val * mult) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_size_expr() {
        assert_eq!(parse_size_expr("500"), Some(500));
        assert_eq!(parse_size_expr("10KB"), Some(10 * 1024));
        assert_eq!(parse_size_expr("100MB"), Some(100 * 1024 * 1024));
        assert_eq!(parse_size_expr("1.5GB"), Some((1.5 * 1024.0 * 1024.0 * 1024.0) as u64));
    }

    #[test]
    fn test_filter_parse() {
        let f = FilterSpec::parse("*.mp4 >100MB video", None, None);
        assert_eq!(f.ext_tokens, vec!["mp4"]);
        assert_eq!(f.min_bytes, Some(100 * 1024 * 1024 + 1));
        assert_eq!(f.name_tokens, vec!["video"]);
    }
}

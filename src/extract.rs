use std::collections::HashMap;

use tl::{HTMLTag, Node, NodeHandle, Parser, VDom};

/// Tags whose text should never count toward content scoring.
const SKIP_TAGS: &[&str] = &["script", "style", "noscript", "svg", "template"];

/// Tags that get a strong positive prior — likely to be the real content.
const POSITIVE_TAGS: &[&str] = &["article", "main"];

/// Tags that get a strong negative prior — chrome, not content.
const NEGATIVE_TAGS: &[&str] = &["nav", "footer", "aside"];

/// class/id substrings that strongly suggest non-content chrome.
/// Includes `newsletter`/`signup` specifically for FM4 (wrong-content-grabbed
/// failure mode — trafilatura pulling newsletter signup text instead of the
/// article on protocol.com).
///
/// `comment` is intentionally kept despite the WCXB benchmark paper (Foley
/// 2026) documenting "extractors that filter `class=\"comment\"` elements
/// lose the primary content" as a named forum-page failure mode. Tested
/// removing it directly (docs/husk/SPEC.md §11.1.3): forum F1 barely moved
/// (0.548 -> 0.553) while article F1 regressed (0.819 -> 0.811 on
/// ScrapingHub) and overall WCXB F1 went slightly negative (0.7472 ->
/// 0.7463). Reverted -- the real forum weakness is very likely structural
/// (this algorithm picks one winning subtree; a forum thread's content is
/// spread across many sibling post containers), not a keyword match, so
/// this specific fix doesn't hold up under measurement even though the
/// stated rationale sounded right.
const JUNK_PATTERNS: &[&str] = &[
    "nav", "sidebar", "comment", "advert", "cookie", "subscribe", "newsletter",
    "signup", "sign-up", "menu", "footer", "banner", "promo", "related",
];

/// class/id substrings that suggest real content.
const CONTENT_PATTERNS: &[&str] = &["content", "article", "post", "main", "body", "entry"];

const CONFIDENCE_THRESHOLD: f64 = 150.0;

/// A sibling qualifies to join the winner's content cluster if its own
/// score is at least this fraction of the winner's score (and it shares
/// the winner's tag name -- see `find_content_cluster`). Not yet tuned
/// against a benchmark; starting value, expected to need adjustment based
/// on real WCXB forum/collection/listing measurement (SPEC.md §11.1.3/.4).
const SIBLING_CLUSTER_RATIO: f64 = 0.2;

#[derive(Debug, Clone, Copy, Default)]
struct NodeStats {
    total_text_len: usize,
    link_text_len: usize,
    /// How much of this subtree's text should be treated as tainted/junk
    /// from an *ancestor's* perspective -- either because this whole node
    /// was itself classified as junk (in which case its entire
    /// `total_text_len` counts), or because junk was found somewhere
    /// nested within an otherwise-clean node (propagated up). This is what
    /// stops a coarse container (e.g. `<body>`) from "inheriting" a high
    /// score just by summing a clean subtree and a junk subtree together
    /// (FM4) -- without it, bigger-but-impure containers always win over
    /// smaller-but-precise ones, since raw text length is monotonic in
    /// subtree size.
    junk_text_len: usize,
}

/// Result of the extraction pass: the winning content node(s) -- usually
/// one, but see `find_content_cluster` for the repeated-sibling case
/// (forum posts, product cards) -- plus an optional sibling `<header>`
/// node found via FM2 handling.
pub struct ExtractedContent {
    pub content: Vec<NodeHandle>,
    pub prepended_header: Option<NodeHandle>,
}

struct Walker<'a, 'p> {
    parser: &'p Parser<'a>,
    parents: HashMap<NodeHandle, NodeHandle>,
    best: Option<(NodeHandle, f64)>,
    fallback: Option<(NodeHandle, usize)>,
    /// Every tag node's own score, not just the winner's -- needed to
    /// evaluate whether the winner's siblings are also content-worthy
    /// (`find_content_cluster`), since a sibling of a real forum post can
    /// legitimately score below the *global* CONFIDENCE_THRESHOLD (that's
    /// exactly why it didn't individually win) while still being real
    /// content once judged relative to its winning sibling instead.
    scores: HashMap<NodeHandle, f64>,
    debug: Vec<(f64, String, usize, usize)>,
}

/// Find the main content node in the parsed document.
///
/// FM3 invariant: never returns `None` if the document contains any text at
/// all — falls back to the single largest text-bearing node.
pub fn find_main_content(dom: &VDom) -> Option<ExtractedContent> {
    let parser = dom.parser();
    let mut walker = Walker {
        parser,
        parents: HashMap::new(),
        best: None,
        fallback: None,
        scores: HashMap::new(),
        debug: Vec::new(),
    };

    for handle in dom.children() {
        walker.walk(*handle, None);
    }

    if std::env::var("HUSK_DEBUG").is_ok() {
        walker.debug.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        eprintln!("--- top 15 candidates (score, tag/class, total_len, junk_len) ---");
        for (score, label, total, junk) in walker.debug.iter().take(15) {
            eprintln!("{:>10.1}  {:<40}  total={:<6} junk={}", score, label, total, junk);
        }
    }

    let (winner, winner_score) = match walker.best {
        Some((h, s)) => (h, s),
        None => {
            let (h, _) = walker.fallback?;
            (h, 0.0)
        }
    };

    let prepended_header = walker.find_sibling_header(winner);
    let content = walker.find_content_cluster(winner, winner_score);

    Some(ExtractedContent {
        content,
        prepended_header,
    })
}

impl<'a, 'p> Walker<'a, 'p> {
    /// Post-order walk: computes stats for `handle`'s subtree, updates the
    /// global best-scoring node and the never-empty fallback (largest text
    /// block seen anywhere), and returns this node's own stats so the
    /// caller (its parent) can aggregate them.
    fn walk(&mut self, handle: NodeHandle, parent: Option<NodeHandle>) -> NodeStats {
        if let Some(parent) = parent {
            self.parents.insert(handle, parent);
        }

        let node = match handle.get(self.parser) {
            Some(n) => n.clone(),
            None => return NodeStats::default(),
        };

        match node {
            Node::Raw(bytes) => {
                let len = bytes.as_utf8_str().trim().len();
                NodeStats {
                    total_text_len: len,
                    link_text_len: 0,
                    junk_text_len: 0,
                }
            }
            Node::Comment(_) => NodeStats::default(),
            Node::Tag(tag) => {
                let name = tag.name().as_utf8_str().to_string();
                if SKIP_TAGS.contains(&name.as_str()) {
                    return NodeStats::default();
                }

                let mut stats = NodeStats::default();
                for child in tag.children().top().iter() {
                    let child_stats = self.walk(*child, Some(handle));
                    stats.total_text_len += child_stats.total_text_len;
                    stats.link_text_len += child_stats.link_text_len;
                    stats.junk_text_len += child_stats.junk_text_len;
                }

                if name == "a" {
                    stats.link_text_len += stats.total_text_len;
                }

                // FM3: track the single largest text-bearing node anywhere,
                // regardless of score/threshold, as the guaranteed fallback.
                let better_fallback = match self.fallback {
                    Some((_, len)) => stats.total_text_len > len,
                    None => true,
                };
                if better_fallback && stats.total_text_len > 0 {
                    self.fallback = Some((handle, stats.total_text_len));
                }

                let class_bonus = class_id_bonus(&tag);
                let is_junk = NEGATIVE_TAGS.contains(&name.as_str()) || class_bonus < 0.0;

                let score = score_node(&stats, class_bonus, POSITIVE_TAGS.contains(&name.as_str()), is_junk);
                self.scores.insert(handle, score);

                if std::env::var("HUSK_DEBUG").is_ok() && stats.total_text_len > 50 {
                    let class = tag
                        .attributes()
                        .get("class")
                        .flatten()
                        .map(|b| b.as_utf8_str().to_string())
                        .unwrap_or_default();
                    self.debug.push((score, format!("<{name} class=\"{class}\">"), stats.total_text_len, stats.junk_text_len));
                }

                let better_best = match self.best {
                    Some((_, best_score)) => score > best_score,
                    None => true,
                };
                if score > CONFIDENCE_THRESHOLD && better_best {
                    self.best = Some((handle, score));
                }

                // What I report upward: if I'm junk, my whole subtree taints
                // any ancestor that sums me in (FM4). If I'm clean, only
                // whatever junk is nested inside me propagates further up.
                NodeStats {
                    total_text_len: stats.total_text_len,
                    link_text_len: stats.link_text_len,
                    junk_text_len: if is_junk { stats.total_text_len } else { stats.junk_text_len },
                }
            }
        }
    }

    /// FM2: if the winning content node has a sibling `<header>` element
    /// (common CMS/blog pattern — the H1 title sits in a `<header>` next to
    /// `<article>`, not inside it) and the winner doesn't already contain an
    /// `<h1>`, return that header so its content can be prepended during
    /// Markdown emission.
    fn find_sibling_header(&self, winner: NodeHandle) -> Option<NodeHandle> {
        let winner_node = winner.get(self.parser)?.clone();
        let winner_tag = winner_node.as_tag()?;
        if subtree_has_h1(winner_tag, self.parser) {
            return None;
        }

        let parent = *self.parents.get(&winner)?;
        let parent_node = parent.get(self.parser)?.clone();
        let parent_tag = parent_node.as_tag()?;

        for sibling in parent_tag.children().top().iter() {
            if *sibling == winner {
                continue;
            }
            if let Some(node) = sibling.get(self.parser) {
                if let Some(tag) = node.as_tag() {
                    if tag.name().as_utf8_str() == "header" {
                        return Some(*sibling);
                    }
                }
            }
        }
        None
    }

    /// Repeated-sibling-content handling (WCXB-informed, SPEC.md §11.1.3):
    /// forum threads, product grids, and listing cards spread real content
    /// across *many* same-tag sibling containers rather than one. Picking
    /// only the single globally-best-scoring node structurally can't
    /// represent that -- a sibling forum post can score well below the
    /// global CONFIDENCE_THRESHOLD (that's exactly why it didn't win
    /// outright) while still clearly being real content relative to its
    /// winning sibling.
    ///
    /// Extends the winner to include same-tag siblings scoring at least
    /// `SIBLING_CLUSTER_RATIO` of the winner's own score, in document
    /// order. For the common single-article case (no qualifying siblings),
    /// this returns exactly `[winner]` -- purely additive, zero regression
    /// risk for page types that already work.
    fn find_content_cluster(&self, winner: NodeHandle, winner_score: f64) -> Vec<NodeHandle> {
        let winner_name = winner
            .get(self.parser)
            .and_then(Node::as_tag)
            .map(|t| t.name().as_utf8_str().to_string());
        let (Some(winner_name), Some(&parent)) = (winner_name, self.parents.get(&winner)) else {
            return vec![winner];
        };
        let Some(parent_tag) = parent.get(self.parser).and_then(Node::as_tag) else {
            return vec![winner];
        };

        let threshold = winner_score * SIBLING_CLUSTER_RATIO;
        let mut cluster = Vec::new();
        for sibling in parent_tag.children().top().iter() {
            if *sibling == winner {
                cluster.push(*sibling);
                continue;
            }
            let Some(sibling_tag) = sibling.get(self.parser).and_then(Node::as_tag) else {
                continue;
            };
            if sibling_tag.name().as_utf8_str() != winner_name {
                continue;
            }
            let sibling_score = self.scores.get(sibling).copied().unwrap_or(0.0);
            if sibling_score >= threshold {
                cluster.push(*sibling);
            }
        }
        // `.top()` iteration is already document order, so `cluster` is too.
        cluster
    }
}

/// Scores using *clean* text length (total minus whatever's tainted by a
/// junk-classified descendant subtree, per `NodeStats::junk_text_len`) --
/// not raw total length. This is what stops a coarse ancestor from
/// out-scoring a precise one just by summing in extra (junk) text (FM4).
fn score_node(stats: &NodeStats, class_bonus: f64, is_positive_tag: bool, is_junk: bool) -> f64 {
    if stats.total_text_len == 0 {
        return 0.0;
    }

    let clean_text_len = stats.total_text_len.saturating_sub(stats.junk_text_len);
    let link_density = stats.link_text_len as f64 / stats.total_text_len as f64;
    let mut score = clean_text_len as f64 * (1.0 - link_density);

    if is_positive_tag {
        score += 100.0;
    } else if is_junk {
        score -= 200.0;
    }

    score += class_bonus;

    score
}

/// FM4: class/id keyword scoring — penalizes newsletter/signup/nav-style
/// chrome, rewards content-like containers. FM5: this is purely
/// feature-based, not a tag allowlist, so `<form>`-wrapped content is
/// scored the same as any other container.
fn class_id_bonus(tag: &HTMLTag) -> f64 {
    let mut haystack = String::new();
    if let Some(Some(class)) = tag.attributes().get("class") {
        haystack.push_str(&class.as_utf8_str().to_lowercase());
    }
    if let Some(Some(id)) = tag.attributes().get("id") {
        haystack.push(' ');
        haystack.push_str(&id.as_utf8_str().to_lowercase());
    }
    if haystack.is_empty() {
        return 0.0;
    }

    let mut bonus = 0.0;
    for pattern in JUNK_PATTERNS {
        if haystack.contains(pattern) {
            bonus -= 150.0;
        }
    }
    for pattern in CONTENT_PATTERNS {
        if haystack.contains(pattern) {
            bonus += 50.0;
        }
    }
    bonus
}

fn subtree_has_h1(tag: &HTMLTag, parser: &Parser) -> bool {
    if tag.name().as_utf8_str() == "h1" {
        return true;
    }
    for child in tag.children().top().iter() {
        if let Some(node) = child.get(parser) {
            if let Some(child_tag) = node.as_tag() {
                if subtree_has_h1(child_tag, parser) {
                    return true;
                }
            }
        }
    }
    false
}

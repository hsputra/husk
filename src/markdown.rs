use tl::{HTMLTag, Node, Parser};

use crate::extract::ExtractedContent;

/// Tags that structure output (start a new block). Anything else
/// encountered as a direct child of a block container is inline content
/// and gets folded into an implicit paragraph (FM3 -- bare text/inline
/// content with no wrapping `<p>` must not be silently dropped).
const BLOCK_TAGS: &[&str] = &[
    "h1", "h2", "h3", "h4", "h5", "h6", "p", "ul", "ol", "blockquote", "div",
    "section", "article", "main", "figure", "form",
];

/// Chrome tags that must never be folded into inline/implicit-paragraph
/// content, even when they turn up *inside* the winning content node
/// (e.g. a breadcrumb `<nav>` nested at the top of an `<article>`).
/// Without this, the "fold unknown tags into inline text" fallback that
/// exists for FM3 ends up leaking chrome into the output instead of
/// dropping it -- this was measured directly against a real page during
/// v0.1 accuracy testing (precision 0.691 due to leaked breadcrumb links).
/// Note: `form` is deliberately *not* here -- FM5 requires form-wrapped
/// content to still be extracted, since real sites (e.g. Reddit comments)
/// nest legitimate content inside `<form>`.
const EXCLUDE_TAGS: &[&str] = &["nav", "header", "footer", "aside", "button"];

/// v0.1 scope: headings, paragraphs, nested lists, links. No tables, code
/// blocks, or images yet (SPEC.md §14 milestones) -- those are v0.2.
pub fn emit(extracted: &ExtractedContent, parser: &Parser) -> String {
    let mut out = String::new();

    if let Some(header) = extracted.prepended_header {
        if let Some(node) = header.get(parser) {
            if let Some(tag) = node.as_tag() {
                let text = inline_text(tag, parser);
                if !text.trim().is_empty() {
                    out.push_str("# ");
                    out.push_str(text.trim());
                    out.push_str("\n\n");
                }
            }
        }
    }

    // Usually one node; multiple when a repeated-sibling content cluster
    // was detected (forum posts, product cards -- see extract.rs
    // find_content_cluster). Each is emitted in document order, same
    // paragraph/list/heading rules as a single-node extraction.
    for handle in &extracted.content {
        if let Some(node) = handle.get(parser) {
            if let Some(tag) = node.as_tag() {
                emit_block_children(tag, parser, &mut out);
            }
        }
    }

    normalize_whitespace(&out)
}

fn emit_block_children(tag: &HTMLTag, parser: &Parser, out: &mut String) {
    let mut inline_buffer = String::new();

    for child in tag.children().top().iter() {
        let node = match child.get(parser) {
            Some(n) => n.clone(),
            None => continue,
        };
        match node {
            Node::Raw(bytes) => {
                inline_buffer.push_str(&bytes.as_utf8_str());
                inline_buffer.push(' ');
            }
            Node::Tag(ref child_tag) => {
                let name = child_tag.name().as_utf8_str().to_string();
                if EXCLUDE_TAGS.contains(&name.as_str()) {
                    // Chrome nested inside the winning content node (e.g. a
                    // breadcrumb <nav> at the top of an <article>) -- drop
                    // it, don't fold it into surrounding prose.
                } else if BLOCK_TAGS.contains(&name.as_str()) {
                    flush_inline(&mut inline_buffer, out);
                    emit_block(child_tag, parser, out, 0);
                } else {
                    // Inline tag (a/span/strong/em/b/i/code/...) sitting
                    // directly in a block container with no wrapping <p> --
                    // fold it into the pending implicit paragraph instead
                    // of dropping it.
                    inline_buffer.push_str(&render_inline_node(&node, parser));
                    inline_buffer.push(' ');
                }
            }
            Node::Comment(_) => {}
        }
    }
    flush_inline(&mut inline_buffer, out);
}

fn flush_inline(buffer: &mut String, out: &mut String) {
    let text = collapse_spaces(buffer);
    if !text.is_empty() {
        out.push_str(&text);
        out.push_str("\n\n");
    }
    buffer.clear();
}

fn emit_block(tag: &HTMLTag, parser: &Parser, out: &mut String, list_depth: usize) {
    let name = tag.name().as_utf8_str().to_string();

    match name.as_str() {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level: usize = name[1..].parse().unwrap_or(1);
            let text = inline_text(tag, parser);
            if !text.trim().is_empty() {
                out.push_str(&"#".repeat(level));
                out.push(' ');
                out.push_str(text.trim());
                out.push_str("\n\n");
            }
        }
        "p" => {
            let text = inline_text(tag, parser);
            if !text.trim().is_empty() {
                out.push_str(text.trim());
                out.push_str("\n\n");
            }
        }
        "ul" | "ol" => {
            emit_list(tag, parser, out, list_depth, name.as_str() == "ol");
            out.push('\n');
        }
        "blockquote" => {
            let text = inline_text(tag, parser);
            if !text.trim().is_empty() {
                for line in text.trim().lines() {
                    out.push_str("> ");
                    out.push_str(line);
                    out.push('\n');
                }
                out.push('\n');
            }
        }
        // Transparent containers: recurse into children as blocks.
        "div" | "section" | "article" | "main" | "figure" | "form" => {
            emit_block_children(tag, parser, out);
        }
        _ => {}
    }
}

fn emit_list(tag: &HTMLTag, parser: &Parser, out: &mut String, depth: usize, ordered: bool) {
    let indent = "  ".repeat(depth);
    let mut index = 1;
    for child in tag.children().top().iter() {
        let node = match child.get(parser) {
            Some(n) => n.clone(),
            None => continue,
        };
        let li_tag = match &node {
            Node::Tag(t) if t.name().as_utf8_str() == "li" => t,
            _ => continue,
        };

        // A nested <ul>/<ol> inside this <li> gets emitted as a nested
        // list (FM1 -- the exact pattern python-markdownify mangles);
        // everything else in the <li> is inline text on the bullet line.
        let mut inline_parts = String::new();
        let mut nested = String::new();
        for grandchild in li_tag.children().top().iter() {
            let gnode = match grandchild.get(parser) {
                Some(n) => n.clone(),
                None => continue,
            };
            match gnode {
                Node::Tag(ref t) if t.name().as_utf8_str() == "ul" => {
                    emit_list(t, parser, &mut nested, depth + 1, false);
                }
                Node::Tag(ref t) if t.name().as_utf8_str() == "ol" => {
                    emit_list(t, parser, &mut nested, depth + 1, true);
                }
                Node::Tag(ref t) => inline_parts.push_str(&inline_text(t, parser)),
                Node::Raw(ref bytes) => inline_parts.push_str(&bytes.as_utf8_str()),
                _ => {}
            }
        }

        let bullet = if ordered {
            format!("{}. ", index)
        } else {
            "- ".to_string()
        };
        out.push_str(&indent);
        out.push_str(&bullet);
        out.push_str(inline_parts.trim());
        out.push('\n');
        out.push_str(&nested);
        index += 1;
    }
}

/// Flattens inline content to a Markdown string, preserving `<a href>` as
/// `[text](href)`. Other inline tags (span/strong/em/...) are flattened to
/// their text content in v0.1.
fn inline_text(tag: &HTMLTag, parser: &Parser) -> String {
    let mut out = String::new();
    for child in tag.children().top().iter() {
        let node = match child.get(parser) {
            Some(n) => n.clone(),
            None => continue,
        };
        out.push_str(&render_inline_node(&node, parser));
    }
    collapse_spaces(&out)
}

/// Renders a single node (text, `<a>`, or any other inline/unknown tag) to
/// an inline Markdown fragment. Shared by `inline_text` (looping over a
/// parent's children) and `emit_block_children`'s bare-inline-content path
/// (FM3), so both dropping points render inline content identically.
fn render_inline_node(node: &Node, parser: &Parser) -> String {
    match node {
        Node::Raw(bytes) => bytes.as_utf8_str().to_string(),
        Node::Tag(t) if t.name().as_utf8_str() == "a" => {
            let link_text = inline_text(t, parser);
            let href = t
                .attributes()
                .get("href")
                .flatten()
                .map(|b| b.as_utf8_str().to_string())
                .unwrap_or_default();
            if href.is_empty() || link_text.trim().is_empty() {
                link_text
            } else {
                format!("[{}]({})", link_text.trim(), href)
            }
        }
        Node::Tag(t) if t.name().as_utf8_str() == "br" => " ".to_string(),
        Node::Tag(t) => inline_text(t, parser),
        Node::Comment(_) => String::new(),
    }
}

fn collapse_spaces(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut last_was_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_was_space {
                result.push(' ');
            }
            last_was_space = true;
        } else {
            result.push(c);
            last_was_space = false;
        }
    }
    result.trim().to_string()
}

fn normalize_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank_run = 0;
    for line in s.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
    // FM3 note: an empty extraction produces an empty string here, which is
    // a valid (if degenerate) Markdown document -- the never-empty
    // invariant is about the *extraction* stage never picking nothing when
    // real text exists, not about every possible output being non-empty.
}

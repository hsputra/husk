//! Golden-file / invariant tests for the failure modes documented in
//! docs/husk/SPEC.md §4 (FM1-FM7). Each test is built from the actual HTML
//! pattern that broke a competitor tool, per the citations in the spec.
//! v0.1 scope covers the extraction-stage failure modes (FM1-FM5); FM6
//! (code-block language tags) is Markdown-emission-stage and lands in v0.2.

const LOREM: &str = "This paragraph contains enough substantive prose text to \
clear the extraction confidence threshold reliably during scoring, since \
short snippets would not accumulate sufficient text density to win against \
surrounding chrome elements in the density-based heuristic.";

/// FM1: nested lists must not get mangled (python-markdownify#84).
#[test]
fn fm1_nested_lists_preserved() {
    let html = format!(
        r#"<html><body><article><p>{LOREM}</p><p>{LOREM}</p>
        <ul>
            <li>Top level A
                <ul>
                    <li>Nested A1</li>
                    <li>Nested A2</li>
                </ul>
            </li>
            <li>Top level B</li>
        </ul>
        </article></body></html>"#
    );
    let md = husk::extract_markdown(&html);

    assert!(md.contains("- Top level A"), "output was:\n{md}");
    assert!(md.contains("- Top level B"), "output was:\n{md}");
    assert!(md.contains("  - Nested A1"), "nested item not indented, output was:\n{md}");
    assert!(md.contains("  - Nested A2"), "nested item not indented, output was:\n{md}");
}

/// FM2: H1 must not be dropped when `<header>` sits as a sibling outside
/// `<article>` (trafilatura#642) -- a very common CMS/blog theme pattern.
#[test]
fn fm2_sibling_header_h1_preserved() {
    let html = format!(
        r#"<html><body>
        <header><h1>The Real Article Title</h1></header>
        <article><p>{LOREM}</p><p>{LOREM}</p></article>
        </body></html>"#
    );
    let md = husk::extract_markdown(&html);

    assert!(
        md.starts_with("# The Real Article Title"),
        "sibling header H1 not prepended, output was:\n{md}"
    );
}

/// FM3: extraction must never silently return nothing on non-empty input
/// (trafilatura#586) -- even on atypical structure with no `<article>`/
/// `<main>` container, real text must survive.
#[test]
fn fm3_never_empty_on_atypical_structure() {
    let html = r#"<html><body>
    <div>Just a plain div with some real prose content in it, no article or
    main wrapper at all, the kind of atypical page structure that trips up
    extractors that only look for semantic containers.</div>
    </body></html>"#;
    let md = husk::extract_markdown(html);

    assert!(!md.trim().is_empty(), "extraction returned empty on non-empty input");
    assert!(md.contains("plain div with some real prose"));
}

/// FM4: junk-pattern scoring must specifically reject newsletter/signup
/// content, not just nav/footer/ads -- the documented trafilatura failure
/// on protocol.com (grabbed newsletter signup text instead of the article).
#[test]
fn fm4_newsletter_signup_rejected() {
    let html = format!(
        r#"<html><body>
        <div class="newsletter-signup">
            <p>Subscribe to our newsletter today and never miss an update,
            sign up now for free and join thousands of other readers who
            get our best content delivered straight to their inbox weekly.</p>
        </div>
        <article><p>{LOREM}</p><p>{LOREM}</p></article>
        </body></html>"#
    );
    let md = husk::extract_markdown(&html);

    assert!(md.contains("substantive prose"), "real article not extracted, output was:\n{md}");
    assert!(
        !md.to_lowercase().contains("subscribe to our newsletter"),
        "newsletter signup box was extracted instead of the article, output was:\n{md}"
    );
}

/// FM5: scoring must not hard-code which container tags can hold content
/// -- `<form>`-wrapped content (e.g. Reddit comments) must still be
/// scoreable, not skipped via a tag allowlist.
#[test]
fn fm5_form_wrapped_content_extracted() {
    let html = format!(
        r#"<html><body>
        <nav><a href="/">Home</a></nav>
        <form>
            <p>{LOREM}</p>
            <p>{LOREM}</p>
        </form>
        </body></html>"#
    );
    let md = husk::extract_markdown(&html);

    assert!(
        md.contains("substantive prose"),
        "form-wrapped content was not extracted, output was:\n{md}"
    );
}

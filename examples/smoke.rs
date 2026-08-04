fn main() {
    let html = r#"
<html><body>
<nav><a href="/">Home</a> <a href="/about">About</a></nav>
<article>
<h1>My Great Article</h1>
<p>This is the <a href="https://example.com">first</a> paragraph of real content with enough text to clear the confidence threshold for scoring purposes here.</p>
<p>Second paragraph continues the article with more substantive content to ensure the density scoring picks this node over the navigation clutter above.</p>
<ul>
<li>Item one
<ul><li>Nested item A</li><li>Nested item B</li></ul>
</li>
<li>Item two</li>
</ul>
</article>
<footer>Copyright 2026</footer>
</body></html>
"#;
    let md = husk::extract_markdown(html);
    println!("=== OUTPUT ===\n{}\n=== END ===", md);
}

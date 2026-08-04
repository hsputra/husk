mod extract;
mod markdown;

use std::sync::LazyLock;

use rayon::prelude::*;
use regex::Regex;

/// `tl`'s parser is deliberately not spec-strict (chosen for raw throughput
/// on real-world HTML -- see SPEC.md §7). In practice this means certain
/// inline `<script>` contents (JS containing `<`/`>`-like character
/// sequences that aren't actually markup) can desync its tokenizer badly
/// enough to lose the rest of the document, including `<body>` itself --
/// confirmed on a real page during v0.1 accuracy testing. Since script/style
/// content is discarded during extraction anyway (SKIP_TAGS), stripping
/// those blocks before parsing at all is a safe, zero-functional-cost fix
/// rather than a hack: we never wanted that content in the first place.
static SCRIPT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>.*?</script\s*>").unwrap());
static STYLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<style\b[^>]*>.*?</style\s*>").unwrap());

fn strip_script_and_style(html: &str) -> String {
    let no_script = SCRIPT_RE.replace_all(html, "");
    STYLE_RE.replace_all(&no_script, "").into_owned()
}

/// Core extraction entry point, usable from pure Rust (tests, benchmarks)
/// without going through Python at all.
pub fn extract_markdown(html: &str) -> String {
    let cleaned = strip_script_and_style(html);
    let dom = tl::parse(&cleaned, tl::ParserOptions::default());
    let dom = match dom {
        Ok(dom) => dom,
        Err(_) => return String::new(),
    };
    let parser = dom.parser();
    match extract::find_main_content(&dom) {
        Some(extracted) => markdown::emit(&extracted, parser),
        None => String::new(),
    }
}

/// Bulk entry point: processes many documents in parallel across all
/// available CPU cores via Rayon. This is the actual claimed differentiator
/// (SPEC.md §11.1 target: throughput at scale) -- unlike single-page
/// `extract_markdown`, which any two-line Python glue script can already
/// approximate the *shape* of, this is the dimension a same-process,
/// no-GIL thread pool can do that Python fundamentally cannot replicate
/// without paying for it in separate OS processes.
pub fn extract_markdown_many(htmls: &[String]) -> Vec<String> {
    htmls.par_iter().map(|html| extract_markdown(html)).collect()
}

#[cfg(feature = "python")]
mod python {
    use pyo3::prelude::*;

    #[pyfunction(name = "extract")]
    fn py_extract(html: &str) -> PyResult<String> {
        Ok(crate::extract_markdown(html))
    }

    /// Releases the GIL for the whole batch so Python threads aren't
    /// blocked while Rayon works across cores.
    #[pyfunction(name = "extract_many")]
    fn py_extract_many(py: Python<'_>, htmls: Vec<String>) -> PyResult<Vec<String>> {
        py.allow_threads(|| Ok(crate::extract_markdown_many(&htmls)))
    }

    #[pymodule]
    fn husk(_py: Python<'_>, m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(py_extract, m)?)?;
        m.add_function(wrap_pyfunction!(py_extract_many, m)?)?;
        Ok(())
    }
}

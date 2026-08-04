mod extract;
mod markdown;

/// Core extraction entry point, usable from pure Rust (tests, benchmarks)
/// without going through Python at all.
pub fn extract_markdown(html: &str) -> String {
    let dom = tl::parse(html, tl::ParserOptions::default());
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

#[cfg(feature = "python")]
mod python {
    use pyo3::prelude::*;

    #[pyfunction(name = "extract")]
    fn py_extract(html: &str) -> PyResult<String> {
        Ok(crate::extract_markdown(html))
    }

    #[pymodule]
    fn husk(_py: Python<'_>, m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(py_extract, m)?)?;
        Ok(())
    }
}

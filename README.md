# Husk

Blazing-fast HTML → clean Markdown extraction for RAG pipelines, written in
Rust with native Python bindings.

Status: early development.

## Why

RAG ingestion pipelines burn enormous CPU time cleaning scraped HTML before
it ever reaches an embedding model — stripping nav/ads/scripts, extracting
main content, and converting to Markdown, usually in Python with
BeautifulSoup/bleach/trafilatura-style tooling. Husk does the same job in
native Rust for an order-of-magnitude speedup, with a drop-in Python API.

## Status

Not yet published. MVP scope and API are still being designed.

## License

Dual-licensed under MIT or Apache-2.0, at your option.

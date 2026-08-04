# Husk

Turn messy real-world HTML into clean Markdown for RAG pipelines — in
Rust, with a native Python API. No GPU required.

```python
import husk

markdown = husk.extract(html)                 # one page
markdown_list = husk.extract_many(list_of_html)  # many, in parallel
```

## Why

Most content-extraction tools today are either:

- **Slow Python heuristics** (trafilatura, readability, BeautifulSoup) — accurate, but single-threaded and CPU-heavy at scale.
- **Neural models** (Jina's ReaderLM-v2, Dripper) — very accurate, but need a GPU and run at a few pages per second.

Husk is a plain heuristic algorithm that runs on CPU only, and lands in the
same accuracy range as those GPU-bound neural models — while processing
thousands of documents per second on a laptop. If you're ingesting content
at a scale where GPU inference per page isn't practical or affordable,
that's the gap Husk fills.

## Where it stands today

Measured on real, public benchmarks — not projected:

| | Result |
|---|---|
| Accuracy (WCXB, 7 page types, 1,497 pages) | **F1 0.747** — beats 6 of 11 published baselines, ties ReaderLM-v2 (1.5B-parameter model) |
| Accuracy (articles only) | F1 0.819 |
| Speed vs. a parallelized Python baseline | **~4.5x**, same hardware, both fully using all cores |
| Throughput | ~5,100 docs/sec (18 cores) / ~660 docs/sec (1 core) |

**Honest caveat**: accuracy is weaker on forum, product, and listing pages
(F1 0.46–0.59) than on articles or docs (F1 0.75–0.86) — those page types
spread real content across many repeated elements (multiple posts, product
cards), and the current algorithm only picks one. That's the next thing
being worked on.

## Status

v0.1: core extraction + Markdown conversion + bulk API all work. Not yet
on crates.io / PyPI. No frontmatter/metadata extraction or chunk-boundary
output yet — that's next.

## License

Dual-licensed under MIT or Apache-2.0, at your option.

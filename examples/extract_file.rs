//! Dev utility: extract a local HTML file to Markdown and print it.
//! `HUSK_DEBUG=1` prints the top-scoring extraction candidates to stderr.
//!
//! Usage: cargo run --example extract_file <path-to-html-file>

use std::env;
use std::fs;

fn main() {
    let path = env::args().nth(1).expect("usage: extract_file <html file>");
    let html = fs::read_to_string(path).unwrap();
    let md = husk::extract_markdown(&html);
    println!("{md}");
}

//! Time repeated lexical search and context selection against a resident workspace.
use glos::{Case, Expansion, Options, Query, Scope, Workspace};
use std::{hint::black_box, time::Instant};

fn main() -> anyhow::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .expect("pass the corpus directory");
    let w = Workspace::open(root, Options::default())?;
    let q = Query::new(&["android".into()], Case::Sensitive, false, false)?;
    let now = Instant::now();
    for _ in 0..100 {
        let lines = w.search(&q, |_| true)?;
        black_box(w.contexts(&lines, Scope::Auto, Expansion::default()));
    }
    println!("{:.4}", now.elapsed().as_secs_f64() * 10.);
    Ok(())
}

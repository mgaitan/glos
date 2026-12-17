//! Run once with "write", then with "read" over the same trusted snapshot.
use panache_parser::{Flavor, ParserOptions, parse};
use salsa::{Database, DatabaseImpl, Setter};
use std::{
    env, fs,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

static PARSES: AtomicUsize = AtomicUsize::new(0);
const SAMPLE: &str = "(datos)=\n# Guía\n\nSee {ref}`datos`.[^uno] [doc](b.md#hey)\n\n| A | B |\n|---|---|\n| α | β |\n\n[^uno]: nota\n\n:::{warning}\n:key: val\nHi!\n:::\n\n```rust\nlet x=1;\n```\n";

#[salsa::input(persist)]
struct File {
    #[returns(ref)]
    text: String,
}

#[salsa::input(persist, singleton)]
struct Root {
    #[returns(ref)]
    files: Vec<File>,
}

fn tree(s: &str) -> panache_parser::SyntaxNode {
    let mut options = ParserOptions::for_flavor(Flavor::Myst);
    options.extensions.myst_colon_fence = true;
    parse(s, Some(options))
}

#[salsa::tracked(persist, returns(ref))]
fn ranges(db: &dyn Database, file: File) -> Vec<(u32, u32)> {
    PARSES.fetch_add(1, Ordering::Relaxed);
    let s = file.text(db);
    let root = tree(s);
    assert_eq!(root.text().to_string(), *s);
    root.descendants()
        .map(|n| (n.text_range().start().into(), n.text_range().end().into()))
        .collect()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.len() < 3 {
        for s in [SAMPLE.to_owned(), SAMPLE.replace('\n', "\r\n")] {
            let t = tree(&s);
            println!("equal={} {t:#?}", t.text().to_string() == s);
        }
        return Ok(());
    }
    let mut db = DatabaseImpl::default();
    let start = Instant::now();
    let root = if args[1] == "write" {
        Root::new(
            &db,
            (0..1000)
                .map(|i| File::new(&db, format!("{SAMPLE}\n{i}")))
                .collect(),
        )
    } else {
        let data = fs::read(&args[2])?;
        <dyn Database>::deserialize(&mut db, &mut serde_json::Deserializer::from_slice(&data))?;
        Root::get(&db)
    };
    println!("init/restore {:?}", start.elapsed());
    for pass in 0..3 {
        let now = Instant::now();
        if pass == 2 {
            let file = root.files(&db)[0];
            file.set_text(&mut db)
                .to(format!("{SAMPLE}\nedit {}", args[1]));
        }
        for &file in root.files(&db) {
            std::hint::black_box(ranges(&db, file));
        }
        println!(
            "pass {pass} {:?} parses {}",
            now.elapsed(),
            PARSES.swap(0, Ordering::Relaxed)
        );
    }
    if args[1] == "write" {
        let now = Instant::now();
        let bytes = serde_json::to_vec(&<dyn Database>::as_serialize(&mut db))?;
        fs::write(&args[2], &bytes)?;
        println!("snapshot {:?} {} bytes", now.elapsed(), bytes.len());
    }
    Ok(())
}

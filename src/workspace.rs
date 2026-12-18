use crate::{
    cache::{self, Entry, Manifest, Stamp},
    db::{self, Database, Inventory, Source},
    graph::{Graph, Resolution},
    parser::{Facts, Flavor},
};
use anyhow::{Result, ensure};
use ignore::WalkBuilder;
use salsa::Setter;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[derive(Debug, Default, Clone)]
pub struct Options {
    pub flavor: Flavor,
    pub hidden: bool,
    pub no_ignore: bool,
    pub no_cache: bool,
    /// Explicit file arguments override ignore rules.
    pub explicit: BTreeSet<String>,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub documents: usize,
    pub parsed: usize,
    pub reused: usize,
    pub targets: usize,
    pub references: usize,
    pub unresolved: usize,
    pub graph_runs: usize,
    pub discovery: Duration,
    pub restore: Duration,
    pub update: Duration,
    pub parsing: Duration,
    pub resolution: Duration,
    pub serialization: Duration,
    pub cache_error: Option<String>,
}

pub struct Workspace {
    root: PathBuf,
    options: Options,
    db: Database,
    inventory: Inventory,
    pub stats: Stats,
    pub errors: Vec<String>,
}

pub(crate) fn is_markdown(p: &Path) -> bool {
    p.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["md", "markdown", "mdown", "myst"]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(s))
    })
}

impl Workspace {
    pub fn open(root: impl AsRef<Path>, options: Options) -> Result<Self> {
        let root = root.as_ref();
        ensure!(
            root.symlink_metadata()?.is_dir(),
            "expected a directory, got {}",
            root.display()
        );
        let root = root.canonicalize()?;
        ensure!(
            !root.components().any(|c| c.as_os_str() == cache::DIR),
            "refusing to index the cache"
        );
        let db = Database::default();
        let inventory = Inventory::new(&db, vec![]);
        let mut w = Self {
            root,
            options,
            db,
            inventory,
            stats: Stats::default(),
            errors: vec![],
        };
        w.refresh()?;
        Ok(w)
    }
    fn discover(&mut self) -> BTreeSet<String> {
        let o = &self.options;
        let mut paths = BTreeSet::new();
        let mut walker = WalkBuilder::new(&self.root);
        walker
            .hidden(!o.hidden)
            .require_git(false)
            .ignore(!o.no_ignore)
            .git_ignore(!o.no_ignore)
            .git_exclude(!o.no_ignore)
            .git_global(!o.no_ignore)
            .filter_entry(|e| e.file_name() != cache::DIR && e.file_name() != ".git");
        if !o.no_ignore {
            walker.add_custom_ignore_filename(".rgignore");
        }
        for item in walker.build() {
            match item {
                Ok(e) if e.file_type().is_some_and(|ty| ty.is_file()) && is_markdown(e.path()) => {
                    let p = e.path().strip_prefix(&self.root).unwrap();
                    if let Some(name) = p.to_str() {
                        paths.insert(name.replace(std::path::MAIN_SEPARATOR, "/"));
                    } else {
                        self.errors.push(format!("{}: non-UTF-8 path", p.display()));
                    }
                }
                Err(e) => self.errors.push(e.to_string()),
                _ => (),
            }
        }
        for p in &o.explicit {
            if Path::new(p).file_name().is_some_and(|n| n == p.as_str())
                && is_markdown(Path::new(p))
            {
                paths.insert(p.clone());
            }
        }
        paths
    }

    /// Rediscover the complete inventory, changing only affected Salsa inputs.
    pub fn refresh(&mut self) -> Result<()> {
        self.errors.clear();
        let mut stats = Stats::default();
        let now = Instant::now();
        let paths = self.discover();
        stats.discovery = now.elapsed();
        let now = Instant::now();
        let o = &self.options;
        let mut previous = if o.no_cache {
            None
        } else {
            Manifest::load(&self.root, o.flavor)
        };
        stats.restore = now.elapsed();
        let mut dirty = previous
            .as_ref()
            .is_none_or(|m| m.files.len() != paths.len());
        let mut manifest = Manifest::empty(&self.root, o.flavor);
        let now = Instant::now();
        let prior: BTreeMap<_, _> = self
            .files()
            .iter()
            .map(|&s| (s.path(&self.db).clone(), s))
            .collect();
        let mut files = Vec::new();
        let mut stamps = vec![];
        for path in paths {
            let full = self.root.join(&path);
            let (stamp, text) = match read(&full) {
                Ok(x) => x,
                Err(e) => {
                    self.errors.push(format!("{path}: {e}"));
                    dirty = true;
                    continue;
                }
            };
            let cached = previous.as_mut().and_then(|m| m.files.remove(&path));
            let fresh = cached.as_ref().is_some_and(|c| stamp.matches(&c.stamp));
            let hash = if o.no_cache {
                String::new()
            } else if fresh {
                cached.as_ref().unwrap().hash.clone()
            } else {
                dirty = true;
                blake3::hash(text.as_bytes()).to_hex().to_string()
            };
            let restored = cached
                .filter(|e| e.hash == hash && cache::valid(&e.facts, &text))
                .map(|e| e.facts);
            dirty |= restored.is_none();
            let source = if let Some(&s) = prior.get(&path) {
                if s.text(&self.db) != &text {
                    s.set_text(&mut self.db).to(text);
                    s.set_restored(&mut self.db).to(restored);
                }
                s
            } else {
                Source::new(&self.db, path, text, o.flavor, restored)
            };
            files.push(source);
            stamps.push((stamp, hash));
        }
        if self.files() != files {
            self.inventory.set_files(&mut self.db).to(files);
        }
        stats.update = now.elapsed();
        let now = Instant::now();
        for (&source, (stamp, hash)) in self.files().iter().zip(stamps) {
            let facts = db::facts(&self.db, source);
            stats.targets += facts.defs.len();
            stats.references += facts.refs.len();
            if dirty && !o.no_cache {
                manifest.files.insert(
                    source.path(&self.db).clone(),
                    Entry {
                        stamp,
                        hash,
                        facts: facts.clone(),
                    },
                );
            }
        }
        stats.parsing = now.elapsed();
        let now = Instant::now();
        let graph = self.graph();
        stats.unresolved = graph
            .forward
            .iter()
            .flatten()
            .filter(|r| matches!(r, Resolution::Missing | Resolution::Ambiguous(_)))
            .count();
        stats.resolution = now.elapsed();
        stats.documents = self.files().len();
        stats.parsed = self.db.counts.parses.swap(0, Ordering::Relaxed);
        stats.graph_runs = self.db.counts.graphs.swap(0, Ordering::Relaxed);
        stats.reused = stats.documents - stats.parsed;
        if dirty && !o.no_cache {
            let now = Instant::now();
            if let Err(e) = manifest.save() {
                stats.cache_error = Some(e.to_string());
            }
            stats.serialization = now.elapsed();
        }
        self.stats = stats;
        self.errors.sort();
        Ok(())
    }

    pub fn diagnostics(&self) -> Vec<String> {
        let graph = self.graph();
        let mut problems = vec![];
        for t in &graph.duplicates {
            let f = self.facts(t.doc.0);
            let d = &f.defs[t.definition.unwrap()];
            problems.push((
                t.doc.0,
                f.line(d.span.start),
                format!("duplicate target '{}'", d.symbol.1),
            ));
        }
        for (i, edges) in graph.forward.iter().enumerate() {
            let f = self.facts(i);
            for (r, state) in f.refs.iter().zip(edges) {
                let reason = match state {
                    Resolution::Missing => "unresolved",
                    Resolution::Ambiguous(_) => "ambiguous",
                    _ => continue,
                };
                problems.push((
                    i,
                    f.line(r.span.start),
                    format!("{reason} reference '{}'", r.key.1),
                ));
            }
        }
        problems.sort();
        problems
            .into_iter()
            .map(|(i, line, msg)| format!("{}:{line}: {msg}", self.path(i)))
            .collect()
    }
    fn files(&self) -> &[Source] {
        self.inventory.files(&self.db)
    }
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files().iter().map(|s| s.path(&self.db).as_str())
    }
    pub(crate) fn graph(&self) -> &Graph {
        db::graph(&self.db, self.inventory)
    }
    pub(crate) fn facts(&self, i: usize) -> &Facts {
        db::facts(&self.db, self.files()[i])
    }
    pub(crate) fn path(&self, i: usize) -> &str {
        self.files()[i].path(&self.db)
    }
    pub(crate) fn text(&self, i: usize) -> &str {
        self.files()[i].text(&self.db)
    }
}

fn read(path: &Path) -> Result<(Stamp, String)> {
    let m = path.symlink_metadata()?;
    ensure!(m.is_file(), "expected a regular file");
    ensure!(
        m.len() < u32::MAX as u64,
        "document exceeds parser size limit"
    );
    Ok((Stamp::new(&m), fs::read_to_string(path)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Case, Expansion, Query, Scope};

    fn compare(incremental: &Workspace) {
        let clean = Workspace::open(
            &incremental.root,
            Options {
                no_cache: true,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(incremental.paths().eq(clean.paths()));
        for i in 0..clean.stats.documents {
            assert_eq!(incremental.facts(i), clean.facts(i));
        }
        assert_eq!(incremental.graph(), clean.graph());
        assert!(incremental.outline(|_| true).eq(clean.outline(|_| true)));
        for path in clean.paths() {
            let a = incremental.locate(path, crate::Selector::Document).unwrap();
            let b = clean.locate(path, crate::Selector::Document).unwrap();
            assert_eq!(a.links(), b.links());
            assert_eq!(a.backlinks(), b.backlinks());
        }
        assert_eq!(incremental.diagnostics(), clean.diagnostics());
        let q = Query::new(
            &["See|Storage|Android".into()],
            Case::Sensitive,
            false,
            false,
        )
        .unwrap();
        let expand = Expansion {
            refs: true,
            backrefs: true,
            ..Expansion::default()
        };
        let a = incremental.search(&q, |_| true).unwrap();
        let b = clean.search(&q, |_| true).unwrap();
        assert_eq!(
            incremental.contexts(&a, Scope::Auto, expand),
            clean.contexts(&b, Scope::Auto, expand)
        );
    }

    #[test]
    fn incremental_equals_clean_after_each_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let a = root.join("a.md");
        let b = root.join("b.md");
        let c = root.join("c.md");
        let d = root.join("d.md");
        let original = "(access)=\n# Android\n\nStorage.";
        let link = "See {ref}`access`.";
        fs::write(&a, link).unwrap();
        fs::write(&b, original).unwrap();
        let mut w = Workspace::open(root, Options::default()).unwrap();
        assert_eq!(w.stats.parsed, 2);
        compare(&w);
        let mut check = |parsed, graphs| {
            w.refresh().unwrap();
            assert_eq!(w.stats.parsed, parsed);
            assert_eq!(w.stats.graph_runs, graphs);
            compare(&w);
            let restored = Workspace::open(root, Options::default()).unwrap();
            assert_eq!(restored.stats.parsed, 0);
            compare(&restored);
        };
        check(0, 0);
        fs::write(&b, format!("{original} Updated.")).unwrap();
        check(1, 0);
        fs::write(&b, format!("Preface\n\n{original}")).unwrap();
        check(1, 0);
        fs::write(&b, original.replace("access", "other")).unwrap();
        check(1, 1);
        fs::write(&b, "# Android\n\nStorage").unwrap();
        check(1, 1);
        fs::write(&c, original).unwrap();
        check(1, 1);
        fs::write(&b, link).unwrap();
        check(1, 1);
        fs::write(&a, "No link").unwrap();
        check(1, 1);
        fs::rename(&c, &d).unwrap();
        check(1, 1);
        fs::remove_file(&d).unwrap();
        check(0, 1);
        fs::write(&a, original).unwrap();
        check(1, 1);
    }
}

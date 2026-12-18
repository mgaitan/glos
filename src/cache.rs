use crate::parser::{Facts, Flavor, Kind, Span};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

pub const DIR: &str = ".glos_cache";
const SCHEMA: &str = concat!(
    "facts-4/glos-",
    env!("CARGO_PKG_VERSION"),
    "/panache-0.38.0"
);
const NAME: &str = "manifest";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    size: u64,
    modified: Option<u128>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}
impl Stamp {
    pub fn new(m: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            size: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
            #[cfg(unix)]
            identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        }
    }
    pub fn matches(&self, other: &Self) -> bool {
        self.modified.is_some() && self == other
    }
}

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub stamp: Stamp,
    pub hash: String,
    pub facts: Arc<Facts>,
}

#[derive(Serialize, Deserialize)]
pub struct Manifest {
    schema: String,
    root: PathBuf,
    flavor: Flavor,
    pub files: BTreeMap<String, Entry>,
}

impl Manifest {
    pub fn empty(root: &Path, flavor: Flavor) -> Self {
        Self {
            schema: SCHEMA.into(),
            root: root.to_owned(),
            flavor,
            files: BTreeMap::new(),
        }
    }
    pub fn load(root: &Path, flavor: Flavor) -> Option<Self> {
        let dir = root.join(DIR);
        let path = dir.join(NAME);
        if !dir.symlink_metadata().ok()?.is_dir() || !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let (digest, data) = bytes.split_at_checked(65)?;
        if blake3::hash(data).to_hex().as_bytes() != &digest[..64] {
            return None;
        }
        let m: Self = serde_json::from_slice(data).ok()?;
        (m.schema == SCHEMA && m.root == root && m.flavor == flavor).then_some(m)
    }
    pub fn save(&self) -> io::Result<()> {
        let dir = self.root.join(DIR);
        match fs::create_dir(&dir) {
            Ok(()) => {
                if let Ok(mut f) = fs::File::create_new(dir.join(".gitignore")) {
                    let _ = f.write_all(b"*\n");
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists && dir.symlink_metadata()?.is_dir() => {
            }
            Err(e) => return Err(e),
        }
        let data = serde_json::to_vec(self)?;
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        writeln!(temp, "{}", blake3::hash(&data))?;
        temp.write_all(&data)?;
        temp.persist(dir.join(NAME))?;
        Ok(())
    }
}

// A checksum detects torn/corrupt data. Also validate indices before using untrusted facts.
pub fn valid(f: &Facts, text: &str) -> bool {
    let span = |s: Span| text.get(s.start..s.end).is_some();
    let inside = |s: Span, outer: Span| span(s) && outer.start <= s.start && s.end <= outer.end;
    let located = |i: usize, s: Span| f.blocks.get(i).is_some_and(|b| inside(s, b.span));
    f.refs
        .windows(2)
        .all(|pair| pair[0].span.start <= pair[1].span.start)
        && f.defs
            .windows(2)
            .all(|pair| pair[0].span.start <= pair[1].span.start && pair[0].block <= pair[1].block)
        && f.lines.first() == Some(&0)
        && f.lines.windows(2).all(|w| {
            w[0] < w[1] && text.is_char_boundary(w[1]) && text.as_bytes()[w[1] - 1] == b'\n'
        })
        && f.blocks.iter().enumerate().all(|(i, b)| {
            span(b.span)
                && (i == 0 || f.blocks[i - 1].span.end <= b.span.start)
                && b.parent
                    .is_none_or(|p| p.0 < i && matches!(f.blocks[p.0].kind, Kind::Heading { .. }))
                && match &b.kind {
                    Kind::Heading { end, level, .. } => {
                        *level <= 6 && *end >= b.span.end && text.is_char_boundary(*end)
                    }
                    Kind::Table(rows) => rows.iter().all(|r| {
                        inside(r.span, b.span) && r.cells.iter().all(|&c| inside(c, r.span))
                    }),
                    _ => true,
                }
        })
        && f.defs
            .iter()
            .all(|d| d.block.0 < f.blocks.len() && span(d.span))
        && f.refs.iter().all(|r| located(r.block.0, r.span))
}

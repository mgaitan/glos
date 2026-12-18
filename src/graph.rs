use crate::{
    db::{Db, Source, declarations, exports},
    parser::{Namespace, Relation},
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct DocId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Target {
    pub doc: DocId,
    pub definition: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Resolution {
    Resolved(Target),
    Ambiguous(Vec<Target>),
    Missing,
    External,
    Unsupported,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Graph {
    pub forward: Vec<Vec<Resolution>>,
    pub incoming: BTreeMap<Target, Vec<(DocId, usize)>>,
    pub duplicates: Vec<Target>,
}

pub(crate) const FRAGMENT_NAMESPACES: [Namespace; 2] = [Namespace::Label, Namespace::Anchor];

type Symbols = BTreeMap<(Option<DocId>, Namespace, String), Vec<Target>>;

impl Graph {
    pub fn resolve(db: &dyn Db, files: &[Source]) -> Self {
        let mut result = Self::default();
        let mut docs = BTreeMap::new();
        let mut symbols = Symbols::new();
        for (i, &file) in files.iter().enumerate() {
            let doc = DocId(i);
            docs.insert(file.path(db).as_str(), doc);
            for (index, (ns, name)) in exports(db, file).iter().enumerate() {
                let target = Target {
                    doc,
                    definition: Some(index),
                };
                let scope = if *ns == Namespace::Label {
                    None
                } else {
                    Some(doc)
                };
                let entries = symbols.entry((scope, *ns, name.clone())).or_default();
                if !entries.is_empty() {
                    result.duplicates.push(target);
                }
                entries.push(target);
                if *ns == Namespace::Label {
                    symbols
                        .entry((Some(doc), *ns, name.clone()))
                        .or_default()
                        .push(target);
                }
            }
        }
        for (i, &file) in files.iter().enumerate() {
            let mut edges = vec![];
            for (j, (ty, name)) in declarations(db, file).iter().enumerate() {
                let state = resolve_one(&docs, &symbols, DocId(i), file.path(db), *ty, name);
                if let Resolution::Resolved(target) = state {
                    result
                        .incoming
                        .entry(target)
                        .or_default()
                        .push((DocId(i), j));
                }
                edges.push(state);
            }
            result.forward.push(edges);
        }
        result
    }
}

fn lookup(targets: Option<&Vec<Target>>) -> Resolution {
    match targets.map(Vec::as_slice) {
        Some([one]) => Resolution::Resolved(*one),
        Some(many) => Resolution::Ambiguous(many.to_vec()),
        None => Resolution::Missing,
    }
}

// Pure path arithmetic. No reference, even an absolute one, opens a file.
fn relative(from: &str, to: &str) -> Option<String> {
    let mut parts: Vec<_> = from.split('/').collect();
    parts.pop();
    for piece in to.split('/') {
        match piece {
            "" | "." => (),
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn resolve_one(
    docs: &BTreeMap<&str, DocId>,
    symbols: &Symbols,
    doc: DocId,
    path: &str,
    ty: Relation,
    name: &str,
) -> Resolution {
    use Resolution::*;
    match ty {
        Relation::Unsupported => return Unsupported,
        Relation::Note => {
            return lookup(symbols.get(&(Some(doc), Namespace::Note, name.to_owned())));
        }
        Relation::Ref => return lookup(symbols.get(&(None, Namespace::Label, name.to_owned()))),
        _ => (),
    }
    if name.starts_with("//")
        || name
            .split(['/', '#'])
            .next()
            .is_some_and(|s| s.contains(':'))
    {
        return External;
    }
    if name.starts_with('/') || name.contains(['?', '\\']) {
        return Unsupported;
    }
    let (file, anchor) = name.split_once('#').unwrap_or((name, ""));
    let dest = if file.is_empty() {
        doc
    } else {
        let Some(mut key) = relative(path, file) else {
            return Unsupported;
        };
        if ty == Relation::Doc && !key.ends_with(".md") {
            key.push_str(".md");
        }
        if !crate::workspace::is_markdown(std::path::Path::new(&key)) {
            return Unsupported;
        }
        let Some(&id) = docs.get(key.as_str()) else {
            return Missing;
        };
        id
    };
    if anchor.is_empty() {
        return Resolved(Target {
            doc: dest,
            definition: None,
        });
    }
    lookup(
        FRAGMENT_NAMESPACES
            .into_iter()
            .find_map(|ns| symbols.get(&(Some(dest), ns, anchor.to_owned()))),
    )
}

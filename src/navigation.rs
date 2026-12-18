//! Read-only navigation over the current inventory and resolved graph.
use crate::{
    Span, Workspace,
    graph::{DocId, FRAGMENT_NAMESPACES, Resolution, Target},
    parser::{BlockId, Kind, Namespace},
};
use anyhow::{Result, bail, ensure};
use std::collections::BTreeSet;

/// A location within one workspace-relative path. Line bounds are inclusive.
#[derive(Clone, Copy, Debug)]
pub enum Selector<'a> {
    Document,
    Fragment(&'a str),
    Lines { first: usize, last: usize },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Heading<'a> {
    pub path: &'a str,
    pub line: usize,
    pub level: usize,
    pub title: &'a str,
    pub anchor: &'a str,
    pub breadcrumbs: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Link<'a> {
    pub path: &'a str,
    pub line: usize,
    pub span: Span,
    pub text: &'a str,
    pub target: &'a str,
    pub status: &'static str,
    pub destination: Option<(&'a str, usize)>,
}

/// A resolved location borrows the workspace so its offsets cannot outlive a refresh.
pub struct Location<'a> {
    workspace: &'a Workspace,
    doc: DocId,
    focus: Focus,
    span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Document,
    Lines,
    Block(BlockId),
}

impl Workspace {
    /// Iterate in path and source order, including headings without explicit labels.
    pub fn outline(&self, include: impl Fn(&str) -> bool) -> impl Iterator<Item = Heading<'_>> {
        self.paths()
            .enumerate()
            .filter(move |(_, p)| include(p))
            .flat_map(|(i, path)| {
                let f = self.facts(i);
                f.defs.iter().filter_map(move |d| {
                    if d.symbol.0 != Namespace::Anchor {
                        return None;
                    }
                    let Kind::Heading { level, title, .. } = &f.blocks[d.block.0].kind else {
                        return None;
                    };
                    Some(Heading {
                        path,
                        line: f.line(d.span.start),
                        level: *level,
                        title,
                        anchor: &d.symbol.1,
                        breadcrumbs: f.breadcrumbs(Some(d.block)),
                    })
                })
            })
    }

    pub fn locate(&self, path: &str, selector: Selector<'_>) -> Result<Location<'_>> {
        let Some(i) = self.paths().position(|p| p == path) else {
            bail!("document not found in workspace: {path}")
        };
        let f = self.facts(i);
        let len = self.text(i).len();
        let (span, focus) = match selector {
            Selector::Document => (Span { start: 0, end: len }, Focus::Document),
            Selector::Fragment(name) => {
                ensure!(!name.is_empty(), "empty fragment in {path}#");
                let mut found = None;
                for ns in FRAGMENT_NAMESPACES {
                    let mut candidates = f
                        .defs
                        .iter()
                        .filter(|d| d.symbol.0 == ns && d.symbol.1 == name);
                    if let Some(d) = candidates.next() {
                        ensure!(
                            candidates.next().is_none(),
                            "ambiguous fragment '{name}' in {path}"
                        );
                        found = Some(d.block);
                        break;
                    }
                }
                let Some(id) = found else {
                    bail!("unknown fragment '{name}' in {path}")
                };
                (f.section_span(id), Focus::Block(id))
            }
            Selector::Lines { first, last } => {
                ensure!(
                    first > 0 && first <= last && last <= f.lines.len() && len > 0,
                    "invalid line range {first}-{last} in {path}"
                );
                let start = f.lines[first - 1];
                let end = f.lines.get(last).copied().unwrap_or(len);
                (Span { start, end }, Focus::Lines)
            }
        };
        Ok(Location {
            workspace: self,
            doc: DocId(i),
            focus,
            span,
        })
    }

    fn link(&self, doc: DocId, index: usize) -> Link<'_> {
        let f = self.facts(doc.0);
        let r = &f.refs[index];
        let (status, destination) = match &self.graph().forward[doc.0][index] {
            Resolution::Resolved(t) => {
                let dest = self.facts(t.doc.0);
                let line = t.definition.map_or(1, |j| {
                    dest.line(dest.blocks[dest.defs[j].block.0].span.start)
                });
                ("resolved", Some((self.path(t.doc.0), line)))
            }
            Resolution::Missing => ("missing", None),
            Resolution::Ambiguous(_) => ("ambiguous", None),
            Resolution::External => ("external", None),
            Resolution::Unsupported => ("unsupported", None),
        };
        Link {
            path: self.path(doc.0),
            line: f.line(r.span.start),
            span: r.span,
            text: r.span.slice(self.text(doc.0)),
            target: &r.key.1,
            status,
            destination,
        }
    }
}

impl<'a> Location<'a> {
    pub fn path(&self) -> &'a str {
        self.workspace.path(self.doc.0)
    }
    pub fn kind(&self) -> &'static str {
        match self.focus {
            Focus::Document => "document",
            Focus::Lines => "lines",
            Focus::Block(id) => match &self.workspace.facts(self.doc.0).blocks[id.0].kind {
                Kind::Heading { .. } => "section",
                Kind::Table(_) => "table",
                k => k.name(),
            },
        }
    }
    pub fn span(&self) -> Span {
        self.span
    }
    pub fn markdown(&self) -> &'a str {
        self.span.slice(self.workspace.text(self.doc.0))
    }
    pub fn lines(&self) -> (usize, usize) {
        let f = self.workspace.facts(self.doc.0);
        (
            f.line(self.span.start),
            f.line(self.span.end.saturating_sub(1)),
        )
    }
    pub fn breadcrumbs(&self) -> Vec<String> {
        let f = self.workspace.facts(self.doc.0);
        if self.focus == Focus::Document {
            return vec![];
        }
        f.breadcrumbs(f.at(self.span.start).and_then(|id| f.section(id)))
    }
    pub fn anchors(&self) -> BTreeSet<&'a str> {
        let f = self.workspace.facts(self.doc.0);
        f.defs
            .iter()
            .filter(|d| d.symbol.0 != Namespace::Note && self.focus == Focus::Block(d.block))
            .map(|d| d.symbol.1.as_str())
            .collect()
    }
    pub fn links(&self) -> Vec<Link<'a>> {
        self.workspace
            .facts(self.doc.0)
            .refs
            .iter()
            .enumerate()
            .filter(|(_, r)| self.span.contains(r.span.start))
            .map(|(j, _)| self.workspace.link(self.doc, j))
            .collect()
    }
    pub fn backlinks(&self) -> Vec<Link<'a>> {
        let f = self.workspace.facts(self.doc.0);
        let graph = self.workspace.graph();
        let mut incoming = vec![];
        let mut add = |definition| {
            if let Some(edges) = graph.incoming.get(&Target {
                doc: self.doc,
                definition,
            }) {
                incoming.extend_from_slice(edges);
            }
        };
        if self.focus == Focus::Document {
            add(None);
        }
        for (j, d) in f.defs.iter().enumerate() {
            let selected = match self.focus {
                Focus::Block(id) => d.block == id,
                Focus::Document => true,
                Focus::Lines => {
                    self.span.contains(d.span.start)
                        || self.span.contains(f.blocks[d.block.0].span.start)
                }
            };
            if selected {
                add(Some(j));
            }
        }
        incoming.sort_unstable();
        incoming
            .into_iter()
            .map(|(doc, j)| self.workspace.link(doc, j))
            .collect()
    }
}

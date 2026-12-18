mod traversal;

use crate::{
    SearchLine, Span, Workspace,
    graph::{DocId, Resolution, Target},
    parser::{BlockId, Facts, Kind, Namespace, Relation},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Auto,
    Paragraph,
    Section,
    Document,
}

/// A numeric window uses grep's line mode. Structural windows select whole units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContextSize {
    #[default]
    None,
    Lines(usize),
    Paragraphs(usize),
    Blocks(usize),
}

impl std::str::FromStr for ContextSize {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (digits, unit): (_, fn(usize) -> Self) = if let Some(n) = value.strip_suffix('p') {
            (n, Self::Paragraphs)
        } else if let Some(n) = value.strip_suffix('b') {
            (n, Self::Blocks)
        } else {
            (value, Self::Lines)
        };
        digits
            .parse()
            .map(unit)
            .map_err(|_| "expected N lines, Np paragraphs or Nb blocks")
    }
}

impl ContextSize {
    pub fn lines(self) -> usize {
        if let Self::Lines(n) = self { n } else { 0 }
    }

    fn neighbors<'a>(
        self,
        blocks: impl Iterator<Item = &'a crate::parser::Block>,
    ) -> impl Iterator<Item = Span> {
        let count = match self {
            Self::Paragraphs(n) | Self::Blocks(n) => n,
            _ => 0,
        };
        blocks
            .take_while(|b| !matches!(b.kind, Kind::Heading { .. }))
            .filter(move |b| match self {
                Self::Paragraphs(_) => matches!(b.kind, Kind::Paragraph),
                _ => !matches!(b.kind, Kind::Blank | Kind::Label),
            })
            .take(count)
            .map(|b| b.span)
    }
}

#[derive(Default, Clone, Copy)]
pub struct Expansion {
    pub before: ContextSize,
    pub after: ContextSize,
    pub refs: bool,
    pub backrefs: bool,
    pub depth: Option<usize>,
    pub max_visits: Option<usize>,
}

/// One merged reading unit. Byte offsets are relative to the original document.
#[derive(Debug, PartialEq, Eq)]
pub struct Context<'a> {
    pub path: &'a str,
    pub line: usize,
    pub kind: &'static str,
    pub breadcrumbs: Vec<String>,
    pub matches: Vec<Span>,
    pub source: &'a str,
    pub fragments: Vec<Span>,
    table_rows: std::ops::Range<usize>,
    pub reason: &'static str,
    pub via: Option<(&'a str, usize)>,
}

impl Context<'_> {
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        for (i, &span) in self.fragments.iter().enumerate() {
            if i > 0 {
                let newline = if self.fragments[i - 1].slice(self.source).ends_with("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                out.push_str(newline);
                if !self.table_rows.contains(&i) || i == self.table_rows.start {
                    out.push_str(newline);
                }
            }
            out.push_str(span.slice(self.source).trim_end_matches(['\r', '\n']));
        }
        out
    }
}

struct Window {
    doc: DocId,
    span: Span,
    section: Option<BlockId>,
    kind: &'static str,
    points: Vec<usize>,
    hits: Vec<Span>,
    reason: &'static str,
    via: Option<(DocId, usize)>,
}

impl Window {
    fn natural(doc: DocId, f: &Facts, id: BlockId, point: usize, scope: Scope) -> Self {
        let block = &f.blocks[id.0];
        let section = f.section(id);
        let mut span = block.span;
        let kind = block.kind.name();
        if matches!(block.kind, Kind::Heading { .. })
            && scope == Scope::Auto
            && let Some(next) = f.blocks[id.0 + 1..]
                .iter()
                .find(|b| !matches!(b.kind, Kind::Blank))
            && next.parent == Some(id)
            && matches!(next.kind, Kind::Paragraph)
        {
            span.end = next.span.end;
        }
        Self {
            doc,
            span,
            section,
            kind,
            points: vec![point],
            hits: vec![],
            reason: "match",
            via: None,
        }
    }
    fn whole(doc: DocId, f: &Facts, section: Option<BlockId>, len: usize) -> Self {
        let span = section.map_or(Span { start: 0, end: len }, |id| f.section_span(id));
        Self {
            doc,
            span,
            section,
            kind: if section.is_some() {
                "section"
            } else {
                "document"
            },
            points: vec![],
            hits: vec![],
            reason: "match",
            via: None,
        }
    }
    fn related(mut self, reason: &'static str, doc: DocId, line: usize) -> Self {
        self.reason = reason;
        self.via = Some((doc, line));
        self
    }
}

// Sections and blocks are nested intervals. Keep a single copy of each source byte.
fn merge(mut windows: Vec<Window>) -> Vec<Window> {
    windows.sort_by_key(|w| (w.doc, w.span.start, std::cmp::Reverse(w.span.end)));
    let mut merged: Vec<Window> = vec![];
    for w in windows {
        if let Some(prev) = merged.last_mut()
            && prev.doc == w.doc
            && prev.span.end > w.span.start
        {
            prev.span.end = prev.span.end.max(w.span.end);
            prev.hits.extend(w.hits);
            prev.points.extend(w.points);
            if w.kind == "table" {
                prev.kind = "table";
            }
            if !prev.hits.is_empty() {
                prev.reason = "match";
                prev.via = None;
            }
        } else {
            merged.push(w);
        }
    }
    merged
}

impl Workspace {
    pub fn contexts<'a>(
        &'a self,
        lines: &[SearchLine<'a>],
        scope: Scope,
        expand: Expansion,
    ) -> Vec<Context<'a>> {
        let mut windows = vec![];
        let mut addresses = BTreeSet::new();
        for line in lines {
            let doc = line.doc;
            let f = self.facts(doc.0);
            for &hit in &line.matches {
                let pos = hit.start.min(self.text(doc.0).len().saturating_sub(1));
                let Some(id) = f.at(pos) else { continue };
                let start = f.blocks[id.0].span.start;
                let id = if matches!(f.blocks[id.0].kind, Kind::Label) {
                    f.defs
                        .iter()
                        .find(|d| d.span.contains(pos))
                        .map_or(id, |d| d.block)
                } else {
                    id
                };
                let section = f.section(id);
                let mut w = match scope {
                    Scope::Document => Window::whole(doc, f, None, self.text(doc.0).len()),
                    Scope::Section => {
                        let mut unit = Window::whole(doc, f, section, self.text(doc.0).len());
                        if section.is_none()
                            && let Some(first) = f
                                .blocks
                                .iter()
                                .find(|b| matches!(b.kind, Kind::Heading { .. }))
                        {
                            unit.span.end = first.span.start;
                            unit.kind = "preamble";
                        }
                        unit
                    }
                    // A label is physically before the block it names. Start
                    // structural navigation at that block and keep the hit below.
                    _ => Window::natural(doc, f, id, pos.max(f.blocks[id.0].span.start), scope),
                };
                w.span.start = w.span.start.min(start);
                w.hits.push(hit);
                windows.push(w);
                if expand.refs || expand.backrefs {
                    addresses.insert((doc, id));
                }
            }
        }
        if !addresses.is_empty() {
            self.traverse(&addresses, expand, &mut windows);
        }
        self.fragments(merge(windows), scope, expand)
    }

    fn fragments(&self, windows: Vec<Window>, scope: Scope, expand: Expansion) -> Vec<Context<'_>> {
        let mut contexts = vec![];
        let mut covered = BTreeMap::new();
        for w in &windows {
            covered.insert((w.doc, w.span.start), w.span.end);
        }
        let mut added = BTreeSet::new();
        for mut w in windows {
            let doc = w.doc;
            let f = self.facts(doc.0);
            let mut available = |span: Span| {
                covered
                    .range((doc, 0)..=(doc, span.start))
                    .next_back()
                    .is_none_or(|(_, end)| *end <= span.start)
                    && added.insert((doc, span))
            };
            let mut fragments = vec![w.span];
            let mut table_rows = 0..0;
            if w.kind == "table_row"
                && let Some(id) = f.at(w.span.start)
                && let Kind::Table(rows) = &f.blocks[id.0].kind
                && rows.len() >= 2
            {
                w.points.sort_unstable();
                fragments = rows
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        *i < 2
                            || w.points
                                .get(w.points.partition_point(|&p| p < r.span.start))
                                .is_some_and(|&p| r.span.contains(p))
                    })
                    .map(|(_, r)| r.span)
                    .collect();
                table_rows = 0..fragments.len();
                if scope == Scope::Auto
                    && let Some(intro) = f.blocks[..id.0]
                        .iter()
                        .rev()
                        .find(|b| !matches!(b.kind, Kind::Blank))
                    && matches!(intro.kind, Kind::Paragraph)
                    && intro.span.slice(self.text(doc.0)).trim_end().ends_with(':')
                    && available(intro.span)
                {
                    fragments.insert(0, intro.span);
                    table_rows = 1..fragments.len();
                }
            }
            if !w.hits.is_empty()
                && matches!(scope, Scope::Auto | Scope::Paragraph)
                && (expand.before != ContextSize::None || expand.after != ContextSize::None)
                && let Some(id) = w.points.iter().max().and_then(|&pos| f.at(pos))
            {
                // Count an automatic heading introduction or table caption only once.
                let first = f.at(w.span.start).unwrap_or(id);
                if w.kind != "heading" {
                    let mut before: Vec<_> = expand
                        .before
                        .neighbors(f.blocks[..first.0].iter().rev())
                        .filter(|s| available(*s))
                        .collect();
                    before.reverse();
                    table_rows.start += before.len();
                    table_rows.end += before.len();
                    fragments.splice(0..0, before);
                }
                fragments.extend(
                    expand
                        .after
                        .neighbors(f.blocks[id.0 + 1..].iter())
                        .filter(|s| available(*s)),
                );
            }
            let mut notes = BTreeSet::new();
            for span in &fragments {
                let first = f.refs.partition_point(|r| r.span.start < span.start);
                for (j, r) in f
                    .refs
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take_while(|(_, r)| r.span.start < span.end)
                {
                    if r.key.0 == Relation::Note
                        && let Resolution::Resolved(t) = self.graph().forward[doc.0][j]
                        && let Some(k) = t.definition
                    {
                        notes.insert(f.blocks[f.defs[k].block.0].span);
                    }
                }
                let first = f.defs.partition_point(|d| d.span.start < span.start);
                for (k, d) in f
                    .defs
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take_while(|(_, d)| d.span.start < span.end)
                {
                    if d.symbol.0 != Namespace::Note {
                        continue;
                    }
                    let target = Target {
                        doc,
                        definition: Some(k),
                    };
                    for &(_, j) in self.graph().incoming.get(&target).into_iter().flatten() {
                        notes.insert(f.blocks[f.refs[j].block.0].span);
                    }
                }
            }
            fragments.extend(notes.into_iter().filter(|s| available(*s)));
            w.hits.sort();
            let line = f.line(w.hits.first().map_or_else(
                || w.points.first().copied().unwrap_or(w.span.start),
                |s| s.start,
            ));
            contexts.push(Context {
                path: self.path(doc.0),
                line,
                kind: w.kind,
                breadcrumbs: f.breadcrumbs(w.section),
                matches: w.hits,
                source: self.text(doc.0),
                fragments,
                table_rows,
                reason: w.reason,
                via: w.via.map(|(d, l)| (self.path(d.0), l)),
            });
        }
        contexts.sort_by_key(|c| c.matches.is_empty());
        contexts
    }
}

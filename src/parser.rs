use panache_parser::{ParserOptions, SyntaxNode, syntax::*};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flavor {
    #[default]
    Myst,
    Commonmark,
    Gfm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}
impl Span {
    fn of(node: &SyntaxNode) -> Self {
        let r = node.text_range();
        Self {
            start: r.start().into(),
            end: r.end().into(),
        }
    }
    pub fn slice(self, s: &str) -> &str {
        &s[self.start..self.end]
    }
    pub(crate) fn contains(self, pos: usize) -> bool {
        self.start <= pos && pos < self.end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
pub(crate) struct BlockId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Heading {
        level: usize,
        title: String,
        end: usize,
    },
    Paragraph,
    Code,
    Table(Vec<Row>),
    Footnote,
    Directive,
    Warning,
    Label,
    Item,
    Blank,
    Other,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Heading { .. } => "heading",
            Kind::Paragraph => "paragraph",
            Kind::Table(_) => "table_row",
            Kind::Code => "code_block",
            Kind::Directive => "directive",
            Kind::Warning => "warning",
            Kind::Footnote => "footnote",
            Kind::Label => "target",
            Kind::Item => "list_item",
            Kind::Blank | Kind::Other => "block",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Row {
    pub span: Span,
    pub cells: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Block {
    pub span: Span,
    pub kind: Kind,
    pub parent: Option<BlockId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
pub(crate) enum Namespace {
    Label,
    Anchor,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Definition {
    pub symbol: (Namespace, String),
    pub span: Span,
    pub block: BlockId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Relation {
    Ref,
    Doc,
    Link,
    Note,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Reference {
    pub key: (Relation, String),
    pub span: Span,
    pub block: BlockId,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Facts {
    pub lines: Vec<usize>,
    pub blocks: Vec<Block>,
    pub defs: Vec<Definition>,
    pub refs: Vec<Reference>,
}
impl Facts {
    pub fn line(&self, pos: usize) -> usize {
        self.lines.partition_point(|&off| off <= pos)
    }
    pub fn at(&self, pos: usize) -> Option<BlockId> {
        let i = self
            .blocks
            .partition_point(|b| b.span.start <= pos)
            .checked_sub(1)?;
        self.blocks[i].span.contains(pos).then_some(BlockId(i))
    }
    pub fn section(&self, id: BlockId) -> Option<BlockId> {
        let block = &self.blocks[id.0];
        if matches!(block.kind, Kind::Heading { .. }) {
            Some(id)
        } else {
            block.parent
        }
    }
    pub fn section_span(&self, id: BlockId) -> Span {
        let b = &self.blocks[id.0];
        if let Kind::Heading { end, .. } = b.kind {
            Span {
                start: b.span.start,
                end,
            }
        } else {
            b.span
        }
    }
    pub fn breadcrumbs(&self, mut section: Option<BlockId>) -> Vec<String> {
        let mut titles = vec![];
        while let Some(id) = section {
            let b = &self.blocks[id.0];
            if let Kind::Heading { title, .. } = &b.kind {
                titles.push(title.clone());
            }
            section = b.parent;
        }
        titles.reverse();
        titles
    }
}

fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                Some('-')
            } else if c.is_alphanumeric() || matches!(c, '-' | '_') {
                Some(c)
            } else {
                None
            }
        })
        .collect()
}

fn role_target(s: &str) -> String {
    let s = s.trim();
    s.strip_suffix('>')
        .and_then(|t| t.rsplit_once('<'))
        .map_or(s, |(_, t)| t.trim())
        .to_owned()
}

fn reference(n: &SyntaxNode, links: &HashMap<String, String>) -> Option<(Relation, String)> {
    match n.kind() {
        SyntaxKind::MYST_ROLE => {
            let role = MystRole::cast(n.clone())?;
            let ty = match role.name()?.as_str() {
                "ref" => Relation::Ref,
                "doc" => Relation::Doc,
                _ => Relation::Unsupported,
            };
            Some((ty, role_target(&role.content()?)))
        }
        SyntaxKind::FOOTNOTE_REFERENCE => {
            Some((Relation::Note, FootnoteReference::cast(n.clone())?.id()))
        }
        SyntaxKind::LINK => {
            let link = Link::cast(n.clone())?;
            let url = if let Some(dest) = link.dest() {
                dest.url_content()
            } else {
                let label = link
                    .reference()
                    .map(|r| r.label())
                    .filter(|s| !s.is_empty())
                    .or_else(|| link.text().map(|t| t.raw_label()))?;
                links
                    .get(&panache_parser::normalize_reference_label(&label))?
                    .clone()
            };
            Some((Relation::Link, url))
        }
        _ => None,
    }
}

pub(crate) fn parse(text: &str, flavor: Flavor) -> Facts {
    use SyntaxKind as K;
    use panache_parser::Flavor as F;
    let mut options = ParserOptions::for_flavor(match flavor {
        Flavor::Myst => F::Myst,
        Flavor::Commonmark => F::CommonMark,
        Flavor::Gfm => F::Gfm,
    });
    options.extensions.myst_colon_fence = flavor == Flavor::Myst;
    let root = panache_parser::parse(text, Some(options));
    let mut facts = Facts::default();
    facts.lines.push(0);
    facts.lines.extend(
        text.match_indices('\n')
            .map(|(i, _)| i + 1)
            .filter(|&i| i < text.len()),
    );
    let mut links = HashMap::new();
    for d in root.children().filter_map(ReferenceDefinition::cast) {
        if let Some(url) = d.url() {
            links
                .entry(panache_parser::normalize_reference_label(&d.label()))
                .or_insert(url);
        }
    }
    let mut stack: Vec<(usize, BlockId)> = vec![];
    let mut used = HashSet::new();
    let mut pending: Vec<usize> = vec![];
    let mut blocks = vec![];
    for node in root.children() {
        if node.kind() == K::LIST {
            blocks.extend(node.children());
        } else {
            blocks.push(node);
        }
    }
    for node in blocks {
        let span = Span::of(&node);
        if span.start == span.end || text.get(span.start..span.end).is_none() {
            continue;
        }
        let id = BlockId(facts.blocks.len());
        let label_start = pending
            .first()
            .map_or(span.start, |&i| facts.defs[i].span.start);
        if !matches!(node.kind(), K::MYST_TARGET | K::BLANK_LINE) {
            for i in pending.drain(..) {
                facts.defs[i].block = id;
            }
        }
        let kind = match node.kind() {
            K::HEADING => {
                let h = Heading::cast(node.clone()).unwrap();
                let level = h.level();
                // Panache's plain text accessor also includes link destinations.
                let title = h
                    .content()
                    .map(|c| c.vitepress_anchor_text(false))
                    .unwrap_or_default();
                while let Some(&(rank, prior)) = stack.last() {
                    if rank < level {
                        break;
                    }
                    if let Kind::Heading { end, .. } = &mut facts.blocks[prior.0].kind {
                        *end = label_start;
                    }
                    stack.pop();
                }
                let base = slug(&title);
                let mut anchor = base.clone();
                let mut num = 0;
                while !used.insert(anchor.clone()) {
                    num += 1;
                    anchor = format!("{base}-{num}");
                }
                facts.defs.push(Definition {
                    symbol: (Namespace::Anchor, anchor),
                    span,
                    block: id,
                });
                Kind::Heading {
                    level,
                    title,
                    end: text.len(),
                }
            }
            K::MYST_TARGET => {
                if let Some(label) = MystTarget::cast(node.clone()).and_then(|t| t.label()) {
                    pending.push(facts.defs.len());
                    facts.defs.push(Definition {
                        symbol: (Namespace::Label, label),
                        span,
                        block: id,
                    });
                }
                Kind::Label
            }
            K::FOOTNOTE_DEFINITION => {
                let name = FootnoteDefinition::cast(node.clone()).unwrap().id();
                facts.defs.push(Definition {
                    symbol: (Namespace::Note, name),
                    span,
                    block: id,
                });
                Kind::Footnote
            }
            K::PIPE_TABLE => Kind::Table(
                node.children()
                    .filter(|n| {
                        matches!(
                            n.kind(),
                            K::TABLE_HEADER | K::TABLE_SEPARATOR | K::TABLE_ROW
                        )
                    })
                    .map(|n| Row {
                        span: Span::of(&n),
                        cells: n
                            .children()
                            .filter(|c| c.kind() == K::TABLE_CELL)
                            .map(|c| Span::of(&c))
                            .collect(),
                    })
                    .collect(),
            ),
            K::MYST_DIRECTIVE => {
                let directive = MystDirective::cast(node.clone()).unwrap();
                if directive.is_code() {
                    Kind::Code
                } else if directive.name().as_deref() == Some("warning") {
                    Kind::Warning
                } else {
                    Kind::Directive
                }
            }
            K::BLOCK_QUOTE
                if node.children().find_map(Alert::cast).and_then(|a| a.kind())
                    == Some(AlertKind::Warning) =>
            {
                Kind::Warning
            }
            K::CODE_BLOCK => Kind::Code,
            K::PARAGRAPH => Kind::Paragraph,
            K::BLANK_LINE => Kind::Blank,
            K::LIST_ITEM => Kind::Item,
            _ => Kind::Other,
        };
        if node.kind() != K::REFERENCE_DEFINITION {
            for n in node.descendants() {
                if let Some(key) = reference(&n, &links) {
                    facts.refs.push(Reference {
                        key,
                        span: Span::of(&n),
                        block: id,
                    });
                }
            }
        }
        let parent = stack.last().map(|p| p.1);
        if let Kind::Heading { level, .. } = kind {
            stack.push((level, id));
        }
        facts.blocks.push(Block { kind, span, parent });
    }
    facts
}

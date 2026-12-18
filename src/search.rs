use crate::{
    Span, Workspace,
    graph::DocId,
    parser::{Facts, Kind},
};
use grep_matcher::Matcher;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};
use std::io;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Case {
    #[default]
    Sensitive,
    Insensitive,
    Smart,
}

/// The outer Markdown block containing a lexical hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    Paragraph,
    Heading,
    Table,
    Code,
    Footnote,
    Warning,
}

impl std::str::FromStr for SearchKind {
    type Err = &'static str;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "paragraph" => Ok(Self::Paragraph),
            "heading" => Ok(Self::Heading),
            "table" => Ok(Self::Table),
            "code" => Ok(Self::Code),
            "footnote" => Ok(Self::Footnote),
            "warning" => Ok(Self::Warning),
            _ => Err("expected paragraph, heading, table, code, footnote or warning"),
        }
    }
}

impl SearchKind {
    fn of(kind: &Kind) -> Option<Self> {
        match kind {
            Kind::Paragraph => Some(Self::Paragraph),
            Kind::Heading { .. } => Some(Self::Heading),
            Kind::Table(_) => Some(Self::Table),
            Kind::Code => Some(Self::Code),
            Kind::Footnote => Some(Self::Footnote),
            Kind::Warning => Some(Self::Warning),
            _ => None,
        }
    }
}

pub struct Query {
    pub kinds: Vec<SearchKind>,
    matcher: RegexMatcher,
    pub before: usize,
    pub after: usize,
    pub limit: Option<u64>,
}

impl Query {
    pub fn new(patterns: &[String], case: Case, fixed: bool, word: bool) -> anyhow::Result<Self> {
        let matcher = RegexMatcherBuilder::new()
            .case_insensitive(case == Case::Insensitive)
            .case_smart(case == Case::Smart)
            .fixed_strings(fixed)
            .word(word)
            .multi_line(true)
            .line_terminator(Some(b'\n'))
            .build_many(patterns)?;
        Ok(Self {
            matcher,
            kinds: vec![],
            before: 0,
            after: 0,
            limit: None,
        })
    }
}

#[derive(Debug)]
pub struct SearchLine<'a> {
    pub(crate) doc: DocId,
    pub path: &'a str,
    pub line: usize,
    pub text: &'a str,
    pub matches: Vec<Span>,
}

struct Collector<'a, 'b> {
    query: &'b Query,
    filter: Option<&'a Facts>,
    accepted: u64,
    out: &'b mut Vec<SearchLine<'a>>,
    doc: DocId,
    path: &'a str,
    text: &'a str,
}
impl Collector<'_, '_> {
    fn record(&mut self, start: usize, len: usize, line: u64, matched: bool) -> io::Result<bool> {
        let text = self.text[start..start + len].trim_end_matches('\n');
        let mut matches = vec![];
        if matched {
            self.query
                .matcher
                .find_iter(text.as_bytes(), |m| {
                    // Byte-regex empty matches may also occur inside a UTF-8 code point.
                    if m.is_empty() && !text.is_char_boundary(m.start()) {
                        return true;
                    }
                    matches.push(Span {
                        start: start + m.start(),
                        end: start + m.end(),
                    });
                    true
                })
                .unwrap();
            if matches
                .iter()
                .any(|s| self.text.get(s.start..s.end).is_none())
            {
                return Err(io::Error::other("pattern splits a UTF-8 character"));
            }
        }
        if let Some(f) = self.filter {
            matches.retain(|m| {
                f.at(m.start.min(self.text.len().saturating_sub(1)))
                    .and_then(|id| SearchKind::of(&f.blocks[id.0].kind))
                    .is_some_and(|kind| self.query.kinds.contains(&kind))
            });
            if matches.is_empty() {
                return Ok(true);
            }
            self.accepted += 1;
        }
        self.out.push(SearchLine {
            doc: self.doc,
            path: self.path,
            line: line as usize,
            text,
            matches,
        });
        Ok(self.filter.is_none() || self.query.limit != Some(self.accepted))
    }
}
impl Sink for Collector<'_, '_> {
    type Error = io::Error;
    fn matched(&mut self, _: &Searcher, m: &SinkMatch<'_>) -> io::Result<bool> {
        self.record(
            m.absolute_byte_offset() as usize,
            m.bytes().len(),
            m.line_number().unwrap(),
            true,
        )
    }
    fn context(&mut self, _: &Searcher, m: &SinkContext<'_>) -> io::Result<bool> {
        self.record(
            m.absolute_byte_offset() as usize,
            m.bytes().len(),
            m.line_number().unwrap(),
            false,
        )
    }
}
impl Workspace {
    pub fn search(
        &self,
        query: &Query,
        include: impl Fn(&str) -> bool,
    ) -> io::Result<Vec<SearchLine<'_>>> {
        let mut hits = vec![];
        // With a kind filter, grep cannot know which lines count toward -m
        // or seed a context window until the sink has checked the source spans.
        let filtered = !query.kinds.is_empty();
        let mut searcher = SearcherBuilder::new()
            .bom_sniffing(false)
            .line_number(true)
            .before_context(if filtered { 0 } else { query.before })
            .after_context(if filtered { 0 } else { query.after })
            .max_matches(if filtered { None } else { query.limit })
            .build();
        for (i, path) in self.paths().enumerate() {
            if !include(path) || query.limit == Some(0) {
                continue;
            }
            let text = self.text(i);
            let first = hits.len();
            let filter = filtered.then(|| self.facts(i));
            searcher.search_slice(
                &query.matcher,
                text.as_bytes(),
                Collector {
                    query,
                    filter,
                    accepted: 0,
                    out: &mut hits,
                    doc: DocId(i),
                    path,
                    text,
                },
            )?;
            if let Some(f) = filter
                && (query.before > 0 || query.after > 0)
            {
                let mut accepted = hits.split_off(first).into_iter().peekable();
                let mut next = 1;
                while let Some(hit) = accepted.next() {
                    let line = hit.line;
                    let context = |n: usize| SearchLine {
                        doc: DocId(i),
                        path,
                        line: n,
                        text: text[f.lines[n - 1]..f.lines.get(n).copied().unwrap_or(text.len())]
                            .trim_end_matches('\n'),
                        matches: vec![],
                    };
                    let start = next.max(line.saturating_sub(query.before));
                    hits.extend((start..line).map(context));
                    hits.push(hit);
                    let end = accepted
                        .peek()
                        .map_or(f.lines.len(), |h| h.line - 1)
                        .min(line.saturating_add(query.after));
                    hits.extend((line + 1..=end).map(context));
                    next = end + 1;
                }
            }
        }
        Ok(hits)
    }
}

use crate::{Span, Workspace, graph::DocId};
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

pub struct Query {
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
        self.out.push(SearchLine {
            doc: self.doc,
            path: self.path,
            line: line as usize,
            text,
            matches,
        });
        Ok(true)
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
        let mut searcher = SearcherBuilder::new()
            .bom_sniffing(false)
            .line_number(true)
            .before_context(query.before)
            .after_context(query.after)
            .max_matches(query.limit)
            .build();
        for (i, path) in self.paths().enumerate() {
            if !include(path) || query.limit == Some(0) {
                continue;
            }
            let text = self.text(i);
            searcher.search_slice(
                &query.matcher,
                text.as_bytes(),
                Collector {
                    query,
                    out: &mut hits,
                    doc: DocId(i),
                    path,
                    text,
                },
            )?;
        }
        Ok(hits)
    }
}

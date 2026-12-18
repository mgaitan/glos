use super::{Expansion, Scope, Window};
use crate::{
    Workspace,
    graph::{DocId, Resolution, Target},
    parser::{BlockId, Kind, Relation},
};
use std::collections::BTreeSet;

impl Workspace {
    // A block can be addressed through several labels, its heading or the file itself.
    fn addresses(&self, doc: DocId, id: BlockId, targets: &mut BTreeSet<Target>) {
        let f = self.facts(doc.0);
        targets.insert(Target {
            doc,
            definition: None,
        });
        for block in [Some(id), f.section(id)].into_iter().flatten() {
            // Labels bind to the next block, so definitions are in block order.
            let first = f.defs.partition_point(|d| d.block < block);
            for (j, _) in f
                .defs
                .iter()
                .enumerate()
                .skip(first)
                .take_while(|(_, d)| d.block == block)
            {
                targets.insert(Target {
                    doc,
                    definition: Some(j),
                });
            }
        }
    }

    pub(super) fn traverse(
        &self,
        hits: &BTreeSet<(DocId, BlockId)>,
        expand: Expansion,
        windows: &mut Vec<Window>,
    ) {
        let depth = expand.depth.unwrap_or(1);
        let mut remaining = expand.max_visits.unwrap_or(usize::MAX);
        if depth == 0 || remaining == 0 {
            return;
        }
        let mut outgoing = BTreeSet::new();
        let mut incoming = BTreeSet::new();
        if expand.refs {
            let sections: BTreeSet<_> = hits
                .iter()
                .map(|&(doc, id)| (doc, self.facts(doc.0).section(id)))
                .collect();
            for doc in hits.iter().map(|p| p.0).collect::<BTreeSet<_>>() {
                let f = self.facts(doc.0);
                for (j, r) in f.refs.iter().enumerate() {
                    if sections.contains(&(doc, f.section(r.block))) {
                        outgoing.insert((doc, j));
                    }
                }
            }
        }
        if expand.backrefs {
            for &(doc, id) in hits {
                self.addresses(doc, id, &mut incoming);
            }
        }

        // Breadth first, outgoing before incoming at equal distance. Each direction
        // keeps its own frontier so enabling both never reverses a path mid-walk.
        let mut destinations = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut expanded = BTreeSet::new();
        for hop in 1..=depth {
            if remaining == 0 || (outgoing.is_empty() && incoming.is_empty()) {
                break;
            }
            // Keep explicit self-links on the first hop. A later cycle back to
            // the starting section must not widen the match to the whole page.
            if hop == 2 && expand.refs {
                for &(doc, id) in hits {
                    destinations.insert((doc, None));
                    destinations.insert((doc, Some(id)));
                    destinations.insert((doc, self.facts(doc.0).section(id)));
                }
            }
            for (doc, j) in std::mem::take(&mut outgoing) {
                let f = self.facts(doc.0);
                let r = &f.refs[j];
                let Resolution::Resolved(t) = self.graph().forward[doc.0][j] else {
                    continue;
                };
                if r.key.0 == Relation::Note {
                    continue;
                }
                let other = self.facts(t.doc.0);
                let block = t.definition.map(|k| other.defs[k].block);
                let line = f.line(r.span.start);
                let key = (t.doc, block);
                if !destinations.contains(&key) {
                    if remaining == 0 {
                        continue;
                    }
                    remaining -= 1;
                    destinations.insert(key);
                    let mut w = if let Some(id) = block
                        && !matches!(other.blocks[id.0].kind, Kind::Heading { .. })
                    {
                        Window::natural(
                            t.doc,
                            other,
                            id,
                            other.blocks[id.0].span.start,
                            Scope::Paragraph,
                        )
                    } else {
                        Window::whole(t.doc, other, block, self.text(t.doc.0).len())
                    };
                    if w.kind == "table_row" {
                        w.kind = "table";
                    }
                    if hop < depth {
                        let first = other.refs.partition_point(|r| r.span.start < w.span.start);
                        let end = other.refs.partition_point(|r| r.span.start < w.span.end);
                        outgoing.extend((first..end).map(|i| (t.doc, i)));
                    }
                    windows.push(w.related("reference", doc, line));
                }
                // Later citations are already inside their parent destination.
                if hop == 1 {
                    windows.push(
                        Window::natural(doc, f, r.block, r.span.start, Scope::Paragraph).related(
                            "reference_source",
                            doc,
                            line,
                        ),
                    );
                }
            }
            for t in std::mem::take(&mut incoming) {
                if !expanded.insert(t) {
                    continue;
                }
                let Some(edges) = self.graph().incoming.get(&t) else {
                    continue;
                };
                let f = self.facts(t.doc.0);
                let line = t
                    .definition
                    .map_or(1, |k| f.line(f.blocks[f.defs[k].block.0].span.start));
                for &(doc, j) in edges {
                    let origin = self.facts(doc.0);
                    let r = &origin.refs[j];
                    if r.key.0 == Relation::Note {
                        continue;
                    }
                    let key = (doc, r.block);
                    if !sources.contains(&key) {
                        if remaining == 0 {
                            continue;
                        }
                        remaining -= 1;
                        sources.insert(key);
                        if hop < depth {
                            self.addresses(doc, r.block, &mut incoming);
                        }
                    }
                    // More than one row in a citing table may contain a link.
                    windows.push(
                        Window::natural(doc, origin, r.block, r.span.start, Scope::Paragraph)
                            .related("backreference", t.doc, line),
                    );
                }
            }
        }
    }
}

use super::Args;
use glos::{Context, SearchLine};
use serde_json::json;
use std::io::{self, Write};

pub fn file(out: &mut impl Write, path: &str, count: Option<usize>, json: bool) -> io::Result<()> {
    if json {
        writeln!(
            out,
            "{}",
            json!({"type":if count.is_some(){"count"}else{"file"},"path":path,"count":count})
        )
    } else if let Some(n) = count {
        writeln!(out, "{path}:{n}")
    } else {
        writeln!(out, "{path}")
    }
}

pub fn lines(
    out: &mut impl Write,
    lines: &[SearchLine],
    display: impl Fn(&str) -> String,
    args: &Args,
    single: bool,
) -> io::Result<()> {
    let mut previous = None;
    for l in lines {
        let path = display(l.path);
        let matched = !l.matches.is_empty();
        if args.json {
            writeln!(
                out,
                "{}",
                json!({"type":if matched{"match"}else{"context_line"},"path":path,"line":l.line,"text":l.text,"matches":l.matches})
            )?;
        } else {
            if previous.is_some_and(|(p, i)| p != l.path || i + 1 != l.line)
                && [args.context, args.before_context, args.after_context]
                    .into_iter()
                    .flatten()
                    .any(|n| n.lines() > 0)
            {
                writeln!(out, "--")?;
            }
            let sep = if matched { ':' } else { '-' };
            if !single {
                write!(out, "{path}{sep}")?;
            }
            if args.line_number {
                write!(out, "{}{sep}", l.line)?;
            }
            writeln!(out, "{}", l.text)?;
            previous = Some((l.path, l.line));
        }
    }
    Ok(())
}

pub fn context(
    out: &mut impl Write,
    c: Context,
    display: impl Fn(&str) -> String,
    args: &Args,
) -> io::Result<()> {
    let path = display(c.path);
    let via = c.via.map(|(p, l)| (display(p), l));
    if args.json {
        let matches: Vec<_> = c
            .matches
            .iter()
            .map(|s| json!({"start_byte":s.start,"end_byte":s.end,"text":s.slice(c.source)}))
            .collect();
        writeln!(
            out,
            "{}",
            json!({"type":"context","path":path,"line":c.line,"kind":c.kind,"breadcrumbs":c.breadcrumbs,"matches":matches,"markdown":c.markdown(),"reason":c.reason,"via":via.map(|(p,l)|json!({"path":p,"line":l})),"fragments":c.fragments})
        )?;
    } else {
        let mut trail = c.breadcrumbs.as_slice();
        if matches!(c.kind, "heading" | "section") && !trail.is_empty() {
            trail = &trail[..trail.len() - 1];
        }
        if !trail.is_empty() {
            writeln!(out, "## {}\n", trail.join(" › "))?;
        }
        write!(out, "{path}:{}", c.line)?;
        if args.line_number {
            let mut last = c.line;
            let mut start = c.matches.first().map_or(0, |m| m.start);
            for m in &c.matches {
                let delta = c.source[start..m.start].matches('\n').count();
                if delta > 0 {
                    last += delta;
                    write!(out, ",{last}")?;
                }
                start = m.start;
            }
        }
        writeln!(out)?;
        if let Some((p, line)) = via {
            match c.reason {
                "reference" => writeln!(out, "Referenced from {p}:{line}")?,
                "backreference" => writeln!(out, "References {p}:{line}")?,
                _ => writeln!(out, "Outgoing link")?,
            }
        }
        writeln!(out, "\n{}\n", c.markdown())?;
    }
    Ok(())
}

pub fn heading(
    out: &mut impl Write,
    h: glos::Heading,
    display: impl Fn(&str) -> String,
    first: bool,
    args: &Args,
) -> io::Result<()> {
    if args.json {
        writeln!(
            out,
            "{}",
            json!({
                "type":"heading", "path":display(h.path), "line":h.line, "level":h.level,
                "title":h.title, "anchor":h.anchor, "breadcrumbs":h.breadcrumbs
            })
        )
    } else {
        if first {
            writeln!(out, "{}", display(h.path))?;
        }
        write!(out, "{}{}", "  ".repeat(h.breadcrumbs.len()), h.title)?;
        if args.line_number {
            write!(out, " (L{})", h.line)?;
        }
        writeln!(out)
    }
}

pub fn location(
    out: &mut impl Write,
    loc: &glos::Location,
    display: impl Fn(&str) -> String,
    args: &Args,
) -> io::Result<()> {
    let path = display(loc.path());
    let (first, last) = loc.lines();
    let span = loc.span();
    let trail = loc.breadcrumbs();
    if args.json {
        let mut record = json!({
            "type":if args.read {"read"} else {"inspect"},
            "path":path,"line":first,"end_line":last,"start_byte":span.start,"end_byte":span.end,
            "kind":loc.kind(),"breadcrumbs":trail
        });
        if args.read {
            record["markdown"] = json!(loc.markdown());
        } else {
            record["anchors"] = json!(loc.anchors());
            record["links"] = json!(loc.links().len());
            record["backlinks"] = json!(loc.backlinks().len());
        }
        return writeln!(out, "{record}");
    }
    write!(out, "{path}:{first}")?;
    if last != first {
        write!(out, "-{last}")?;
    }
    if args.read {
        writeln!(out, "\n")?;
        return out.write_all(loc.markdown().as_bytes());
    }
    writeln!(
        out,
        "  {}  (bytes {}..{})",
        loc.kind(),
        span.start,
        span.end
    )?;
    if !trail.is_empty() {
        writeln!(out, "{}", trail.join(" › "))?;
    }
    for anchor in loc.anchors() {
        writeln!(out, "#{anchor}")?;
    }
    writeln!(
        out,
        "Links {}  Backlinks {}",
        loc.links().len(),
        loc.backlinks().len()
    )
}

pub fn link(
    out: &mut impl Write,
    link: glos::Link,
    display: impl Fn(&str) -> String,
    args: &Args,
) -> io::Result<()> {
    let path = display(link.path);
    let dest = link.destination.map(|(p, l)| (display(p), l));
    if args.json {
        writeln!(
            out,
            "{}",
            json!({
                "type":if args.backlinks{"backlink"}else{"link"},
                "path":path,"line":link.line,"start_byte":link.span.start,"end_byte":link.span.end,
                "text":link.text,"target":link.target,"status":link.status,
                "destination":dest.map(|(p,l)|json!({"path":p,"line":l}))
            })
        )
    } else {
        write!(
            out,
            "{path}:{}  {} → ",
            link.line,
            link.text.replace(['\r', '\n'], " ")
        )?;
        if let Some((p, l)) = dest {
            writeln!(out, "{p}:{l}")
        } else {
            writeln!(out, "{}", link.status)
        }
    }
}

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
                    .any(|n| n > 0)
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

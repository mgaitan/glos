mod render;
use anyhow::{Context, Result, ensure};
use clap::{ArgGroup, Parser};
use glos::{
    Case, ContextSize, Expansion, Flavor, Options, Query, Scope, SearchKind, Selector, Workspace,
};
use ignore::overrides::OverrideBuilder;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

/// Search Markdown and retrieve the surrounding structure.
#[derive(Parser)]
#[command(
    version,
    override_usage = "glos [OPTIONS] PATTERN [PATH ...]
       glos [OPTIONS] -e PATTERN ... [PATH ...]
       glos (--build | --check | --files | --outline) [OPTIONS] [PATH ...]
       glos (--inspect | --read | --links | --backlinks) [OPTIONS] LOCATOR",
    group = ArgGroup::new("operation")
        .args(["build", "check", "files", "outline", "inspect", "read", "links", "backlinks"])
        .conflicts_with("regexp"),
    group = ArgGroup::new("traversal").args(["refs", "backrefs"]).multiple(true),
    group = ArgGroup::new("navigation")
        .args(["outline", "inspect", "read", "links", "backlinks"])
        .conflicts_with_all([
            "files_with_matches", "count", "max_count", "context", "after_context",
            "before_context", "scope", "refs", "backrefs", "ignore_case", "case_sensitive",
            "smart_case", "fixed_strings", "word_regexp",
        ]),
    args_override_self = true
)]
struct Args {
    /// Pattern and paths, paths with -e or --outline, or a file, file#anchor or file:N-M locator.
    #[arg(value_name = "PATTERN_OR_PATH")]
    args: Vec<String>,
    /// Add a search pattern (repeatable).
    #[arg(short = 'e', long, allow_hyphen_values = true, value_name = "PATTERN")]
    regexp: Vec<String>,
    /// Ignore case.
    #[arg(short='i',long,overrides_with_all=["case_sensitive","smart_case"])]
    ignore_case: bool,
    /// Match case (default).
    #[arg(short='s',long,overrides_with_all=["ignore_case","smart_case"])]
    case_sensitive: bool,
    /// Ignore case unless a pattern contains uppercase.
    #[arg(short='S',long,overrides_with_all=["case_sensitive","ignore_case"])]
    smart_case: bool,
    /// Treat patterns as literal strings.
    #[arg(short = 'F', long)]
    fixed_strings: bool,
    /// Require whole words.
    #[arg(short = 'w', long)]
    word_regexp: bool,
    /// Include a glob or exclude with ! (repeatable).
    #[arg(short = 'g', long)]
    glob: Vec<String>,
    /// List matching paths.
    #[arg(short = 'l', long, overrides_with = "count")]
    files_with_matches: bool,
    /// Print matching line counts per file.
    #[arg(short = 'c', long)]
    count: bool,
    /// Show line numbers, including all matching lines in semantic mode.
    #[arg(short = 'n', long)]
    line_number: bool,
    /// Maximum matching lines per file.
    #[arg(short = 'm', long, value_name = "N")]
    max_count: Option<u64>,
    /// Show N lines, Np paragraphs or Nb blocks on either side.
    #[arg(short = 'C', long, value_name = "N")]
    context: Option<ContextSize>,
    /// Show N lines, Np paragraphs or Nb blocks after each hit.
    #[arg(short = 'A', long, value_name = "N")]
    after_context: Option<ContextSize>,
    /// Show N lines, Np paragraphs or Nb blocks before each hit.
    #[arg(short = 'B', long, value_name = "N")]
    before_context: Option<ContextSize>,
    /// List searchable files.
    #[arg(long)]
    files: bool,
    /// List each document's heading tree. Add -n for source lines.
    #[arg(long)]
    outline: bool,
    /// Show source bounds, heading path, anchors and link counts for a locator.
    #[arg(long, conflicts_with = "glob")]
    inspect: bool,
    /// Read a document, fragment, line or inclusive line range.
    #[arg(long, conflicts_with = "glob")]
    read: bool,
    /// List references originating at a locator, including unresolved links.
    #[arg(long, conflicts_with = "glob")]
    links: bool,
    /// List references pointing to a locator.
    #[arg(long, conflicts_with = "glob")]
    backlinks: bool,
    /// Emit JSON Lines.
    #[arg(long)]
    json: bool,
    /// Print execution statistics to stderr.
    #[arg(long)]
    stats: bool,
    /// Search hidden files and directories.
    #[arg(long)]
    hidden: bool,
    /// Disable ignore rules.
    #[arg(long)]
    no_ignore: bool,
    /// Restrict hits to paragraph, heading, table, code, footnote or warning (repeatable).
    #[arg(long, conflicts_with = "operation", value_name = "KIND")]
    kind: Vec<SearchKind>,
    /// Select the reading unit.
    #[arg(long,default_value="auto",value_parser=["auto","paragraph","section","document"])]
    scope: String,
    /// Follow links from each matching section.
    #[arg(long)]
    refs: bool,
    /// Include blocks linking to a matched block, section or document.
    #[arg(long)]
    backrefs: bool,
    /// Maximum link hops for --refs or --backrefs (default 1).
    #[arg(long, requires = "traversal", value_name = "N")]
    depth: Option<usize>,
    /// Limit linked destinations and citing blocks per workspace.
    #[arg(long, requires = "traversal", value_name = "N")]
    max_visits: Option<usize>,
    /// Select a Markdown profile.
    #[arg(long,default_value="myst",value_parser=["myst","commonmark","gfm"])]
    flavor: String,
    /// Build or refresh the workspace cache.
    #[arg(long)]
    build: bool,
    /// Validate links and targets.
    #[arg(long)]
    check: bool,
    /// Skip all persistent cache reads and writes.
    #[arg(long)]
    no_cache: bool,
}

#[derive(Default)]
struct Selection {
    all: bool,
    files: BTreeSet<String>,
}

fn roots(paths: &[String]) -> Result<BTreeMap<PathBuf, Selection>> {
    let mut roots = BTreeMap::<PathBuf, Selection>::new();
    for name in paths {
        let p = Path::new(name);
        let m = p.symlink_metadata().with_context(|| name.clone())?;
        ensure!(!m.is_symlink(), "symlink arguments are unsupported: {name}");
        if m.is_dir() {
            roots.entry(p.to_owned()).or_default().all = true;
        } else {
            ensure!(m.is_file(), "expected a Markdown file or directory: {name}");
            let parent = p
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            roots
                .entry(parent.to_owned())
                .or_default()
                .files
                .insert(p.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    if roots.is_empty() {
        roots.entry(".".into()).or_default().all = true;
    }
    Ok(roots)
}

fn split_locator(value: &str) -> Result<(&str, Selector<'_>)> {
    // An existing filename can itself contain '#' or ':'.
    if Path::new(value).symlink_metadata().is_ok() {
        return Ok((value, Selector::Document));
    }
    if let Some((path, range)) = value.rsplit_once(':')
        && !range.contains(['/', '\\', '#'])
        && (!path.contains('#') || Path::new(path).is_file())
    {
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        let parse = |s: &str| {
            s.parse::<usize>()
                .with_context(|| format!("invalid line range in {value}"))
        };
        return Ok((
            path,
            Selector::Lines {
                first: parse(a)?,
                last: parse(b)?,
            },
        ));
    }
    if let Some((path, name)) = value.rsplit_once('#')
        && !name.contains(['/', '\\'])
    {
        ensure!(!name.is_empty(), "empty fragment in {value}");
        return Ok((path, Selector::Fragment(name)));
    }
    Ok((value, Selector::Document))
}

fn run(mut args: Args) -> Result<bool> {
    let started = Instant::now();
    let located = args.inspect || args.read || args.links || args.backlinks;
    let mode = args.files || args.check || args.build || args.outline || located;
    let before = args.before_context.or(args.context).unwrap_or_default();
    let after = args.after_context.or(args.context).unwrap_or_default();
    let line_mode =
        matches!(before, ContextSize::Lines(_)) || matches!(after, ContextSize::Lines(_));
    ensure!(
        !line_mode
            || [before, after]
                .iter()
                .all(|s| matches!(s, ContextSize::None | ContextSize::Lines(_))),
        "cannot mix line context with paragraph or block context"
    );
    let case = if args.ignore_case {
        Case::Insensitive
    } else if args.smart_case {
        Case::Smart
    } else {
        Case::Sensitive
    };
    let scope = match args.scope.as_str() {
        "section" => Scope::Section,
        "document" => Scope::Document,
        "paragraph" => Scope::Paragraph,
        _ => Scope::Auto,
    };
    let flavor = match args.flavor.as_str() {
        "gfm" => Flavor::Gfm,
        "commonmark" => Flavor::Commonmark,
        _ => Flavor::Myst,
    };
    let query = if mode {
        None
    } else {
        if args.regexp.is_empty() {
            ensure!(
                !args.args.is_empty(),
                "a pattern is required (try glos --help)"
            );
            args.regexp.push(args.args.remove(0));
        }
        let mut q = Query::new(&args.regexp, case, args.fixed_strings, args.word_regexp)?;
        q.limit = args.max_count;
        q.kinds = std::mem::take(&mut args.kind);
        if line_mode && !args.count && !args.files_with_matches {
            q.before = before.lines();
            q.after = after.lines();
        }
        Some(q)
    };
    let (roots, selector) = if located {
        let [value] = args.args.as_slice() else {
            anyhow::bail!("expected one locator: FILE, FILE#ANCHOR, FILE:N or FILE:N-M")
        };
        let (path, selector) = split_locator(value)?;
        let roots = roots(&[path.to_owned()])?;
        ensure!(
            roots.values().all(|s| !s.all),
            "expected a file locator, got {value}"
        );
        (roots, Some(selector))
    } else {
        (roots(&args.args)?, None)
    };
    let single = roots.len() == 1 && roots.values().all(|s| !s.all && s.files.len() == 1);
    let multiple = roots.len() > 1;
    let mut success = args.build || args.check;
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut had_error = false;
    let mut seen = BTreeSet::new();
    for (root, selection) in roots {
        let mut builder = OverrideBuilder::new(".");
        for glob in &args.glob {
            builder.add(glob)?;
        }
        let globs = builder.build()?;
        let canonical = root.canonicalize()?;
        let display = |path: &str| {
            if root == Path::new(".") {
                path.to_owned()
            } else {
                root.join(path).display().to_string()
            }
        };
        let options = Options {
            flavor,
            hidden: args.hidden,
            no_ignore: args.no_ignore,
            no_cache: args.no_cache,
            explicit: selection.files.clone(),
        };
        let workspace = Workspace::open(&root, options)?;
        let include = |p: &str| {
            (selection.all || selection.files.contains(p))
                && !globs.matched(p, false).is_ignore()
                && (!multiple || !seen.contains(&canonical.join(p)))
        };
        let mut n_matches = 0;
        let mut n_contexts = 0;
        let mut search = Duration::ZERO;
        let mut rendering = Duration::ZERO;
        for e in &workspace.errors {
            eprintln!("{}", display(e));
            had_error = true;
        }
        if args.check {
            for d in workspace.diagnostics() {
                eprintln!("{}", display(&d));
                success = false;
            }
        } else if args.files {
            for p in workspace.paths().filter(|p| include(p)) {
                render::file(&mut out, &display(p), None, args.json)?;
                success = true;
            }
        } else if args.outline || located {
            let now = Instant::now();
            if let Some(selector) = selector {
                let name = selection.files.first().expect("one locator");
                let loc = workspace
                    .locate(name, selector)
                    .with_context(|| args.args[0].clone())?;
                if args.links || args.backlinks {
                    let links = if args.links {
                        loc.links()
                    } else {
                        loc.backlinks()
                    };
                    n_contexts = links.len();
                    for link in links {
                        render::link(&mut out, link, display, &args)?;
                    }
                } else {
                    render::location(&mut out, &loc, display, &args)?;
                    n_contexts = 1;
                }
            } else {
                let mut previous = None;
                for heading in workspace.outline(include) {
                    let path = heading.path;
                    render::heading(&mut out, heading, display, previous != Some(path), &args)?;
                    previous = Some(path);
                    n_contexts += 1;
                }
            }
            success |= n_contexts > 0;
            out.flush()?;
            rendering = now.elapsed();
        } else if let Some(q) = &query {
            let now = Instant::now();
            let lines = workspace.search(q, include)?;
            n_matches = lines.iter().map(|l| l.matches.len()).sum();
            success |= n_matches > 0;
            let contexts = if line_mode || args.count || args.files_with_matches {
                vec![]
            } else {
                workspace.contexts(
                    &lines,
                    scope,
                    Expansion {
                        before,
                        after,
                        refs: args.refs,
                        backrefs: args.backrefs,
                        depth: args.depth,
                        max_visits: args.max_visits,
                    },
                )
            };
            search = now.elapsed();
            let now = Instant::now();
            if args.count || args.files_with_matches {
                for group in lines.chunk_by(|a, b| a.path == b.path) {
                    render::file(
                        &mut out,
                        &display(group[0].path),
                        args.count.then_some(group.len()),
                        args.json,
                    )?;
                }
            } else if line_mode {
                render::lines(&mut out, &lines, display, &args, single)?;
            } else {
                n_contexts = contexts.len();
                for c in contexts {
                    render::context(&mut out, c, display, &args)?;
                }
            }
            out.flush()?;
            rendering = now.elapsed();
        }
        if args.stats {
            let s = &workspace.stats;
            eprintln!(
                "Workspace {}\n  Documents {}  Parsed {}  Reused {}\n  Targets {}  References {}  Unresolved {}  Graph runs {}",
                root.display(),
                s.documents,
                s.parsed,
                s.reused,
                s.targets,
                s.references,
                s.unresolved,
                s.graph_runs
            );
            if args.outline || located {
                eprintln!("Navigation\n  Records {n_contexts}");
            } else if query.is_some() {
                eprintln!("Search\n  Matches {n_matches}  Contexts {n_contexts}");
            }
            eprintln!("Timing (ms)");
            for (key, value) in [
                ("Discovery", s.discovery),
                ("Restore", s.restore),
                ("Update", s.update),
                ("Parsing", s.parsing),
                ("Resolution", s.resolution),
                ("Serialization", s.serialization),
                ("Search", search),
                ("Rendering", rendering),
                ("Total", started.elapsed()),
            ] {
                eprintln!("  {key} {:.3}", value.as_secs_f64() * 1000.);
            }
            if let Some(e) = &s.cache_error {
                eprintln!("  Cache unavailable ({e})");
            }
        }
        if multiple {
            let selected: Vec<_> = workspace
                .paths()
                .filter(|p| include(p))
                .map(|p| canonical.join(p))
                .collect();
            seen.extend(selected);
        }
    }
    out.flush()?;
    ensure!(!had_error, "could not read all input documents");
    Ok(success)
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e)
            if e.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("glos: {e:#}");
            ExitCode::from(2)
        }
    }
}

mod render;
use anyhow::{Context, Result, ensure};
use clap::{ArgGroup, Parser};
use glos::{Case, Expansion, Flavor, Options, Query, Scope, Workspace};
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
#[command(version, override_usage="glos [OPTIONS] PATTERN [PATH ...]\n       glos [OPTIONS] -e PATTERN ... [PATH ...]\n       glos (--build | --check | --files) [OPTIONS] [PATH ...]",
    group=ArgGroup::new("operation").args(["build","check","files"]).conflicts_with("regexp"),
    args_override_self=true)]
struct Args {
    /// Regular expression, then paths. With -e or administrative flags, all are paths.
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
    /// Switch to line mode with N lines on either side.
    #[arg(short = 'C', long, value_name = "N")]
    context: Option<usize>,
    /// Switch to line mode with N following lines.
    #[arg(short = 'A', long, value_name = "N")]
    after_context: Option<usize>,
    /// Switch to line mode with N preceding lines.
    #[arg(short = 'B', long, value_name = "N")]
    before_context: Option<usize>,
    /// List searchable files.
    #[arg(long)]
    files: bool,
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
    /// Select the reading unit.
    #[arg(long,default_value="auto",value_parser=["auto","paragraph","section","document"])]
    scope: String,
    /// Follow direct links from each matching section.
    #[arg(long)]
    refs: bool,
    /// Include blocks linking to a matched block, section or document.
    #[arg(long)]
    backrefs: bool,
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

fn run(mut args: Args) -> Result<bool> {
    let started = Instant::now();
    let mode = args.files || args.check || args.build;
    let line_mode = args
        .context
        .or(args.after_context)
        .or(args.before_context)
        .is_some();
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
        if line_mode && !args.count && !args.files_with_matches {
            q.before = args.before_context.or(args.context).unwrap_or(0);
            q.after = args.after_context.or(args.context).unwrap_or(0);
        }
        Some(q)
    };
    let roots = roots(&args.args)?;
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
                        refs: args.refs,
                        backrefs: args.backrefs,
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
                "Workspace {}\n  Documents {}  Parsed {}  Reused {}\n  Targets {}  References {}  Unresolved {}  Graph runs {}\nSearch\n  Matches {n_matches}  Contexts {n_contexts}\nTiming (ms)",
                root.display(),
                s.documents,
                s.parsed,
                s.reused,
                s.targets,
                s.references,
                s.unresolved,
                s.graph_runs
            );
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

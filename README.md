# glos

**Find the needle. Retrieve the context.**

glos is a structure-aware search tool for Markdown documentation, written in Rust.
Give it a regular expression and a path. It searches the original Markdown,
finds the reading unit around each match and follows explicit links on request.

```console
$ glos android docs/example/
## Installation › Mobile devices › Requirements

docs/example/mobile.md:11

Supported platform identifiers and minimum versions:

| Platform | Version | Memory |
|----------|---------|--------|
| android  | 12      | 4 GB   |
```

The header explains what “12” means. The other platform and the uninstallation
instructions stay out of the result. Try `--refs` to read the linked permissions
section, or search that section with `--backrefs` to find the original caller.

```mermaid
flowchart LR
    subgraph mobile["mobile.md · Requirements"]
        row["Matching row · line 11"] -->|auto| context["Column headers + row"]
        row -. same section .-> link["MyST reference · line 14"]
    end
    link -->|--refs| access["security.md · Special permissions"]
    access -->|--backrefs| link
```

## Install and try it

With Git and stable Rust 1.95 or newer, run

```sh
git clone https://github.com/mgaitan/glos.git
cd glos
cargo install --locked --path .
glos android docs/
glos android docs/example/ --refs
glos 'Storage access' docs/example/security.md --backrefs
glos -i android fixtures/myst/mobile.md --json
```

Alternatively, `cargo build --release --locked` produces `target/release/glos`.
The binary runs offline. It needs no Sphinx, Python, daemon, embeddings,
configuration file or separate indexing command.

## Search

```text
glos [OPTIONS] PATTERN [PATH ...]
glos [OPTIONS] -e PATTERN ... [PATH ...]
glos (--build | --check | --files) [OPTIONS] [PATH ...]
```

```sh
glos build                        # search for "build"
glos --build docs/ --stats        # populate or refresh the cache
glos --check docs/                # report reference problems
glos --files docs/ -g '!drafts/**'
glos -i -w 'android|ios' docs/
glos -S 'Storage' docs/
glos -F 'android.permission.READ' docs/
glos -e android -e ios docs/ -g '*.md'
glos -n -C 2 android docs/
glos --scope section android docs/
glos --flavor gfm Linux fixtures/gfm
```

| Options | Behavior |
| --- | --- |
| `-i`, `-s`, `-S` | Ignore case, match case (default), or ignore case for lowercase patterns. Last switch wins. |
| `-F`, `-w`, `-e` | Fixed strings, word boundaries, or repeated alternative patterns. Use `-e -foo` to search for a leading dash. |
| `-g`, `--hidden`, `--no-ignore` | Filter paths by repeatable root-relative globs, include hidden entries, or disable ignore files. Prefix an exclusion glob with `!`. |
| `-l`, `-c`, `-m N` | List matching paths, count matching lines per path, or stop after N matching lines per file. |
| `-n` | Prefix conventional lines with numbers. Semantic output always gives the first hit line, and `-n` adds the other matching lines. |
| `-A N`, `-B N`, `-C N` | Switch to conventional following, preceding or symmetric line context, even for zero. This bypasses scope and link expansion. |
| `--scope` | Choose `auto`, `paragraph`, `section` or `document`. |
| `--refs`, `--backrefs` | Include outgoing or incoming links, or both, one hop each. |
| `--flavor` | Use `myst` (default), `gfm` or `commonmark` for the entire workspace. |
| `--json`, `--stats`, `--no-cache` | Write JSON Lines, report counters and timings on stderr, or bypass persistent state. |
| `-h`, `-V` | Show help or the version. |

glos uses ripgrep's regex, matcher, searcher and ignore crates. It searches
UTF-8 Markdown files in sorted path order. Searches are line-oriented and
case-sensitive by default. A pattern like `Android` will miss `And**roi**d`.
Only the options above and their long names in `--help` are supported.
Input comes from paths even in a pipeline. Counts always include paths.
The default output is Markdown and the JSON protocol is specific to glos.

### Reading units

- `auto` returns a complete paragraph, outer list item, code block, directive
  or other containing block. A heading includes its immediately following
  introductory paragraph. A table includes the header, delimiter and selected
  rows. An immediately preceding paragraph ending in a colon introduces it.
- `paragraph` keeps the natural block and skips those introductions.
- `section` includes the heading and its descendants up to the next equal or
  higher heading. Before the first heading it returns the preamble.
- `document` includes the whole matching source. In all scopes, Markdown
  fragments retain their source formatting. The renderer trims terminal line
  breaks between units and adds a breadcrumb and source locator.
- Footnotes work in both directions. A paragraph brings its definition and
  a definition brings the blocks citing it. Shared definitions appear once.
  Matching rows in one table and overlapping source ranges are merged.

### Links and workspace boundaries

With no path, the current directory is the root. Each directory argument
defines an independent workspace. A file argument uses its parent as the root
and restricts search to that file. Files sharing a parent share the graph.
Overlapping search paths emit each direct match once. Use a common ancestor
as the root when links cross sibling directories.

Discovery includes `.md`, `.markdown`, `.mdown` and `.myst` recursively.
It honors ignore files including `.gitignore`, `.ignore` and `.rgignore`.
Explicit files can override ignore and hidden filtering. Globs narrow visible
results within the discovered inventory. Even a file excluded by a glob can
supply a reference. `--build` and `--check` cover the whole root. Discovery
skips symlinks, `.git` and `.glos_cache`. A symlink supplied directly is rejected.

`--refs` examines links in the **immediate section of each hit**, including
other paragraphs in that section. It emits the citing block and the destination
section, labeled block or whole linked document. `--backrefs` includes blocks
linking to the hit's block, its immediate heading or its document. Before the
first heading, outgoing links come from the preamble. Wider output scopes do
not create new traversal starting points. Cycles stop after one hop.

MyST labels such as `(access)=` name the next block. They are workspace-wide
for {ref} roles, including titled roles. A {doc} role resolves a relative
document and adds `.md` when omitted. Markdown links can use local fragments,
relative Markdown paths and fragments, or reference-style destinations.
Fragments prefer explicit labels within the destination, then heading slugs.
Slugs lowercase the heading, map whitespace to hyphens, retain letters,
digits, hyphens and underscores, and append `-1`, `-2`, … on collisions.
Labels and fragments are case-sensitive. Footnote names are document-local.

### Output and status

`--json` writes one self-contained object per context, with `type`, `path`,
`line`, `kind`, `breadcrumbs`, `matches`, `markdown`, `fragments`, `reason`
and `via`. Each match has `start_byte`, `end_byte` and `text`. Fragment spans
use `start` and `end`. All ranges are zero-based UTF-8 bytes, end exclusive,
in the original source. Lines are one-based. Related records have empty
matches, a reason of `reference_source`, `reference` or `backreference`, and
a `via` path and line. A direct match takes precedence when windows overlap.
Line mode uses `match` and `context_line` records with line text and match
spans. File and count modes use `file` and `count` records.

Results go to stdout. Diagnostics and statistics go to stderr.
Search returns 0 for matches, 1 for none and 2 for a usage or execution
error. `--check` returns 0 for a clean graph, 1 for missing or ambiguous
references or duplicate labels, and 2 for execution errors including unreadable
input. Broken links never suppress ordinary matches.

### Cache and limitations

The first invocation analyzes every discovered document. Later invocations
reuse semantic facts from `.glos_cache/manifest`, read current sources for
search and rebuild the graph. Removing that directory is safe. Unchanged
workspaces require no cache writes. Metadata is a fast path, so edits
preserving all observed timestamps, identity and size can escape detection.
Use `--no-cache` for a fresh analysis. An unwritable cache falls back to memory.

This MVP implements a subset of MyST, CommonMark and GFM. It never runs
directives, configuration or code, or fetches URLs. Unknown directives stay
intact. Sphinx domains, includes, generated pages, HTML anchors, percent
decoding and full renderer-specific slug rules are outside this subset.
Absolute and out-of-root paths, query strings, non-Markdown assets and
unsupported roles are skipped by link validation. Nested structures inside
containers generally return the outer block. All source text and matches for
a root must fit in memory. See [architecture](docs/architecture.md),
[measurements](benchmarks/README.md) and [deferred issues](docs/backlog.md).

Inspired by [Sphinx Lens](https://github.com/mgaitan/sphinx-lens).
Licensed under [BSD-3-Clause](LICENSE).

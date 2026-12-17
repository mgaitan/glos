# Deferred issues

These are independent proposals for later releases. The examples describe
future interfaces. None of these switches is part of the MVP.

## [01 — Token-aware context budgeting](https://github.com/mgaitan/glos/issues/1)

Agents often have a fixed input allowance. Select complete units under a global
budget, including generated headings and citations. Compare approximate and
exact counters with `glos storage docs/ --tokens 1500`.

**Acceptance criteria** — Output respects the documented counter, never cuts
a fence or row, and handles an oversized unit deterministically.

**Dependencies** — Fragment selection, renderer and tokenizer evaluation.

## [02 — Multi-hop reference traversal](https://github.com/mgaitan/glos/issues/2)

A direct destination may defer an exception to another page. Allow
`glos storage --refs --depth 2` with relationship priorities, visit limits
and graph depth independent of filesystem recursion.

**Acceptance criteria** — Cycles terminate, repeated targets appear once and
depth one preserves current results.

**Dependencies** — Forward and reverse indexes and source identity.

## [03 — Semantic context units](https://github.com/mgaitan/glos/issues/3)

Readers sometimes need neighboring prose. Support `-C 2p`, `-B 1p` and
`-A 2b` for paragraphs and blocks.

**Acceptance criteria** — Unit windows preserve block boundaries and numeric
arguments retain their current line behavior.

**Dependencies** — Block ordering and context argument parsing.

## [04 — Structural search filters](https://github.com/mgaitan/glos/issues/4)

Code examples and prose often share terms. Restrict hits with
`glos storage --kind paragraph` or heading, table, code, footnote and warning
filters.

**Acceptance criteria** — Only requested kinds produce hits and their
structural dependencies remain readable.

**Dependencies** — Block classification and directive recognition.

## [05 — Selective context projections](https://github.com/mgaitan/glos/issues/5)

Some tasks need only evidence of a particular relationship. Explore
`--only-footnotes`, `--only-refs`, `--include warnings,footnotes` and
`--exclude code`.

**Acceptance criteria** — Precedence is explicit and projected output retains
source locations without unrelated units.

**Dependencies** — Inclusion reasons and typed context fragments.

## [06 — Metadata and frontmatter filtering](https://github.com/mgaitan/glos/issues/6)

Large collections reuse templates across clients. Read YAML fields for
queries such as `glos welding hse/ --meta client=Pecom --meta type=ATS`.
Evaluate typed values and inheritance.

**Acceptance criteria** — Multiple filters combine predictably and malformed,
missing or inherited values have tested behavior.

**Dependencies** — Safe YAML parsing and per-document metadata facts.

## [07 — Document navigation operations](https://github.com/mgaitan/glos/issues/7)

A known location should be directly readable. Explore `--outline manual.md`,
`--inspect manual.md#setup`, `--read manual.md:42-57`, `--links` and
`--backlinks` with path, fragment and line locators.

**Acceptance criteria** — Locators resolve deterministically, ranges carry
provenance and ambiguous or invalid locations are reported.

**Dependencies** — Line index, heading tree and link graph.

## [08 — Advanced MyST directive semantics](https://github.com/mgaitan/glos/issues/8)

Warnings and captions may change the interpretation of a hit. Interpret
nested admonitions, figures, captions, substitutions, definition lists and
options. Evaluate declarative handling of custom directives.

**Acceptance criteria** — Known directives have tested boundaries and
dependencies, unknown forms preserve source, and project code stays inert.

**Dependencies** — Panache directive wrappers and safe configuration.

## [09 — Includes and toctree relationships](https://github.com/mgaitan/glos/issues/9)

Composed manuals distribute one reading unit across files. Model includes and
navigation trees separately from links, tracking transitive dependencies.

**Acceptance criteria** — Edits invalidate affected parents, citations retain
the original file, and missing includes and cycles produce diagnostics.

**Dependencies** — Directive extraction, workspace containment and Salsa.

## [10 — Advanced table semantics](https://github.com/mgaitan/glos/issues/10)

Safety matrices can require one column from complex tables. Explore list
tables, grids, multiline cells, captions, row and column spans, and
`glos welding --kind table --column prevention`.

**Acceptance criteria** — Selected cells retain governing headers, captions
and coordinates across merged cells.

**Dependencies** — Table layout analysis and structural filters.

## [11 — Normalized visible-text search](https://github.com/mgaitan/glos/issues/11)

Formatting can split visible words. Add `glos Platform --search-in text` to
find `Plat**for**m` and map normalized hits back to source intervals.

**Acceptance criteria** — Nested formatting, entities and Unicode map to
correct original bytes, and source search stays available.

**Dependencies** — Inline text projection and offset maps.

## [12 — Search ranking and BM25](https://github.com/mgaitan/glos/issues/12)

A common term may yield too many hits to scan. Evaluate BM25, term frequency,
proximity, headings, exact matches, definitions and metadata as ranking
signals.

**Acceptance criteria** — Compare ordering on a labeled corpus, specify tie
breaks and retain deterministic source-order search.

**Dependencies** — Corpus statistics and retrieval-quality measurements.

## [13 — Explainable retrieval](https://github.com/mgaitan/glos/issues/13)

Readers need to audit why context appeared. Add `glos storage --explain` for
selection rules, excluded candidates, traversed edges and any budget decisions.

**Acceptance criteria** — Every returned fragment has an explanation and
ordinary output remains unchanged.

**Dependencies** — Inclusion reasons, provenance and optional budgeting.

## [14 — Workspace configuration](https://github.com/mgaitan/glos/issues/14)

Repositories may have recurring exclusions and different Markdown profiles.
Consider an optional `glos.toml` with workspace root, include and exclude
globs, default flavor, path-specific flavors, token allowance and depth.

**Acceptance criteria** — Zero-configuration behavior is preserved, CLI
precedence is tested and relevant changes invalidate cached facts.

**Dependencies** — TOML parsing, discovery and parser inputs.

## [15 — Additional Markdown flavors](https://github.com/mgaitan/glos/issues/15)

Teams use Pandoc, Quarto, MultiMarkdown, RMarkdown, Hugo, VitePress and
Jupyter conventions. Evaluate parser profiles and Obsidian wikilinks and
block references.

**Acceptance criteria** — Each accepted profile has fixtures and documented
link and anchor behavior without changing existing profiles.

**Dependencies** — Panache extension support and flavor-specific tests.

## [16 — MCP server](https://github.com/mgaitan/glos/issues/16)

Agent clients may benefit from repeated queries on one graph. Expose search,
locate, read, inspect, links, backlinks and outline through `glos --mcp`.

**Acceptance criteria** — Tools reuse the library and warm database, respect
workspace boundaries and agree with CLI provenance.

**Dependencies** — Navigation API, MCP transport and session lifecycle.

## [17 — Resident workspace and filesystem watcher](https://github.com/mgaitan/glos/issues/17)

Repeated launches pay restoration costs. Evaluate `glos --watch` using
filesystem events to update an open workspace.

**Acceptance criteria** — Bursts, renames and missed events converge to fresh
results. Compare resources and response times with ordinary CLI invocations.

**Dependencies** — Refresh API, filesystem notifications and benchmarks.

## [18 — Python distribution through PyPI](https://github.com/mgaitan/glos/issues/18)

Python users may want to install the standalone binary via
`uv tool install glos`, `uvx glos storage docs/` or `pipx install glos`.
Evaluate maturin and alternative wheel builders.

**Acceptance criteria** — Test wheel installs on common Linux, macOS and
Windows architectures in isolated environments.

**Dependencies** — Release builds, packaging metadata and platform CI.

## [19 — Python library bindings](https://github.com/mgaitan/glos/issues/19)

Notebook and automation workflows need programmatic access. Wrap the library
with PyO3 so callers can use `Workspace.open("docs/").search("storage")`.

**Acceptance criteria** — Iteration exposes Markdown and source locations,
errors map to Python exceptions and standalone builds remain independent.

**Dependencies** — Stable library types, PyO3 and wheel testing.

## [20 — Sphinx semantic provider](https://github.com/mgaitan/glos/issues/20)

Compiled projects may need Python domain objects, autodoc, intersphinx,
generated pages, dynamic directives and Sphinx-specific roles. Explore an
optional importer of Sphinx Lens facts.

**Acceptance criteria** — Imported and source targets have explicit precedence
and provenance. Ordinary workspaces remain usable without Sphinx.

**Dependencies** — Sphinx Lens export format and identity mapping.

## [21 — Portable prebuilt indexes](https://github.com/mgaitan/glos/issues/21)

Third-party manuals may be expensive to build. Define a portable artifact
with source identity, revision, version and compatibility information.

**Acceptance criteria** — A relocated index produces verifiable citations.
Corrupt, stale and incompatible artifacts are detected safely.

**Dependencies** — Versioned fact encoding, fingerprints and provenance.

## [22 — Stdin and Unix pipeline integration](https://github.com/mgaitan/glos/issues/22)

Pipelines may provide source text or a file inventory. Explore
`cat README.md | glos storage -` and `git ls-files '*.md' | glos storage --files-from -`.

**Acceptance criteria** — Define standalone document identity, missing graph
behavior and path list semantics without unintended cache writes.

**Dependencies** — Input abstraction and workspace selection.

## [23 — Additional ripgrep compatibility](https://github.com/mgaitan/glos/issues/23)

Existing scripts may rely on pattern files, file types, multiline patterns,
replacement formats, ignore controls, NUL-separated paths, completions and
environment configuration. Evaluate each against demonstrated demand.

**Acceptance criteria** — Differential tests cover every adopted option,
including flag conflicts, and explain intentional differences.

**Dependencies** — clap, grep crates and ripgrep comparison fixtures.

## [24 — Retrieval-quality benchmark suite](https://github.com/mgaitan/glos/issues/24)

Latency alone cannot show whether a reader received enough evidence. Build
question-to-evidence datasets comparing ripgrep, fixed line windows, Sphinx
Lens, glos and applicable vector retrieval systems.

**Acceptance criteria** — Report evidence recall at fixed token budgets,
precision, tokens, citations, latency, agent calls and exception or warning
coverage on reproducible splits.

**Dependencies** — Annotated corpora, evaluation harness and token accounting.

## [25 — Alternative candidate retrieval strategies](https://github.com/mgaitan/glos/issues/25)

Vocabulary mismatches can hide relevant sections. Evaluate optional
synonyms, glossary terms, stemming, language-specific search, embeddings
and external indexes independently of context reconstruction.

**Acceptance criteria** — Providers return source-mapped candidates to the
same selector, and quality and cost are compared with lexical search.

**Dependencies** — Candidate interface and evidence benchmarks.

## [26 — Additional document formats](https://github.com/mgaitan/glos/issues/26)

Mixed manuals may contain reStructuredText, AsciiDoc, HTML, Jupyter notebooks
and structured conversion output. Investigate one frontend at a time.

**Acceptance criteria** — Each adopted format maps scopes and links back to
original sources and demonstrates a concrete use case before generalization.

**Dependencies** — Format-specific parsers and shared fact semantics.

## [27 — Optional advanced query language](https://github.com/mgaitan/glos/issues/27)

Complex selection may eventually exceed composable flags. Collect examples
and evaluate an existing engine such as `mq-lang` if the need is established.

**Acceptance criteria** — Document unmet use cases, compare alternatives and
show that simple invocations and navigation remain unchanged.

**Dependencies** — Composable navigation API and evidence of demand.

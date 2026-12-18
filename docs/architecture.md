# How glos retrieves context

glos ships one Cargo package with a reusable library and a binary. The binary
owns clap, path selection, stdout, diagnostics and presentation. The library
owns the workspace, graph, lexical search and reading units.

## What carried over from Sphinx Lens

[Sphinx Lens](https://github.com/mgaitan/sphinx-lens) uses the Sphinx build
to capture independently addressable scopes and resolved links. Its extractor
writes every document during an incremental build so links from untouched
documents survive. Its navigation tests also distinguish a symbolic target
from its physical location. glos preserves those two properties. It restricts
itself to semantics available in the source, so it can read untrusted projects
without importing their configuration. There is no compiled domain inventory.

The [ripgrep guide](https://github.com/BurntSushi/ripgrep/blob/master/GUIDE.md)
informed positional patterns, repeatable `-e`, ignore filtering and numeric
context. [mq](https://github.com/harehare/mq) and
[mdq](https://github.com/yshavit/mdq) provide useful examples of querying
Markdown elements. [markymark](https://github.com/sethyanow/markymark),
[markdown-matters](https://github.com/srobinson/markdown-matters) and
[manly](https://github.com/KennFatt/manly) illustrate other indexing and
navigation interfaces. Here a source regex chooses the candidates. The
document structure determines what to read.

## Startup and refresh

The workspace supplies two views of each file. Search needs the original bytes
to locate a hit. Context selection needs the structure and links of the entire
workspace, even when only one file is searched.

```mermaid
flowchart TD
    files["Discover Markdown files"] --> sources["Read source and metadata"]
    sources --> facts["Restore or extract facts for every file"]
    facts --> resolved["Resolve targets and build backlinks"]
    resolved --> check["--check diagnostics"]
    sources --> search["Search selected sources with grep"]
    query["Patterns and path filters"] --> search
    search -->|byte ranges| select["Select reading units"]
    facts -->|block boundaries| select
    resolved -->|links and footnotes| select
    select --> merge["Merge overlapping fragments"]
    merge --> output["Markdown or JSON Lines"]
```

1. `workspace.rs` uses `ignore` to discover each root in deterministic order.
   It reads regular UTF-8 files, collects metadata and loads any valid cache.
   It never opens a link destination obtained from Markdown.
2. Each Salsa source input holds a relative path, source text, flavor and an
   optional validated set of restored facts. The inventory is an ordered list
   of these inputs. Refresh updates only changed inputs and inventory.
3. Warm-up demands facts for **all** files. It then demands the graph, including
   unresolved declarations from documents that might never match the query.
   Search, listing, checking and explicit builds use this same path.
4. `search.rs` passes original source slices through `grep-searcher` and
   `grep-regex`. A sink uses absolute line offsets and `grep-matcher` to
   recover every occurrence. By default the searcher handles line limits
   and numeric context. With `--kind`, the sink checks each occurrence against
   its outer block before counting the line. The line index then supplies
   numeric windows around accepted hits. Filters never remove graph symbols.
5. `context.rs` locates a block by binary search, selects a natural unit,
   expands requested links and merges overlapping intervals per document.
   Table rows are selected by position, with header and separator retained.
   Footnote associations use the forward and inverse indexes. Shared fragments
   are emitted once by source identity. `render.rs` writes Markdown or JSON
   Lines. Records are emitted individually after selection for a root.

## Parsing and identity

[Panache Parser 0.38.0](https://docs.rs/panache-parser/0.38.0/panache_parser/)
provides the CST and typed wrappers. The feasibility example round-tripped
a UTF-8 sample with both LF and CRLF. The parser emits distinct table header,
separator, row and cell ranges, and keeps role-shaped text in code opaque.
MyST has pipe tables and footnotes enabled. glos opts into colon fences.
`MystTarget::label` and `MystRole::{name,content}` expose definitions and
references. `MystDirective` exposes the name, argument and option nodes.
`MystDirectiveOption` and `MystSubstitution` give syntax access only. We keep
the outer directive range and leave substitution expansion disabled.

The parser crate's semantic module covers math. The project symbol index and
workspace queries in Panache 3.21.0 live in the application, outside the
published parser library. glos uses the parser directly. Its incremental
`diff_edit` and `reparse` helpers assume access to an older tree. A fresh CLI
process has compact facts, so the unit of parsing is a changed file.

The Rowan tree stays local to extraction. Owned facts avoid thread-affine
syntax handles, borrowed input lifetimes and dependencies on a tree's binary
layout. A line-start vector and half-open byte spans refer back to the source.
A heading stack records parents and closes sections at the next equal or
higher rank. Boundary labels belong to the following block. A heading has a
short block span and a longer section extent. Children, including subsections,
are in source order. Top-level list items preserve nested content as one unit.
Heading titles use Panache's visible anchor text with emoji substitution
disabled so link destinations stay out of both titles and slugs.

The document graph uses separate namespaces for global MyST labels, local
labels, generated anchors and footnotes. A document target has no definition
ordinal. Each edge carries the source document and declaration ordinal.
These ordinals are local to one inventory. Logical target keys and relative
paths determine lookup. Each declaration keeps its own source span and
originating block. Repeated headings receive numbered slugs. Ambiguous
lookups preserve every candidate and produce no arbitrary backlinks.
The reverse map contains only resolved edges. Unsupported and external
destinations remain distinct from missing ones.

## Context selection and traversal

For `-A`, `-B` and `-C`, the suffix determines whether to walk the ordered
blocks or use line context. Paragraph windows skip non-prose blocks. Block
windows skip blank lines and labels. Both stop at heading boundaries. The
selector reserves direct windows before adding neighbors and footnotes, so
an overlapping request cannot turn a direct match into a context-only record.
The original hit positions determine source lines and selected table rows.

```mermaid
flowchart LR
    hits["Accepted hits"] --> sections["Immediate sections"]
    hits --> address["Block, heading and document"]
    sections --> forward["Outgoing declarations"]
    address --> reverse["Incoming index"]
    forward --> targets["Destination spans"]
    reverse --> callers["Citing blocks"]
    targets -->|next hop| forward
    callers -->|next hop| reverse
    hits --> merge["Merge source ranges"]
    targets --> merge
    callers --> merge
    merge --> units["Neighbors and local footnotes"]
```

`context/traversal.rs` walks two ordered frontiers breadth first. Forwards,
the first hop uses the immediate section. Later hops use binary searches
over references in the retrieved span. A destination is keyed by document
and optional block, so explicit labels and generated anchors can coincide.
Backwards, each block contributes its definitions, heading and document to
the incoming index lookup. Each target is expanded once. Several edges from
one table can select different rows while charging one citing block.

Both directions share a per-root visit budget with outgoing links first at
each depth. An empty frontier ends traversal even for very large limits.
The renderer keeps the original path and line of the adjacent hop. All of
this runs against one immutable workspace snapshot without reading files.

## Direct navigation

`Workspace::outline` walks the generated heading definitions in inventory
order. Each heading contributes one entry regardless of how many labels name
it. The original Markdown rank and the parent chain are both available.

`Workspace::locate` resolves a document, a local fragment or inclusive line
bounds against the current facts. A location borrows the workspace, so a
refresh cannot invalidate its byte offsets while it is in use. The CLI splits
the path from the selector before discovery. Fragment lookup uses the same
label-before-slug precedence as Markdown links. Outgoing references are
selected by their source offsets. Incoming references come from the reverse
index for the selected definitions, sorted by origin. Neither operation runs
a regex search or opens a link destination.

## Salsa and persistence

### Which computations depend on an edit?

Each arrow runs from an input to a consumer. A paragraph edit can move a
reference without changing the keys that determine where it points.

```mermaid
flowchart TD
    file["Source text, flavor and restored facts"] --> facts["facts per file"]
    facts --> exports["exports · ordered symbol keys"]
    facts --> declarations["declarations · ordered reference keys"]
    inventory["Inventory and relative paths"] --> resolved["graph · resolutions and backlinks"]
    exports --> resolved
    declarations --> resolved
    facts -->|current spans and line numbers| result["Contexts and diagnostics"]
    resolved -->|definition and reference ordinals| result
```

[Salsa 0.29.0](https://docs.rs/salsa/0.29.0/salsa/) maintains the computational
dependency graph in `db.rs`. The tracked queries return owned, comparable
values by reference. Definitions and declarations project just ordered
logical keys from the full facts. Equality lets Salsa backdate those
projections after spans move. The tracked graph depends on the projections,
paths and inventory. Diagnostics and contexts look up current locations in
the latest facts. Counters increment at actual parser and graph executions.
The edit test verifies zero graph runs after a pure paragraph edit or an
insertion before a target, and one after a label rename. Interned identifiers
and tracked structs would add a second identity layer here. The MVP needs
only input handles, tracked functions and ordinary value types.

### Executable snapshot experiment

Run the probe on a trusted temporary file from the same binary.

```sh
cargo build --release --example probe --locked
target/release/examples/probe
snapshot=$(mktemp)
target/release/examples/probe write "$snapshot"
target/release/examples/probe read "$snapshot"
rm "$snapshot"
```

The probe uses persisted input and singleton handles and a persisted range
query. It serializes the database through Salsa's serde interface. A release
run over 1,000 small documents produced these timings on the benchmark host.

| Operation | Elapsed | Actual parses |
| --- | ---: | ---: |
| First demand | 29.841 ms | 1,000 |
| Same process, repeated demand | 0.044 ms | 0 |
| Same process, one input edit and demand | 0.136 ms | 1 |
| Write snapshot of 744,595 bytes | 5.080 ms | — |
| Restore in a second process | 9.705 ms | — |
| First demand after restore | 0.038 ms | 0 |
| Edit after restore | 0.256 ms | 1 |

Snapshot reuse works. This small experiment stores source inputs and ranges
only. A snapshot also captures runtime revisions, ingredient numbering and
dependency records. Persisting those across software changes and validating
them in arbitrary checkouts would couple cache recovery to database internals.
The production cache therefore serializes document facts using serde and
reconstructs Salsa inputs. The probe does **not** establish that one encoding
is faster than the other. Only the example enables Salsa persistence.

### Cache contract and costs

The CLI makes the reuse decision separately for each discovered file.
An unchanged fingerprint allows a metadata-only update after a file is touched.

```mermaid
flowchart TD
    entry("Compatible cache entry?")
    entry -->|No or --no-cache| parse["Parse source with Panache"]
    entry -->|Yes| stamp("Metadata unchanged?")
    stamp -->|Yes| valid("Facts valid for this file?")
    stamp -->|No or uncertain| hash("BLAKE3 hash unchanged?")
    hash -->|Yes| valid
    hash -->|No| parse
    valid -->|No| parse
    valid -->|Yes| reuse["Reuse stored facts"]
    reuse --> resolved["Assemble the workspace graph"]
    parse --> resolved
    resolved -->|Cache enabled and dirty| write["Replace manifest atomically"]
```

`.glos_cache/manifest` contains a BLAKE3 checksum line and JSON with the
canonical root, glos and parser versions, schema, flavor, sorted file inventory,
metadata, content hashes and semantic facts. Original source text is read
again for lexical matching. Size and modification time provide a fast path.
Unix also compares device, inode and change time. Changed or uncertain stamps
trigger BLAKE3 hashing. Equal fingerprints permit reuse after a touch.
Deleted files disappear from the inventory. A rename currently costs one
parse. Switching flavor replaces the root's cached profile.

Readers check the checksum, schema, identity and source ranges, parent indices
and reference origins. Invalid data is disposable. A checksummed cache is
not authenticated. A malicious writer with access to the cache could forge
plausible facts. Use `--no-cache` when independent verification matters.
Writers use unique temporary files and atomic replacement within the cache
directory. Concurrent processes can race to publish complete manifests.
The next refresh validates the winner. There is no lock on source edits,
so simultaneous changes can require another invocation. If storage fails,
the in-memory result remains usable and `--stats` reports the problem.

Across processes, parsing is incremental, while graph assembly and manifest
decoding are linear in the workspace plus index lookup costs. An edit rewrites
the whole facts manifest. An unchanged run performs no writes. The benchmark
shows substantial costs for decoding and graph assembly on many tiny files.
The single manifest keeps deletion, concurrent reads and recovery simple.
Measurements in `benchmarks/README.md` provide a baseline for evaluating
other storage layouts. No latency target is assumed.

## Verification

`cargo test --workspace` compares facts, source locations, forward states,
reverse edges, diagnostics and retrieved contexts against fresh analysis after
each edit. Independent-process tests exercise cache reuse, corruption,
unavailable storage, concurrency, flavor switches and deletion. CLI snapshots
cover Markdown, JSON, paths, scopes, code, tables and Unicode. Dependencies
and their declared licenses were checked with `cargo metadata`. The lockfile
pins the tested versions. The direct dependencies offer permissive licenses,
including MIT for Panache and MIT or Apache-2.0 for Salsa.

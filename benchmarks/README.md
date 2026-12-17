# Measuring glos

From the repository root, use release builds and Python 3 for the optional
corpus driver. The binary has no Python dependency.

```sh
cargo build --release --examples --locked
cargo build --release --locked
python3 benchmarks/run.py > /tmp/glos-results.jsonl
python3 benchmarks/run.py 100 1000
```

The script creates temporary corpora with two headings per file, an explicit
label, a MyST reference and a Markdown link to the next file, a table and a
footnote. Every tenth document matches. Three rounds each remove the cache,
search twice in separate processes, change one ordinary paragraph and then
rename one label. The driver checks actual parse counts. Cold means an empty
glos cache. The OS page cache is left alone. Wall times include launch, output
to the null device and process teardown. Internal stage times come from
`--stats`. The repeated query example times 100 searches and context selections
against one open workspace, excluding rendering and refresh.

## Recorded run

Linux x86-64, Intel Core i7-10510U, Rust 1.95.0, ripgrep 15.2.0.
Times are milliseconds. Process columns are medians, resident is the mean per
query. Cache size is logical file bytes after the last edit. The
[raw results](results.jsonl) include all stage timings and reuse counts.

| Documents | Cold | Warm | Edit | Label rename | Resident | Cache bytes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10 | 3.644 | 2.959 | 3.133 | 3.205 | 0.0050 | 18,870 |
| 100 | 9.135 | 5.810 | 6.608 | 6.643 | 0.0252 | 187,711 |
| 1,000 | 54.977 | 30.066 | 38.251 | 38.871 | 0.2278 | 1,881,512 |
| 10,000 | 517.058 | 304.933 | 381.931 | 394.561 | 4.4024 | 18,873,513 |

All cold runs parsed every document. All warm runs parsed zero and wrote
nothing. Both edits reparsed exactly one file at every size. At 10,000 files,
warm restoration took 135.697 ms and graph assembly took 67.543 ms.
Rewriting the manifest after a paragraph edit took 77.842 ms. Many small
files emphasize per-file overhead. These figures describe a single machine
and corpus shape.

### File listing and evidence

With ripgrep available, the driver also measures five separate invocations of
`rg -l -tmd android DIR` and warm `glos -l android DIR`. Both emit only
matching paths. glos still initializes the complete graph.

| Documents | rg median (ms) | glos median (ms) |
| ---: | ---: | ---: |
| 10 | 5.753 | 2.919 |
| 100 | 6.052 | 5.563 |
| 1,000 | 7.275 | 29.630 |
| 10,000 | 24.462 | 291.281 |

Use the fixtures to inspect concrete differences in retrieved evidence.

```sh
rg -C 1 Android fixtures/myst/mobile.md
target/release/glos Android fixtures/myst/mobile.md
rg -C 1 Android fixtures/myst/platforms.md
target/release/glos Android fixtures/myst/platforms.md
```

For the table, one line on either side gives the separator and the iOS row,
omitting all column names. glos returns the column names and introductory
sentence, omitting iOS. For the paragraph, both neighboring lines are blank.
glos includes the application manifest footnote four lines away. These are
specific examples. They do not measure retrieval quality across other corpora.

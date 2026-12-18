use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

fn run(cwd: &Path, args: &[&str], status: i32) -> (String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_glos"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(status),
        "{args:?}\n{stdout}\n{stderr}"
    );
    (stdout, stderr)
}
fn fixture(profile: &str, args: &[&str]) -> String {
    let mut cmd = args.to_owned();
    cmd.extend(["--no-cache", "--flavor", profile]);
    let (out, err) = run(&Path::new("fixtures").join(profile), &cmd, 0);
    assert!(err.is_empty(), "{err}");
    out
}
fn records(out: &str) -> Vec<Value> {
    assert!(!out.contains('\x1b'));
    out.lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

#[test]
fn table_and_reference_snapshot() {
    let out = fixture("myst", &["-i", "android", "mobile.md", "--refs"]);
    assert_eq!(
        out,
        "## Installation › Mobile devices › Requirements

mobile.md:11

Devices must satisfy the following requirements:

| Platform | Version | Memory |
|----------|---------|--------|
| Android  | 12      | 4 GB   |

## Installation › Mobile devices › Requirements

mobile.md:14
Outgoing link

See {ref}`special-permissions`.

security.md:2
Referenced from mobile.md:14

# Special permissions

Storage access must be granted explicitly.

Some manufacturers require additional confirmation.

"
    );
    let out = fixture("gfm", &["-e", "Linux", "-e", "macOS", "-n"]);
    assert_eq!(
        out,
        "## Versions\n\ntable.md:5,7\n\nSystem | Release\n--- | ---\nLinux | 6\nmacOS | 15\n\n"
    );
    let out = fixture("myst", &["Android|iOS", "mobile.md", "--json"]);
    let rows = records(&out);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["matches"].as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["matches"][0]["start_byte"], 169);
    assert_eq!(rows[0]["kind"], "table_row");
}

#[test]
fn natural_blocks_and_scopes() {
    let code = fixture("myst", &["Hola"]);
    assert_eq!(
        code,
        "## Guía práctica › Conexión\n\nguide.md:16\n\n```rust\n// {ref}`not-a-link`\nprintln!(\"¡Hola!\");\n```\n\n"
    );
    let directive = fixture("myst", &["Administrador"]);
    assert!(
        directive.contains(":::{warning}\n:class: importante\n\nAdministrador requerido.\n:::")
    );
    assert!(fixture("myst", &["verbatim"]).contains(":::{unknown}\nPreserve this verbatim.\n:::"));
    let out = fixture("myst", &["Android", "mobile.md", "--scope", "section"]);
    assert!(
        out.contains("iOS")
            && out.contains("special-permissions")
            && !out.contains("Uninstallation")
    );
    let doc = fixture("myst", &["Android", "mobile.md", "--scope", "document"]);
    assert!(doc.contains(include_str!("../fixtures/myst/mobile.md")));
    let paragraph = fixture("myst", &["Android", "mobile.md", "--scope", "paragraph"]);
    assert!(!paragraph.contains("Devices must"));
    let heading = fixture("myst", &["Requirements", "mobile.md"]);
    assert!(heading.contains("Devices must") && !heading.contains("Android"));
    let out = fixture("commonmark", &["té", "--json"]);
    let record = &records(&out)[0];
    assert_eq!(record["line"], 5);
    assert_eq!(record["matches"][0]["start_byte"], 38);
    assert_eq!(record["markdown"], "Café **caliente**\r\ny té");
}

#[test]
fn notes_both_directions_and_dedup() {
    let out = fixture("myst", &["Android", "platforms.md"]);
    assert_eq!(
        out,
        "## Platforms\n\nplatforms.md:3\n\nAndroid requires additional permissions.[^android]\n\n[^android]: Check the application manifest.\n\n"
    );
    let out = fixture("myst", &["manifest"]);
    assert!(out.contains("Android requires") && !out.contains("iOS"));
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("a.md"),
        "hit hit.[^x]\n\nhit again.[^x]\n\n[^x]: One note.",
    )
    .unwrap();
    let out = run(dir.path(), &["hit", "--json"], 0).0;
    assert_eq!(out.matches("One note").count(), 1);
    let rows = records(&out);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["matches"].as_array().unwrap().len(), 2);
    assert_eq!(
        run(dir.path(), &["One note"], 0).0.matches("hit").count(),
        3
    );
}

#[test]
fn backlinks_and_source_locations() {
    let out = fixture(
        "myst",
        &["Storage access", "security.md", "--backrefs", "--json"],
    );
    let rows = records(&out);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["reason"], "match");
    assert_eq!(rows[1]["path"], "guide.md");
    assert_eq!(rows[1]["line"], 6);
    assert_eq!(rows[2]["path"], "mobile.md");
    assert_eq!(rows[2]["via"]["line"], 2);
    assert_eq!(rows[2]["reason"], "backreference");
    assert_eq!(rows[2]["matches"], serde_json::json!([]));
    assert_eq!(fixture("myst", &["--check"]), "");
}

#[test]
fn command_names_regex_and_line_mode() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("a.md"),
        "build\nAbc.def\nabcXdef\nAndroid Android\nAndroids\nlast\n",
    )
    .unwrap();
    for (args, expected) in [
        (vec!["build", "-l"], "a.md\n"),
        (vec!["-i", "-w", "android", "-c"], "a.md:1\n"),
        (vec!["-S", "android", "-c"], "a.md:2\n"),
        (vec!["-i", "-s", "-F", "Abc.def", "-c"], "a.md:1\n"),
        (vec!["-e", "Abc", "-e", "last", "-m1", "-c"], "a.md:1\n"),
        (
            vec!["-nC1", "Abc", "a.md"],
            "1-build\n2:Abc.def\n3-abcXdef\n",
        ),
        (vec!["-nB1", "-A0", "Abc"], "a.md-1-build\na.md:2:Abc.def\n"),
        (vec!["-C0", "Abc"], "a.md:Abc.def\n"),
    ] {
        assert_eq!(run(root, &args, 0), (expected.into(), String::new()));
    }
    for args in [&["unmatched"][..], &["-m0", "build"], &["-is", "android"]] {
        assert_eq!(run(root, args, 1), (String::new(), String::new()));
    }
    for args in [
        &["("][..],
        &["--build", "--check"],
        &["--scope", "bad", "test"],
        &[],
        &["test", "missing.md"],
    ] {
        let (out, err) = run(root, args, 2);
        assert!(out.is_empty() && !err.is_empty());
    }
    assert!(run(root, &["-V"], 0).0.starts_with("glos "));
    assert!(run(root, &["-h"], 0).0.contains("--backrefs"));
}

#[test]
fn discovery_and_filters() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("sub")).unwrap();
    for name in [
        "b.md",
        "a.md",
        "sub/a.md",
        ".hidden.md",
        "ignored.md",
        "bad.txt",
    ] {
        fs::write(root.join(name), "find me").unwrap();
    }
    fs::write(root.join(".gitignore"), "ignored.md\n").unwrap();
    assert_eq!(run(root, &["--files"], 0).0, "a.md\nb.md\nsub/a.md\n");
    assert_eq!(
        run(root, &["find", "-l", "-g", "*.md", "-g", "!b.md"], 0).0,
        "a.md\nsub/a.md\n"
    );
    assert_eq!(
        run(root, &["find", "b.md", "ignored.md", "-l"], 0).0,
        "b.md\nignored.md\n"
    );
    fs::write(root.join(".glos_cache/extra.md"), "never index").unwrap();
    assert_eq!(
        run(root, &["--hidden", "--no-ignore", "--files"], 0).0,
        ".hidden.md\na.md\nb.md\nignored.md\nsub/a.md\n"
    );
    assert_eq!(
        run(root, &["find", ".", "sub", "-l"], 0).0,
        "a.md\nb.md\nsub/a.md\n"
    );
}

#[test]
fn resolution_states_and_one_hop() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/a.md"),"# Start\n\nprobe [self](#start) [remote](../b.md#b) {doc}`Title <../b>`\n\n{py:func}`skip` [other](https://example.org) [escape](../../outside.md)").unwrap();
    fs::write(
        root.join("b.md"),
        "(b)=\n# B\n\nsecond [cycle](sub/a.md) {ref}`third`",
    )
    .unwrap();
    fs::write(root.join("c.md"), "(third)=\n# Third\n\nsecret").unwrap();
    run(root, &["--check"], 0);
    let out = run(root, &["probe", "--refs"], 0).0;
    assert!(out.contains("second") && !out.contains("secret"));
    fs::write(root.join("bad.md"),"(third)=\n# Duplicate\n\n[broken](#absent) [missing](missing.md) [bad](b.md#absent)\n\nUnresolved {ref}`none`.").unwrap();
    let (out, err) = run(root, &["--check"], 1);
    assert!(out.is_empty());
    for item in [
        "ambiguous reference 'third'",
        "duplicate target 'third'",
        "'#absent'",
        "'missing.md'",
        "'b.md#absent'",
        "'none'",
    ] {
        assert!(err.contains(item), "{err}");
    }
    assert!(run(root, &["probe", "--refs"], 0).1.is_empty());
}

#[test]
fn cache_across_processes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let cache = root.join(".glos_cache");
    let manifest = cache.join("manifest");
    let b = root.join("b.md");
    let source = "(permissions)=\n# Access\n\nStorage";
    fs::write(&b, source).unwrap();
    for file in ["a.md", "c.md"] {
        fs::write(root.join(file), "# Start\n\nSee {ref}`permissions`.").unwrap();
    }
    let cold = run(root, &["Storage", "--backrefs", "--no-cache", "--json"], 0).0;
    assert!(!cache.exists());
    let args = ["Storage", "--backrefs", "--json", "--stats"];
    let stats = |parsed, reused| {
        let (out, err) = run(root, &args, 0);
        assert!(
            err.contains(&format!("Parsed {parsed}  Reused {reused}")),
            "{err}"
        );
        out
    };
    assert_eq!(stats(3, 0), cold);
    let before = manifest.metadata().unwrap().modified().unwrap();
    assert_eq!(stats(0, 3), cold);
    assert_eq!(before, manifest.metadata().unwrap().modified().unwrap());
    fs::write(&b, source.replace("permissions", "replacement")).unwrap();
    assert_eq!(records(&stats(1, 2)).len(), 1);
    assert_eq!(
        run(root, &["--check"], 1).1,
        "a.md:3: unresolved reference 'permissions'\nc.md:3: unresolved reference 'permissions'\n"
    );
    fs::write(&b, source).unwrap();
    assert_eq!(stats(1, 2), cold);
    run(root, &["--check"], 0);
    let (_, err) = run(root, &["--build", "--flavor", "commonmark", "--stats"], 0);
    assert!(err.contains("Parsed 3  Reused 0"));
    assert_eq!(stats(3, 0), cold);
    fs::write(&manifest, b"damaged").unwrap();
    assert_eq!(
        run(root, &["Storage", "--backrefs", "--no-cache", "--json"], 0).0,
        cold
    );
    assert_eq!(fs::read(&manifest).unwrap(), b"damaged");
    assert_eq!(stats(3, 0), cold);
    fs::remove_dir_all(&cache).unwrap();
    assert_eq!(stats(3, 0), cold);
    fs::remove_dir_all(&cache).unwrap();
    fs::write(&cache, "unavailable").unwrap();
    assert_eq!(stats(3, 0), cold);
    assert_eq!(fs::read_to_string(&cache).unwrap(), "unavailable");
}

#[test]
fn concurrent_writers_and_invalid_utf8() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"), "# Hello\n\nworld").unwrap();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| run(root, &["--build"], 0));
        }
    });
    assert!(
        run(root, &["--build", "--stats"], 0)
            .1
            .contains("Parsed 0  Reused 1")
    );
    fs::write(root.join("bad.md"), [255, 255]).unwrap();
    let (out, err) = run(root, &["world"], 2);
    assert!(out.contains("world") && err.contains("bad.md"));
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_traversed() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "secret").unwrap();
    fs::write(root.join("a.md"), "[link](../secret.md)").unwrap();
    symlink(outside.path(), root.join(".glos_cache")).unwrap();
    symlink(outside.path(), root.join("sub")).unwrap();
    symlink(outside.path().join("secret.md"), root.join("b.md")).unwrap();
    run(root, &["--check", "--hidden", "--no-ignore"], 0);
    assert_eq!(run(root, &["--files"], 0).0, "a.md\n");
    assert!(!outside.path().join("manifest").exists());
    run(root, &["secret", "b.md"], 2);
}

#[test]
fn partial_label_utf8_and_list_boundaries() {
    let out = fixture("myst", &["permissions", "security.md"]);
    assert!(out.contains("(special-permissions)=\n# Special permissions"));
    assert_eq!(fixture("commonmark", &["", "-c"]), "unicode.md:5\n");
    let tmp = tempdir().unwrap();
    fs::write(
        tmp.path().join("list.md"),
        "# Start\n\n- before\n- match **this**\n  continued\n- after\n\n(next)=\n# Next\n",
    )
    .unwrap();
    let out = run(tmp.path(), &["match"], 0).0;
    assert_eq!(
        out,
        "## Start\n\nlist.md:4\n\n- match **this**\n  continued\n\n"
    );
    assert!(
        !run(tmp.path(), &["match", "--scope", "section"], 0)
            .0
            .contains("(next)=")
    );
}

#[test]
fn table_target_and_row_hit_have_distinct_scopes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("source.md"), "Read the {ref}`matrix`.").unwrap();
    fs::write(
        root.join("target.md"),
        "(matrix)=\n| Key | Value |\n|-----|-------|\n| red | 3 |\n| blue | 4 |\n",
    )
    .unwrap();
    let out = run(root, &["Read", "--refs", "-g", "source.md"], 0).0;
    assert!(out.contains("| red | 3 |\n| blue | 4 |"));
    let back = run(root, &["red", "--backrefs"], 0).0;
    assert!(back.contains("Read the") && !back.contains("blue"));
}

#[test]
fn a_valid_checksum_does_not_authorize_invalid_ranges() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"), "Café").unwrap();
    fs::write(root.join("b.md"), "Other").unwrap();
    run(root, &["--build"], 0);
    let path = root.join(".glos_cache/manifest");
    let bytes = fs::read(&path).unwrap();
    let mut manifest: Value = serde_json::from_slice(&bytes[65..]).unwrap();
    manifest["files"]["a.md"]["facts"]["blocks"][0]["span"]["end"] = 4.into();
    let data = serde_json::to_string(&manifest).unwrap();
    fs::write(&path, format!("{}\n{data}", blake3::hash(data.as_bytes()))).unwrap();
    let (out, err) = run(root, &["Café", "--stats"], 0);
    assert!(
        out.contains("Café") && err.contains("Parsed 1  Reused 1"),
        "{err}"
    );
}

#[test]
fn outline_uses_heading_parents_and_source_order() {
    let out = fixture("myst", &["--outline", "-n", "mobile.md", "guide.md"]);
    assert_eq!(
        out,
        "guide.md
  Guía práctica (L1)
    Conexión (L3)
    Conexión (L19)
mobile.md
  Installation (L1)
    Mobile devices (L3)
      Requirements (L5)
      Uninstallation (L16)
"
    );
    let headings = records(&fixture("myst", &["--outline", "-g", "guide.md", "--json"]));
    assert_eq!(headings.len(), 3);
    assert_eq!(
        headings[2],
        serde_json::json!({
            "type":"heading","path":"guide.md","line":19,"level":3,"title":"Conexión",
            "anchor":"conexión-1","breadcrumbs":["Guía práctica","Conexión"]
        })
    );
    assert_eq!(
        fixture("commonmark", &["--outline"]),
        "unicode.md\n  Title\n"
    );
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("a.md"),
        "# [**Start** here](https://example.org)\n\n```\n## Hidden\n```\n",
    )
    .unwrap();
    let out = run(root.path(), &["--outline"], 0).0;
    assert_eq!(out, "a.md\n  Start here\n");
    run(root.path(), &["--inspect", "a.md#start-here"], 0);
}

#[test]
fn navigation_reads_exact_lines_fragments_and_documents() {
    let section = fixture("myst", &["--read", "mobile.md#mobile-devices"]);
    let source = include_str!("../fixtures/myst/mobile.md");
    assert_eq!(
        section,
        format!(
            "mobile.md:3-18\n\n{}",
            &source[source.find("## Mobile").unwrap()..]
        )
    );
    assert_eq!(
        fixture("myst", &["--read", "mobile.md:11"]),
        "mobile.md:11\n\n| Android  | 12      | 4 GB   |\n"
    );
    let read = records(&fixture(
        "commonmark",
        &["--read", "unicode.md:4-5", "--json"],
    ));
    assert_eq!(
        read[0],
        serde_json::json!({
            "type":"read","path":"unicode.md","line":4,"end_line":5,
            "start_byte":16,"end_byte":41,"kind":"lines","breadcrumbs":["Title"],
            "markdown":"Café **caliente**\r\ny té"
        })
    );
    assert_eq!(
        fixture("commonmark", &["--read", "unicode.md:4"]),
        "unicode.md:4\n\nCafé **caliente**\r\n"
    );
    let full = records(&fixture("myst", &["--read", "mobile.md", "--json"]));
    assert_eq!(full[0]["markdown"], source);
    assert_eq!(full[0]["kind"], "document");
    assert_eq!(
        fixture("myst", &["--inspect", "mobile.md#requirements"]),
        "mobile.md:5-15  section  (bytes 35..265)\nInstallation › Mobile devices › Requirements\n#requirements\nLinks 1  Backlinks 1\n"
    );
    let meta = records(&fixture(
        "myst",
        &["--inspect", "security.md#special-permissions", "--json"],
    ));
    assert_eq!(
        meta[0]["anchors"],
        serde_json::json!(["special-permissions"])
    );
    assert_eq!(meta[0]["backlinks"], 2);
    assert_eq!(meta[0]["line"], 2);
    let second = fixture("myst", &["--read", "guide.md#conexión-1"]);
    assert!(second.contains("[Anterior]") && !second.contains("Administrador"));
}

#[test]
fn links_preserve_origins_and_backlinks_follow_aliases() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"),"# From\n\n[whole](b.md)\n\n{ref}`label` and [heading](b.md#topic).\n\n[missing](b.md#gone) [web](https://example.org) {py:func}`unknown`\n\n[child](b.md#child)").unwrap();
    fs::write(
        root.join("b.md"),
        "(label)=\n# Topic\n\nA paragraph.\n\n## Child",
    )
    .unwrap();
    let links = records(&run(root, &["--links", "a.md#from", "--json"], 0).0);
    assert_eq!(links.len(), 7);
    assert_eq!(
        links[0]["destination"],
        serde_json::json!({"path":"b.md","line":1})
    );
    assert_eq!(
        links[1]["destination"],
        serde_json::json!({"path":"b.md","line":2})
    );
    assert_eq!(links[3]["status"], "missing");
    assert_eq!(links[4]["status"], "external");
    assert_eq!(links[5]["status"], "unsupported");
    let out = "a.md:5  {ref}`label` → b.md:2\na.md:5  [heading](b.md#topic) → b.md:2\n";
    for args in [
        ["--backlinks", "b.md#topic"],
        ["--backlinks", "b.md#label"],
        ["--backlinks", "b.md:1-2"],
        ["--links", "a.md:5"],
    ] {
        assert_eq!(run(root, &args, 0).0, out);
    }
    let incoming = records(&run(root, &["--backlinks", "b.md", "--json"], 0).0);
    assert_eq!(incoming.len(), 4);
    assert_eq!(incoming[3]["line"], 9);
    assert_eq!(incoming[3]["type"], "backlink");
    assert_eq!(run(root, &["--links", "b.md"], 1).0, "");
    assert_eq!(
        fixture("myst", &["--backlinks", "platforms.md:7"]),
        "platforms.md:3  [^android] → platforms.md:7\n"
    );
}

#[test]
fn navigation_reports_invalid_and_ambiguous_locators() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"), "(same)=\n# First\n\n(same)=\n# Second\n").unwrap();
    fs::write(root.join("empty.md"), "").unwrap();
    for loc in [
        "a.md:0",
        "a.md:4-2",
        "a.md:2-6",
        "a.md:3-",
        "a.md:-1",
        "a.md:xyz",
        "a.md#",
        "a.md#absent",
        "missing.md",
        "empty.md:1",
        ".",
    ] {
        let (out, err) = run(root, &["--read", loc], 2);
        assert!(out.is_empty() && !err.is_empty(), "{loc}");
    }
    assert!(
        run(root, &["--inspect", "a.md#same"], 2)
            .1
            .contains("ambiguous fragment")
    );
    for args in [
        &["--read"][..],
        &["--inspect", "a.md", "empty.md"],
        &["--outline", "--links", "a.md"],
        &["--read", "-e", "test"],
        &["--outline", "-C1"],
    ] {
        run(root, args, 2);
    }
    run(root, &["--outline", "empty.md"], 1);
    assert_eq!(
        records(&run(root, &["--read", "empty.md", "--json"], 0).0)[0]["markdown"],
        ""
    );
}

#[test]
fn navigation_refresh_matches_cold_output_across_processes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("from.md"), "# Start\n\nSee {ref}`target`.").unwrap();
    let dest = root.join("to.md");
    let original = "(target)=\n# Topic\n\nStorage";
    fs::write(&dest, original).unwrap();
    let check = |parsed: usize, selector: &str, status: i32| {
        let (out, stats) = run(
            root,
            &["--backlinks", selector, "--json", "--stats"],
            status,
        );
        assert!(
            stats.contains(&format!("Parsed {parsed}  Reused {}", 2 - parsed)),
            "{stats}"
        );
        assert_eq!(
            out,
            run(
                root,
                &["--backlinks", selector, "--json", "--no-cache"],
                status
            )
            .0
        );
        for args in [
            vec!["--outline"],
            vec!["--inspect", selector],
            vec!["--read", selector],
            vec!["--links", "from.md"],
        ] {
            let mut cmd = args;
            cmd.push("--json");
            let warm = run(root, &cmd, 0).0;
            cmd.push("--no-cache");
            assert_eq!(warm, run(root, &cmd, 0).0);
        }
        out
    };
    check(2, "to.md#topic", 0);
    check(0, "to.md#topic", 0);
    fs::write(&dest, format!("Preface\n\n{original}")).unwrap();
    assert_eq!(
        records(&check(1, "to.md#topic", 0))[0]["destination"]["line"],
        4
    );
    fs::write(&dest, original.replace("target", "other")).unwrap();
    check(1, "to.md#topic", 1);
    fs::write(&dest, original).unwrap();
    check(1, "to.md#topic", 0);
}

#[test]
fn locators_preserve_hashes_in_paths_and_colons_in_labels() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("guide#2.md"), "(api:v2)=\n# Version two\n").unwrap();
    for value in ["guide#2.md:2", "guide#2.md#api:v2"] {
        assert_eq!(
            run(root, &["--read", value], 0).0,
            "guide#2.md:2\n\n# Version two\n"
        );
    }
    assert_eq!(
        run(root, &["--read", "guide#2.md"], 0).0,
        "guide#2.md:1-2\n\n(api:v2)=\n# Version two\n"
    );
}

#[test]
fn structural_context_counts_whole_units_within_the_section() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("manual.md"), "# Earlier\n\nOutside\n\n# Start\n\nFirst\ncontinued\n\n```rust\nopaque\n```\n\nNeedle\n\n- list item\n\n| Key |\n| --- |\n| Value |\n\nLast.[^n]\n\n## Next\n\nUnrelated\n\n[^n]: Source").unwrap();
    let out = run(root, &["Needle", "-B1p", "-A2b"], 0).0;
    assert_eq!(
        out,
        "## Start\n\nmanual.md:14\n\nFirst\ncontinued\n\nNeedle\n\n- list item\n\n| Key |\n| --- |\n| Value |\n\n"
    );
    let out = run(root, &["Needle", "-C", "20p", "--json"], 0).0;
    let rows = records(&out);
    assert_eq!(
        rows[0]["markdown"],
        "First\ncontinued\n\nNeedle\n\nLast.[^n]\n\n[^n]: Source"
    );
    assert_eq!(rows[0]["line"], 14);
    let out = run(root, &["Needle|First", "-C1b"], 0).0;
    assert_eq!(out.matches("```rust\nopaque\n```").count(), 1);
    assert!(!out.contains("Outside"));
    assert_eq!(
        run(root, &["Needle", "-C0p"], 0).0,
        run(root, &["Needle"], 0).0
    );
    assert_eq!(run(root, &["Needle", "-C0", "manual.md"], 0).0, "Needle\n");
    assert!(!run(root, &["Start", "-C1b"], 0).0.contains("opaque"));
    run(root, &["Needle", "-A1b", "-B2"], 2);
    run(root, &["Needle", "-C3x"], 2);
    fs::write(
        root.join("label.md"),
        "Earlier.\n\n(start)=\n# Intro\n\nOne.\n\nTwo.\n\nThree.",
    )
    .unwrap();
    assert_eq!(
        run(root, &["start", "label.md", "-C2p"], 0).0,
        "label.md:3\n\n(start)=\n# Intro\n\nOne.\n\nTwo.\n\n"
    );
    let table = fixture("myst", &["Android", "-C1p", "mobile.md"]);
    assert_eq!(table.matches("Devices must").count(), 1);
    assert!(table.contains("|----------|---------|--------|\n| Android"));
    assert!(table.contains("special-permissions") && !table.contains("iOS"));
}

#[test]
fn breadth_first_links_preserve_one_hop_and_terminate_on_cycles() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("nested/pages")).unwrap();
    fs::write(
        root.join("a.md"),
        "# Start\n\nprobe\n\n[Left](b.md#left) {ref}`alias` [Right](c.md)\n\n## Other\n\nUnrelated",
    )
    .unwrap();
    fs::write(root.join("b.md"), "(alias)=\n# Left\n\nLeft branch [exception](nested/pages/d.md)\n\n# Sibling\n\n[skip](e.md)").unwrap();
    fs::write(
        root.join("c.md"),
        "# Right\n\nRight branch [also](nested/pages/d.md)",
    )
    .unwrap();
    fs::write(
        root.join("nested/pages/d.md"),
        "# Exception\n\nRare detail [loop](../../a.md)",
    )
    .unwrap();
    fs::write(root.join("e.md"), "# Sibling only").unwrap();
    let search = |args: &[&str]| run(root, &[&["probe", "a.md"][..], args].concat(), 0).0;
    let direct = search(&["--refs"]);
    assert_eq!(direct, search(&["--refs", "--depth", "1"]));
    assert!(direct.contains("Left branch") && direct.contains("Right branch"));
    assert!(!direct.contains("Rare detail"));
    assert_eq!(search(&["--refs", "--depth", "0"]), search(&[]));
    let two = search(&["--refs", "--depth", "2"]);
    assert_eq!(two.matches("Rare detail").count(), 1);
    assert!(two.contains("Referenced from b.md:4"));
    assert!(!two.contains("Sibling"));
    assert_eq!(two, search(&["--refs", "--depth", "1000000"]));
    assert_eq!(
        direct,
        search(&["--refs", "--depth", "3", "--max-visits", "2"])
    );
    let one = search(&["--refs", "--backrefs", "--max-visits", "1"]);
    assert!(
        one.contains("Left branch")
            && !one.contains("Right branch")
            && !one.contains("Rare detail")
    );
    let callers = search(&["--backrefs", "--depth", "2"]);
    assert!(
        callers.contains("Rare detail")
            && callers.contains("Left branch")
            && callers.contains("Right branch")
    );
    assert!(!callers.contains("Sibling"));
    let both = search(&["--backrefs", "--refs", "--depth", "999"]);
    assert_eq!(both.matches("Rare detail").count(), 1);
    assert_eq!(both.matches("probe").count(), 1);
    assert_eq!(search(&["--backrefs", "--max-visits", "0"]), search(&[]));
    run(root, &["probe", "--depth", "2"], 2);
    run(root, &["probe", "--max-visits", "1"], 2);
}

#[test]
fn later_hops_follow_current_links_after_an_edit() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"), "probe [next](b.md)").unwrap();
    fs::write(root.join("b.md"), "See {ref}`missing`").unwrap();
    fs::write(root.join("c.md"), "(last)=\n# End\n\nFinal detail").unwrap();
    let args = ["probe", "--refs", "--depth", "2", "--json", "--stats"];
    assert!(!run(root, &args, 0).0.contains("Final detail"));
    fs::write(root.join("b.md"), "See {ref}`last`").unwrap();
    let (out, stats) = run(root, &args, 0);
    assert!(stats.contains("Parsed 1  Reused 2"));
    assert!(run(root, &args, 0).1.contains("Parsed 0  Reused 3"));
    assert_eq!(out, run(root, &[&args[..], &["--no-cache"]].concat(), 0).0);
    let rows = records(&out);
    assert_eq!(rows[2]["via"]["path"], "b.md");
    assert!(
        rows[2]["markdown"]
            .as_str()
            .unwrap()
            .contains("Final detail")
    );
}

#[test]
fn kinds_filter_occurrences_and_keep_their_dependencies() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("a.md"), "# shared title\n\nshared prose.[^n]\n\n| Name |\n| --- |\n| shared cell |\n| skip |\n\n```rust\nshared code\n```\n\n:::{warning}\nshared warning\n:::\n\n:::{note}\nshared note\n:::\n\n[^n]: shared footnote\n").unwrap();
    let search = |kind| {
        let rows = records(&run(root, &["shared", "--kind", kind, "--json"], 0).0);
        assert_eq!(rows.len(), 1, "{kind}");
        assert_eq!(rows[0]["matches"].as_array().unwrap().len(), 1, "{kind}");
        rows[0]["markdown"].as_str().unwrap().to_owned()
    };
    assert!(search("heading").starts_with("# shared title\n\nshared prose."));
    assert_eq!(
        search("paragraph"),
        "shared prose.[^n]\n\n[^n]: shared footnote"
    );
    assert_eq!(
        search("footnote"),
        "[^n]: shared footnote\n\nshared prose.[^n]"
    );
    assert_eq!(search("table"), "| Name |\n| --- |\n| shared cell |");
    assert_eq!(search("code"), "```rust\nshared code\n```");
    assert_eq!(search("warning"), ":::{warning}\nshared warning\n:::");
    assert_eq!(
        run(
            root,
            &["shared", "--kind", "heading", "--kind", "code", "-c"],
            0
        )
        .0,
        "a.md:2\n"
    );
    run(root, &["warning", "--kind", "paragraph"], 1);
    run(root, &["shared", "--kind", "unknown"], 2);
    run(root, &["--outline", "--kind", "code"], 2);
    let out = fixture(
        "myst",
        &[
            "Android",
            "mobile.md",
            "--kind",
            "table",
            "--refs",
            "--depth",
            "2",
            "-B1p",
        ],
    );
    assert!(out.contains("Devices must") && out.contains("Storage access"));
    assert!(!out.contains("iOS"));
}

#[test]
fn filtered_line_context_and_limits_use_only_accepted_hits() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("a.md"),
        "# term\r\n\r\nterm term\r\nterm again\r\n\r\n## term\r\n\r\nterm last",
    )
    .unwrap();
    fs::write(root.join("b.md"), "# term").unwrap();
    let args = ["term", "--kind", "paragraph"];
    let search = |extra: &[&str]| run(root, &[&args[..], extra].concat(), 0);
    assert_eq!(search(&["-c"]).0, "a.md:3\n");
    assert_eq!(search(&["-l"]).0, "a.md\n");
    let (out, stats) = search(&["-m1", "-nC2", "a.md", "--stats"]);
    assert_eq!(
        out,
        "1-# term\r\n2-\r\n3:term term\r\n4-term again\r\n5-\r\n"
    );
    assert!(stats.contains("Matches 2"));
    let lines = records(&search(&["-C2", "--json"]).0);
    assert_eq!(lines.len(), 8);
    for (i, l) in lines.iter().enumerate() {
        assert_eq!(l["line"], i + 1);
        assert_eq!(
            l["type"],
            if matches!(i + 1, 3 | 4 | 8) {
                "match"
            } else {
                "context_line"
            }
        );
    }
    assert_eq!(
        search(&["-m1", "--json"]).0,
        search(&["-m1", "--json", "--no-cache"]).0
    );
}

#[test]
fn warning_and_code_filters_follow_parser_profiles() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("a.md");
    fs::write(
        &path,
        "```{warning}\nCafé\n```\n\n```{code-block} rust\nCafé\n```",
    )
    .unwrap();
    assert!(
        run(root, &["Café", "--kind", "warning"], 0)
            .0
            .contains("{warning}")
    );
    assert!(
        run(root, &["Café", "--kind", "code"], 0)
            .0
            .contains("{code-block}")
    );
    fs::write(&path, "> [!WARNING]\n> Café\n\n> [!NOTE]\n> skip").unwrap();
    let args = ["Café", "--kind", "warning", "--flavor", "gfm", "--stats"];
    let (out, stats) = run(root, &args, 0);
    assert!(out.contains("> [!WARNING]\n> Café") && !out.contains("skip"));
    assert!(stats.contains("Parsed 1  Reused 0"));
    assert!(run(root, &args, 0).1.contains("Parsed 0  Reused 1"));
    run(
        root,
        &["Café", "--kind", "warning", "--flavor", "commonmark"],
        1,
    );
}

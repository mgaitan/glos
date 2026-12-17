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

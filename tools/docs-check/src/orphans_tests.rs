use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// A throwaway crate folder under the temp dir, removed first and on drop.
struct TempTree(PathBuf);

impl TempTree {
    fn new(case: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("docs-check-orphans-{}-{case}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let tree = TempTree(dir);
        tree.file(
            "Cargo.toml",
            "[package]\nname = \"t\"\nversion = \"0.0.0\"\n",
        );
        tree
    }

    fn file(&self, rel: &str, text: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn report(&self) -> Report {
        check_crate(&self.0).unwrap()
    }

    fn reached(&self, report: &Report, rel: &str) -> bool {
        let want = normalize(&self.0.join(rel));
        report.reached.contains(&want)
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_unreached_file_is_reported() {
    let t = TempTree::new("unreached");
    t.file("src/lib.rs", "mod a;\n");
    t.file("src/a.rs", "");
    t.file("src/b.rs", "");
    t.file("src/deep/c.rs", "");
    let report = t.report();
    assert_eq!(report.orphans, ["src/b.rs", "src/deep/c.rs"]);
    assert!(t.reached(&report, "src/a.rs"));
}

#[test]
fn every_mod_form_reaches_its_file() {
    let t = TempTree::new("forms");
    t.file(
        "src/lib.rs",
        "#[cfg(test)]\nmod t;\npub(crate) mod v;\npub(in crate) mod w;\n\
         #[cfg(all(\n    test,\n    unix))]\nmod u;\nmod x;\npub mod d;\nmod f;\n\
         mod inline {\n    mod h;\n}\nmod r#type;\n",
    );
    for leaf in [
        "t", "v", "w", "u", "x_tests", "type", "f/g", "inline/h", "d/e", "m",
    ] {
        t.file(&format!("src/{leaf}.rs"), "");
    }
    t.file(
        "src/x.rs",
        "#[cfg(test)] #[path = \"x_tests.rs\"] mod tests;\n",
    );
    t.file("src/d/mod.rs", "mod e;\n");
    t.file("src/f.rs", "mod g;\n");
    t.file("src/main.rs", "mod m;\n");
    t.file("src/bin/tool.rs", "mod helper;\n");
    t.file("src/bin/helper.rs", "");
    t.file("src/bin/multi/main.rs", "mod part;\n");
    t.file("src/bin/multi/part.rs", "");
    let report = t.report();
    assert!(report.orphans.is_empty(), "orphans: {:?}", report.orphans);
    for rel in [
        "src/x_tests.rs",
        "src/d/e.rs",
        "src/f/g.rs",
        "src/inline/h.rs",
        "src/type.rs",
    ] {
        assert!(t.reached(&report, rel), "{rel} not reached");
    }
    assert_eq!(report.reached.len(), 19);
}

#[test]
fn comments_strings_and_chars_do_not_reach() {
    let t = TempTree::new("lexer");
    t.file(
        "src/lib.rs",
        "// mod a;\n/* mod b; /* nested */ mod c; */\nconst S: &str = \"mod d;\";\n\
         const R: &str = r#\"mod e;\"#;\nconst Q: char = '\"';\nfn f<'a>(x: &'a str) {}\nmod real;\n",
    );
    for leaf in ["a", "b", "c", "d", "e", "real"] {
        t.file(&format!("src/{leaf}.rs"), "");
    }
    let report = t.report();
    assert_eq!(
        report.orphans,
        ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs", "src/e.rs"]
    );
    assert!(t.reached(&report, "src/real.rs"));
}

#[test]
fn the_workspace_has_no_orphan_modules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let crates = crate_dirs(&root);
    assert!(crates.len() >= 6, "crates: {crates:?}");
    let (mut reached, mut orphans) = (Vec::new(), Vec::new());
    for dir in &crates {
        let report = check_crate(dir).unwrap();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        orphans.extend(report.orphans.iter().map(|o| format!("{name}/{o}")));
        reached.extend(report.reached);
    }
    assert!(
        orphans.is_empty(),
        "files under src not reached by any `mod`: {orphans:?}"
    );
    assert!(reached.len() >= 100, "only {} files reached", reached.len());
    let me = normalize(&root.join("tools/docs-check/src/orphans_tests.rs"));
    assert!(reached.contains(&me), "orphans_tests.rs not reached");
}

use std::{
    fs,
    path::{Path, PathBuf},
};

use engine_asset::PackageRules;

#[test]
fn recursive_selection_skips_metadata_and_excluded_subtrees() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("assets");
    fs::create_dir_all(root.join("draft")).unwrap();
    for name in ["draft/test.txt", "draft-notes.txt", "draft-notes.txt.meta"] {
        fs::write(root.join(name), "content").unwrap();
    }
    let manifest = temp.path().join("package.ron");
    fs::write(
        &manifest,
        r#"(include:[".", "draft-notes.txt"], exclude:["./draft"])"#,
    )
    .unwrap();
    let rules = PackageRules::load(&manifest).unwrap();
    assert_eq!(
        rules.extra_files(&root).unwrap(),
        [PathBuf::from("draft-notes.txt")].into()
    );
    assert!(rules.excludes(Path::new("draft/nested/data")));
}

#[test]
fn invalid_paths_and_unavailable_inclusions_identify_the_problem() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("package.ron");
    fs::write(&file, r#"(include:["../outside"])"#).unwrap();
    assert!(PackageRules::load(&file).is_err());
    fs::write(&file, r#"(include:["missing.txt"])"#).unwrap();
    let rules = PackageRules::load(&file).unwrap();
    assert!(
        rules
            .extra_files(temp.path())
            .unwrap_err()
            .to_string()
            .contains("missing.txt")
    );
}

#[test]
fn a_loose_file_has_one_disposition_and_exclusion_wins() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("package.ron");
    fs::write(
        &file,
        r#"(include:["a","b"],loose:{"a":"cfg/rules","b":"b"},exclude:["b"])"#,
    )
    .unwrap();
    let rules = PackageRules::load(&file).unwrap();
    assert!(rules.extra_files(root.path()).unwrap().is_empty());
    assert_eq!(
        rules.loose_files().collect::<Vec<_>>(),
        [(Path::new("a"), Path::new("cfg/rules"))]
    );
    for bad in ["../outside", "C:/outside", "config/NUL", "game.pak:stream"] {
        assert!(engine_asset::relative_file(Path::new(bad)).is_err());
    }
}

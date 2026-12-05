//! User theme discovery through the public Core API.

use natidb_core::{AppPaths, Core};
use std::fs;

fn core_with_themes(files: &[(&str, &str)]) -> (tempfile::TempDir, Core) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::new(tmp.path().join("cfg"), tmp.path().join("data"));
    paths.ensure().unwrap();
    for (name, body) in files {
        fs::write(paths.themes_dir.join(name), body).unwrap();
    }
    (tmp, Core::new(paths))
}

const GOOD: &str = r##"{"id":"my-dark","name":"My Dark","kind":"dark",
  "colors":{"bg":"#101010","--fg":"rgb(240, 240, 240)","accent":"hsl(210 80% 60%)","bg-hover":"#2228"}}"##;

#[tokio::test]
async fn lists_valid_themes_and_normalizes_keys() {
    let (_tmp, core) = core_with_themes(&[("a.json", GOOD)]);
    let themes = core.list_user_themes().await.unwrap();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0].id, "my-dark");
    assert_eq!(themes[0].name, "My Dark");
    assert_eq!(themes[0].kind, "dark");
    assert_eq!(themes[0].colors.get("--bg").unwrap(), "#101010");
    assert_eq!(themes[0].colors.get("--fg").unwrap(), "rgb(240, 240, 240)");
    assert!(themes[0].colors.contains_key("--bg-hover"));
    assert_eq!(themes[0].colors.len(), 4);
}

#[tokio::test]
async fn missing_themes_dir_yields_empty_list() {
    let tmp = tempfile::tempdir().unwrap();
    let core = Core::new(AppPaths::new(tmp.path().join("c"), tmp.path().join("d")));
    assert!(core.list_user_themes().await.unwrap().is_empty());
}

#[tokio::test]
async fn skips_invalid_files_and_keeps_the_rest() {
    let (_tmp, core) = core_with_themes(&[
        ("good.json", GOOD),
        ("broken.json", "{ not json"),
        ("notes.txt", GOOD),
        (
            "bad-kind.json",
            r##"{"id":"x","name":"X","kind":"sepia","colors":{"bg":"#000"}}"##,
        ),
        (
            "bad-id.json",
            r##"{"id":"../evil","name":"X","kind":"dark","colors":{"bg":"#000"}}"##,
        ),
        (
            "empty-name.json",
            r##"{"id":"y","name":"  ","kind":"dark","colors":{"bg":"#000"}}"##,
        ),
        (
            "unknown-key.json",
            r##"{"id":"z","name":"Z","kind":"dark","colors":{"font-size":"#000"}}"##,
        ),
        (
            "bad-value.json",
            r##"{"id":"w","name":"W","kind":"dark","colors":{"bg":"url(http://x)"}}"##,
        ),
        (
            "injection.json",
            r##"{"id":"v","name":"V","kind":"dark","colors":{"bg":"#000; background: red"}}"##,
        ),
    ]);
    let themes = core.list_user_themes().await.unwrap();
    let ids: Vec<_> = themes.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["my-dark"]);
}

#[tokio::test]
async fn duplicate_ids_keep_the_first_file_by_name() {
    let (_tmp, core) = core_with_themes(&[
        ("b.json", &GOOD.replace("My Dark", "Second")),
        ("a.json", GOOD),
    ]);
    let themes = core.list_user_themes().await.unwrap();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0].name, "My Dark");
}

#[tokio::test]
async fn themes_dir_reports_the_configured_folder() {
    let (tmp, core) = core_with_themes(&[]);
    assert_eq!(
        core.themes_dir(),
        tmp.path().join("cfg").join("themes").to_string_lossy()
    );
}

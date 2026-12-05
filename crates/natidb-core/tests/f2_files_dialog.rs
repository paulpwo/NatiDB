//! JD-W3: file access only for dialog-picked paths; export handles instead of export_text.

use natidb_core::{AppPaths, Core};
use std::path::Path;

fn core() -> (tempfile::TempDir, Core) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::new(tmp.path().join("cfg"), tmp.path().join("data"));
    paths.ensure().unwrap();
    (tmp, Core::new(paths))
}

fn s(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

#[tokio::test]
async fn export_handle_streams_chunks_and_finishes() {
    let (t, core) = core();
    let target = t.path().join("out.csv");
    let h = core.export_begin_at(&s(&target)).await.unwrap();
    // The handle reports the symlink-resolved path (macOS /var -> /private/var).
    assert_eq!(h.path, s(&t.path().canonicalize().unwrap().join("out.csv")));
    core.export_append(&h.id, "a,b\n").await.unwrap();
    core.export_append(&h.id, "1,2\n").await.unwrap();
    core.export_finish(&h.id).await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "a,b\n1,2\n");
    // A finished handle is gone.
    assert_eq!(
        core.export_append(&h.id, "x").await.unwrap_err().code(),
        "not_found"
    );
    assert_eq!(
        core.export_finish(&h.id).await.unwrap_err().code(),
        "not_found"
    );
}

#[tokio::test]
async fn export_abort_deletes_the_partial_file() {
    let (t, core) = core();
    let target = t.path().join("partial.json");
    let h = core.export_begin_at(&s(&target)).await.unwrap();
    core.export_append(&h.id, "[1,").await.unwrap();
    assert!(target.exists());
    core.export_abort(&h.id).await.unwrap();
    assert!(!target.exists());
    assert_eq!(
        core.export_abort(&h.id).await.unwrap_err().code(),
        "not_found"
    );
}

#[tokio::test]
async fn unknown_export_ids_are_errors_and_bad_paths_refused() {
    let (_t, core) = core();
    assert_eq!(
        core.export_append("nope", "x").await.unwrap_err().code(),
        "not_found"
    );
    assert_eq!(
        core.export_finish("nope").await.unwrap_err().code(),
        "not_found"
    );
    assert_eq!(
        core.export_abort("nope").await.unwrap_err().code(),
        "not_found"
    );
    assert_eq!(
        core.export_begin_at("rel.csv").await.unwrap_err().code(),
        "invalid"
    );
    assert_eq!(
        core.export_begin_at("/tmp/../etc/x.csv")
            .await
            .unwrap_err()
            .code(),
        "invalid"
    );
}

#[tokio::test]
async fn only_picked_scripts_become_readable_and_traversal_is_refused() {
    let (t, core) = core();
    let outside = t.path().join("outside.sql");
    std::fs::write(&outside, "select 1;").unwrap();
    let other = t.path().join("other.sql");
    std::fs::write(&other, "select 2;").unwrap();
    // Not picked yet: refused, even though it is an absolute path.
    assert_eq!(
        core.read_script(&s(&outside)).await.unwrap_err().code(),
        "invalid"
    );
    let picked = core.register_picked_script(&s(&outside)).await.unwrap();
    assert_eq!(core.read_script(&picked.path).await.unwrap(), "select 1;");
    // Only that path: siblings and traversal through the picked file's dir stay refused.
    assert_eq!(
        core.read_script(&s(&other)).await.unwrap_err().code(),
        "invalid"
    );
    let sneaky = format!("{}/../other.sql", t.path().display());
    assert_eq!(
        core.read_script(&sneaky).await.unwrap_err().code(),
        "invalid"
    );
}

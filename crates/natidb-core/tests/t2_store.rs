//! Connection store and the Core-level connection commands (S1, S5 color storage).

mod common;

use std::sync::Arc;

use natidb_core::model::{Engine, SecretsInput};
use natidb_core::store::ConnectionStore;
use natidb_core::{AppPaths, CoreError};

use common::{mysql_config, test_core};

fn store_in(root: &std::path::Path) -> ConnectionStore {
    ConnectionStore::new(&AppPaths::new(root.join("config"), root.join("data")))
}

#[test]
fn missing_file_lists_empty() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(store_in(tmp.path()).list().unwrap().is_empty());
}

#[test]
fn save_assigns_uuid_v4_and_rfc3339_timestamps() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    let saved = store.save(mysql_config("prod")).unwrap();
    let id = uuid::Uuid::parse_str(&saved.id).unwrap();
    assert_eq!(id.get_version_num(), 4);
    chrono::DateTime::parse_from_rfc3339(&saved.created_at).unwrap();
    chrono::DateTime::parse_from_rfc3339(&saved.updated_at).unwrap();
    assert_eq!(saved.created_at, saved.updated_at);
    assert_eq!(saved.color.as_deref(), Some("#ff0000"));
    assert_eq!(store.list().unwrap(), vec![saved.clone()]);
    assert_eq!(store.get(&saved.id).unwrap(), saved);
}

#[test]
fn update_keeps_created_at_and_position() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    let a = store.save(mysql_config("a")).unwrap();
    let b = store.save(mysql_config("b")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(15));
    let mut edited = a.clone();
    edited.name = "a2".into();
    edited.created_at = "1999-01-01T00:00:00Z".into(); // client cannot rewrite it
    let updated = store.save(edited).unwrap();
    assert_eq!(updated.id, a.id);
    assert_eq!(updated.created_at, a.created_at);
    assert!(updated.updated_at > a.updated_at);
    let all = store.list().unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].name, "a2");
    assert_eq!(all[1].id, b.id);
}

#[test]
fn write_is_atomic_and_private() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    store.save(mysql_config("a")).unwrap();
    store.save(mysql_config("b")).unwrap();
    let dir = store.file.parent().unwrap();
    let names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["connections.json".to_string()],
        "no tmp leftovers"
    );
    serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&store.file).unwrap())
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&store.file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn validation_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    let bad = |f: &dyn Fn(&mut natidb_core::model::ConnectionConfig)| {
        let mut c = mysql_config("ok");
        f(&mut c);
        let err = store.save(c).unwrap_err();
        assert!(matches!(err, CoreError::Invalid(_)), "{err:?}");
        err.to_string()
    };
    assert!(bad(&|c| c.name = "   ".into()).contains("name"));
    assert!(bad(&|c| c.color = Some("red".into())).contains("color"));
    assert!(bad(&|c| c.color = Some("#fff".into())).contains("color"));
    assert!(bad(&|c| c.color = Some("#12345g".into())).contains("color"));
    assert!(bad(&|c| c.port = 0).contains("port"));
    assert!(bad(&|c| {
        c.engine = Engine::Sqlite;
        c.sqlite_path = None;
    })
    .contains("sqlite"));
    assert!(bad(&|c| {
        c.engine = Engine::Sqlite;
        c.sqlite_path = Some(" ".into());
    })
    .contains("sqlite"));
    assert!(
        store.list().unwrap().is_empty(),
        "nothing persisted on error"
    );

    // Valid edge cases: no color, uppercase hex, sqlite needs no port.
    let mut c = mysql_config("no color");
    c.color = None;
    store.save(c).unwrap();
    let mut c = mysql_config("upper");
    c.color = Some("#AABBCC".into());
    store.save(c).unwrap();
    let mut c = mysql_config("lite");
    c.engine = Engine::Sqlite;
    c.port = 0;
    c.host = String::new();
    c.sqlite_path = Some("/tmp/x.db".into());
    store.save(c).unwrap();
}

#[test]
fn delete_and_unknown_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    let a = store.save(mysql_config("a")).unwrap();
    store.delete(&a.id).unwrap();
    assert!(store.list().unwrap().is_empty());
    assert!(matches!(store.delete(&a.id), Err(CoreError::NotFound(_))));
    assert!(matches!(store.get("nope"), Err(CoreError::NotFound(_))));
}

#[test]
fn corrupt_file_is_an_error_not_a_panic() {
    let tmp = tempfile::tempdir().unwrap();
    let store = store_in(tmp.path());
    std::fs::create_dir_all(store.file.parent().unwrap()).unwrap();
    std::fs::write(&store.file, "{ not json").unwrap();
    assert!(matches!(store.list(), Err(CoreError::Json(_))));
}

#[test]
fn concurrent_saves_lose_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(store_in(tmp.path()));
    std::thread::scope(|s| {
        for i in 0..8 {
            let store = store.clone();
            s.spawn(move || store.save(mysql_config(&format!("c{i}"))).unwrap());
        }
    });
    assert_eq!(store.list().unwrap().len(), 8);
}

#[tokio::test]
async fn config_file_never_contains_secrets_and_presence_follows_input() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let saved = core
        .save_connection(
            mysql_config("prod"),
            SecretsInput {
                password: Some("s3cr3t-t2-password".into()),
                ssh_password: Some("s3cr3t-t2-ssh".into()),
                ssh_key_passphrase: None,
            },
        )
        .await
        .unwrap();
    let raw = std::fs::read_to_string(&core.store.file).unwrap();
    assert!(
        !raw.contains("s3cr3t-t2"),
        "secrets leaked into connections.json"
    );
    let p = core.secrets_presence(&saved.id).await.unwrap();
    assert!(p.password && p.ssh_password && !p.ssh_key_passphrase);

    // None keeps, Some("") deletes.
    core.save_connection(saved.clone(), SecretsInput::default())
        .await
        .unwrap();
    let p = core.secrets_presence(&saved.id).await.unwrap();
    assert!(p.password && p.ssh_password);
    core.save_connection(
        saved.clone(),
        SecretsInput {
            password: Some(String::new()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let p = core.secrets_presence(&saved.id).await.unwrap();
    assert!(!p.password && p.ssh_password);
}

#[tokio::test]
async fn invalid_config_stores_no_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let mut c = mysql_config("x");
    c.port = 0;
    let err = core
        .save_connection(
            c,
            SecretsInput {
                password: Some("pw".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, CoreError::Invalid(_)));
    assert!(core.list_connections().await.unwrap().is_empty());
}

#[tokio::test]
async fn delete_connection_removes_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let core = test_core(tmp.path());
    let saved = core
        .save_connection(
            mysql_config("prod"),
            SecretsInput {
                password: Some("pw".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    core.delete_connection(&saved.id).await.unwrap();
    assert!(core.list_connections().await.unwrap().is_empty());
    assert!(!core.secrets_presence(&saved.id).await.unwrap().password);
    assert!(matches!(
        core.delete_connection(&saved.id).await,
        Err(CoreError::NotFound(_))
    ));
}

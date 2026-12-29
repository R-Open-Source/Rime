use super::*;
use rime_protocol::*;
use route::CancellationToken;
use serde_json::json;
use uuid::Uuid;

#[test]
fn manifests_match_client_and_gateway_contract() {
    assert!(reign_package::valid_key(
        include_str!("../publisher.pub").trim()
    ));
    let service: toml::Value = toml::from_str(include_str!("../service.toml")).unwrap();
    let clients: toml::Value = toml::from_str(include_str!("../clients.toml")).unwrap();
    assert_eq!(service["service_id"].as_str(), Some(SERVICE));
    assert_eq!(service["api_major"].as_integer(), Some(API as i64));
    assert_eq!(service["manifest_version"].as_integer(), Some(2));
    assert_eq!(service["database"]["schema_version"].as_integer(), Some(2));
    assert_eq!(service["storage"]["files"].as_bool(), Some(true));
    assert_eq!(service["audit"]["enabled"].as_bool(), Some(true));
    assert_eq!(service["isolation"].as_str(), Some("personal"));
    let ops = service["operations"].as_array().unwrap();
    assert_eq!(ops.len(), OPERATIONS.len());
    for name in OPERATIONS {
        let op = ops
            .iter()
            .find(|op| op["name"].as_str() == Some(name))
            .unwrap();
        assert_eq!(op["scope"].as_str(), scope(name));
        assert_eq!(
            op["codec"].as_str(),
            Some(if binary(name) { "bytes" } else { "json" })
        );
        assert_eq!(op["mode"].as_str(), Some("unary"));
        assert_eq!(op["protection"].as_str(), Some("transport"));
        assert_eq!(
            op["retry"].as_str(),
            Some(if name == "progress.put" {
                "keyed"
            } else if scope(name) == Some("rime:read") {
                "safe"
            } else {
                "never"
            })
        );
    }
    let apps = clients["clients"].as_array().unwrap();
    assert_eq!(apps.len(), CLIENTS.len());
    for id in CLIENTS {
        let client = apps.iter().find(|c| c["id"].as_str() == Some(id)).unwrap();
        assert_eq!(
            client["scopes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap())
                .collect::<Vec<_>>(),
            SCOPES
        );
    }
}

fn bootstrap(root: &std::path::Path, quota: Option<u64>) -> anyhow::Result<Bootstrap> {
    let root = root.canonicalize()?;
    let path = root.join("test.sqlite3");
    if !path.try_exists()? {
        std::fs::File::create_new(&path)?;
    }
    let files = root.join("files");
    std::fs::create_dir_all(&files)?;
    Ok(serde_json::from_value(json!({
        "registration":{"service_id":"rime","instance_id":"local","api_major":1,"release":"0.2.0-preview.1","manifest_sha256":"test"},
        "data_dir":root,"address":"127.0.0.1:1","client_cert":"","client_key":"","server_ca":"",
        "resources":{"data_version":1,"previous":null,"database":{"path":path,"schema_version":2},
            "files":reign_service::FileStore::new(files,quota),"cache":null,"audit_enabled":true,
            "config":{"read_only":false,"max_book_mib":16384}}
    }))?)
}

#[tokio::test]
async fn rejects_untrusted_context_and_unknown_requests() -> anyhow::Result<()> {
    let open = Open::new(
        SERVICE,
        API,
        "catalog.list",
        Mode::Unary,
        Codec::Json,
        Protection::Transport,
        5000,
    );
    assert!(matches!(authorize(&open), Err(Code::Forbidden)));
    let tmp = tempfile::tempdir()?;
    let db = store::Store::open(&bootstrap(tmp.path(), None)?).await?;
    let cancel = CancellationToken::new();
    let ns = digest(b"user");
    assert!(
        db.handle("../outside", "catalog.list", b"0", &cancel)
            .await
            .is_err()
    );
    assert!(db.handle(&ns, "admin", b"0", &cancel).await.is_err());
    assert!(
        db.handle(
            &ns,
            "block.get",
            br#"{"book":"../outside","number":0}"#,
            &cancel
        )
        .await
        .is_err()
    );
    assert!(
        db.handle(
            &ns,
            "catalog.list",
            br#"{"issuer":"spoof","after":0}"#,
            &cancel
        )
        .await
        .is_err()
    );
    cancel.cancel();
    assert!(db.handle(&ns, "catalog.list", b"0", &cancel).await.is_err());
    Ok(())
}

#[tokio::test]
async fn metadata_and_blob_survive_restart_and_remain_partitioned() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let ns = partition("issuer", "alice", "space");
    let other = partition("issuer", "bob", "space");
    let b = bootstrap(tmp.path(), None)?;
    let db = store::Store::open(&b).await?;
    let cancel = CancellationToken::new();
    let bytes = b"chapter";
    let id = digest(bytes);
    let meta = serde_json::to_vec(
        &json!({"title":"Book","format":"txt","id":id,"bytes":bytes.len(),"parts":1}),
    )?;
    db.handle(&ns, "book.begin", &meta, &cancel).await?;
    let block = Block {
        book: id.clone(),
        number: 0,
    };
    let packet = pack(
        &Header {
            block: block.clone(),
            codec: "identity".into(),
            sha256: id.clone(),
        },
        bytes,
    )?;
    let request = serde_json::to_vec(&block)?;
    db.handle(&ns, "block.put", &packet, &cancel).await?;
    assert_eq!(
        db.handle(&ns, "block.get", &request, &cancel).await?,
        packet
    );
    let first: Catalog =
        serde_json::from_slice(&db.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    drop(db);
    let db = store::Store::open(&b).await?;
    let latest: Catalog =
        serde_json::from_slice(&db.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(first.server, latest.server);
    assert!(latest.items[0].ready);
    assert_eq!(
        db.handle(&ns, "block.get", &request, &cancel).await?,
        packet
    );
    assert!(
        db.handle(&other, "block.get", &request, &cancel)
            .await
            .is_err()
    );
    let up: Upload =
        serde_json::from_slice(&db.handle(&other, "book.begin", &meta, &cancel).await?)?;
    assert!(!up.ready);
    assert_eq!(up.offset, 0);
    let mark = json!({"id":Uuid::new_v4().to_string(),"position":{"part":0,"offset":1},"label":"note","deleted":false});
    let mut bad = mark.clone();
    bad["id"] = json!("not-a-uuid");
    let batch = serde_json::to_vec(&json!({"book":id,"value":[mark,bad]}))?;
    assert!(db.handle(&ns, "marks.put", &batch, &cancel).await.is_err());
    let query = serde_json::to_vec(&json!({"book":id,"value":""}))?;
    assert_eq!(db.handle(&ns, "marks.list", &query, &cancel).await?, b"[]");
    Ok(())
}

#[test]
fn only_the_declared_route_capability_may_read() {
    let mut open = Open::new(
        SERVICE,
        API,
        "catalog.list",
        Mode::Unary,
        Codec::Json,
        Protection::Transport,
        5000,
    );
    let mut fields = route::Map::from([
        ("issuer".into(), "https://localhost".into()),
        ("sub".into(), "reader".into()),
        ("space_id".into(), "personal".into()),
        ("app_id".into(), SERVICE.into()),
        ("client_id".into(), CLIENTS[0].into()),
        ("request_id".into(), "r".into()),
        ("grant_id".into(), "g".into()),
        ("session_id".into(), "s".into()),
        ("service_id".into(), SERVICE.into()),
        ("operation".into(), "catalog.list".into()),
        ("api_major".into(), u64::from(API).into()),
        ("generation".into(), 1u64.into()),
        ("connection_epoch".into(), 1u64.into()),
        (
            "scopes".into(),
            route::Value::Array(vec!["rime:read".into()]),
        ),
    ]);
    open.context = Some(fields.clone());
    assert!(authorize(&open).is_ok());
    open.protection = Protection::EndToEnd;
    assert!(matches!(authorize(&open), Err(Code::Forbidden)));
    open.protection = Protection::Transport;
    for (key, value) in [
        ("client_id", "other".into()),
        ("app_id", "other".into()),
        ("operation", "block.get".into()),
        ("space_id", "".into()),
        ("scopes", route::Value::Array(vec!["rime:write".into()])),
        (
            "scopes",
            route::Value::Array(vec!["rime:read".into(), "rime:write".into()]),
        ),
    ] {
        let prior = fields.insert(key.to_string(), value).unwrap();
        open.context = Some(fields.clone());
        assert!(matches!(authorize(&open), Err(Code::Forbidden)));
        fields.insert(key.to_string(), prior);
    }
}

#[tokio::test]
async fn managed_migrations_preserve_library_and_refuse_missing_or_newer_data() -> anyhow::Result<()>
{
    use reign_service::rusqlite::Connection;
    let tmp = tempfile::tempdir()?;
    let mut b = bootstrap(tmp.path(), None)?;
    let file = tmp.path().join("test.sqlite3");
    let old = {
        let mut db = Connection::open(&file)?;
        let tx = db.transaction()?;
        store::library(&tx)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
        db.query_row("SELECT server FROM library", [], |r| r.get::<_, String>(0))?
    };
    let service = store::Store::open(&b).await?;
    let ns = digest(b"only");
    let cancel = CancellationToken::new();
    let before: Catalog =
        serde_json::from_slice(&service.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(before.server, old);
    drop(service);
    b.resources.as_mut().unwrap().previous = Some(reign_service::PreviousData {
        manifest_version: 2,
        data_version: 1,
        schema_version: Some(2),
        restoring: true,
    });
    let service = store::Store::open(&b).await?;
    let after: Catalog =
        serde_json::from_slice(&service.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(after.server, old);
    assert_ne!(after.snapshot, before.snapshot);
    drop(service);
    let db = Connection::open(&file)?;
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))?,
        2
    );
    db.pragma_update(None, "user_version", 3)?;
    drop(db);
    assert!(store::Store::open(&b).await.is_err());
    std::fs::remove_file(&file)?;
    assert!(store::Store::open(&b).await.is_err());
    assert!(!file.exists());
    let mut b = bootstrap(tmp.path(), None)?;
    b.resources.as_mut().unwrap().files = None;
    assert!(store::Store::open(&b).await.is_err());
    Ok(())
}

#[tokio::test]
async fn failed_managed_write_and_invalid_config_cannot_publish_a_book() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = bootstrap(tmp.path(), Some(3))?;
    let ns = digest(b"user");
    let cancel = CancellationToken::new();
    let content = b"original";
    let id = digest(content);
    let mut meta = json!({"id":id,"title":"test","format":"txt","bytes":content.len(),"parts":1});
    let db = store::Store::open(&b).await?;
    db.handle(&ns, "book.begin", &serde_json::to_vec(&meta)?, &cancel)
        .await?;
    let packet = pack(
        &Header {
            block: Block {
                book: id.clone(),
                number: 0,
            },
            codec: "identity".into(),
            sha256: id,
        },
        content,
    )?;
    assert!(db.handle(&ns, "block.put", &packet, &cancel).await.is_err());
    let upload: Upload = serde_json::from_slice(
        &db.handle(&ns, "book.begin", &serde_json::to_vec(&meta)?, &cancel)
            .await?,
    )?;
    assert!(!upload.ready);
    assert_eq!(upload.offset, 0);
    assert!(db.files.list(&ns)?.is_empty());
    meta["space_id"] = json!("ignored");
    assert!(
        db.handle(&ns, "book.begin", &serde_json::to_vec(&meta)?, &cancel)
            .await
            .is_err()
    );
    drop(db);
    b.resources
        .as_mut()
        .unwrap()
        .config
        .insert("max_book_mib".into(), json!(0));
    assert!(store::Store::open(&b).await.is_err());
    Ok(())
}

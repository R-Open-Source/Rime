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
    assert_eq!(service["manifest_version"].as_integer(), Some(3));
    assert_eq!(service["database"]["engine"].as_str(), Some("postgresql"));
    assert_eq!(service["storage"]["backend"].as_str(), Some("s3"));
    assert_eq!(service["data_version"].as_integer(), Some(2));
    assert_eq!(service["migrate_from"][0].as_integer(), Some(1));
    assert_eq!(service["database"]["schema_version"].as_integer(), Some(1));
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
        assert_eq!(client["native_login"].as_bool(), Some(true));
        assert!(client.get("device_flow").is_none());
        assert!(client.get("redirect_uris").is_none());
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

fn bootstrap(url: &str) -> anyhow::Result<Bootstrap> {
    Ok(serde_json::from_value(json!({
       "registration":{"service_id": "rime","instance_id":"test","api_major":1,"release":env!("CARGO_PKG_VERSION"),"manifest_sha256":"test"},
       "address":"127.0.0.1:1","data_dir":".","server_ca":"","client_key":"","client_cert":"",
       "resources":{"database":{"url":url,"schema_version":1},"data_version":2,"files":true,"cache":null,
         "config":{"read_only":false,"max_book_mib":16384},"audit_enabled":true}
    }))?)
}

#[tokio::test]
async fn refuses_invalid_storage_config_or_schema_before_connecting() -> anyhow::Result<()> {
    let mut boot = bootstrap("invalid")?;
    boot.resources.as_mut().unwrap().files = false;
    assert!(boot.files().is_err());
    boot.resources.as_mut().unwrap().files = true;
    boot.resources
        .as_mut()
        .unwrap()
        .config
        .insert("max_book_mib".into(), json!(0));
    assert!(
        store::Store::open(&boot)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("limit")
    );
    let mut boot = bootstrap("invalid")?;
    boot.resources.as_mut().unwrap().previous = Some(reign_service::PreviousData {
        manifest_version: 3,
        data_version: 2,
        schema_version: Some(2),
        restoring: false,
    });
    assert!(
        store::Store::open(&boot)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("format")
    );
    Ok(())
}

// The Python integration runner always creates a new database for this test.
#[tokio::test]
#[ignore = "requires PostgreSQL from scripts/test-reign.py"]
async fn managed_database() -> anyhow::Result<()> {
    use reign_service::{PreviousData, sqlx};
    let url = std::env::var("RIME_TEST_POSTGRES")?;
    let boot = bootstrap(&url)?;
    let db = store::Store::open(&boot).await?;
    db.initialize(None).await?;
    legacy_import_is_atomic(&db).await?;
    let cancel = CancellationToken::new();
    let ns = digest(b"reader");
    let other = digest(b"member");
    let content = b"original";
    let id = digest(content);
    let meta = json!({"id":id,"title":"Book","bytes":content.len(),"format":"txt","parts":2});
    let begin = serde_json::to_vec(&meta)?;
    for (space, op, data) in [
        ("../outside", "catalog.list", &b"0"[..]),
        (&ns, "unknown", &b"0"[..]),
        (&ns, "catalog.list", &br#"{"issuer":"user","after":0}"#[..]),
        (
            &ns,
            "block.get",
            &br#"{"book":"../outside","number":0}"#[..],
        ),
    ] {
        assert!(db.handle(space, op, data, &cancel).await.is_err());
    }
    let mut bad = meta.clone();
    bad["space_id"] = json!("other");
    assert!(
        db.handle(&ns, "book.begin", &serde_json::to_vec(&bad)?, &cancel)
            .await
            .is_err()
    );
    let (a, b) = tokio::join!(
        db.handle(&ns, "book.begin", &begin, &cancel),
        db.handle(&ns, "book.begin", &begin, &cancel)
    );
    assert_eq!(a?, b?);
    let packet = pack(
        &Header {
            block: Block {
                book: id.clone(),
                number: 0,
            },
            codec: "identity".into(),
            sha256: id.clone(),
        },
        content,
    )?;
    // No managed file channel exists in this DB-only fixture.
    assert!(db.handle(&ns, "block.put", &packet, &cancel).await.is_err());
    let state: Upload =
        serde_json::from_slice(&db.handle(&ns, "book.begin", &begin, &cancel).await?)?;
    assert!(!state.ready && state.offset == 0);
    let mark = json!({"id":Uuid::new_v4().to_string(),"position":{"part":0,"offset":1},"label":"note","deleted":false});
    let mut invalid = mark.clone();
    invalid["id"] = json!("not-a-uuid");
    let batch = serde_json::to_vec(&json!({"book":id,"value":[mark,invalid]}))?;
    assert!(db.handle(&ns, "marks.put", &batch, &cancel).await.is_err());
    let query = serde_json::to_vec(&json!({"book":id,"value":""}))?;
    assert_eq!(db.handle(&ns, "marks.list", &query, &cancel).await?, b"[]");
    assert!(
        db.handle(&other, "marks.list", &query, &cancel)
            .await
            .is_err()
    );
    let before: Catalog =
        serde_json::from_slice(&db.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(before.items.len(), 1);
    assert_eq!(before.items[0].cursor, 1);
    let change = |offset| {
        serde_json::to_vec(&Change {
            book: id.clone(),
            value: Progress {
                device: Uuid::new_v4().to_string(),
                seq: 1,
                base: 0,
                op: Uuid::new_v4().to_string(),
                position: Location { part: 0, offset },
            },
        })
    };
    let (first, second) = (change(1)?, change(2)?);
    let (one, two) = tokio::join!(
        db.handle(&ns, "progress.put", &first, &cancel),
        db.handle(&ns, "progress.put", &second, &cancel)
    );
    let (one, two) = (one?, two?);
    assert_ne!(
        serde_json::from_slice::<Reply>(&one)?.conflict,
        serde_json::from_slice::<Reply>(&two)?.conflict
    );
    assert_eq!(one, db.handle(&ns, "progress.put", &first, &cancel).await?);
    cancel.cancel();
    assert!(db.handle(&ns, "catalog.list", b"0", &cancel).await.is_err());
    db.db.close().await;
    let reopened = store::Store::open(&boot).await?;
    reopened.initialize(None).await?;
    let cancel = CancellationToken::new();
    let after: Catalog =
        serde_json::from_slice(&reopened.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(before.server, after.server);
    assert_eq!(before.snapshot, after.snapshot);
    reopened
        .initialize(Some(PreviousData {
            manifest_version: 3,
            data_version: 2,
            schema_version: Some(1),
            restoring: true,
        }))
        .await?;
    let restored: Catalog =
        serde_json::from_slice(&reopened.handle(&ns, "catalog.list", b"0", &cancel).await?)?;
    assert_eq!(before.server, restored.server);
    assert_ne!(before.snapshot, restored.snapshot);
    sqlx::query("DELETE FROM library")
        .execute(&reopened.db)
        .await?;
    assert!(reopened.initialize(None).await.is_err());
    sqlx::query("INSERT INTO reign_migrations(version,checksum) VALUES(2,'test')")
        .execute(&reopened.db)
        .await?;
    assert!(store::Store::open(&boot).await.is_err());
    Ok(())
}

// Use only the disposable database from managed_database. In particular no
// real managed file channel exists, so a "ready" book must abort the import.
async fn legacy_import_is_atomic(store: &store::Store) -> anyhow::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use reign_service::{PreviousData, sqlx};
    let db = &store.db;
    let original: (String, String) = sqlx::query_as("SELECT server,snapshot FROM library")
        .fetch_one(db)
        .await?;
    sqlx::query(
        "CREATE TABLE public.reign_legacy_rows (
        relation text NOT NULL, ordinal bigint NOT NULL, data jsonb NOT NULL,
        PRIMARY KEY(relation,ordinal))",
    )
    .execute(db)
    .await?;
    let previous = PreviousData {
        manifest_version: 2,
        data_version: 1,
        schema_version: Some(1),
        restoring: false,
    };
    let server = Uuid::new_v4().to_string();
    let ns = digest(b"legacy");
    let id = digest(b"content");
    let payload = json!({
        "meta":{"id":id,"title":"Test","format":"txt","bytes":7,"parts":1},
        "cursor":1,"ready":true,"head":Head::default()
    });
    for (relation, row) in [
        ("library", json!({"singleton":1,"server":server})),
        ("clocks", json!({"space":ns,"revision":1})),
        (
            "books",
            json!({"book":id,"space":ns,"received":7,"cursor":1,
            "payload":{"$bytes":STANDARD.encode(serde_json::to_vec(&payload)?)}}),
        ),
    ] {
        sqlx::query("INSERT INTO public.reign_legacy_rows VALUES($1,1,$2::jsonb)")
            .bind(relation)
            .bind(row.to_string())
            .execute(db)
            .await?;
    }
    for kind in ["books", "unrecognized"] {
        sqlx::query("UPDATE public.reign_legacy_rows SET relation=$1 WHERE relation='books'")
            .bind(kind)
            .execute(db)
            .await?;
        assert!(store.initialize(Some(previous)).await.is_err());
        let untouched: (String, String) = sqlx::query_as("SELECT server,snapshot FROM library")
            .fetch_one(db)
            .await?;
        assert_eq!(original, untouched);
        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM public.reign_legacy_rows), (SELECT count(*) FROM clocks)",
        )
        .fetch_one(db)
        .await?;
        assert_eq!(counts, (3, 0));
    }
    sqlx::query("DELETE FROM public.reign_legacy_rows WHERE relation='unrecognized'")
        .execute(db)
        .await?;
    store.initialize(Some(previous)).await?;
    let (migrated, snapshot): (String, String) =
        sqlx::query_as("SELECT server,snapshot FROM library")
            .fetch_one(db)
            .await?;
    assert_eq!(server, migrated);
    assert_ne!(snapshot, original.1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM public.reign_legacy_rows")
            .fetch_one(db)
            .await?,
        0
    );
    Ok(())
}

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
    assert_eq!(service["storage"].as_str(), Some("service"));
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

#[test]
fn rejects_untrusted_context_and_unknown_requests() -> anyhow::Result<()> {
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
    let root = tempfile::tempdir()?;
    let db = store::Store::open(root.path())?;
    let cancel = CancellationToken::new();
    let ns = digest(b"user");
    assert!(
        db.handle("../outside", "catalog.list", b"0", &cancel)
            .is_err()
    );
    assert!(db.handle(&ns, "admin", b"0", &cancel).is_err());
    assert!(
        db.handle(
            &ns,
            "block.get",
            br#"{"book":"../outside","number":0}"#,
            &cancel
        )
        .is_err()
    );
    assert!(
        db.handle(
            &ns,
            "catalog.list",
            br#"{"issuer":"spoof","after":0}"#,
            &cancel
        )
        .is_err()
    );
    cancel.cancel();
    assert!(db.handle(&ns, "catalog.list", b"0", &cancel).is_err());
    Ok(())
}

#[test]
fn metadata_and_blob_survive_restart_and_remain_partitioned() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let ns = partition("issuer", "alice", "space");
    let other = partition("issuer", "bob", "space");
    let db = store::Store::open(temp.path())?;
    let cancel = CancellationToken::new();
    let bytes = b"chapter";
    let id = digest(bytes);
    let meta = serde_json::to_vec(
        &json!({"title":"Book","format":"txt","id":id,"bytes":bytes.len(),"parts":1}),
    )?;
    db.handle(&ns, "book.begin", &meta, &cancel)?;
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
    db.handle(&ns, "block.put", &packet, &cancel)?;
    assert_eq!(db.handle(&ns, "block.get", &request, &cancel)?, packet);
    let row = |op: &str| db.handle(&ns, op, b"0", &cancel);
    let first: Catalog = serde_json::from_slice(&row("catalog.list")?)?;
    drop(db);
    let db = store::Store::open(temp.path())?;
    let latest: Catalog =
        serde_json::from_slice(&db.handle(&ns, "catalog.list", b"0", &cancel)?)?;
    assert_eq!(first.server, latest.server);
    assert!(latest.items[0].ready);
    assert_eq!(db.handle(&ns, "block.get", &request, &cancel)?, packet);
    assert!(db.handle(&other, "block.get", &request, &cancel).is_err());
    let up: Upload = serde_json::from_slice(&db.handle(&other, "book.begin", &meta, &cancel)?)?;
    assert!(!up.ready);
    assert_eq!(up.offset, 0);
    // A batch with one bad record must roll back the entire transaction.
    let mark = json!({"id":Uuid::new_v4().to_string(),"position":{"part":0,"offset":1},"label":"note","deleted":false});
    let mut bad = mark.clone();
    bad["id"] = json!("not-a-uuid");
    let batch = serde_json::to_vec(&json!({"book":id,"value":[mark,bad]}))?;
    assert!(db.handle(&ns, "marks.put", &batch, &cancel).is_err());
    let query = serde_json::to_vec(&json!({"book":id,"value":""}))?;
    assert_eq!(db.handle(&ns, "marks.list", &query, &cancel)?, b"[]");
    Ok(())
}

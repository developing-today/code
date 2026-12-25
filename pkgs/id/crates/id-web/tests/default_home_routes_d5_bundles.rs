//! HTTP integration tests for `id-web`'s D5 bundle import and export. Split
//! from `default_home_routes_regressions.rs` (F11.10, #20452).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::similar_names
)]

mod default_home_support;

use default_home_support::*;

#[tokio::test]
async fn d5_import_takes_a_bundle_in_as_the_importers_private_copy() {
    let (from, _from_dir) = make_router().await;
    let (into, _into_dir) = make_router().await;
    provision_core_graph_fixture(&from).await;
    provision_core_graph_fixture(&into).await;

    let strings = |v: &Value| -> Vec<String> {
        let mut out: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_owned())
            .collect();
        out.sort();
        out
    };
    let direct = |router: &Router, viewer: &str| {
        let uri = format!("/api/core-graph/direct?id=trip-note&viewer={viewer}");
        let router = router.clone();
        async move { get_req(&router, &uri).await.0 }
    };

    // Bob shares a note that embeds a seed object, in a collection of his.
    let (s, _, _) = post_json(
        &from,
        "/api/core-graph/object",
        json!({
            "id": "trip-note",
            "title": "Trip",
            "body": "TRIP-BODY",
            "owner": "bob",
            "object_policy": "public",
            "managers": ["bob"],
            "inner_embeds": [{ "link_id": "trip-embed", "target_id": "pub-item", "kind": "live" }]
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = post_json(
        &from,
        "/api/core-graph/collection",
        json!({ "id": "trip-col", "owner": "bob", "members": ["trip-note", "pub-item"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, export, _) = post_json(
        &from,
        "/api/d5/export",
        json!({ "focus": "trip-col", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{export}");
    let bundle = export["bundle_b64"].as_str().unwrap().to_owned();

    // A tampered bundle, or one with no importer, changes nothing.
    let mut raw = BASE64_STD.decode(&bundle).unwrap();
    *raw.last_mut().unwrap() ^= 1;
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": BASE64_STD.encode(&raw), "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["ok"], false);
    let (s, j, _) = post_json(&into, "/api/d5/import", json!({ "bundle_b64": bundle })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(j["error"], "actor_required");
    assert_eq!(direct(&into, "carol").await, StatusCode::FORBIDDEN);

    // Carol takes it in: the new note and collection are hers, the seed
    // objects already here stay as they were.
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": bundle, "actor": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(strings(&j["imported"]), ["trip-col", "trip-note"]);
    assert!(strings(&j["kept_existing"]).contains(&"pub-item".to_owned()));
    let kept = strings(&j["links_kept"]);
    for link in [
        "trip-col#member:pub-item",
        "trip-col#member:trip-note",
        "trip-embed",
    ] {
        assert!(kept.contains(&link.to_owned()), "{link} not kept: {j}");
    }
    assert_eq!(j["bundle_uri"], export["bundle_uri"]);

    // The copy is private to carol, whoever could read the original.
    assert_eq!(direct(&into, "carol").await, StatusCode::OK);
    assert_eq!(direct(&into, "bob").await, StatusCode::FORBIDDEN);
    assert_eq!(direct(&into, "outsider").await, StatusCode::FORBIDDEN);
    let frame_ids = |j: &Value| -> Vec<String> {
        j["frame"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (s, f, _) = post_json(
        &into,
        "/api/d5/frame",
        json!({ "focus": "trip-col", "viewer": "carol" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert!(frame_ids(&f).contains(&"trip-note".to_owned()));
    let (s, f, _) = post_json(
        &into,
        "/api/d5/frame",
        json!({ "focus": "trip-col", "viewer": "outsider" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert!(!frame_ids(&f).contains(&"trip-note".to_owned()));

    // Only carol may organise the imported collection.
    let (s, _, _) = post_json(
        &into,
        "/api/core-graph/collection/add",
        json!({ "id": "trip-col", "member_id": "x", "actor": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Importing again overwrites nothing.
    let (s, j, _) = post_json(
        &into,
        "/api/d5/import",
        json!({ "bundle_b64": bundle, "actor": "mallory" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(j["imported"], json!([]));
    assert_eq!(direct(&into, "carol").await, StatusCode::OK);
    assert_eq!(direct(&into, "mallory").await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn d5_export_carries_only_what_the_viewer_sees_as_a_d4_bundle() {
    let (router, _dir) = make_router().await;
    provision_core_graph_fixture(&router).await;

    let ids = |j: &Value| -> Vec<String> {
        j["object_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };

    // An outsider carries the collection, the member they may read, and the
    // nest link between them; the private member is not in the bundle.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "outsider", "created_at": 1_700_000_000_000_u64 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert_eq!(
        ids(&j),
        ["col-mixed", "col-mixed#member:pub-item", "pub-item"]
    );
    assert_eq!(j["object_count"], 3);
    let raw = BASE64_STD
        .decode(j["bundle_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&raw[0..8], b"IDBUNDLE");
    assert!(
        !raw.windows(b"priv-doc".len()).any(|w| w == b"priv-doc"),
        "a private member leaked into the outsider's bundle"
    );

    // The bundle passes D4's verify-before-merge reader as it stands.
    let (s, imp, _) = post_json(
        &router,
        "/api/idbundle/import",
        json!({ "bundle_b64": j["bundle_b64"], "peer_store_id": "lane3-export" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{imp}");
    assert_eq!(imp["imported_count"], 3);

    // The same export is byte-for-byte stable at a fixed time.
    let (_, again, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "outsider", "created_at": 1_700_000_000_000_u64 }),
    )
    .await;
    assert_eq!(again["bundle_b64"], j["bundle_b64"]);

    // The private member's owner carries both members.
    let (s, j, _) = post_json(
        &router,
        "/api/d5/export",
        json!({ "focus": "col-mixed", "viewer": "bob" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{j}");
    assert!(ids(&j).contains(&"priv-doc".to_owned()));
    assert!(ids(&j).contains(&"col-mixed#member:priv-doc".to_owned()));

    // A focus the viewer can't read answers like a missing one.
    for focus in ["priv-doc", "no-such-object"] {
        let (s, j, _) = post_json(
            &router,
            "/api/d5/export",
            json!({ "focus": focus, "viewer": "outsider" }),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{focus}: {j}");
        assert_eq!(j["error"], "focus_unavailable");
        assert!(j.get("bundle_b64").is_none());
    }
}

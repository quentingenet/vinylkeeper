#![allow(clippy::unwrap_used)]
//! The guards of the API through the whole app, on the PostgreSQL 17 of TEST_DATABASE_URL: CSRF,
//! private collections, admin routes, refresh token reuse, concurrent writes. Each test makes its
//! own members under its own names and removes them, which removes what they own.

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::login::Passwords;
use vinylkeeper_infrastructure::passwords::Argon2Passwords;

const ORIGIN: (&str, &str) = ("origin", "https://example.org");
const PASSWORD: &str = "guards-Password-1";

struct Member {
    id: i32,
    uuid: Uuid,
    email: String,
}

impl Member {
    fn access_token(&self) -> String {
        common::signed(&json!({
            "sub": self.uuid.to_string(),
            "type": "access",
            "ver": 0,
            "exp": common::in_one_hour(),
        }))
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.access_token())
    }
}

async fn remove(pool: &PgPool, usernames: &[&str]) {
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind(usernames)
        .execute(pool)
        .await
        .unwrap();
}

/// A member who accepted the terms, with PASSWORD when a login is needed. An admin has both the
/// admin role and is_superuser, as the API requires.
async fn member(pool: &PgPool, username: &str, admin: bool, password_hash: &str) -> Member {
    let uuid = Uuid::new_v4();
    let email = format!("{username}@example.org");
    let role = if admin { "admin" } else { "user" };
    sqlx::query("INSERT INTO roles (name) VALUES ($1) ON CONFLICT (name) DO NOTHING")
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO users (user_uuid, username, email, password, role_id, is_accepted_terms, \
             is_active, is_superuser, is_email_confirmed, timezone, number_of_connections, \
             token_version) \
         SELECT $1, $2, $3, $4, r.id, true, true, $5, true, 'Europe/Paris', 0, 0 \
         FROM roles r WHERE r.name = $6 RETURNING id",
    )
    .bind(uuid)
    .bind(username)
    .bind(&email)
    .bind(password_hash)
    .bind(admin)
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap();
    Member { id, uuid, email }
}

async fn collection(pool: &PgPool, owner: &Member, name: &str, public: bool) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO collections (name, description, is_public, share_token, owner_id) \
         VALUES ($1, '', $2, $3, $4) RETURNING id",
    )
    .bind(name)
    .bind(public)
    .bind(format!("{name}.token"))
    .bind(owner.id)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn code(answer: &common::Answer) -> Value {
    answer.json()["code"].clone()
}

#[tokio::test]
async fn a_browser_write_needs_the_csrf_double_submit() {
    let app = common::TestApp::new();
    remove(&app.pool, &["guards.csrf"]).await;
    let member = member(&app.pool, "guards.csrf", false, "unused").await;
    let session = format!("access_token={}", member.access_token());
    let language = Some(json!({"language": "fr"}));
    let uri = "/api/users/me/language";

    let missing = app
        .send(
            "PUT",
            uri,
            &[ORIGIN, ("cookie", &session)],
            language.clone(),
        )
        .await;
    assert_eq!(missing.status, StatusCode::FORBIDDEN);
    assert_eq!(code(&missing), 4004);

    let mismatched = format!("{session}; csrf_token=aaa");
    let answer = app
        .send(
            "PUT",
            uri,
            &[ORIGIN, ("cookie", &mismatched), ("x-csrf-token", "bbb")],
            language.clone(),
        )
        .await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);

    let empty = format!("{session}; csrf_token=");
    let answer = app
        .send(
            "PUT",
            uri,
            &[ORIGIN, ("cookie", &empty), ("x-csrf-token", "")],
            language.clone(),
        )
        .await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);

    let matching = format!("{session}; csrf_token=aaa");
    let answer = app
        .send(
            "PUT",
            uri,
            &[ORIGIN, ("cookie", &matching), ("x-csrf-token", "aaa")],
            language.clone(),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK);

    // A native client sends no cookie, so nothing can be forged on its behalf
    let answer = app
        .send(
            "PUT",
            uri,
            &[ORIGIN, ("authorization", &member.bearer())],
            language,
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    remove(&app.pool, &["guards.csrf"]).await;
}

#[tokio::test]
async fn a_private_collection_is_shown_to_its_owner_only() {
    let app = common::TestApp::new();
    let names = ["guards.owner", "guards.visitor"];
    remove(&app.pool, &names).await;
    let owner = member(&app.pool, names[0], false, "unused").await;
    let visitor = member(&app.pool, names[1], false, "unused").await;
    let private = collection(&app.pool, &owner, "guards.private", false).await;
    let public = collection(&app.pool, &owner, "guards.public", true).await;
    // details has its own check; records, artists, search and likes share another one
    let reads = ["details", "records", "artists", "search?q=a"];
    let uri = |id: i32, what: &str| format!("/api/collections/{id}/{what}");

    for what in reads {
        let answer = app
            .send(
                "GET",
                &uri(private, what),
                &[ORIGIN, ("authorization", &visitor.bearer())],
                None,
            )
            .await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{what}");
        assert_eq!(code(&answer), 4003, "{what}");
        assert_eq!(
            answer.json()["details"],
            json!({"collection_id": private}),
            "{what}"
        );

        let answer = app.send("GET", &uri(private, what), &[ORIGIN], None).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{what}");

        for (id, viewer) in [(private, &owner), (public, &visitor)] {
            let answer = app
                .send(
                    "GET",
                    &uri(id, what),
                    &[ORIGIN, ("authorization", &viewer.bearer())],
                    None,
                )
                .await;
            assert_eq!(answer.status, StatusCode::OK, "{what} of collection {id}");
        }
    }
    let answer = app
        .send(
            "POST",
            &uri(private, "like"),
            &[ORIGIN, ("authorization", &visitor.bearer())],
            None,
        )
        .await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    remove(&app.pool, &names).await;
}

#[tokio::test]
async fn a_new_collection_is_created_with_201() {
    let app = common::TestApp::new();
    remove(&app.pool, &["guards.creator"]).await;
    let creator = member(&app.pool, "guards.creator", false, "unused").await;

    let answer = app
        .send(
            "POST",
            "/api/collections/add",
            &[ORIGIN, ("authorization", &creator.bearer())],
            Some(json!({"name": "Guards shelf"})),
        )
        .await;
    assert_eq!(answer.status, StatusCode::CREATED);
    let id = answer.json()["collection_id"].as_i64().unwrap();
    let owner: i32 = sqlx::query_scalar("SELECT owner_id FROM collections WHERE id = $1")
        .bind(id as i32)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(owner, creator.id);
    remove(&app.pool, &["guards.creator"]).await;
}

#[tokio::test]
async fn admin_routes_refuse_other_members() {
    let app = common::TestApp::new();
    let names = [
        "guards.member",
        "guards.admin",
        "guards.superuser",
        "guards.role",
    ];
    remove(&app.pool, &names).await;
    let plain = member(&app.pool, names[0], false, "unused").await;
    let admin = member(&app.pool, names[1], true, "unused").await;
    // Each half of the check alone is not enough
    let superuser_only = member(&app.pool, names[2], false, "unused").await;
    sqlx::query("UPDATE users SET is_superuser = true WHERE id = $1")
        .bind(superuser_only.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let role_only = member(&app.pool, names[3], true, "unused").await;
    sqlx::query("UPDATE users SET is_superuser = false WHERE id = $1")
        .bind(role_only.id)
        .execute(&app.pool)
        .await
        .unwrap();

    for uri in [
        "/api/vk-admin/moderation-stats",
        "/api/vk-admin/place-reports",
        "/api/vk-admin/collection-reports",
        "/api/vk-admin/discogs-usage",
        "/api/vk-admin/members",
        "/api/vk-admin/top-members",
    ] {
        for refused in [&plain, &superuser_only, &role_only] {
            let answer = app
                .send(
                    "GET",
                    uri,
                    &[ORIGIN, ("authorization", &refused.bearer())],
                    None,
                )
                .await;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{uri}");
            assert_eq!(code(&answer), 4030, "{uri}");
        }

        let answer = app
            .send(
                "GET",
                uri,
                &[ORIGIN, ("authorization", &admin.bearer())],
                None,
            )
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{uri}");
    }
    remove(&app.pool, &names).await;
}

/// A native login, as the mobile apps make it: the refresh token comes in the body
async fn native_refresh_token(app: &common::TestApp, member: &Member) -> String {
    let answer = app
        .send(
            "POST",
            "/api/users/auth",
            &[ORIGIN],
            Some(json!({"email": member.email, "password": PASSWORD, "client": "native"})),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK);
    answer.json()["refresh_token"].as_str().unwrap().to_owned()
}

async fn refresh(app: &common::TestApp, token: &str) -> common::Answer {
    let bearer = format!("Bearer {token}");
    app.send(
        "POST",
        "/api/users/refresh-token",
        &[ORIGIN, ("authorization", &bearer)],
        None,
    )
    .await
}

#[tokio::test]
async fn a_rotated_refresh_token_is_refused_after_the_grace_period() {
    let app = common::TestApp::new();
    remove(&app.pool, &["guards.refresh"]).await;
    let hash = Argon2Passwords::new().hash(PASSWORD).await.unwrap();
    let member = member(&app.pool, "guards.refresh", false, &hash).await;
    let first = native_refresh_token(&app, &member).await;

    let rotated = refresh(&app, &first).await;
    assert_eq!(rotated.status, StatusCode::OK);
    let second = rotated.json()["refresh_token"].as_str().unwrap().to_owned();
    // Two requests sent together by the app: the older token still works for a moment
    assert_eq!(refresh(&app, &first).await.status, StatusCode::OK);

    sqlx::query(
        "UPDATE refresh_sessions SET rotated_at = rotated_at - interval '2 minutes' \
         WHERE user_id = $1",
    )
    .bind(member.id)
    .execute(&app.pool)
    .await
    .unwrap();
    let reused = refresh(&app, &first).await;
    assert_eq!(reused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(reused.json()["message"], "Session revoked");
    // A reuse is taken for a theft: the whole session is closed
    assert_eq!(
        refresh(&app, &second).await.status,
        StatusCode::UNAUTHORIZED
    );
    remove(&app.pool, &["guards.refresh"]).await;
}

#[tokio::test]
async fn two_rotations_at_once_keep_one_session() {
    let app = common::TestApp::new();
    remove(&app.pool, &["guards.race"]).await;
    let hash = Argon2Passwords::new().hash(PASSWORD).await.unwrap();
    let member = member(&app.pool, "guards.race", false, &hash).await;
    let token = native_refresh_token(&app, &member).await;

    let (one, two) = tokio::join!(refresh(&app, &token), refresh(&app, &token));
    assert_eq!(one.status, StatusCode::OK);
    assert_eq!(two.status, StatusCode::OK);
    let sessions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM refresh_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(member.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(sessions, 1);
    remove(&app.pool, &["guards.race"]).await;
}

#[tokio::test]
async fn likes_sent_together_count_once() {
    let app = common::TestApp::new();
    let names = ["guards.liked", "guards.liker"];
    remove(&app.pool, &names).await;
    let owner = member(&app.pool, names[0], false, "unused").await;
    let liker = member(&app.pool, names[1], false, "unused").await;
    let id = collection(&app.pool, &owner, "guards.liked.shelf", true).await;
    let uri = format!("/api/collections/{id}/like");
    let bearer = liker.bearer();
    let headers = [ORIGIN, ("authorization", bearer.as_str())];

    let answers = futures_join(&app, &uri, &headers).await;
    for answer in &answers {
        assert!(
            answer.status.is_success() || answer.status.is_client_error(),
            "{} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
    }
    assert!(answers.iter().any(|answer| answer.status.is_success()));
    let likes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM likes WHERE collection_id = $1 AND user_id = $2")
            .bind(id)
            .bind(liker.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(likes, 1);
    remove(&app.pool, &names).await;
}

async fn futures_join(
    app: &common::TestApp,
    uri: &str,
    headers: &[(&str, &str)],
) -> [common::Answer; 4] {
    let like = || app.send("POST", uri, headers, None);
    let (a, b, c, d) = tokio::join!(like(), like(), like(), like());
    [a, b, c, d]
}

#[tokio::test]
async fn one_reset_link_per_address_and_per_minute() {
    let app = common::TestApp::new();
    let uri = "/api/users/forgot-password";
    // No account behind this address: the rule is the same, so the answer tells nothing
    let body = || Some(json!({"email": "guards.reset@example.org"}));

    let first = app.send("POST", uri, &[ORIGIN], body()).await;
    assert_eq!(first.status, StatusCode::OK);

    let again = app.send("POST", uri, &[ORIGIN], body()).await;
    assert_eq!(again.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(code(&again), 4290);

    // The same address in capitals is the same address
    let capitals = Some(json!({"email": "Guards.Reset@Example.org"}));
    let shouted = app.send("POST", uri, &[ORIGIN], capitals).await;
    assert_eq!(shouted.status, StatusCode::TOO_MANY_REQUESTS);

    let other = Some(json!({"email": "guards.other@example.org"}));
    let other = app.send("POST", uri, &[ORIGIN], other).await;
    assert_eq!(other.status, StatusCode::OK);
}

#[tokio::test]
async fn spinning_now_reads_the_community_only_when_asked() {
    let app = common::TestApp::new();
    remove(&app.pool, &["guards.spinner"]).await;
    let spinner = member(&app.pool, "guards.spinner", false, "unused").await;
    collection(&app.pool, &spinner, "guards.spin.shelf", false).await;
    let bearer = spinner.bearer();
    let get = |uri: String| {
        let bearer = bearer.clone();
        let app = &app;
        async move {
            app.send("GET", &uri, &[ORIGIN, ("authorization", &bearer)], None)
                .await
        }
    };

    // Without a scope, the member's own records as before: none here
    let mine = get("/api/spinning-now/?limit=1".to_owned()).await;
    assert_eq!(mine.status, StatusCode::OK);
    assert_eq!(mine.json(), json!({"total": 0, "items": []}));
    let mine = get("/api/spinning-now/?scope=mine&limit=1".to_owned()).await;
    assert_eq!(mine.json(), json!({"total": 0, "items": []}));

    for uri in [
        "/api/spinning-now/?scope=community",
        "/api/spinning-now/?scope=community&hide_owned=true&seed=abc123&page=2",
        "/api/spinning-now/?seed=abc123",
        "/api/spinning-now/options?scope=community&hide_owned=1",
    ] {
        assert_eq!(get(uri.to_owned()).await.status, StatusCode::OK, "{uri}");
    }
    // The collections offered are the member's own, with records, whatever the scope
    let options = get("/api/spinning-now/options?scope=community".to_owned()).await;
    assert_eq!(options.json()["collections"], json!([]));

    for uri in [
        "/api/spinning-now/?scope=all",
        "/api/spinning-now/?scope=",
        "/api/spinning-now/options?scope=everyone",
        "/api/spinning-now/?scope=community&hide_owned=maybe",
        // A page belongs to a shuffle
        "/api/spinning-now/?page=2",
        "/api/spinning-now/?seed=abc&page=0",
        "/api/spinning-now/?seed=abc&page=10001",
        "/api/spinning-now/?seed=abc&page=two",
        "/api/spinning-now/?seed=no%20spaces",
        "/api/spinning-now/?seed=",
    ] {
        let answer = get(uri.to_owned()).await;
        assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
        assert_eq!(code(&answer), 3000, "{uri}");
    }
    // The refusals of the filters still come first, as before the scope
    let refused = get("/api/spinning-now/?moods=zen&scope=all".to_owned()).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    remove(&app.pool, &["guards.spinner"]).await;
}

#[tokio::test]
async fn the_podiums_rank_the_members_without_the_admins() {
    let app = common::TestApp::new();
    let names = ["podium.boss", "podium.first", "podium.second"];
    remove(&app.pool, &names).await;
    let admin = member(&app.pool, names[0], true, "unused").await;
    let first = member(&app.pool, names[1], false, "unused").await;
    let second = member(&app.pool, names[2], false, "unused").await;
    // Far above whatever the test database holds
    for (who, logins) in [
        (&admin, 9_000_000),
        (&first, 8_000_000),
        (&second, 7_000_000),
    ] {
        sqlx::query("UPDATE users SET number_of_connections = $2 WHERE user_uuid = $1::uuid")
            .bind(who.uuid.to_string())
            .bind(logins)
            .execute(&app.pool)
            .await
            .unwrap();
    }

    let top = app
        .send(
            "GET",
            "/api/vk-admin/top-members",
            &[ORIGIN, ("authorization", &admin.bearer())],
            None,
        )
        .await;
    assert_eq!(top.status, StatusCode::OK);
    let logins = &top.json()["logins"];
    assert_eq!(logins["members"][0]["username"], names[1]);
    assert_eq!(logins["members"][0]["score"], 8_000_000);
    assert_eq!(logins["members"][1]["username"], names[2]);
    let total = logins["total"].as_i64().unwrap();
    assert!((15_000_000..16_000_000).contains(&total), "{total}");
    for ranking in ["albums", "artists", "spots"] {
        assert!(top.json()[ranking]["members"].is_array());
    }
    remove(&app.pool, &names).await;
}

#[tokio::test]
async fn an_admin_disables_enables_and_deletes_an_account() {
    let app = common::TestApp::new();
    let names = ["guards.boss", "guards.rude_one", "guards.reader"];
    remove(&app.pool, &names).await;
    let admin = member(&app.pool, names[0], true, "unused").await;
    let rude = member(&app.pool, names[1], false, "unused").await;
    let reader = member(&app.pool, names[2], false, "unused").await;
    let shelf = collection(&app.pool, &rude, "guards-rude", true).await;
    let token = "0123456789abcdef0123456789abcdef";
    sqlx::query("UPDATE collections SET share_token = $2 WHERE id = $1")
        .bind(shelf)
        .bind(token)
        .execute(&app.pool)
        .await
        .unwrap();
    let boss = admin.bearer();
    let account = format!("/api/vk-admin/members/{}", rude.uuid);
    let send = async |method: &str, uri: &str, bearer: &str| {
        app.send(method, uri, &[ORIGIN, ("authorization", bearer)], None)
            .await
    };
    // What the account, another member and a visitor get
    let statuses = async || {
        [
            send("GET", "/api/users/me", &rude.bearer()).await.status,
            send(
                "GET",
                &format!("/api/collections/{shelf}/details"),
                &reader.bearer(),
            )
            .await
            .status,
            app.send(
                "GET",
                &format!("/api/collections/shared/{token}"),
                &[ORIGIN],
                None,
            )
            .await
            .status,
        ]
    };
    assert_eq!(statuses().await, [StatusCode::OK; 3]);

    // The _ of the search is a plain character
    let found = send("GET", "/api/vk-admin/members?q=S.RUDE_", &boss).await;
    assert_eq!(found.json()["total"], 1);
    let listed = &found.json()["items"][0];
    assert_eq!(listed["username"], names[1]);
    assert_eq!(listed["public_collections_count"], 1);
    assert_eq!(listed["is_active"], true);
    assert!(listed.get("email").is_none());

    let refused = send("POST", &format!("{account}/disable"), &reader.bearer()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    let disabled = send("POST", &format!("{account}/disable"), &boss).await;
    assert_eq!(disabled.status, StatusCode::NO_CONTENT);
    assert_eq!(
        statuses().await,
        [
            StatusCode::UNAUTHORIZED,
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND
        ]
    );

    let enabled = send("POST", &format!("{account}/enable"), &boss).await;
    assert_eq!(enabled.status, StatusCode::NO_CONTENT);
    assert_eq!(statuses().await, [StatusCode::OK; 3]);

    let deleted = send("DELETE", &account, &boss).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM collections WHERE id = $1")
        .bind(shelf)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(
        send("DELETE", &account, &boss).await.status,
        StatusCode::NOT_FOUND
    );

    // No admin account, one's own included
    let own = format!("/api/vk-admin/members/{}", admin.uuid);
    for (method, uri) in [("DELETE", own.clone()), ("POST", format!("{own}/disable"))] {
        assert_eq!(
            send(method, &uri, &boss).await.status,
            StatusCode::FORBIDDEN
        );
    }
    remove(&app.pool, &names).await;
}

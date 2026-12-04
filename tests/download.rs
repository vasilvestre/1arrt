use onerarrt::download::{DownloadClient, QBittorrentClient, QueueState};
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

fn login_mock() -> Mock {
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .and(body_string_contains("username=admin"))
        .and(body_string_contains("password=secret"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "SID=abc123; HttpOnly; path=/")
                .set_body_string("Ok."),
        )
        .expect(1)
}

#[tokio::test]
async fn login_then_add_returns_hash() {
    let server = MockServer::start().await;

    login_mock().mount(&server).await;

    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/add"))
        .and(header("Cookie", "SID=abc123"))
        .and(body_string_contains("urls=magnet"))
        .respond_with(ResponseTemplate::new(200).set_body_string(HASH))
        .expect(1)
        .mount(&server)
        .await;

    let client = QBittorrentClient::new(server.uri(), "admin", "secret");
    let hash = client
        .add("magnet:?xt=urn:btih:abc")
        .await
        .expect("add succeeds");

    assert_eq!(hash, HASH);
}

#[tokio::test]
async fn list_reuses_session_and_maps_states() {
    let server = MockServer::start().await;

    login_mock().mount(&server).await;

    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .and(header("Cookie", "SID=abc123"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"[
                        {"hash":"a1","name":"One","progress":0.5,"state":"downloading","eta":120,"size":1000},
                        {"hash":"a2","name":"Two","progress":1.0,"state":"uploading","eta":0,"size":2000},
                        {"hash":"a3","name":"Three","progress":0.25,"state":"pausedDL","eta":60,"size":3000},
                        {"hash":"a4","name":"Four","progress":0.1,"state":"error","eta":0,"size":4000},
                        {"hash":"a5","name":"Five","progress":0.0,"state":"weird","eta":0,"size":5000}
                    ]"#,
                ),
        )
        .expect(1)
        .mount(&server)
        .await;

    let client = QBittorrentClient::new(server.uri(), "admin", "secret");
    client.login().await.expect("login succeeds");
    let torrents = client.list().await.expect("list succeeds");

    assert_eq!(torrents.len(), 5);
    assert_eq!(torrents[0].hash, "a1");
    assert_eq!(torrents[0].name, "One");
    assert_eq!(torrents[0].progress, 0.5);
    assert_eq!(torrents[0].eta, 120);
    assert_eq!(torrents[0].size, 1000);
    assert_eq!(torrents[0].state, QueueState::Downloading);
    assert_eq!(torrents[1].state, QueueState::Seeding);
    assert_eq!(torrents[2].state, QueueState::Paused);
    assert_eq!(torrents[3].state, QueueState::Error);
    assert_eq!(torrents[4].state, QueueState::Unknown);
}

#[tokio::test]
async fn list_fails_on_unauthorized() {
    let server = MockServer::start().await;

    login_mock().mount(&server).await;

    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;

    let client = QBittorrentClient::new(server.uri(), "admin", "secret");
    client.login().await.expect("login succeeds");

    let err = client.list().await.expect_err("401 must fail");
    assert!(err.to_string().contains("401"), "unexpected error: {err}");
}

#[tokio::test]
async fn login_fails_on_unauthorized() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;

    let client = QBittorrentClient::new(server.uri(), "admin", "wrong");

    let err = client.login().await.expect_err("401 must fail");
    assert!(err.to_string().contains("401"), "unexpected error: {err}");
}

#[tokio::test]
async fn remove_sends_hash_and_delete_flag() {
    let server = MockServer::start().await;

    login_mock().mount(&server).await;

    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/delete"))
        .and(header("Cookie", "SID=abc123"))
        .and(body_string_contains("hashes=0123456789abcdef"))
        .and(body_string_contains("deleteFiles=true"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let client = QBittorrentClient::new(server.uri(), "admin", "secret");
    client
        .remove("0123456789abcdef", true)
        .await
        .expect("remove succeeds");
}

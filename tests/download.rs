#![cfg(feature = "arr")]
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

#[tokio::test]
async fn transmission_lists_torrents() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/transmission/rpc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"result":"success","arguments":{"torrents":[{"hashString":"abc","name":"Movie","percentDone":0.5,"status":4,"eta":60,"totalSize":1000}]}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let client =
        onerarrt::download::transmission::TransmissionClient::new(server.uri(), None, None);
    let torrents = client.list().await.expect("list works");
    assert_eq!(torrents.len(), 1);
    assert_eq!(torrents[0].name, "Movie");
    assert_eq!(torrents[0].progress, 0.5);
}

#[tokio::test]
async fn transmission_negotiates_session_and_adds() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/transmission/rpc"))
        .and(header("X-Transmission-Session-Id", "sid-1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"result":"success","arguments":{"torrent-added":{"hashString":"abc"}}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/transmission/rpc"))
        .respond_with(
            ResponseTemplate::new(409).insert_header("X-Transmission-Session-Id", "sid-1"),
        )
        .mount(&server)
        .await;
    let client =
        onerarrt::download::transmission::TransmissionClient::new(server.uri(), None, None);
    let hash = client
        .add("magnet:?xt=urn:btih:abc")
        .await
        .expect("add works");
    assert_eq!(hash, "abc");
}

#[tokio::test]
async fn deluge_lists_torrents() {
    use wiremock::matchers::body_string_contains;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/json"))
        .and(body_string_contains("auth.login"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "_session_id=abc; Path=/")
                .set_body_raw(r#"{"result":true,"error":null,"id":1}"#, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/json"))
        .and(body_string_contains("web.update_ui"))
        .and(header("Cookie", "_session_id=abc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"result":{"torrents":{"h1":{"name":"Movie","progress":50.0,"state":"Downloading","eta":60,"total_size":1000,"hash":"h1"}}},"error":null,"id":2}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let client = onerarrt::download::deluge::DelugeClient::new(server.uri(), "deluge");
    let torrents = client.list().await.expect("list works");
    assert_eq!(torrents.len(), 1);
    assert_eq!(torrents[0].name, "Movie");
    assert_eq!(torrents[0].progress, 0.5);
    assert_eq!(torrents[0].state, QueueState::Downloading);
}

#[tokio::test]
async fn deluge_adds_torrent() {
    use wiremock::matchers::body_string_contains;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/json"))
        .and(body_string_contains("auth.login"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "_session_id=abc; Path=/")
                .set_body_raw(r#"{"result":true,"error":null,"id":1}"#, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/json"))
        .and(body_string_contains("web.add_torrents"))
        .and(header("Cookie", "_session_id=abc"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"result":[true],"error":null,"id":2}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let client = onerarrt::download::deluge::DelugeClient::new(server.uri(), "deluge");
    client
        .add("magnet:?xt=urn:btih:abc")
        .await
        .expect("add works");
}

#[tokio::test]
async fn sabnzbd_lists_queue() {
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("mode", "queue"))
        .and(query_param("apikey", "key"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"status":true,"queue":{"slots":[{"nzo_id":"n1","filename":"Show","percentage":42.0,"timeleft":"0:01:02","mb":100.0,"status":"Downloading"}]}}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let client = onerarrt::download::sabnzbd::SabnzbdClient::new(server.uri(), "key");
    let items = client.list().await.expect("list works");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Show");
    assert_eq!(items[0].eta, 62);
}

#[tokio::test]
async fn sabnzbd_adds_url() {
    use wiremock::matchers::query_param;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .and(query_param("mode", "addurl"))
        .and(query_param("apikey", "key"))
        .and(query_param("name", "http://example/file.nzb"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"status":true,"nzo_ids":["n1"]}"#, "application/json"),
        )
        .mount(&server)
        .await;
    let client = onerarrt::download::sabnzbd::SabnzbdClient::new(server.uri(), "key");
    let id = client
        .add("http://example/file.nzb")
        .await
        .expect("add works");
    assert_eq!(id, "n1");
}

#[tokio::test]
async fn nzbget_lists_groups() {
    use wiremock::matchers::body_string_contains;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jsonrpc"))
        .and(body_string_contains("listgroups"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"result":[{"NZBID":7,"NZBName":"Show","Status":"DOWNLOADING","FileSizeMB":100.0,"RemainingSizeMB":40.0}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let client = onerarrt::download::nzbget::NzbgetClient::new(server.uri(), "user", "pass");
    let items = client.list().await.expect("list works");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].hash, "7");
    assert!((items[0].progress - 0.6).abs() < 1e-6);
}

#[tokio::test]
async fn nzbget_adds_url() {
    use wiremock::matchers::body_string_contains;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jsonrpc"))
        .and(body_string_contains("appendurl"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(r#"{"result":42}"#, "application/json"),
        )
        .mount(&server)
        .await;
    let client = onerarrt::download::nzbget::NzbgetClient::new(server.uri(), "user", "pass");
    let id = client
        .add("http://example/file.nzb")
        .await
        .expect("add works");
    assert_eq!(id, "42");
}

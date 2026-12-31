use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::net::TcpStream as TokioTcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use vault_core::{DocType, NewDocument, Vault};

const EXT: &str = "abcdefghijklmnopabcdefghijklmnop";
const OTHER_EXT: &str = "ponmlkjihgfedcbaponmlkjihgfedcba";
const SECRET_BODY: &str = "Rahasia react jangan bocor.";
const REACT_BODY: &str = "Pakai TypeScript dan React.";

type Ws = WebSocketStream<MaybeTlsStream<TokioTcpStream>>;

struct Server {
    child: Child,
    home: TempDir,
    port: u16,
    token: String,
}

impl Server {
    fn start(allowed: &[&str]) -> Self {
        let home = tempfile::tempdir().unwrap();
        let info = vault_core::init(home.path()).unwrap();
        let token = info.config.token.clone();

        {
            let mut vault = Vault::open(home.path()).unwrap();
            vault
                .add_document(NewDocument {
                    id: "stack-react".to_string(),
                    title: "Aturan Stack React".to_string(),
                    kind: DocType::Profile,
                    tags: vec!["react".to_string(), "coding".to_string()],
                    body: REACT_BODY.to_string(),
                    project: None,
                })
                .unwrap();
            vault
                .add_document(NewDocument {
                    id: "rahasia".to_string(),
                    title: "Catatan Rahasia".to_string(),
                    kind: DocType::Profile,
                    tags: vec!["react".to_string()],
                    body: SECRET_BODY.to_string(),
                    project: None,
                })
                .unwrap();
        }

        let port = free_port();
        let allowed_toml = allowed
            .iter()
            .map(|id| format!("{id:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        fs::write(
            home.path().join("config.toml"),
            format!("port = {port}\ntoken = {token:?}\nallowed_extensions = [{allowed_toml}]\n"),
        )
        .unwrap();

        let mut child = Command::new(env!("CARGO_BIN_EXE_cortex"))
            .env("CORTEX_HOME", home.path())
            .arg("serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("gagal menjalankan cortex serve");

        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                panic!("cortex serve berhenti lebih awal: {status}");
            }
            if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("cortex serve tidak siap di {addr}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        Self {
            child,
            home,
            port,
            token,
        }
    }

    fn url(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    async fn connect(&self, origin: Option<&str>) -> Result<Ws, WsError> {
        connect_url(&self.url(), origin).await
    }

    async fn connect_authed(&self) -> Ws {
        let mut ws = self.connect(Some(&origin(EXT))).await.unwrap();
        hello(&mut ws, &self.token).await;
        call(
            &mut ws,
            0,
            "search_vault",
            json!({"query": "react"}),
            &["stack-react"],
        )
        .await
        .text();
        ws
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn origin(extension_id: &str) -> String {
    format!("chrome-extension://{extension_id}")
}

fn free_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

async fn connect_url(url: &str, origin: Option<&str>) -> Result<Ws, WsError> {
    let mut request = url.into_client_request().unwrap();
    request.headers_mut().remove("origin");
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("Origin", HeaderValue::from_str(origin).unwrap());
    }
    connect_async(request).await.map(|(ws, _)| ws)
}

async fn expect_forbidden(server: &Server, origin: Option<&str>) {
    match server.connect(origin).await {
        Err(WsError::Http(response)) => {
            assert_eq!(response.status().as_u16(), 403, "origin: {origin:?}");
        }
        Ok(_) => panic!("handshake seharusnya ditolak untuk origin {origin:?}"),
        Err(other) => panic!("error tidak terduga untuk origin {origin:?}: {other}"),
    }
}

async fn send_json(ws: &mut Ws, value: Value) {
    ws.send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn send_raw(ws: &mut Ws, text: &str) {
    ws.send(Message::Text(text.to_string().into()))
        .await
        .unwrap();
}

async fn recv_json(ws: &mut Ws) -> Value {
    let frame = timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("timeout menunggu balasan server")
        .expect("koneksi ditutup sebelum balasan")
        .expect("error websocket");
    match frame {
        Message::Text(text) => serde_json::from_str(text.as_str()).unwrap(),
        other => panic!("bukan pesan teks: {other:?}"),
    }
}

async fn hello(ws: &mut Ws, token: &str) {
    send_json(ws, json!({"type": "hello", "token": token})).await;
}

struct Reply {
    value: Value,
}

impl Reply {
    fn text(&self) -> String {
        self.value["text"].as_str().unwrap().to_string()
    }
}

async fn call_raw(ws: &mut Ws, message: Value) -> Reply {
    send_json(ws, message).await;
    Reply {
        value: recv_json(ws).await,
    }
}

async fn call(ws: &mut Ws, id: u64, command: &str, params: Value, scope: &[&str]) -> Reply {
    let reply = call_raw(
        ws,
        json!({"type": "call", "id": id, "command": command, "params": params, "scope": scope}),
    )
    .await;
    assert_eq!(reply.value["type"], "result");
    assert_eq!(reply.value["id"], id);
    assert_eq!(reply.value["ok"], true, "call gagal: {}", reply.value);
    reply
}

async fn call_error(ws: &mut Ws, id: u64, command: &str, params: Value, scope: &[&str]) -> String {
    let reply = call_raw(
        ws,
        json!({"type": "call", "id": id, "command": command, "params": params, "scope": scope}),
    )
    .await;
    assert_eq!(reply.value["type"], "result");
    assert_eq!(reply.value["id"], id);
    assert_eq!(
        reply.value["ok"], false,
        "call seharusnya gagal: {}",
        reply.value
    );
    let text = reply.text();
    assert!(!text.is_empty());
    assert!(!text.contains('\n'), "error harus satu baris: {text:?}");
    text
}

async fn expect_closed(ws: &mut Ws) {
    let closed = timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => continue,
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "koneksi seharusnya ditutup oleh server");
}

#[tokio::test]
async fn handshake_rejects_missing_or_wrong_origin() {
    let server = Server::start(&[EXT]);

    expect_forbidden(&server, None).await;
    expect_forbidden(&server, Some("https://evil.example")).await;
    expect_forbidden(&server, Some(&format!("http://127.0.0.1:{}", server.port))).await;
    expect_forbidden(&server, Some("null")).await;
    expect_forbidden(&server, Some(&origin(OTHER_EXT))).await;
    expect_forbidden(&server, Some(&format!("{}.evil", origin(EXT)))).await;
    expect_forbidden(&server, Some(&format!("{}/", origin(EXT)))).await;
    expect_forbidden(&server, Some(&format!("{EXT}.evil"))).await;

    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    hello(&mut ws, &server.token).await;
    let reply = call(
        &mut ws,
        1,
        "search_vault",
        json!({"query": "react"}),
        &["stack-react"],
    )
    .await;
    assert!(reply.text().contains("stack-react"));
}

#[tokio::test]
async fn handshake_rejects_everything_when_no_extension_is_paired() {
    let server = Server::start(&[]);
    expect_forbidden(&server, None).await;
    expect_forbidden(&server, Some(&origin(EXT))).await;
}

#[tokio::test]
async fn first_message_must_be_hello_with_correct_token() {
    let server = Server::start(&[EXT]);
    let call_message = json!({
        "type": "call",
        "id": 1,
        "command": "read_context",
        "params": {"id": "stack-react"},
        "scope": ["stack-react"]
    });

    // call sebelum hello
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    send_json(&mut ws, call_message.clone()).await;
    expect_closed(&mut ws).await;

    // token salah (panjang sama, satu karakter berbeda)
    let mut wrong_same_len = server.token.clone().into_bytes();
    let last = wrong_same_len.last_mut().unwrap();
    *last = if *last == b'0' { b'1' } else { b'0' };
    let wrong_same_len = String::from_utf8(wrong_same_len).unwrap();
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    hello(&mut ws, &wrong_same_len).await;
    expect_closed(&mut ws).await;

    // token salah (beda panjang)
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    hello(&mut ws, "token-pendek").await;
    expect_closed(&mut ws).await;

    // hello tanpa token
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    send_json(&mut ws, json!({"type": "hello"})).await;
    expect_closed(&mut ws).await;

    // JSON rusak sebagai pesan pertama
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    send_raw(&mut ws, "bukan json").await;
    expect_closed(&mut ws).await;

    // tipe pesan tidak dikenal sebagai pesan pertama
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    send_json(&mut ws, json!({"type": "ping"})).await;
    expect_closed(&mut ws).await;

    // server tetap melayani koneksi dengan token benar
    let mut ws = server.connect_authed().await;
    let reply = call(
        &mut ws,
        9,
        "read_context",
        json!({"id": "stack-react"}),
        &["stack-react"],
    )
    .await;
    assert_eq!(reply.text(), REACT_BODY);
}

#[tokio::test]
async fn broken_message_or_second_hello_closes_connection() {
    let server = Server::start(&[EXT]);

    let mut ws = server.connect_authed().await;
    send_raw(&mut ws, "{tidak valid").await;
    expect_closed(&mut ws).await;

    let mut ws = server.connect_authed().await;
    hello(&mut ws, &server.token).await;
    expect_closed(&mut ws).await;

    let mut ws = server.connect_authed().await;
    send_json(&mut ws, json!({"type": "unknown"})).await;
    expect_closed(&mut ws).await;

    let mut ws = server.connect_authed().await;
    send_json(
        &mut ws,
        json!({"type": "call", "id": 5, "command": "search_vault", "params": {"query": "react"}}),
    )
    .await;
    let value = recv_json(&mut ws).await;
    assert_eq!(value["ok"], true);
    assert_eq!(value["text"], "Tidak ada hasil.");
}

#[tokio::test]
async fn search_vault_and_read_context_enforce_scope_on_daemon() {
    let server = Server::start(&[EXT]);
    let mut ws = server.connect_authed().await;

    // search_vault hanya mengembalikan dokumen dalam scope.
    let reply = call(
        &mut ws,
        1,
        "search_vault",
        json!({"query": "react"}),
        &["stack-react"],
    )
    .await;
    let text = reply.text();
    assert!(text.starts_with("- stack-react — Aturan Stack React: "));
    assert!(text.contains("React"));
    assert!(!text.contains("rahasia"));
    assert!(!text.contains("Rahasia"));
    assert_eq!(text.lines().count(), 1);

    // dua dokumen dalam scope → dua baris, satu baris per hit.
    let reply = call(
        &mut ws,
        2,
        "search_vault",
        json!({"query": "react"}),
        &["stack-react", "rahasia"],
    )
    .await;
    let text = reply.text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines
        .iter()
        .any(|line| line.starts_with("- stack-react — ")));
    assert!(lines
        .iter()
        .any(|line| line.starts_with("- rahasia — Catatan Rahasia: ")));

    // scope kosong, id tidak ada, atau id tidak valid → tidak ada hasil.
    for scope in [vec![], vec!["tidak-ada"], vec!["../evil"], vec!["UPPER"]] {
        let reply = call(
            &mut ws,
            3,
            "search_vault",
            json!({"query": "react"}),
            &scope,
        )
        .await;
        assert_eq!(reply.text(), "Tidak ada hasil.", "scope: {scope:?}");
    }

    // query tanpa hasil.
    let reply = call(
        &mut ws,
        4,
        "search_vault",
        json!({"query": "zzzz-tidak-ada"}),
        &["rahasia"],
    )
    .await;
    assert_eq!(reply.text(), "Tidak ada hasil.");

    // read_context di luar scope ditolak tanpa membaca isi.
    let error = call_error(
        &mut ws,
        5,
        "read_context",
        json!({"id": "rahasia"}),
        &["stack-react"],
    )
    .await;
    assert_eq!(error, "akses ditolak: \"rahasia\" di luar scope");
    assert!(!error.contains("Rahasia"));

    let error = call_error(
        &mut ws,
        6,
        "read_context",
        json!({"id": "stack-react"}),
        &[],
    )
    .await;
    assert_eq!(error, "akses ditolak: \"stack-react\" di luar scope");

    let error = call_error(
        &mut ws,
        7,
        "read_context",
        json!({"id": "stack-react"}),
        &["rahasia"],
    )
    .await;
    assert_eq!(error, "akses ditolak: \"stack-react\" di luar scope");

    // read_context dalam scope mengembalikan body saja.
    let reply = call(
        &mut ws,
        8,
        "read_context",
        json!({"id": "stack-react"}),
        &["stack-react"],
    )
    .await;
    assert_eq!(reply.text(), REACT_BODY);
    assert!(!reply.text().contains("---"));
    assert!(!reply.text().contains("title:"));

    let reply = call(
        &mut ws,
        9,
        "read_context",
        json!({"id": "rahasia"}),
        &["rahasia"],
    )
    .await;
    assert_eq!(reply.text(), SECRET_BODY);

    // dokumen tidak ada dan path traversal tetap ditolak walau id ada di scope.
    let missing = call_error(
        &mut ws,
        10,
        "read_context",
        json!({"id": "hilang"}),
        &["hilang"],
    )
    .await;
    assert!(missing.contains("tidak ditemukan"), "pesan: {missing}");

    let traversal = call_error(
        &mut ws,
        11,
        "read_context",
        json!({"id": "../evil"}),
        &["../evil"],
    )
    .await;
    assert!(traversal.contains("id tidak valid"), "pesan: {traversal}");
}

#[tokio::test]
async fn save_memory_always_goes_to_inbox_and_stays_unreadable() {
    let server = Server::start(&[EXT]);
    let mut ws = server.connect_authed().await;

    let reply = call(
        &mut ws,
        1,
        "save_memory",
        json!({
            "title": "Gaya santai",
            "content": "Gunakan bahasa santai.",
            "project": "snapback"
        }),
        &["stack-react"],
    )
    .await;
    let text = reply.text();
    let prefix = "Masuk Inbox, menunggu persetujuan (id: ";
    let inbox_id = text
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| panic!("format hasil save_memory tak terduga: {text:?}"))
        .to_string();
    assert!(!inbox_id.is_empty());

    let listing = Vault::open(server.home.path())
        .unwrap()
        .list_inbox()
        .unwrap();
    assert_eq!(listing.items.len(), 1);
    let item = &listing.items[0];
    assert_eq!(item.id, inbox_id);
    assert_eq!(item.title, "Gaya santai");
    assert_eq!(item.project.as_deref(), Some("snapback"));
    assert_eq!(item.body, "Gunakan bahasa santai.");

    // Usulan tidak membuat dokumen dan tidak masuk indeks pencarian.
    assert!(!server.home.path().join("profiles/gaya-santai.md").exists());
    assert!(!server.home.path().join("projects/gaya-santai.md").exists());
    let reply = call(
        &mut ws,
        2,
        "search_vault",
        json!({"query": "santai"}),
        &["stack-react", "rahasia", &inbox_id],
    )
    .await;
    assert_eq!(reply.text(), "Tidak ada hasil.");

    // Isi Inbox tidak bisa dibaca lewat read_context walau id-nya ada di scope.
    let error = call_error(
        &mut ws,
        3,
        "read_context",
        json!({"id": inbox_id}),
        &[inbox_id.as_str()],
    )
    .await;
    assert!(error.contains("tidak ditemukan"), "pesan: {error}");
    assert!(!error.contains("santai"));

    // Tanpa project tetap masuk Inbox.
    let reply = call(
        &mut ws,
        4,
        "save_memory",
        json!({"title": "Keputusan database", "content": "Pakai SQLite dan FTS5."}),
        &[],
    )
    .await;
    assert!(reply.text().starts_with(prefix));
    let listing = Vault::open(server.home.path())
        .unwrap()
        .list_inbox()
        .unwrap();
    assert_eq!(listing.items.len(), 2);
    assert!(listing
        .items
        .iter()
        .any(|item| item.title == "Keputusan database" && item.project.is_none()));

    // scope tidak membatasi save_memory; yang dilindungi adalah Inbox.
    assert!(!server
        .home
        .path()
        .join("profiles/keputusan-database.md")
        .exists());
}

#[tokio::test]
async fn invalid_command_or_params_return_single_line_error_and_keep_connection() {
    let server = Server::start(&[EXT]);
    let mut ws = server.connect_authed().await;

    let error = call_error(&mut ws, 1, "run_shell", json!({"cmd": "whoami"}), &[]).await;
    assert_eq!(error, "perintah tidak dikenal: run_shell");

    let error = call_error(&mut ws, 2, "read_context", json!({}), &["stack-react"]).await;
    assert!(
        error.starts_with("parameter tidak valid:"),
        "pesan: {error}"
    );

    let error = call_error(
        &mut ws,
        3,
        "search_vault",
        json!({"query": 123}),
        &["stack-react"],
    )
    .await;
    assert!(
        error.starts_with("parameter tidak valid:"),
        "pesan: {error}"
    );

    let error = call_error(&mut ws, 4, "search_vault", json!({}), &["stack-react"]).await;
    assert!(
        error.starts_with("parameter tidak valid:"),
        "pesan: {error}"
    );

    let error = call_error(
        &mut ws,
        5,
        "save_memory",
        json!({"title": "Hanya judul"}),
        &[],
    )
    .await;
    assert!(
        error.starts_with("parameter tidak valid:"),
        "pesan: {error}"
    );

    let error = call_error(
        &mut ws,
        6,
        "save_memory",
        json!({"title": "   ", "content": "isi"}),
        &[],
    )
    .await;
    assert_eq!(error, "judul tidak boleh kosong");

    let error = call_error(
        &mut ws,
        8,
        "save_memory",
        json!({"title": "Judul", "content": "  "}),
        &[],
    )
    .await;
    assert_eq!(error, "konten tidak boleh kosong");

    // Koneksi tetap hidup setelah error parameter.
    let reply = call(
        &mut ws,
        7,
        "read_context",
        json!({"id": "stack-react"}),
        &["stack-react"],
    )
    .await;
    assert_eq!(reply.text(), REACT_BODY);
    assert!(server.home.path().join("inbox").is_dir());
}

#[tokio::test]
async fn pairing_new_extension_is_accepted_without_restart() {
    let server = Server::start(&[EXT]);
    expect_forbidden(&server, Some(&origin(OTHER_EXT))).await;

    let pair = Command::new(env!("CARGO_BIN_EXE_cortex"))
        .env("CORTEX_HOME", server.home.path())
        .args(["pair", OTHER_EXT])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        pair.status.success(),
        "pair gagal: {}",
        String::from_utf8_lossy(&pair.stderr)
    );
    assert!(String::from_utf8_lossy(&pair.stdout).contains("Extension terdaftar"));

    let mut ws = server.connect(Some(&origin(OTHER_EXT))).await.unwrap();
    hello(&mut ws, &server.token).await;
    let reply = call(
        &mut ws,
        1,
        "read_context",
        json!({"id": "rahasia"}),
        &["rahasia"],
    )
    .await;
    assert_eq!(reply.text(), SECRET_BODY);

    // Extension lama tetap boleh.
    let mut ws = server.connect(Some(&origin(EXT))).await.unwrap();
    hello(&mut ws, &server.token).await;
    let reply = call(
        &mut ws,
        1,
        "read_context",
        json!({"id": "stack-react"}),
        &["stack-react"],
    )
    .await;
    assert_eq!(reply.text(), REACT_BODY);

    // Extension lain yang tidak terdaftar tetap ditolak.
    expect_forbidden(&server, Some("chrome-extension://tidakterdaftar")).await;
}

#[tokio::test]
async fn config_without_allowed_extensions_runs_and_pairs_via_cli() {
    let home = tempfile::tempdir().unwrap();
    let info = vault_core::init(home.path()).unwrap();
    let port = free_port();
    fs::write(
        home.path().join("config.toml"),
        format!("port = {port}\ntoken = {:?}\n", info.config.token),
    )
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_cortex"))
        .env("CORTEX_HOME", home.path())
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            panic!("cortex serve berhenti lebih awal: {status}");
        }
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("cortex serve tidak siap di {addr}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let url = format!("ws://127.0.0.1:{port}");
    match connect_url(&url, Some(&origin(EXT))).await {
        Err(WsError::Http(response)) => assert_eq!(response.status().as_u16(), 403),
        other => panic!("seharusnya 403, hasil: {other:?}"),
    }

    let pair = Command::new(env!("CARGO_BIN_EXE_cortex"))
        .env("CORTEX_HOME", home.path())
        .args(["pair", EXT])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(pair.status.success());

    let mut ws = connect_url(&url, Some(&origin(EXT))).await.unwrap();
    hello(&mut ws, &info.config.token).await;
    let reply = call_raw(
        &mut ws,
        json!({"type": "call", "id": 1, "command": "search_vault", "params": {"query": "apa"}, "scope": ["stack-react"]}),
    )
    .await;
    assert_eq!(reply.value["ok"], true);
    assert_eq!(reply.text(), "Tidak ada hasil.");

    let _ = child.kill();
    let _ = child.wait();
    assert!(home.path().join("config.toml").is_file());
}

use std::future::Future;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_hdr_async, WebSocketStream};
use vault_core::{Config, SearchHit, Vault};

/// Batas waktu menunggu pesan `hello` pertama setelah handshake.
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Hello {
        token: String,
    },
    Call {
        id: u64,
        command: String,
        #[serde(default)]
        params: Value,
        #[serde(default)]
        scope: Vec<String>,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMessage {
    Result { id: u64, ok: bool, text: String },
}

#[derive(Debug, Deserialize)]
struct SearchVaultParams {
    query: String,
}

#[derive(Debug, Deserialize)]
struct ReadContextParams {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SaveMemoryParams {
    title: String,
    content: String,
    #[serde(default)]
    project: Option<String>,
}

struct ServerState {
    vault: Mutex<Vault>,
    root: PathBuf,
    token: String,
}

impl ServerState {
    fn new(vault: Vault, root: PathBuf, config: &Config) -> Self {
        Self {
            vault: Mutex::new(vault),
            root,
            token: config.token.clone(),
        }
    }
}

/// Menjalankan daemon WebSocket di `127.0.0.1:<port>`.
pub async fn run(root: PathBuf) -> Result<()> {
    let config = vault_core::load_config(&root)?;
    let vault = Vault::open(&root)?;
    let port = config.port;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| format!("gagal bind ke 127.0.0.1:{port}"))?;

    println!("Cortex serve mendengarkan di ws://127.0.0.1:{port}");
    if config.allowed_extensions.is_empty() {
        println!(
            "Peringatan: belum ada extension terdaftar. Jalankan `cortex pair <extension-id>`."
        );
    } else {
        println!("Extension terdaftar: {}", config.allowed_extensions.len());
    }

    let state = Arc::new(ServerState::new(vault, root, &config));
    run_with_listener(listener, state, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}

async fn run_with_listener<F>(
    listener: TcpListener,
    state: Arc<ServerState>,
    shutdown: F,
) -> Result<()>
where
    F: Future<Output = ()>,
{
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _peer)) => {
                        let state = Arc::clone(&state);
                        tokio::spawn(async move {
                            let _ = handle_connection(stream, state).await;
                        });
                    }
                    Err(err) => {
                        eprintln!("peringatan: gagal menerima koneksi: {err}");
                    }
                }
            }
        }
    }
    Ok(())
}

async fn handle_connection(stream: TcpStream, state: Arc<ServerState>) -> Result<()> {
    let root = state.root.clone();
    let ws = accept_hdr_async(stream, move |request: &Request, response: Response| {
        let origin = request
            .headers()
            .get("origin")
            .and_then(|value| value.to_str().ok());
        // Baca ulang config saat handshake supaya `cortex pair` berlaku tanpa restart.
        let origin_allowed = origin
            .and_then(|origin| origin.strip_prefix("chrome-extension://"))
            .is_some_and(|id| {
                vault_core::load_config(&root)
                    .map(|config| {
                        config
                            .allowed_extensions
                            .iter()
                            .any(|allowed| allowed == id)
                    })
                    .unwrap_or(false)
            });

        if origin_allowed {
            Ok(response)
        } else {
            let mut error = ErrorResponse::new(Some("origin tidak diizinkan".to_string()));
            *error.status_mut() = StatusCode::FORBIDDEN;
            Err(error)
        }
    })
    .await;

    let ws = match ws {
        Ok(ws) => ws,
        Err(_) => return Ok(()),
    };

    handle_authenticated(ws, state).await
}

async fn handle_authenticated(
    ws: WebSocketStream<TcpStream>,
    state: Arc<ServerState>,
) -> Result<()> {
    let (mut sink, mut stream) = ws.split();

    let first = timeout(HELLO_TIMEOUT, stream.next()).await;
    let Ok(Some(Ok(Message::Text(text)))) = first else {
        let _ = sink.send(Message::Close(None)).await;
        return Ok(());
    };

    let authenticated = match serde_json::from_str::<ClientMessage>(text.as_str()) {
        Ok(ClientMessage::Hello { token }) => {
            constant_time_eq(token.as_bytes(), state.token.as_bytes())
        }
        _ => false,
    };
    if !authenticated {
        let _ = sink.send(Message::Close(None)).await;
        return Ok(());
    }

    loop {
        let frame = match stream.next().await {
            Some(Ok(frame)) => frame,
            Some(Err(_)) | None => break,
        };

        match frame {
            Message::Text(text) => {
                let message: ClientMessage = match serde_json::from_str(text.as_str()) {
                    Ok(message) => message,
                    Err(_) => {
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                };

                match message {
                    ClientMessage::Hello { .. } => {
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                    ClientMessage::Call {
                        id,
                        command,
                        params,
                        scope,
                    } => {
                        let (ok, text) = dispatch(&state, &command, params, &scope).await;
                        let response = ServerMessage::Result { id, ok, text };
                        let json = serde_json::to_string(&response)?;
                        sink.send(Message::Text(json.into())).await?;
                    }
                }
            }
            Message::Ping(payload) => {
                sink.send(Message::Pong(payload)).await?;
            }
            Message::Close(_) => break,
            Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }

    Ok(())
}

async fn dispatch(
    state: &ServerState,
    command: &str,
    params: Value,
    scope: &[String],
) -> (bool, String) {
    match command {
        "search_vault" => {
            let params: SearchVaultParams = match serde_json::from_value(params) {
                Ok(params) => params,
                Err(err) => return (false, param_error(err)),
            };
            let vault = state.vault.lock().await;
            match vault.search_scoped(&params.query, scope) {
                Ok(hits) => (true, format_hits(&hits)),
                Err(err) => (false, one_line(&err.to_string())),
            }
        }
        "read_context" => {
            let params: ReadContextParams = match serde_json::from_value(params) {
                Ok(params) => params,
                Err(err) => return (false, param_error(err)),
            };
            if !scope.iter().any(|allowed| allowed == &params.id) {
                return (
                    false,
                    format!("akses ditolak: {:?} di luar scope", params.id),
                );
            }
            let vault = state.vault.lock().await;
            match vault.read_context(&params.id) {
                Ok(doc) => (true, doc.body),
                Err(err) => (false, one_line(&err.to_string())),
            }
        }
        "save_memory" => {
            let params: SaveMemoryParams = match serde_json::from_value(params) {
                Ok(params) => params,
                Err(err) => return (false, param_error(err)),
            };
            let vault = state.vault.lock().await;
            match vault.save_memory(&params.title, &params.content, params.project.as_deref()) {
                Ok(item) => (
                    true,
                    format!("Masuk Inbox, menunggu persetujuan (id: {})", item.id),
                ),
                Err(err) => (false, one_line(&err.to_string())),
            }
        }
        other => (false, format!("perintah tidak dikenal: {other}")),
    }
}

fn format_hits(hits: &[SearchHit]) -> String {
    if hits.is_empty() {
        return "Tidak ada hasil.".to_string();
    }
    hits.iter()
        .map(|hit| format!("- {} — {}: {}", hit.id, hit.title, hit.snippet))
        .collect::<Vec<_>>()
        .join("\n")
}

fn param_error(err: serde_json::Error) -> String {
    format!("parameter tidak valid: {}", one_line(&err.to_string()))
}

fn one_line(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_prefix_is_extracted_exactly() {
        let allowed = ["abcdefghijklmnopabcdefghijklmnop".to_string()];
        let check = |origin: Option<&str>| {
            origin
                .and_then(|origin| origin.strip_prefix("chrome-extension://"))
                .is_some_and(|id| allowed.iter().any(|registered| registered == id))
        };
        assert!(check(Some(
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop"
        )));
        assert!(!check(None));
        assert!(!check(Some(
            "chrome-extension://abcdefghijklmnopabcdefghijklonop"
        )));
        assert!(!check(Some("https://abcdefghijklmnopabcdefghijklmnop")));
        assert!(!check(Some(
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop.evil"
        )));
        assert!(!check(Some("null")));
    }

    #[test]
    fn constant_time_eq_compares_values() {
        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn hits_are_formatted_one_per_line() {
        let hits = vec![SearchHit {
            id: "stack-react".to_string(),
            title: "Aturan Stack React".to_string(),
            snippet: "Pakai [TypeScript].".to_string(),
        }];
        assert_eq!(
            format_hits(&hits),
            "- stack-react — Aturan Stack React: Pakai [TypeScript]."
        );
        assert_eq!(format_hits(&[]), "Tidak ada hasil.");
    }

    #[test]
    fn one_line_collapses_whitespace() {
        assert_eq!(
            one_line("baris satu\nbaris dua\t x"),
            "baris satu baris dua x"
        );
    }
}

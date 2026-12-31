# Cortex

Brankas konteks lokal untuk AI: simpan gaya bahasa, aturan coding, profil, dan konteks project sebagai Markdown, lalu pakai ulang di AI mana pun.

Status: **Tahap 1 dan 2 selesai** (`vault-core`, CLI, `cortex pair`, `cortex serve` + keamanan WebSocket). Tahap 3-8 (extension, adapter, MCP, `sync`, launcher) belum dikerjakan dan mengikuti urutan di [RANCANGAN-cortex.md](RANCANGAN-cortex.md).

[![CI](https://github.com/yuwanch3/Cortex/actions/workflows/ci.yml/badge.svg)](https://github.com/yuwanch3/Cortex/actions/workflows/ci.yml)

## Prinsip

- Markdown adalah sumber data; SQLite (`index.db`) hanya indeks dan bisa dibangun ulang dengan `cortex reindex`.
- Data tersimpan di komputer pengguna, tanpa akun dan tanpa server.
- AI hanya boleh mengusulkan simpanan lewat Inbox; manusia yang menyetujui.
- Tidak ada perintah shell dan tidak ada akses file di luar vault.
- Jangan menyimpan password, API key, atau data rahasia.

## Struktur

```text
cortex/
├── .github/workflows/ci.yml    # CI: fmt, clippy, test, build release
├── Cargo.toml                  # workspace
├── crates/
│   ├── vault-core/             # baca/tulis Markdown, indeks, pencarian, inbox, config/pair
│   └── cortex/                 # binary CLI `cortex`
│       ├── src/
│       │   ├── main.rs
│       │   ├── cli.rs
│       │   └── serve.rs        # daemon WebSocket: cek Origin, token, scope
│       └── tests/
│           ├── cli.rs
│           └── serve.rs
├── docs/decisions.md
├── RANCANGAN-cortex.md
└── README.md
```

## Lokasi data

Default: `~/.cortex/` (`%USERPROFILE%\.cortex` di Windows). Bisa diganti lewat environment variable `CORTEX_HOME`.

```text
~/.cortex/
├── profiles/      # contoh: stack-react.md
├── projects/      # contoh: snapback.md
├── inbox/         # usulan yang belum disetujui
├── index.db       # indeks FTS5; boleh dihapus lalu `cortex reindex`
└── config.toml    # port, token, allowed_extensions
```

Contoh dokumen:

```markdown
---
id: stack-react
title: Aturan Stack React
type: profile
tags:
- react
- coding
updated: 2026-12-31
---

- Pakai TypeScript.
- Komponen fungsional saja.
```

Aturan:

- `id` hanya huruf kecil, angka, dan `-` (maksimal 64 karakter). Perintah selalu memakai `id`, bukan path file.
- Satu dokumen maksimal 32 KB (file Markdown utuh).
- `list` dan `search` membaca indeks. Setelah mengedit file Markdown secara manual, jalankan `cortex reindex`.

## CLI

```text
cortex init
cortex pair <extension-id>
cortex add <id> [--title <judul>] [--type profile|project] [--tags a,b] [--content <teks>]
cortex list
cortex search <kata...>
cortex show <id>
cortex copy <id>
cortex inbox
cortex approve <n>
cortex reject <n>
cortex reindex
cortex serve
```

Contoh:

```powershell
cortex init
cortex add stack-react --title "Aturan Stack React" --tags react,coding --content "- Pakai TypeScript.`n- Komponen fungsional saja."
cortex add snapback --type project --title "Project Snapback"

# Konten dari stdin
Get-Content .\catatan.md -Raw | cortex add catatan --title "Catatan"

cortex list
cortex search react
cortex show stack-react
cortex copy stack-react

cortex inbox
cortex approve 1
cortex reject 2

cortex reindex

# Daftarkan ID extension lalu jalankan daemon
cortex pair abcdefghijklmnopabcdefghijklmnop
cortex serve
```

Catatan perilaku:

- `init` membuat folder, token acak 64 karakter heksadesimal, dan `config.toml` (`port = 17890`). Aman dijalankan berulang; token yang sudah ada tidak diubah.
- `add` membuat dokumen baru dan menolak id yang sudah ada. Jika `--title` tidak diisi, judul memakai `id`. Jika `--content` tidak diisi dan stdin bukan terminal, isi dibaca dari stdin.
- `show` menampilkan file Markdown mentah (termasuk frontmatter). `copy` menyalin isi dokumen saja ke clipboard.
- `search` mencocokkan semua kata pada judul, isi, dan tag; maksimal 5 hasil.
- `inbox` menampilkan usulan bernomor mulai dari 1. `approve <n>` membuat dokumen baru di `profiles/` (atau `projects/` jika usulan punya `project`) dengan id dari slug judul; id unik mendapat akhiran `-2`, `-3`, dan seterusnya. `reject <n>` menghapus usulan.
- `pair <extension-id>` mendaftarkan ID extension ke `allowed_extensions` di `config.toml`. ID hanya huruf kecil, angka, dan `-` (1-128 karakter). Perintah ini idempoten; menjalankan ulang ID yang sama tidak menggandakan entri. Perintah ini belum mengisi Inbox; usulan masuk lewat `save_memory` di daemon.
- `serve` membaca `config.toml`, membuka vault, lalu mendengarkan WebSocket di `127.0.0.1:<port>`. Berhenti dengan Ctrl-C.

## Daemon WebSocket (Tahap 2)

`cortex serve` hanya untuk browser extension (Tahap 3). Belum ada extension di repo ini; protokol di bawah diuji langsung dengan klien WebSocket.

### Keamanan

- Hanya bind ke `127.0.0.1` (loopback), bukan `0.0.0.0`.
- Handshake HTTP wajib menyertakan header `Origin: chrome-extension://<id terdaftar>` yang cocok persis dengan salah satu entri `allowed_extensions`. Tanpa `Origin`, `Origin` situs web, `null`, ID lain, atau ID dengan tambahan karakter ditolak dengan **HTTP 403**.
- Setelah handshake, pesan pertama wajib `{"type":"hello","token":"..."}` dalam 10 detik. Token dibandingkan constant-time. Token salah, pesan pertama bukan `hello`, JSON rusak, atau timeout → server mengirim Close dan menutup koneksi tanpa membalas.
- JSON rusak atau `hello` kedua setelah terautentikasi → koneksi ditutup.
- `allowed_extensions` dibaca ulang dari `config.toml` setiap handshake, jadi `cortex pair` langsung berlaku tanpa restart. Perubahan `token` dan `port` memerlukan restart `cortex serve`.

### Protokol

```json
{"type":"hello","token":"..."}
{"type":"call","id":1,"command":"read_context","params":{"id":"stack-react"},"scope":["stack-react"]}
{"type":"result","id":1,"ok":true,"text":"..."}
```

`scope` adalah daftar id dokumen yang boleh dilihat AI di sesi itu. `id` pada `call` dikembalikan apa adanya pada `result`.

| Perintah | `params` | Hasil `ok: true` |
|---|---|---|
| `search_vault` | `query` | Satu baris per hit `- <id> — <judul>: <cuplikan>`, maksimal 5, hanya dari `scope`; jika kosong `Tidak ada hasil.` |
| `read_context` | `id` | Body dokumen saja (tanpa frontmatter), hanya jika `id` ada di `scope` |
| `save_memory` | `title`, `content`, `project` (opsional) | `Masuk Inbox, menunggu persetujuan (id: <id>)` |

Aturan:

- **Scope ditegakkan daemon**, bukan hanya extension. `search_vault` memfilter `id` di query SQL (`Vault::search_scoped`); `read_context` menolak sebelum membaca dengan `ok: false` dan teks `akses ditolak: "<id>" di luar scope`. Scope kosong berarti tidak ada hasil/akses. `save_memory` tidak dibatasi scope.
- `save_memory` selalu menulis ke Inbox; tidak membuat dokumen, tidak masuk indeks, dan tidak bisa dibaca lewat `read_context` maupun `search_vault`.
- Perintah lain ditolak dengan `perintah tidak dikenal: <nama>`; tidak ada akses shell.
- Parameter tidak valid, id tidak valid, dokumen tidak ada, atau ukuran melampaui batas → `result` dengan `ok: false` dan teks error satu baris; koneksi tetap terbuka.
- Frame `ping` dibalas `pong`; frame biner diabaikan.

## Build dan test

```powershell
cargo build --release
cargo test --workspace
```

Di Windows tanpa linker MSVC, gunakan toolchain GNU yang sudah terpasang dan pastikan `gcc` (misalnya winlibs/mingw) ada di `PATH`:

```powershell
$env:PATH = "C:\tools\winlibs\mingw64\bin;" + $env:PATH
cargo +stable-x86_64-pc-windows-gnu test --workspace
```

Setiap push dan pull request menjalankan GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, dan `cargo build --workspace --release` di `ubuntu-latest` dan `windows-latest`. Binary `cortex` hasil build release diunggah sebagai artifact workflow.

## Tahapan

| Tahap | Isi | Status |
|---|---|---|
| 1 | `vault-core` + CLI | selesai |
| 2 | `cortex serve` + keamanan | selesai |
| 3 | Extension + adapter Claude | belum |
| 4 | Adapter ChatGPT | belum |
| 5 | Adapter Gemini | belum |
| 6 | MCP + `sync` | belum |
| 7 | Sisipkan manual + klik kanan | belum |
| 8 | Launcher Tauri (opsional) | belum |

Keputusan implementasi yang menyempurnakan atau menyimpang dari rancangan dicatat di [docs/decisions.md](docs/decisions.md).

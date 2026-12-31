# Cortex

Brankas konteks lokal untuk AI: simpan gaya bahasa, aturan coding, profil, dan konteks project sebagai Markdown, lalu pakai ulang di AI mana pun.

Status: **Tahap 1 dan 2 selesai** (`vault-core`, CLI, `cortex pair`, `cortex serve` + keamanan WebSocket). **Tahap 3** (extension browser + adapter Claude) sudah diimplementasikan dan diuji dengan fixture HTML asli `claude.ai`; verifikasi manual tiga perintah di `claude.ai` belum dicatat. Tahap 4-8 (adapter ChatGPT/Gemini, MCP, `sync`, sisip manual/klik kanan, launcher) belum dikerjakan dan mengikuti urutan di [RANCANGAN-cortex.md](RANCANGAN-cortex.md).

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
├── .github/workflows/ci.yml    # CI: Rust (fmt, clippy, test, build) + extension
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
├── extension/                  # extension browser (WXT + TypeScript, MV3)
│   ├── entrypoints/
│   │   ├── background.ts       # WebSocket ke daemon, token, validasi call
│   │   ├── chat.content.ts     # loop di halaman chat, heartbeat, panel
│   │   └── popup/              # UI pairing, token, port, scope, aktivasi
│   ├── src/
│   │   ├── adapters/           # types.ts, claude.ts, index.ts
│   │   ├── content/ui.ts       # panel status, Stop, error + salin
│   │   ├── loop.ts             # state machine loop Vault
│   │   ├── parser.ts           # parser blok perintah
│   │   ├── protocol.ts         # tipe & format pesan
│   │   └── settings.ts
│   ├── tests/                  # Vitest + fixture HTML claude.ai
│   ├── package.json
│   └── wxt.config.ts
├── docs/
│   ├── decisions.md
│   └── claude-*.html           # potongan HTML asli claude.ai untuk selector
├── CHANGELOG.md                # ringkasan perubahan tiap versi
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

`cortex serve` dipakai oleh extension browser di `extension/` (Tahap 3). Protokol di bawah diuji dengan klien WebSocket dan oleh daemon; extension memakai protokol yang sama.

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

## Extension browser (Tahap 3)

Extension ada di `extension/` (WXT 0.21.5, TypeScript, Manifest V3) dan hanya mendukung `claude.ai` pada tahap ini. Izin extension: `storage`, dengan `host_permissions` `https://claude.ai/*` dan `http://127.0.0.1/*`.

### Build dan pasang (unpacked)

Butuh Node 22 atau lebih baru.

```powershell
cd extension
npm ci
npm run typecheck
npm test
npm run build
```

Hasil build ada di `extension/.output/chrome-mv3`. Pasang lewat `chrome://extensions`: aktifkan **Developer mode** → **Load unpacked** → pilih folder tersebut.

### Alur pemakaian

1. Buka popup extension, salin ID extension, lalu jalankan `cortex pair <id>` di terminal.
2. Jalankan `cortex serve` (biarkan terminal tetap terbuka).
3. Di popup, tempel token dari `config.toml` (`~/.cortex/config.toml`), isi port (default `17890`), klik **Simpan**, lalu **Tes koneksi**. Token disimpan di `chrome.storage.local` dan hanya dipakai background; token tidak pernah dikirim ke content script.
4. Isi **Scope Vault** dengan id dokumen yang boleh dibaca AI, dipisah koma atau baris baru (lihat `cortex list`). Popup menolak scope kosong dan id yang bukan `[a-z0-9-]{1,64}`. Karena protokol belum punya perintah daftar dokumen, scope ditulis manual.
5. Buka halaman chat `claude.ai`, buka popup, lalu klik **Aktifkan Vault**. Extension menyisipkan instruksi awal ke kotak chat dan mengirimnya.
6. Saat Vault aktif, panel mengambang di kanan bawah menampilkan status, tombol **Stop**, dan pesan error dengan tombol **Salin ke clipboard**. **Nonaktifkan** di popup menghentikan loop di tab itu.

Aturan loop:

- Hanya berjalan setelah **Aktifkan Vault** di tab tersebut. Balasan AI yang sudah ada sebelum aktivasi diabaikan sampai muncul giliran balasan baru.
- Hanya membaca balasan AI terakhir setelah AI selesai menghasilkan (`!isGenerating()`) dan teksnya stabil 800 ms.
- Blok perintah adalah blok kode yang isinya tepat satu objek JSON dengan `command` string. Instruksi awal memuat contoh persis ketiga perintah (`{"command":"search_vault","query":"..."}`, `{"command":"read_context","id":"..."}`, `{"command":"save_memory","title":"...","content":"...","project":"..."}`). Jika ada lebih dari satu perintah dalam satu balasan, tidak ada yang dijalankan dan extension mengirim error `[CORTEX RESULT: parser, error]`.
- Blok berlabel `cortex` yang bukan perintah valid, JSON dengan `command` bukan string, atau JSON yang memakai nama perintah (`search_vault`, `read_context`, `save_memory`) sebagai key di level atas tidak dieksekusi; extension mengirim `[CORTEX RESULT: parser, error]` berisi format yang benar dan contoh ketiga perintah. Blok lain yang tidak berlabel `cortex` diabaikan. Jika ada satu perintah valid sekaligus blok rusak, tidak ada yang dijalankan dan error format dikirim.
- Perintah hanya `search_vault`, `read_context`, dan `save_memory`; parameter divalidasi di extension dan daemon. Error dari parser atau daemon dikirim balik ke chat sebagai `[CORTEX RESULT: <cmd>, error]` satu baris.
- Satu perintah dijalankan sekali per percakapan + giliran + isi. Maksimal 5 perintah berturut-turut per pesan pengguna, termasuk balasan salah format (error parser) yang dikirim balik ke AI; setelah kuota habis, balasan berikutnya dijawab sekali dengan error batas tanpa dieksekusi sampai pengguna mengirim pesan baru.
- **Stop** membatalkan hasil operasi yang masih berjalan; hasil yang terlambat tidak diketik ke chat.
- Jika gagal mengetik atau mengirim ke chat, panel menampilkan error dan teks untuk disalin manual.
- Scope dikirim di setiap panggilan dan tetap ditegakkan daemon. `save_memory` selalu masuk Inbox dan baru bisa dibaca AI setelah `cortex approve`.

### Adapter Claude dan batasan

Selector diambil dari HTML asli `claude.ai` (`docs/claude-selesai.html`, `docs/claude-menjawab.html`) dan diuji ulang di `extension/tests/claude.test.ts` dengan fixture jsdom. Atribut yang dipakai antara lain `data-testid` untuk editor (`chat-input`), tombol kirim (`chat-input-send`), tombol stop (`chat-input-stop`), pesan pengguna (`user-message`), pesan AI (`assistant-message`), `data-turn-key`, `data-reply-words`, `data-is-streaming`, serta blok kode `pre > code`. Label blok kode diambil dari `[role="group"] [data-chrome]`, lalu fallback class `language-*`, lalu `aria-label` berbentuk `"<label> code"`.

Teks diketik dengan memilih seluruh isi editor lalu `document.execCommand('insertText')` (fallback event `paste` `text/plain`), dan tombol kirim ditunggu sampai aktif sebelum diklik. Tampilan situs AI bisa berubah kapan saja; jika Claude mengubah DOM-nya, adapter perlu diperbarui dan diverifikasi ulang di halaman asli.

### Verifikasi manual di `claude.ai`

CI tidak memiliki sesi login `claude.ai`, jadi tiga perintah harus diverifikasi manual:

1. Siapkan dokumen di vault dan scope yang memuatnya; jalankan `cortex serve`; muat ulang tab `claude.ai` setelah memasang/membangun ulang extension.
2. Isi token/port, **Simpan**, **Tes koneksi**, lalu **Aktifkan Vault**.
3. Minta Claude memakai Cortex, lalu pastikan:
   - `search_vault` mengembalikan hasil dari scope dan Claude melanjutkan jawaban;
   - `read_context` mengembalikan isi dokumen dan Claude memakai isinya;
   - `save_memory` menghasilkan `Masuk Inbox, menunggu persetujuan (id: ...)`, terlihat di `cortex inbox`, dan belum terbaca AI sebelum di-approve.

## Build dan test

```powershell
cargo build --release
cargo test --workspace
```

Extension:

```powershell
cd extension
npm ci
npm run typecheck
npm test
npm run build
```

Di Windows tanpa linker MSVC, gunakan toolchain GNU yang sudah terpasang dan pastikan `gcc` (misalnya winlibs/mingw) ada di `PATH`:

```powershell
$env:PATH = "C:\tools\winlibs\mingw64\bin;" + $env:PATH
cargo +stable-x86_64-pc-windows-gnu test --workspace
```

Setiap push dan pull request menjalankan GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)):

- Job Rust di `ubuntu-latest` dan `windows-latest`: `cargo fmt --all -- --check` (Linux), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, dan `cargo build --workspace --release`. Binary `cortex` hasil build release diunggah sebagai artifact workflow.
- Job `extension` di `ubuntu-latest` dengan Node 22: `npm ci`, `npm run typecheck`, `npm test`, `npm run build`, lalu folder `.output/chrome-mv3` diunggah sebagai artifact `cortex-extension-chrome-mv3`.
- Job `release` hanya berjalan saat tag `v*` di-push; setelah job Rust dan extension sukses, CI membuat GitHub Release dengan aset build.

## Rilis

Hasil build setiap versi tersedia di tab [Releases](https://github.com/yuwanch3/Cortex/releases). Untuk tag `vX.Y.Z`, aset yang diunggah:

- `cortex-linux-x86_64` — binary CLI Linux.
- `cortex-windows-x86_64.exe` — binary CLI Windows.
- `cortex-extension-chrome-mv3.zip` — folder extension siap ekstrak lalu **Load unpacked** di `chrome://extensions`.

Rilis dibuat otomatis oleh CI saat tag `vX.Y.Z` di-push ke `main`. Keterangan rilis diambil dari bagian versi yang sesuai di [CHANGELOG.md](CHANGELOG.md) (`## [X.Y.Z]`), jadi tambahkan bagian versi baru di sana sebelum membuat tag:

```powershell
git tag -a v0.1.0 -m "Rilis v0.1.0"
git push origin v0.1.0
```

Job `release` juga idempoten: jika rilis untuk tag tersebut sudah ada, keterangan dan asetnya diperbarui.

## Tahapan

| Tahap | Isi | Status |
|---|---|---|
| 1 | `vault-core` + CLI | selesai |
| 2 | `cortex serve` + keamanan | selesai |
| 3 | Extension + adapter Claude | implementasi selesai; verifikasi manual `claude.ai` belum |
| 4 | Adapter ChatGPT | belum |
| 5 | Adapter Gemini | belum |
| 6 | MCP + `sync` | belum |
| 7 | Sisipkan manual + klik kanan | belum |
| 8 | Launcher Tauri (opsional) | belum |

Keputusan implementasi yang menyempurnakan atau menyimpang dari rancangan dicatat di [docs/decisions.md](docs/decisions.md).

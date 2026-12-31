# Keputusan Implementasi

Catatan keputusan yang menyempurnakan atau menyimpang dari `RANCANGAN-cortex.md`.

## 2026-12-31 — Tahap 1

### Penamaan Cortex

- Nama produk: **Cortex** (sebelumnya "Context Vault"). Nama file rancangan diganti menjadi `RANCANGAN-cortex.md`.
- Perintah CLI: `cortex` (sebelumnya `ctxv`).
- Direktori data default: `~/.cortex/` (sebelumnya `~/.context-vault/`).
- Penanda protokol untuk tahap berikutnya memakai nama baru: `[CORTEX RESULT: ...]` / `[AKHIR CORTEX RESULT]`, blok perintah ```` ```cortex ````, dan penanda sync `<!-- cortex:start -->` / `<!-- cortex:end -->`. Nama tool MCP tidak berubah: `search_vault`, `read_context`, `save_memory`.
- Environment variable `CORTEX_HOME` ditambahkan untuk mengganti lokasi vault (dipakai juga oleh test).

### Ruang lingkup

- Hanya Tahap 1 yang dikerjakan pada sesi ini: `vault-core` + CLI.
- Perintah `pair`, `serve`, `mcp`, dan `sync` belum dibuat karena termasuk Tahap 2 dan 6. Tidak ada perintah atau tool tambahan di luar rancangan.

### CLI

- `add` menerima flag `--title`, `--type <profile|project>`, `--tags a,b`, dan `--content`. Jika `--title` kosong, judul memakai `id`. Jika `--content` kosong dan stdin bukan terminal, isi dibaca dari stdin. `--content` memakai `allow_hyphen_values` agar isi Markdown yang diawali `-` bisa diberikan langsung.
- `show` menampilkan file Markdown mentah (termasuk frontmatter). `copy` menyalin body dokumen saja ke clipboard memakai crate `arboard`.
- `search` menerima satu atau beberapa kata sebagai argumen terpisah, digabung dengan spasi.
- `reindex` dan `init` melaporkan file yang dilewati ke stderr; file rusak tidak menggagalkan proses.
- `init` idempoten: jika `config.toml` sudah ada, token dan port dipertahankan. `init` juga menjalankan `reindex`.

### Format data

- Frontmatter YAML ditulis memakai `serde_yaml_ng` (pengganti `serde_yaml` yang sudah deprecated). Tag ditulis sebagai daftar YAML blok; daftar gaya flow (`[react, coding]`) tetap bisa dibaca.
- Field opsional `project` ditambahkan pada frontmatter dokumen hasil approval usulan yang punya `project`.
- Batas 32 KB dihitung dari ukuran file Markdown utuh (frontmatter + body), baik saat menulis maupun saat membaca/reindex.
- `id` dibatasi 1-64 karakter. `title` dan tag diringkas spasinya menjadi satu baris.
- Akhir baris body dinormalkan menjadi LF; spasi di awal/akhir body dipangkas. Frontmatter CRLF dan BOM UTF-8 tetap diterima saat parsing.
- Tanggal `updated` memakai tanggal lokal (`YYYY-MM-DD`); `created` di Inbox memakai RFC 3339 UTC.
- Nama `project` di Inbox dibersihkan spasinya dan dibatasi 100 karakter; project tidak dipakai sebagai path file.
- Jika id yang sama ada di `profiles/` dan `projects/`, `reindex` mengindeks file pertama (profiles) dan melewati duplikat; akses langsung ke id ambigu mengembalikan error.

### Inbox

- Format file Inbox: `inbox/<id>.md` dengan frontmatter `id`, `title`, `project` (opsional), `created`, `status: pending`, lalu body Markdown.
- `id` Inbox dibuat dari timestamp milidetik + 8 karakter heksadesimal acak.
- `approve <n>` selalu membuat dokumen baru, tidak menimpa atau menggabungkan dokumen lama:
  - tanpa `project` → `profiles/<slug-judul>.md`, `type: profile`;
  - dengan `project` → `projects/<slug-judul>.md`, `type: project`, dan field `project` diisi.
  - Jika id sudah dipakai, ditambahkan akhiran `-2`, `-3`, dan seterusnya.
- `reject <n>` menghapus file Inbox tanpa membuat dokumen.
- Nomor `n` pada `inbox`, `approve`, dan `reject` berbasis 1 sesuai urutan `created`.
- Inbox tidak masuk indeks FTS sehingga tidak bisa ditemukan lewat `search_vault`.

### Indeks dan pencarian

- Tabel `documents` menyimpan metadata (`id`, `title`, `kind`, `tags`, `updated`, `project`); tabel FTS5 `documents_fts` menyimpan `id` (unindexed), `title`, `body`, `tags`.
- Pencarian FTS5 memakai tokenizer `unicode61 remove_diacritics 2`, semua kata digabung dengan AND, dibungkus tanda kutip agar karakter khusus tidak menjadi sintaks FTS, dan dibatasi 5 hasil (`SEARCH_LIMIT`).
- Cuplikan memakai `snippet(..., '[', ']', '…', 16)` dan spasinya diringkas menjadi satu baris.
- `add_document` dan `approve_inbox` memperbarui indeks secara langsung. Perubahan manual pada file Markdown memerlukan `cortex reindex`.
- Jika `index.db` dihapus, `Vault::open` membuat skema kosong; `reindex` membangun ulang isinya.

### Konfigurasi dan dependensi

- `config.toml` berisi `port` (default `17890`) dan `token` (64 karakter heksadesimal dari 32 byte acak via `getrandom`). Port 0 dan token kosong ditolak.
- Dependensi Tahap 1: `clap`, `rusqlite` (`bundled` + `cache`, FTS5), `serde`, `serde_json`, `serde_yaml_ng`, `toml`, `chrono`, `dirs`, `getrandom`, `thiserror`, `anyhow`, `arboard`, `tempfile` (dev).
- `Cargo.lock` dikunci dari build pertama.

## 2026-12-31 — Tahap 2

### Ruang lingkup

- Tahap 2 hanya menambah `cortex pair <extension-id>`, `cortex serve`, dan keamanan WebSocket. Extension, MCP (`cortex mcp`), `sync`, serta adapter situs belum dibuat. Tidak ada perintah atau tool tambahan di luar rancangan.

### Pairing extension

- `Config` mendapat field `allowed_extensions: Vec<String>` dengan `#[serde(default, skip_serializing_if = "Vec::is_empty")]`. `config.toml` Tahap 1 tanpa field ini tetap terbaca; field hanya ditulis jika tidak kosong.
- ID extension divalidasi: 1-128 karakter, hanya huruf kecil ASCII, angka, dan `-`. ID tidak valid ditolak dengan `Error::InvalidExtensionId`, baik saat `pair` maupun saat memuat config.
- `pair_extension` idempoten: ID yang sudah terdaftar tidak digandakan. `cortex pair` mencetak "Extension terdaftar" atau "Extension sudah terdaftar" beserta total extension terdaftar.
- `pair` memerlukan vault yang sudah diinisialisasi (`config.toml` ada), sama seperti perintah lain.
- `load_config` dan `pair_extension` diekspor dari `vault-core` agar CLI dan daemon memakai logika yang sama.

### Daemon `cortex serve`

- Bind hanya ke `127.0.0.1:<port>` (port dari `config.toml`); tidak ada opsi bind ke antarmuka lain. Berhenti dengan Ctrl-C.
- `allowed_extensions` dibaca ulang dari `config.toml` pada setiap handshake, sehingga `cortex pair` berlaku tanpa restart. Token dan port dimuat saat start; perubahannya memerlukan restart (dan `port` adalah port bind).
- Peringatan ke stdout jika belum ada extension terdaftar.

### Keamanan WebSocket

- Handshake memakai `accept_hdr_async`; header `Origin` wajib ada dan harus tepat `chrome-extension://<id>` dengan `<id>` terdaftar. Perbandingan persis setelah prefix (tanpa normalisasi, wildcard, atau prefix matching), sehingga `<id>.evil` dan `<id>/` ditolak. Penolakan memakai HTTP 403. Header HTTP di-trim sesuai aturan OWS oleh parser HTTP sebelum dibandingkan.
- Pesan pertama setelah handshake wajib berupa frame teks JSON `{"type":"hello","token":"..."}` dalam 10 detik (`HELLO_TIMEOUT`). Token dibandingkan constant-time setelah dicek panjangnya. Gagal/timeout/bukan teks → server mengirim Close tanpa payload lalu menutup koneksi; klien yang mengirim `call` sebelum `hello` tidak pernah dibalas.
- Setelah terautentikasi: JSON rusak, tipe pesan tidak dikenal, atau `hello` kedua menutup koneksi. `call` dengan parameter tidak valid tetap dibalas `result` `ok:false` satu baris dan koneksi tetap terbuka. Frame `ping` dibalas `pong`; `pong` dan frame biner diabaikan; `close` mengakhiri koneksi.
- Tidak ada perintah selain `search_vault`, `read_context`, `save_memory`; nama lain dibalas `perintah tidak dikenal: <nama>`. Tidak ada kemampuan menjalankan shell.

### Scope dan format hasil

- `search_vault` memakai `Vault::search_scoped`: id scope yang valid dideduplikasi lalu difilter di SQL (`documents.id IN (...)`) dengan batas 5 hasil. Scope kosong, id tidak valid, atau tanpa hit → `Tidak ada hasil.`. Format sukses satu baris per hit: `- <id> — <judul>: <cuplikan>`.
- `read_context` memeriksa `id` ada di `scope` sebelum menyentuh vault; jika tidak → `ok:false` dengan teks `akses ditolak: "<id>" di luar scope`. Jika lolos, hasilnya body dokumen saja (tanpa frontmatter). Validasi id dan path traversal tetap dilakukan `vault-core`.
- `save_memory` tidak dibatasi scope. Hasilnya Inbox dengan teks `Masuk Inbox, menunggu persetujuan (id: <id>)`; usulan tidak masuk indeks dan tidak bisa dibaca lewat `search_vault`/`read_context`.
- Semua pesan error dari perintah diringkas menjadi satu baris; error parameter memakai awalan `parameter tidak valid: `.
- Pembungkusan `[CORTEX RESULT: ...]` / `[AKHIR CORTEX RESULT]` tetap tugas extension (Tahap 3); daemon mengirim `result.text` apa adanya.

### Dependensi dan test

- Dependensi baru: `tokio` (rt-multi-thread, macros, net, sync, time, signal), `tokio-tungstenite` 0.30, `futures-util` 0.3.
- Test integrasi `crates/cortex/tests/serve.rs` menjalankan binary `cortex serve` sungguhan dengan `CORTEX_HOME` ke direktori sementara dan port bebas, lalu menyambung sebagai klien WebSocket. Test clipboard dilewati jika clipboard tidak tersedia di environment.
- CI GitHub Actions (`.github/workflows/ci.yml`) berjalan pada push, pull request, dan `workflow_dispatch` dengan matrix `ubuntu-latest` + `windows-latest`: fmt check, clippy `-D warnings`, test workspace, build release, dan unggah artifact binary.

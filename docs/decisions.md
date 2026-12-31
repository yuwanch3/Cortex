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

## 2026-12-31 — Tahap 3

### Ruang lingkup dan dependensi

- Extension ada di `extension/` memakai WXT 0.21.5, TypeScript 7.1.2, Vitest 5.1.2, jsdom 29.1.1, `@types/chrome` 0.3.10, dan `@types/node` 22. WXT 0.21.5 membutuhkan Node >=22; Vitest 5.1.2 membutuhkan Node ^22.12. jsdom 30/31 mensyaratkan Node >=22.22.2 sedangkan Node lokal 22.22.0, sehingga jsdom dikunci di `^29.1.1`. `package-lock.json` ikut di-commit.
- Tahap ini hanya menambahkan extension dan adapter Claude. Adapter ChatGPT/Gemini, MCP, `sync`, sisip manual, klik kanan, dan launcher belum dibuat. Tidak ada perintah atau tool baru di luar tiga perintah yang sudah ada.

### Manifest dan content script

- Manifest: `permissions: ["storage"]`, `host_permissions: ["https://claude.ai/*", "http://127.0.0.1/*"]`. Izin untuk `chatgpt.com` dan `gemini.google.com` belum ditambahkan karena baru relevan di Tahap 4/5.
- Content script `chat.content.ts` cocok dengan `https://claude.ai/*` (`runAt: document_idle`), memilih adapter lewat `findAdapter(window.location.href)`, dan berhenti diam-diam bila tidak ada adapter yang cocok.
- `tick()` loop berjalan tiap 400 ms. Heartbeat ke background (`cortex:ensure_connection`) berjalan tiap 20 detik saat Vault aktif untuk menjaga service worker MV3 tetap hidup dan menyambung ulang WebSocket.

### Popup dan konfigurasi

- Popup menampilkan ID extension dan perintah `cortex pair <id>`, input token, port (default 17890), textarea scope, tombol Simpan, Tes koneksi, Aktifkan Vault/Aktifkan Ulang, dan Nonaktifkan.
- Token dan port disimpan di `chrome.storage.local`; token hanya dipakai background dan tidak pernah dikirim ke content script. Token yang dibiarkan kosong saat Simpan mempertahankan token lama. Belum ada tombol untuk menghapus token.
- Scope dipilih dengan mengetik id dokumen (hasil `cortex list`) dipisah koma/spasi/baris baru karena protokol belum punya perintah daftar dokumen. Popup menolak scope kosong dan id yang tidak cocok `[a-z0-9-]{1,64}`; content script memvalidasi ulang scope sebelum aktivasi. Scope dikirim ke daemon di setiap `cortex:call` dan tetap ditegakkan daemon.
- Aktivasi di tab mengirim instruksi awal dari rancangan melalui loop. Aktivasi ulang mengirim ulang instruksi dan mereset state loop. Nonaktifkan menghentikan loop dan mengosongkan scope tab.

### Antarmuka adapter dan adapter Claude

- `SiteAdapter` dari rancangan disempurnakan menjadi:
  - `AssistantBlock` berisi `{ label, text }`; `AssistantMessage` berisi `{ key, text, blocks: AssistantBlock[] }`. `blocks` adalah teks utuh tiap blok kode di DOM sesuai urutan beserta label bahasanya, sehingga parser tidak perlu menebak dari teks gabungan.
  - `userMessageCount(): number` untuk menghitung pesan pengguna di halaman; loop memakainya untuk reset batas 5 perintah per pesan pengguna dan mengurangkan pesan yang dikirim extension sendiri.
- `conversationKey()` adapter Claude memakai `location.pathname` (id percakapan ada di path `/chat/<uuid>`).
- Selector Claude diambil dari HTML asli yang disimpan pengguna di `docs/claude-selesai.html` (AI selesai) dan `docs/claude-menjawab.html` (AI sedang menjawab/streaming), bukan dikarang:
  - editor: `[data-testid="chat-input"][contenteditable="true"]` (Tiptap/ProseMirror);
  - tombol kirim: `button[data-testid="chat-input-send"]` (disabled saat editor kosong);
  - tombol stop: `button[data-testid="chat-input-stop"]`;
  - pesan AI: `[data-testid="assistant-message"]`, dengan `data-turn-key`, `data-is-streaming`, dan isi balasan di `[data-reply-words]`;
  - blok kode: `pre` di dalam pesan AI, teks diambil dari `code` di dalamnya; label diambil dari `[role="group"] [data-chrome]`, lalu fallback class `language-*` pada `code`, lalu `aria-label` grup berbentuk `"<label> code"`, dan dinormalisasi lowercase setelah trim;
  - pesan pengguna: `[data-testid="user-message"]`.
- `key` giliran AI memakai `data-turn-key`; jika tidak ada, fallback `turn-<indeks>`.
- `text` balasan diambil dari `[data-reply-words]` (fallback seluruh pesan) agar label tombol aksi, teks sr-only, dan waktu relatif tidak memengaruhi deteksi perubahan debounce.
- `isGenerating()` bernilai true jika tombol `chat-input-stop` ada atau ada `assistant-message[data-is-streaming="true"]`. `userMessageCount()` menghitung elemen `[data-testid="user-message"]`.
- `insertText(text)` memfokuskan editor, memilih seluruh isi editor, lalu memanggil `document.execCommand('insertText', false, text)`. Di Chrome, baris baru dipecah menjadi paragraf terpisah dan ProseMirror memperbarui state. Keberhasilan dicek dengan membandingkan teks editor dan teks yang diminta setelah semua whitespace/zero-width dihapus. Jika gagal, adapter mencoba event `paste` sintetis berisi `text/plain` (fallback) dan mengembalikan `false` bila editor tetap tidak cocok.
- `send()` mencari tombol kirim; jika tombol tidak ada langsung gagal. Jika tombol disabled, adapter menunggu sampai 2 detik (polling 50 ms) sampai tombol aktif, lalu mengkliknya.
- Fixture test yang ringkas diekstrak dari dua HTML asli ke `extension/tests/fixtures/` (daftar percakapan + form composer) dan diuji dengan jsdom. HTML asli tetap disimpan di `docs/` sebagai bukti selector dan tidak dipakai saat build.

### Loop, parser, dan format pesan

- Instruksi awal kini memuat contoh persis JSON untuk ketiga perintah (`{"command":"search_vault","query":"..."}`, `{"command":"read_context","id":"..."}`, `{"command":"save_memory","title":"...","content":"...","project":"..."}`) dan peringatan agar nama perintah tidak dipakai sebagai key JSON. Ini ditambahkan setelah uji langsung di `claude.ai` menunjukkan AI membalas `{"search_vault":{"query":"tes"}}` saat instruksi hanya berisi daftar singkat parameter. Balasan AI yang sudah ada sebelum aktivasi diabaikan dengan menyimpan `key` balasan terakhir saat aktivasi (baseline) sampai muncul giliran balasan dengan `key` berbeda; ini mencegah perintah lama dari riwayat dijalankan ulang saat Vault diaktifkan di tengah percakapan.
- Hanya balasan AI terakhir yang diproses, setelah `!isGenerating()` dan teksnya tidak berubah selama 800 ms.
- Parser menganggap blok kode sebagai kandidat perintah jika trim-nya tepat satu objek JSON dengan field `command` string. Blok berlabel `cortex` yang bukan kandidat, JSON dengan field `command` non-string, atau objek JSON yang memakai nama salah satu perintah (`search_vault`, `read_context`, `save_memory`) sebagai key di level atas dianggap rusak (malformed). Jika ada blok rusak, tidak ada yang dieksekusi dan parser mengembalikan `COMMAND_FORMAT_MESSAGE` (satu baris, berisi contoh ketiga perintah) yang dikirim sebagai `[CORTEX RESULT: parser, error]` ke AI; parser tidak menebak lalu mengeksekusi. Blok non-JSON, array, JSON rusak, atau objek tanpa `command` dan tanpa nama perintah sebagai key yang tidak berlabel `cortex` diabaikan tanpa menebak. Lebih dari satu kandidat (termasuk kandidat yang rusak) menghasilkan error `MULTIPLE_COMMANDS_MESSAGE`, tidak ada yang dijalankan, dan error dikirim dengan command `parser`. Kandidat valid yang bercampur dengan blok rusak juga menghasilkan error format dan tidak ada yang dijalankan.
- Perintah tidak dikenal dan parameter tidak valid dikirim sebagai `[CORTEX RESULT: parser, error]` satu baris. Error dari daemon memakai command asli dengan `ok:false` dan teks satu baris. Hasil sukses mempertahankan teks multi-baris. Format: `[CORTEX RESULT: <cmd>, ok|error]` … `[AKHIR CORTEX RESULT]`.
- Kunci deduplikasi: `${conversationKey}:${message.key}:${commandKey}`, dengan `commandKey` = nama perintah + JSON parameter kanonik. Satu perintah hanya dieksekusi sekali.
- Batas 5 perintah berturut-turut per pesan pengguna dihitung dari pesan pengguna nyata (jumlah `user-message` dikurangi jumlah pesan yang dikirim extension). Balasan salah format (`parsed.kind === 'error'`) ikut menambah hitungan dan memakai perilaku batas yang sama: error parser ke-1 sampai ke-5 dikirim sebagai `[CORTEX RESULT: parser, error]`, balasan ke-6 dan seterusnya dijawab `ok:false` dengan `COMMAND_LIMIT_MESSAGE` memakai command `parser` (untuk error parser) atau command asli (untuk perintah valid), tanpa memanggil daemon; error batas hanya dikirim sekali per pesan pengguna. Mengirim pesan pengguna baru mereset hitungan.
- Tombol Stop menaikkan sesi loop; hasil panggilan daemon atau operasi ketik yang selesai setelah Stop diabaikan. Gagal mengetik atau mengirim hasil menampilkan error di panel beserta teks yang bisa disalin manual, bukan dikirim ulang otomatis.

### Background service worker

- Satu WebSocket per service worker ke `ws://127.0.0.1:<port>`; setelah `open`, background mengirim `hello` berisi token. Timeout koneksi 5 detik, timeout balasan panggilan 15 detik; `id` panggilan naik monoton dan balasan dicocokkan lewat `parseResultMessage`.
- Konfigurasi di-cache di memori; `cortex:set_config` memvalidasi port 1-65535, menyimpan token/port, menaikkan generasi config, menutup socket lama, menolak panggilan tertunda, dan panggilan berikutnya menyambung ulang. Socket lama yang tertutup tidak boleh menolak panggilan socket baru.
- Pesan runtime divalidasi: `sender.id` harus ID extension sendiri; `cortex:call` harus punya `command` yang dikenal, `params` objek non-array, dan `scope` array string. `cortex:test_connection` memanggil `search_vault` dengan query kosong dan scope kosong lalu menganggap `ok:true` sebagai berhasil. `cortex:ensure_connection` hanya memastikan socket terbuka.
- `chrome.runtime.onSuspend` menutup socket dan menolak panggilan tertunda. Detail implementasi WebSocket (Origin, hello, constant-time token) tetap ditegakkan daemon.

### UI panel di halaman

- Panel memakai Shadow DOM (`#cortex-vault-ui`) fixed di kanan bawah agar tidak mengubah CSS halaman. Isinya fase (`siaga`/`aktif`/`bekerja`/`berhenti`), detail status, kotak error, tombol salin, dan tombol Stop.
- Salin memakai `navigator.clipboard.writeText`, dengan fallback textarea + `document.execCommand('copy')`. Panel hanya muncul setelah ada status/error (awalnya tersembunyi).

### Test dan CI

- Unit test extension memakai Vitest: `parser.test.ts`, `protocol.test.ts`, `settings.test.ts`, `loop.test.ts`, `adapters.test.ts`, dan `claude.test.ts` (environment jsdom dengan fixture HTML asli). Total 75 test lulus, termasuk batas 5 perintah (termasuk balasan salah format berturut-turut dan campuran dengan perintah valid), dedupe, Stop, error transport, tombol Stop/kirim, ekstraksi blok kode beserta label, fallback baseline aktivasi, deteksi blok rusak/JSON nama-perintah-sebagai-key, error format ke AI, dan contoh JSON di `INSTRUCTION`.
- CI mendapat job `extension` di `ubuntu-latest` dengan Node 22: `npm ci`, `npm run typecheck`, `npm test`, `npm run build`, lalu mengunggah `extension/.output/chrome-mv3` sebagai artifact `cortex-extension-chrome-mv3`.
- Rilis memakai tag `vX.Y.Z` yang menunjuk commit di `main` dan ringkasan perubahan tiap versi dicatat di `CHANGELOG.md` (`## [X.Y.Z]`). Saat tag `v*` di-push, job `release` (butuh `contents: write`) menunggu job Rust dan extension sukses, mengunduh artifact, lalu membuat GitHub Release berisi binary Linux, binary Windows, dan zip extension (`cortex-extension-chrome-mv3.zip`). Keterangan rilis diambil dari bagian versi di `CHANGELOG.md` (script Python mengekstrak section lalu `gh release create --notes-file`); jika rilis untuk tag itu sudah ada, job memperbarui keterangan dan asetnya (`gh release edit`, `gh release upload --clobber`). Tag annotated tetap dipakai untuk riwayat git, tetapi pesannya bukan sumber keterangan rilis.
- Verifikasi manual tiga perintah di `claude.ai` tidak dapat dilakukan otomatis karena tidak ada sesi login di lingkungan build; langkahnya dicatat di README.

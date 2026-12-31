# Changelog

Semua perubahan penting Cortex dicatat di file ini. Versi mengikuti [Semantic Versioning](https://semver.org/lang/id/).

## [0.1.0] - 2026-12-31

### Ditambahkan
- Tahap 1: `vault-core` dan CLI `cortex` (`init`, `add`, `list`, `search`, `show`, `copy`, `inbox`, `approve`, `reject`, `reindex`).
- Tahap 2: `cortex pair` dan `cortex serve` dengan WebSocket di `127.0.0.1`, cek `Origin`, token constant-time, dan penegakan `scope`.
- Tahap 3: extension Chrome MV3 (WXT + TypeScript) untuk `claude.ai` dengan popup pairing/token/port/scope, panel status + Stop, loop tiga perintah (`search_vault`, `read_context`, `save_memory`), serta adapter Claude berdasarkan HTML asli.
- CI GitHub Actions untuk Rust (Linux/Windows) dan extension; tag `v*` membuat GitHub Release berisi binary Linux, binary Windows, dan zip extension.

### Diperbaiki
- Instruksi awal memuat contoh persis JSON ketiga perintah dan melarang nama perintah sebagai key JSON.
- Blok berlabel `cortex` yang rusak atau JSON dengan nama perintah sebagai key menghasilkan `[CORTEX RESULT: parser, error]` berisi format yang benar, tanpa eksekusi.
- Error parser dihitung ke batas 5 perintah per pesan pengguna sehingga balasan salah format berturut-turut tidak memicu loop tanpa batas.

[0.1.0]: https://github.com/yuwanch3/Cortex/releases/tag/v0.1.0

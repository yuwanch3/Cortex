use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("vault belum diinisialisasi di {0}; jalankan `cortex init` terlebih dahulu")]
    NotInitialized(PathBuf),

    #[error("direktori home pengguna tidak ditemukan")]
    HomeDirNotFound,

    #[error("id tidak valid: {0:?} (hanya huruf kecil, angka, dan '-', maksimal 64 karakter)")]
    InvalidId(String),

    #[error("id extension tidak valid: {0:?} (hanya huruf kecil, angka, dan '-', maksimal 128 karakter)")]
    InvalidExtensionId(String),

    #[error("dokumen {0:?} sudah ada")]
    AlreadyExists(String),

    #[error("dokumen {0:?} tidak ditemukan")]
    NotFound(String),

    #[error("dokumen melebihi batas 32 KB ({size} byte)")]
    TooLarge { size: usize },

    #[error("judul tidak boleh kosong")]
    EmptyTitle,

    #[error("konten tidak boleh kosong")]
    EmptyContent,

    #[error("frontmatter tidak valid: {0}")]
    InvalidFrontMatter(String),

    #[error("gagal parsing YAML: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    #[error("nomor inbox tidak valid: {index} (tersedia {available})")]
    InvalidInboxIndex { index: usize, available: usize },

    #[error("nama project tidak valid: {0:?}")]
    InvalidProject(String),

    #[error("tidak bisa membuat id unik untuk {0:?}")]
    IdExhausted(String),

    #[error("dokumen rusak: {0}")]
    Corrupt(String),

    #[error("config tidak valid: {0}")]
    Config(String),

    #[error("gagal membuat angka acak: {0}")]
    Random(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
}

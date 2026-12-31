use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Local, SecondsFormat, Utc};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, Row};

use crate::error::Error;
use crate::markdown::{self, MAX_DOC_BYTES};
use crate::model::*;

/// Variabel lingkungan untuk mengganti lokasi vault.
pub const HOME_ENV: &str = "CORTEX_HOME";

/// Port default daemon `cortex serve`.
pub const DEFAULT_PORT: u16 = 17890;

/// Jumlah maksimal hasil `search_vault`.
pub const SEARCH_LIMIT: usize = 5;

const SUBDIRS: [&str; 3] = ["profiles", "projects", "inbox"];

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    tags TEXT NOT NULL,
    updated TEXT NOT NULL,
    project TEXT
);
CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
    id UNINDEXED,
    title,
    body,
    tags,
    tokenize = 'unicode61 remove_diacritics 2'
);
"#;

/// Membuat folder vault, `config.toml` (token acak), dan indeks awal.
/// Aman dipanggil berulang: token yang sudah ada tidak diubah.
pub fn init(root: &Path) -> Result<InitInfo, Error> {
    fs::create_dir_all(root)?;
    for dir in SUBDIRS {
        fs::create_dir_all(root.join(dir))?;
    }

    let config_path = root.join("config.toml");
    let (config, created) = if config_path.exists() {
        (load_config(root)?, false)
    } else {
        let config = Config {
            port: DEFAULT_PORT,
            token: generate_token()?,
            allowed_extensions: Vec::new(),
        };
        save_config(root, &config)?;
        (config, true)
    };

    let mut vault = Vault::open(root)?;
    let reindex = vault.reindex()?;

    Ok(InitInfo {
        root: root.to_path_buf(),
        created,
        config,
        reindex,
    })
}

pub struct Vault {
    root: PathBuf,
    config: Config,
    conn: Connection,
}

impl Vault {
    /// Membuka vault yang sudah diinisialisasi.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Error> {
        let root = root.as_ref().to_path_buf();
        let config = load_config(&root)?;

        for dir in SUBDIRS {
            fs::create_dir_all(root.join(dir))?;
        }

        let conn = Connection::open(root.join("index.db"))?;
        conn.execute_batch(SCHEMA)?;

        Ok(Self { root, config, conn })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    fn doc_path(&self, id: &str, kind: DocType) -> PathBuf {
        self.root.join(kind.dir()).join(format!("{id}.md"))
    }

    fn inbox_dir(&self) -> PathBuf {
        self.root.join("inbox")
    }

    fn inbox_path(&self, id: &str) -> PathBuf {
        self.inbox_dir().join(format!("{id}.md"))
    }

    fn doc_exists(&self, id: &str) -> bool {
        DocType::ALL
            .iter()
            .any(|kind| self.doc_path(id, *kind).exists())
    }

    /// Membuat dokumen baru di `profiles/` atau `projects/`.
    pub fn add_document(&mut self, input: NewDocument) -> Result<Document, Error> {
        markdown::validate_id(&input.id)?;
        let title = markdown::normalize_single_line(&input.title);
        if title.is_empty() {
            return Err(Error::EmptyTitle);
        }
        let project = markdown::normalize_project(input.project.as_deref())?;
        let tags = normalize_tags(input.tags);
        if self.doc_exists(&input.id) {
            return Err(Error::AlreadyExists(input.id));
        }

        let doc = Document {
            id: input.id,
            title,
            kind: input.kind,
            tags,
            updated: today(),
            body: markdown::normalize_body(&input.body),
            project,
        };
        let content = markdown::format_document(&doc)?;
        let path = self.doc_path(&doc.id, doc.kind);
        fs::write(&path, content)?;
        upsert_document(&self.conn, &doc)?;
        Ok(doc)
    }

    /// Daftar dokumen yang sudah disetujui (dari indeks).
    pub fn list_documents(&self) -> Result<Vec<DocumentSummary>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, title, kind, tags, updated, project FROM documents ORDER BY id")?;
        let rows = stmt.query_map([], |row| {
            let kind_raw: String = row.get(2)?;
            let tags_raw: String = row.get(3)?;
            let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
            Ok(DocumentSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                kind: DocType::parse(&kind_raw).unwrap_or(DocType::Profile),
                tags,
                updated: row.get(4)?,
                project: row.get(5)?,
            })
        })?;

        let mut docs = Vec::new();
        for row in rows {
            docs.push(row?);
        }
        Ok(docs)
    }

    /// Membaca dokumen melalui `id` (tidak pernah path file).
    pub fn read_context(&self, id: &str) -> Result<Document, Error> {
        let (doc, _) = self.load_document(id)?;
        Ok(doc)
    }

    /// Isi file Markdown mentah (termasuk frontmatter).
    pub fn document_markdown(&self, id: &str) -> Result<String, Error> {
        let (_, raw) = self.load_document(id)?;
        Ok(raw)
    }

    fn load_document(&self, id: &str) -> Result<(Document, String), Error> {
        markdown::validate_id(id)?;
        let profile_path = self.doc_path(id, DocType::Profile);
        let project_path = self.doc_path(id, DocType::Project);

        let (path, kind) = match (profile_path.is_file(), project_path.is_file()) {
            (true, true) => {
                return Err(Error::Corrupt(format!(
                    "id {id:?} ada di profiles dan projects sekaligus"
                )));
            }
            (true, false) => (profile_path, DocType::Profile),
            (false, true) => (project_path, DocType::Project),
            (false, false) => return Err(Error::NotFound(id.to_string())),
        };

        let raw = fs::read_to_string(&path)?;
        let doc = markdown::parse_document(&raw)?;
        if doc.id != id {
            return Err(Error::Corrupt(format!(
                "id di frontmatter ({:?}) tidak cocok dengan nama file ({id:?})",
                doc.id
            )));
        }
        if doc.kind != kind {
            return Err(Error::Corrupt(format!(
                "tipe {:?} tidak cocok dengan folder {}",
                doc.kind,
                kind.dir()
            )));
        }
        Ok((doc, raw))
    }

    /// Pencarian FTS5, maksimal [`SEARCH_LIMIT`] hasil.
    pub fn search(&self, query: &str) -> Result<Vec<SearchHit>, Error> {
        self.search_inner(query, None)
    }

    /// Pencarian FTS5 yang dibatasi ke daftar id tertentu (scope browser).
    pub fn search_scoped(&self, query: &str, scope: &[String]) -> Result<Vec<SearchHit>, Error> {
        let mut allowed: Vec<&str> = scope
            .iter()
            .map(String::as_str)
            .filter(|id| markdown::is_valid_id(id))
            .collect();
        allowed.sort_unstable();
        allowed.dedup();
        if allowed.is_empty() {
            return Ok(Vec::new());
        }
        self.search_inner(query, Some(&allowed))
    }

    fn search_inner(&self, query: &str, allowed: Option<&[&str]>) -> Result<Vec<SearchHit>, Error> {
        let Some(fts_query) = build_fts_query(query) else {
            return Ok(Vec::new());
        };
        if matches!(allowed, Some(ids) if ids.is_empty()) {
            return Ok(Vec::new());
        }

        let mut hits = Vec::new();
        if let Some(allowed) = allowed {
            let placeholders = (0..allowed.len())
                .map(|index| format!("?{}", index + 2))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT documents_fts.id, documents.title,
                        snippet(documents_fts, -1, '[', ']', '…', 16)
                 FROM documents_fts
                 JOIN documents ON documents.id = documents_fts.id
                 WHERE documents_fts MATCH ?1 AND documents.id IN ({placeholders})
                 ORDER BY documents_fts.rank
                 LIMIT ?{}",
                allowed.len() + 2
            );
            let mut values = Vec::with_capacity(allowed.len() + 2);
            values.push(Value::Text(fts_query));
            values.extend(allowed.iter().map(|id| Value::Text((*id).to_string())));
            values.push(Value::Integer(SEARCH_LIMIT as i64));

            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(values.iter()), hit_from_row)?;
            for row in rows {
                hits.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT documents_fts.id, documents.title,
                        snippet(documents_fts, -1, '[', ']', '…', 16)
                 FROM documents_fts
                 JOIN documents ON documents.id = documents_fts.id
                 WHERE documents_fts MATCH ?1
                 ORDER BY documents_fts.rank
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![fts_query, SEARCH_LIMIT as i64], hit_from_row)?;
            for row in rows {
                hits.push(row?);
            }
        }
        Ok(hits)
    }

    /// Membangun ulang indeks SQLite dari file Markdown.
    pub fn reindex(&mut self) -> Result<ReindexReport, Error> {
        let mut docs: Vec<Document> = Vec::new();
        let mut skipped: Vec<SkippedFile> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        for kind in DocType::ALL {
            let dir = self.root.join(kind.dir());
            fs::create_dir_all(&dir)?;
            for path in md_files(&dir)? {
                let Some(stem) = file_stem(&path) else {
                    skipped.push(SkippedFile {
                        path,
                        reason: "nama file bukan UTF-8".to_string(),
                    });
                    continue;
                };

                match read_checked(&path) {
                    Ok(raw) => match markdown::parse_document(&raw) {
                        Ok(doc) => {
                            if doc.id != stem {
                                skipped.push(SkippedFile {
                                    path,
                                    reason: format!(
                                        "id frontmatter {:?} tidak cocok dengan nama file {:?}",
                                        doc.id, stem
                                    ),
                                });
                            } else if doc.kind != kind {
                                skipped.push(SkippedFile {
                                    path,
                                    reason: format!(
                                        "tipe {:?} tidak cocok dengan folder {}",
                                        doc.kind,
                                        kind.dir()
                                    ),
                                });
                            } else if !seen.insert(doc.id.clone()) {
                                skipped.push(SkippedFile {
                                    path,
                                    reason: format!(
                                        "id {:?} duplikat (sudah ada di folder lain)",
                                        doc.id
                                    ),
                                });
                            } else {
                                docs.push(doc);
                            }
                        }
                        Err(err) => skipped.push(SkippedFile {
                            path,
                            reason: err.to_string(),
                        }),
                    },
                    Err(reason) => skipped.push(SkippedFile { path, reason }),
                }
            }
        }

        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM documents", [])?;
        tx.execute("DELETE FROM documents_fts", [])?;
        for doc in &docs {
            upsert_document(&tx, doc)?;
        }
        tx.commit()?;

        Ok(ReindexReport {
            indexed: docs.len(),
            skipped,
        })
    }

    /// Menyimpan usulan memori dari AI ke Inbox (belum disetujui).
    pub fn save_memory(
        &self,
        title: &str,
        content: &str,
        project: Option<&str>,
    ) -> Result<InboxItem, Error> {
        let title = markdown::normalize_single_line(title);
        if title.is_empty() {
            return Err(Error::EmptyTitle);
        }
        let body = markdown::normalize_body(content);
        if body.is_empty() {
            return Err(Error::EmptyContent);
        }
        let project = markdown::normalize_project(project)?;

        let now = Utc::now();
        let mut id = String::new();
        for _ in 0..8 {
            let candidate = format!(
                "{}-{}",
                now.timestamp_millis(),
                hex_encode(&random_bytes::<4>()?)
            );
            if !self.inbox_path(&candidate).exists() {
                id = candidate;
                break;
            }
        }
        if id.is_empty() {
            return Err(Error::IdExhausted("inbox".to_string()));
        }

        let item = InboxItem {
            id,
            title,
            project,
            created: now.to_rfc3339_opts(SecondsFormat::Secs, true),
            body,
        };
        let content = markdown::format_inbox_item(&item)?;
        fs::write(self.inbox_path(&item.id), content)?;
        Ok(item)
    }

    /// Daftar usulan Inbox, diurutkan dari yang paling lama.
    pub fn list_inbox(&self) -> Result<InboxListing, Error> {
        let dir = self.inbox_dir();
        fs::create_dir_all(&dir)?;
        let mut items = Vec::new();
        let mut skipped = Vec::new();

        for path in md_files(&dir)? {
            let Some(stem) = file_stem(&path) else {
                skipped.push(SkippedFile {
                    path,
                    reason: "nama file bukan UTF-8".to_string(),
                });
                continue;
            };
            match read_checked(&path) {
                Ok(raw) => match markdown::parse_inbox_item(&raw) {
                    Ok(item) => {
                        if item.id != stem {
                            skipped.push(SkippedFile {
                                path,
                                reason: format!(
                                    "id frontmatter {:?} tidak cocok dengan nama file {:?}",
                                    item.id, stem
                                ),
                            });
                        } else {
                            items.push(item);
                        }
                    }
                    Err(err) => skipped.push(SkippedFile {
                        path,
                        reason: err.to_string(),
                    }),
                },
                Err(reason) => skipped.push(SkippedFile { path, reason }),
            }
        }

        items.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
        Ok(InboxListing { items, skipped })
    }

    /// Menyetujui usulan Inbox ke-`index` (mulai dari 1) menjadi dokumen.
    pub fn approve_inbox(&mut self, index: usize) -> Result<Document, Error> {
        let item = self.pick_inbox_item(index)?;

        let kind = if item.project.is_some() {
            DocType::Project
        } else {
            DocType::Profile
        };
        let base = markdown::slugify(&item.title);
        let id = self.unique_document_id(&base)?;

        let doc = Document {
            id,
            title: item.title.clone(),
            kind,
            tags: Vec::new(),
            updated: today(),
            body: item.body.clone(),
            project: item.project.clone(),
        };
        let content = markdown::format_document(&doc)?;
        fs::write(self.doc_path(&doc.id, doc.kind), content)?;
        upsert_document(&self.conn, &doc)?;
        fs::remove_file(self.inbox_path(&item.id))?;
        Ok(doc)
    }

    /// Menolak usulan Inbox ke-`index` (mulai dari 1) dan menghapusnya.
    pub fn reject_inbox(&mut self, index: usize) -> Result<InboxItem, Error> {
        let item = self.pick_inbox_item(index)?;
        fs::remove_file(self.inbox_path(&item.id))?;
        Ok(item)
    }

    fn pick_inbox_item(&self, index: usize) -> Result<InboxItem, Error> {
        let listing = self.list_inbox()?;
        let available = listing.items.len();
        if index == 0 || index > available {
            return Err(Error::InvalidInboxIndex { index, available });
        }
        Ok(listing.items[index - 1].clone())
    }

    fn unique_document_id(&self, base: &str) -> Result<String, Error> {
        for n in 1..=10_000u32 {
            let candidate = if n == 1 {
                base.to_string()
            } else {
                let suffix = format!("-{n}");
                let max_base = markdown::MAX_ID_LEN.saturating_sub(suffix.len());
                let mut head = base.to_string();
                if head.len() > max_base {
                    head.truncate(max_base);
                }
                while head.ends_with('-') {
                    head.pop();
                }
                format!("{head}{suffix}")
            };
            if markdown::is_valid_id(&candidate) && !self.doc_exists(&candidate) {
                return Ok(candidate);
            }
        }
        Err(Error::IdExhausted(base.to_string()))
    }
}

/// Memuat `config.toml`; error jika vault belum diinisialisasi.
pub fn load_config(root: &Path) -> Result<Config, Error> {
    let config_path = root.join("config.toml");
    if !config_path.exists() {
        return Err(Error::NotInitialized(root.to_path_buf()));
    }
    let raw = fs::read_to_string(&config_path)
        .map_err(|e| Error::Config(format!("{}: {e}", config_path.display())))?;
    let config: Config = toml::from_str(&raw)
        .map_err(|e| Error::Config(format!("{}: {e}", config_path.display())))?;
    validate_config(&config, &config_path)?;
    Ok(config)
}

fn save_config(root: &Path, config: &Config) -> Result<(), Error> {
    let config_path = root.join("config.toml");
    validate_config(config, &config_path)?;
    let raw = toml::to_string(config)
        .map_err(|e| Error::Config(format!("{}: {e}", config_path.display())))?;
    fs::write(&config_path, raw)?;
    Ok(())
}

fn validate_config(config: &Config, path: &Path) -> Result<(), Error> {
    if config.token.trim().is_empty() {
        return Err(Error::Config(format!(
            "{}: token tidak boleh kosong",
            path.display()
        )));
    }
    if config.port == 0 {
        return Err(Error::Config(format!(
            "{}: port tidak boleh 0",
            path.display()
        )));
    }
    for extension in &config.allowed_extensions {
        if validate_extension_id(extension).is_err() {
            return Err(Error::Config(format!(
                "{}: id extension tidak valid: {extension:?}",
                path.display()
            )));
        }
    }
    Ok(())
}

/// Id extension: huruf kecil, angka, dan `-`; 1-128 karakter.
pub fn validate_extension_id(extension_id: &str) -> Result<(), Error> {
    let valid = !extension_id.is_empty()
        && extension_id.len() <= 128
        && extension_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidExtensionId(extension_id.to_string()))
    }
}

/// Mendaftarkan extension yang boleh menyambung ke `cortex serve`.
pub fn pair_extension(root: &Path, extension_id: &str) -> Result<PairOutcome, Error> {
    validate_extension_id(extension_id)?;
    let mut config = load_config(root)?;
    let added = if config
        .allowed_extensions
        .iter()
        .any(|existing| existing == extension_id)
    {
        false
    } else {
        config.allowed_extensions.push(extension_id.to_string());
        save_config(root, &config)?;
        true
    };
    Ok(PairOutcome { config, added })
}

fn hit_from_row(row: &Row<'_>) -> rusqlite::Result<SearchHit> {
    let snippet: String = row.get(2)?;
    Ok(SearchHit {
        id: row.get(0)?,
        title: row.get(1)?,
        snippet: collapse_whitespace(&snippet),
    })
}

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for tag in tags {
        let tag = markdown::normalize_single_line(&tag);
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

fn md_files(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let is_md = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
        if entry.file_type()?.is_file() && is_md {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn file_stem(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::to_string)
}

fn read_checked(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() as usize > MAX_DOC_BYTES {
        return Err(format!(
            "melebihi batas {} byte ({} byte)",
            MAX_DOC_BYTES,
            meta.len()
        ));
    }
    fs::read_to_string(path).map_err(|e| e.to_string())
}

fn upsert_document(conn: &Connection, doc: &Document) -> Result<(), rusqlite::Error> {
    let tags_json = serde_json::to_string(&doc.tags).unwrap_or_else(|_| "[]".to_string());
    conn.execute(
        "INSERT INTO documents (id, title, kind, tags, updated, project)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
             title = excluded.title,
             kind = excluded.kind,
             tags = excluded.tags,
             updated = excluded.updated,
             project = excluded.project",
        params![
            doc.id,
            doc.title,
            doc.kind.as_str(),
            tags_json,
            doc.updated,
            doc.project
        ],
    )?;
    conn.execute("DELETE FROM documents_fts WHERE id = ?1", params![doc.id])?;
    conn.execute(
        "INSERT INTO documents_fts (id, title, body, tags) VALUES (?1, ?2, ?3, ?4)",
        params![doc.id, doc.title, doc.body, doc.tags.join(" ")],
    )?;
    Ok(())
}

fn build_fts_query(query: &str) -> Option<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in query.chars() {
        if ch.is_alphanumeric() {
            current.extend(ch.to_lowercase());
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
            if tokens.len() == 20 {
                break;
            }
        }
    }
    if tokens.len() < 20 && !current.is_empty() {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return None;
    }
    Some(
        tokens
            .into_iter()
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn random_bytes<const N: usize>() -> Result<[u8; N], Error> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| Error::Random(e.to_string()))?;
    Ok(buf)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn generate_token() -> Result<String, Error> {
    Ok(hex_encode(&random_bytes::<32>()?))
}

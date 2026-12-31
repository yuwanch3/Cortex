use std::fs;
use std::path::Path;

use tempfile::TempDir;
use vault_core::{
    init, load_config, pair_extension, validate_extension_id, DocType, Error, NewDocument, Vault,
    DEFAULT_PORT, MAX_DOC_BYTES, SEARCH_LIMIT,
};

fn setup() -> (TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path()).unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    (dir, vault)
}

fn add(vault: &mut Vault, id: &str, title: &str, kind: DocType, tags: &[&str], body: &str) {
    vault
        .add_document(NewDocument {
            id: id.to_string(),
            title: title.to_string(),
            kind,
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            body: body.to_string(),
            project: None,
        })
        .unwrap();
}

fn write_inbox_files(dir: &Path) -> Vec<String> {
    let inbox = dir.join("inbox");
    let mut names = Vec::new();
    for entry in fs::read_dir(inbox).unwrap() {
        let path = entry.unwrap().path();
        names.push(path.file_name().unwrap().to_string_lossy().to_string());
    }
    names.sort();
    names
}

#[test]
fn init_is_idempotent_and_creates_layout() {
    let dir = tempfile::tempdir().unwrap();
    let info = init(dir.path()).unwrap();

    assert!(info.created);
    assert_eq!(info.config.port, DEFAULT_PORT);
    assert_eq!(info.config.token.len(), 64);
    assert!(info.config.token.chars().all(|c| c.is_ascii_hexdigit()));
    for folder in ["profiles", "projects", "inbox"] {
        assert!(dir.path().join(folder).is_dir(), "folder {folder} hilang");
    }
    assert!(dir.path().join("index.db").is_file());
    let config = fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(config.contains(&info.config.token));
    assert!(config.contains(&format!("port = {}", DEFAULT_PORT)));

    let second = init(dir.path()).unwrap();
    assert!(!second.created);
    assert_eq!(second.config, info.config);
    assert_eq!(second.reindex.indexed, 0);
}

#[test]
fn open_requires_init() {
    let dir = tempfile::tempdir().unwrap();
    let err = Vault::open(dir.path()).err().unwrap();
    assert!(matches!(err, Error::NotInitialized(_)));
}

#[test]
fn add_list_read_show_and_search_roundtrip() {
    let (dir, mut vault) = setup();

    add(
        &mut vault,
        "stack-react",
        "Aturan Stack React",
        DocType::Profile,
        &["react", "coding"],
        "- Pakai TypeScript.\n- Komponen fungsional saja.",
    );
    add(
        &mut vault,
        "snapback",
        "Project Snapback",
        DocType::Project,
        &[],
        "Aplikasi desktop untuk snapshot project.",
    );

    assert!(dir.path().join("profiles/stack-react.md").is_file());
    assert!(dir.path().join("projects/snapback.md").is_file());

    let listed = vault.list_documents().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, "snapback");
    assert_eq!(listed[0].kind, DocType::Project);
    assert_eq!(listed[1].id, "stack-react");
    assert_eq!(listed[1].tags, vec!["react", "coding"]);

    let doc = vault.read_context("stack-react").unwrap();
    assert_eq!(doc.title, "Aturan Stack React");
    assert_eq!(doc.kind, DocType::Profile);
    assert_eq!(doc.tags, vec!["react", "coding"]);
    assert_eq!(doc.body, "- Pakai TypeScript.\n- Komponen fungsional saja.");

    let raw = vault.document_markdown("stack-react").unwrap();
    assert!(raw.starts_with("---\n"));
    assert!(raw.contains("id: stack-react"));
    assert!(raw.contains("- Pakai TypeScript."));

    let hits = vault.search("typescript").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "stack-react");
    assert_eq!(hits[0].title, "Aturan Stack React");
    assert!(
        hits[0].snippet.to_lowercase().contains("typescript"),
        "snippet: {}",
        hits[0].snippet
    );

    // Pencarian juga mencakup tag.
    let by_tag = vault.search("react coding").unwrap();
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].id, "stack-react");

    // Pencarian multi kata dan project.
    assert_eq!(vault.search("pakai typescript").unwrap().len(), 1);
    assert_eq!(vault.search("desktop snapshot").unwrap()[0].id, "snapback");
    assert!(vault.search("tidak-ada-kata-ini").unwrap().is_empty());
    assert!(vault.search("   !!!   ").unwrap().is_empty());
}

#[test]
fn example_document_from_spec_can_be_reindexed() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path()).unwrap();
    let example = "---\nid: stack-react\ntitle: Aturan Stack React\ntype: profile\ntags: [react, coding]\nupdated: 2026-12-31\n---\n\n- Pakai TypeScript.\n- Komponen fungsional saja.\n";
    fs::write(dir.path().join("profiles/stack-react.md"), example).unwrap();

    let mut vault = Vault::open(dir.path()).unwrap();
    let report = vault.reindex().unwrap();
    assert_eq!(report.indexed, 1);
    assert!(report.skipped.is_empty());

    let doc = vault.read_context("stack-react").unwrap();
    assert_eq!(doc.title, "Aturan Stack React");
    assert_eq!(doc.tags, vec!["react", "coding"]);
    assert_eq!(doc.updated, "2026-12-31");
    assert_eq!(doc.body, "- Pakai TypeScript.\n- Komponen fungsional saja.");
    assert_eq!(vault.search("react").unwrap()[0].id, "stack-react");
}

#[test]
fn add_rejects_invalid_ids_path_traversal_and_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path()).unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();

    let bad_ids = [
        "../evil",
        "..\\evil",
        "a/b",
        "a\\b",
        "Stack",
        "a b",
        "a.b",
        "a_b",
        "id!",
        "",
        &"a".repeat(65),
    ];
    for bad in bad_ids {
        let result = vault.add_document(NewDocument {
            id: bad.to_string(),
            title: "x".to_string(),
            kind: DocType::Profile,
            tags: vec![],
            body: "x".to_string(),
            project: None,
        });
        assert!(
            matches!(result, Err(Error::InvalidId(_))),
            "id {bad:?} seharusnya ditolak"
        );
    }

    // Tidak ada file di luar vault maupun di dalam profiles/.
    assert!(!dir.path().parent().unwrap().join("evil.md").exists());
    assert_eq!(
        fs::read_dir(dir.path().join("profiles")).unwrap().count(),
        0
    );

    add(
        &mut vault,
        "stack-react",
        "Satu",
        DocType::Profile,
        &[],
        "isi satu",
    );
    let duplicate = vault.add_document(NewDocument {
        id: "stack-react".to_string(),
        title: "Dua".to_string(),
        kind: DocType::Profile,
        tags: vec![],
        body: "isi dua".to_string(),
        project: None,
    });
    assert!(matches!(duplicate, Err(Error::AlreadyExists(_))));

    // Id yang sama tidak boleh dipakai di folder lain.
    let cross_dir = vault.add_document(NewDocument {
        id: "stack-react".to_string(),
        title: "Tiga".to_string(),
        kind: DocType::Project,
        tags: vec![],
        body: "isi tiga".to_string(),
        project: None,
    });
    assert!(matches!(cross_dir, Err(Error::AlreadyExists(_))));
    assert_eq!(vault.read_context("stack-react").unwrap().title, "Satu");
}

#[test]
fn document_size_limit_is_enforced() {
    let (dir, mut vault) = setup();

    let result = vault.add_document(NewDocument {
        id: "terlalu-besar".to_string(),
        title: "Terlalu besar".to_string(),
        kind: DocType::Profile,
        tags: vec![],
        body: "a".repeat(MAX_DOC_BYTES),
        project: None,
    });
    assert!(matches!(result, Err(Error::TooLarge { .. })));
    assert!(!dir.path().join("profiles/terlalu-besar.md").exists());
    assert!(vault.list_documents().unwrap().is_empty());

    add(
        &mut vault,
        "pas",
        "Pas",
        DocType::Profile,
        &[],
        &"a".repeat(1000),
    );
    assert!(dir.path().join("profiles/pas.md").is_file());
}

#[test]
fn missing_and_invalid_ids_are_not_found() {
    let (_dir, vault) = setup();
    assert!(matches!(
        vault.read_context("tidak-ada"),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        vault.read_context("../rahasia"),
        Err(Error::InvalidId(_))
    ));
    assert!(matches!(
        vault.document_markdown("a/b"),
        Err(Error::InvalidId(_))
    ));
}

#[test]
fn save_memory_enters_inbox_and_approve_creates_unique_documents() {
    let (dir, mut vault) = setup();

    let item = vault
        .save_memory(
            "  Gaya  santai ",
            "Gunakan bahasa santai dan singkat.",
            None,
        )
        .unwrap();
    assert_eq!(item.title, "Gaya santai");
    assert_eq!(item.project, None);
    assert!(dir
        .path()
        .join("inbox")
        .join(format!("{}.md", item.id))
        .is_file());
    assert_eq!(write_inbox_files(dir.path()).len(), 1);

    let listing = vault.list_inbox().unwrap();
    assert_eq!(listing.items.len(), 1);
    assert!(listing.skipped.is_empty());

    // Inbox belum disetujui: tidak boleh muncul di pencarian atau daftar dokumen.
    assert!(vault.search("santai").unwrap().is_empty());
    assert!(vault.list_documents().unwrap().is_empty());
    assert!(matches!(
        vault.read_context(&item.id),
        Err(Error::NotFound(_))
    ));

    let approved = vault.approve_inbox(1).unwrap();
    assert_eq!(approved.id, "gaya-santai");
    assert_eq!(approved.kind, DocType::Profile);
    assert_eq!(approved.title, "Gaya santai");
    assert_eq!(approved.body, "Gunakan bahasa santai dan singkat.");
    assert!(dir.path().join("profiles/gaya-santai.md").is_file());
    assert!(vault.list_inbox().unwrap().items.is_empty());
    assert_eq!(vault.search("santai").unwrap()[0].id, "gaya-santai");
    assert_eq!(vault.list_documents().unwrap().len(), 1);

    // Judul yang sama tidak menimpa dokumen sebelumnya.
    vault
        .save_memory("Gaya santai", "Isi kedua.", None)
        .unwrap();
    let second = vault.approve_inbox(1).unwrap();
    assert_eq!(second.id, "gaya-santai-2");
    assert!(dir.path().join("profiles/gaya-santai-2.md").is_file());

    vault
        .save_memory("Gaya santai", "Isi ketiga.", None)
        .unwrap();
    let third = vault.approve_inbox(1).unwrap();
    assert_eq!(third.id, "gaya-santai-3");
}

#[test]
fn save_memory_with_project_becomes_project_document() {
    let (dir, mut vault) = setup();

    let item = vault
        .save_memory("Keputusan Database", "Pakai SQLite.", Some(" snapback "))
        .unwrap();
    assert_eq!(item.project.as_deref(), Some("snapback"));

    let doc = vault.approve_inbox(1).unwrap();
    assert_eq!(doc.id, "keputusan-database");
    assert_eq!(doc.kind, DocType::Project);
    assert_eq!(doc.project.as_deref(), Some("snapback"));
    assert!(dir.path().join("projects/keputusan-database.md").is_file());

    let raw = fs::read_to_string(dir.path().join("projects/keputusan-database.md")).unwrap();
    assert!(raw.contains("project: snapback"));
    assert!(raw.contains("type: project"));

    let loaded = vault.read_context("keputusan-database").unwrap();
    assert_eq!(loaded.project.as_deref(), Some("snapback"));
    assert_eq!(
        vault.list_documents().unwrap()[0].project.as_deref(),
        Some("snapback")
    );
}

#[test]
fn approve_and_reject_use_one_based_index() {
    let (_dir, mut vault) = setup();
    vault.save_memory("Satu", "Isi satu.", None).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    vault.save_memory("Dua", "Isi dua.", None).unwrap();

    assert!(matches!(
        vault.approve_inbox(0),
        Err(Error::InvalidInboxIndex { index: 0, .. })
    ));
    assert!(matches!(
        vault.reject_inbox(3),
        Err(Error::InvalidInboxIndex {
            index: 3,
            available: 2
        })
    ));

    let listing = vault.list_inbox().unwrap();
    assert_eq!(listing.items[0].title, "Satu");
    assert_eq!(listing.items[1].title, "Dua");

    let rejected = vault.reject_inbox(2).unwrap();
    assert_eq!(rejected.title, "Dua");
    let listing = vault.list_inbox().unwrap();
    assert_eq!(listing.items.len(), 1);
    assert_eq!(listing.items[0].title, "Satu");
    assert!(vault.read_context("dua").is_err());

    let approved = vault.approve_inbox(1).unwrap();
    assert_eq!(approved.id, "satu");
    assert!(vault.list_inbox().unwrap().items.is_empty());
    assert!(matches!(
        vault.approve_inbox(1),
        Err(Error::InvalidInboxIndex {
            index: 1,
            available: 0
        })
    ));
}

#[test]
fn save_memory_validates_title_content_and_project() {
    let (_dir, vault) = setup();
    assert!(matches!(
        vault.save_memory("   ", "isi", None),
        Err(Error::EmptyTitle)
    ));
    assert!(matches!(
        vault.save_memory("Judul", "  \n ", None),
        Err(Error::EmptyContent)
    ));
    assert!(matches!(
        vault.save_memory("Judul", "isi", Some("\u{7}")),
        Err(Error::InvalidProject(_))
    ));
    assert!(matches!(
        vault.save_memory("Judul", "isi", Some(&"p".repeat(101))),
        Err(Error::InvalidProject(_))
    ));
    assert!(vault.list_inbox().unwrap().items.is_empty());
}

#[test]
fn reindex_rebuilds_index_after_database_is_deleted() {
    let (dir, mut vault) = setup();
    add(
        &mut vault,
        "satu",
        "Satu",
        DocType::Profile,
        &["a"],
        "isi satu",
    );
    add(&mut vault, "dua", "Dua", DocType::Project, &[], "isi dua");
    drop(vault);

    fs::remove_file(dir.path().join("index.db")).unwrap();
    let mut vault = Vault::open(dir.path()).unwrap();
    assert!(vault.list_documents().unwrap().is_empty());
    assert!(vault.search("satu").unwrap().is_empty());

    let report = vault.reindex().unwrap();
    assert_eq!(report.indexed, 2);
    assert!(report.skipped.is_empty());
    assert_eq!(vault.list_documents().unwrap().len(), 2);
    assert_eq!(vault.search("satu").unwrap()[0].id, "satu");
    assert_eq!(vault.search("dua").unwrap()[0].id, "dua");
}

#[test]
fn reindex_skips_invalid_oversized_mismatched_and_duplicate_files() {
    let (dir, mut vault) = setup();
    add(
        &mut vault,
        "good",
        "Yang Baik",
        DocType::Profile,
        &[],
        "isi baik",
    );
    drop(vault);

    let profiles = dir.path().join("profiles");
    let projects = dir.path().join("projects");

    fs::write(profiles.join("rusak.md"), "bukan frontmatter").unwrap();
    fs::write(
        profiles.join("salah-tipe.md"),
        "---\nid: salah-tipe\ntitle: Salah Tipe\ntype: project\nupdated: 2026-12-31\n---\n\nisi\n",
    )
    .unwrap();
    fs::write(
        profiles.join("nama-beda.md"),
        "---\nid: lain\ntitle: Nama Beda\ntype: profile\nupdated: 2026-12-31\n---\n\nisi\n",
    )
    .unwrap();
    let huge = format!(
        "---\nid: raksasa\ntitle: Raksasa\ntype: profile\nupdated: 2026-12-31\n---\n\n{}\n",
        "a".repeat(MAX_DOC_BYTES)
    );
    fs::write(profiles.join("raksasa.md"), huge).unwrap();
    fs::write(
        projects.join("good.md"),
        "---\nid: good\ntitle: Duplikat\ntype: project\nupdated: 2026-12-31\n---\n\nduplikat\n",
    )
    .unwrap();
    fs::write(profiles.join("catatan.txt"), "bukan markdown").unwrap();

    let mut vault = Vault::open(dir.path()).unwrap();
    let report = vault.reindex().unwrap();
    assert_eq!(report.indexed, 1);
    assert_eq!(report.skipped.len(), 5, "skipped: {:#?}", report.skipped);
    assert!(report
        .skipped
        .iter()
        .any(|entry| entry.path.ends_with("rusak.md")));
    assert!(
        report
            .skipped
            .iter()
            .any(|entry| entry.path.ends_with("raksasa.md")
                && entry.reason.contains("melebihi batas"))
    );
    assert!(report
        .skipped
        .iter()
        .any(|entry| entry.path.ends_with("salah-tipe.md")));
    assert!(report
        .skipped
        .iter()
        .any(|entry| entry.path.ends_with("nama-beda.md")));
    assert!(report
        .skipped
        .iter()
        .any(|entry| entry.path.ends_with("good.md")));

    let docs = vault.list_documents().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].id, "good");
    assert_eq!(docs[0].title, "Yang Baik");
    assert_eq!(vault.search("baik").unwrap()[0].id, "good");
    assert!(vault.read_context("rusak").is_err());
    // Dua file dengan id sama (profiles dan projects) dianggap ambigu.
    assert!(matches!(vault.read_context("good"), Err(Error::Corrupt(_))));
}

#[test]
fn search_is_capped_at_five_results() {
    let (_dir, mut vault) = setup();
    for index in 1..=7 {
        add(
            &mut vault,
            &format!("catatan-{index}"),
            &format!("Catatan {index}"),
            DocType::Profile,
            &[],
            "kata kunci bersama untuk pencarian",
        );
    }
    let hits = vault.search("bersama").unwrap();
    assert_eq!(hits.len(), SEARCH_LIMIT);
    assert_eq!(SEARCH_LIMIT, 5);
    for hit in &hits {
        assert!(hit.id.starts_with("catatan-"));
        assert!(!hit.snippet.is_empty());
    }
}

#[test]
fn config_without_allowed_extensions_from_stage_one_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path()).unwrap();
    let old = load_config(dir.path()).unwrap();
    fs::write(
        dir.path().join("config.toml"),
        format!("port = 18999\ntoken = \"{}\"\n", old.token),
    )
    .unwrap();

    let config = load_config(dir.path()).unwrap();
    assert_eq!(config.port, 18999);
    assert_eq!(config.token, old.token);
    assert!(config.allowed_extensions.is_empty());
    let vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.config(), &config);
}

#[test]
fn pair_extension_registers_valid_idempotently() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path()).unwrap();

    let extension = "abcdefghijklmnopabcdefghijklmnop";
    let first = pair_extension(dir.path(), extension).unwrap();
    assert!(first.added);
    assert_eq!(first.config.allowed_extensions, vec![extension]);

    let second = pair_extension(dir.path(), extension).unwrap();
    assert!(!second.added);
    assert_eq!(second.config.allowed_extensions, vec![extension]);

    let third = pair_extension(dir.path(), "fake-extension-id").unwrap();
    assert!(third.added);
    assert_eq!(
        third.config.allowed_extensions,
        vec![extension, "fake-extension-id"]
    );

    let loaded = load_config(dir.path()).unwrap();
    assert_eq!(
        loaded.allowed_extensions,
        vec![extension, "fake-extension-id"]
    );
    let raw = fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(raw.contains("allowed_extensions"));
    assert!(raw.contains(extension));

    let too_long = "a".repeat(129);
    for bad in ["", "UPPER", "a/b", "a b", "ext.id", too_long.as_str()] {
        assert!(
            matches!(
                validate_extension_id(bad),
                Err(Error::InvalidExtensionId(_))
            ),
            "{bad:?} seharusnya tidak valid"
        );
        assert!(matches!(
            pair_extension(dir.path(), bad),
            Err(Error::InvalidExtensionId(_))
        ));
    }

    let empty = tempfile::tempdir().unwrap();
    assert!(matches!(
        pair_extension(empty.path(), extension),
        Err(Error::NotInitialized(_))
    ));
}

#[test]
fn search_scoped_only_returns_documents_in_scope() {
    let (_dir, mut vault) = setup();
    for (id, title, body) in [
        ("alpha", "Alpha", "kata bersama alpha"),
        ("beta", "Beta", "kata bersama beta"),
        ("gamma", "Gamma", "kata bersama gamma"),
    ] {
        add(&mut vault, id, title, DocType::Profile, &[], body);
    }

    let hits = vault
        .search_scoped("bersama", &["beta".to_string()])
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "beta");

    let hits = vault
        .search_scoped("bersama", &["gamma".to_string(), "alpha".to_string()])
        .unwrap();
    let ids: Vec<&str> = hits.iter().map(|hit| hit.id.as_str()).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&"alpha"));
    assert!(ids.contains(&"gamma"));

    assert!(vault.search_scoped("bersama", &[]).unwrap().is_empty());
    assert!(vault
        .search_scoped("bersama", &["tidak-ada".to_string(), "../bad".to_string()])
        .unwrap()
        .is_empty());

    for index in 0..6 {
        add(
            &mut vault,
            &format!("extra-{index}"),
            &format!("Extra {index}"),
            DocType::Profile,
            &[],
            "kata bersama extra",
        );
    }
    let scope: Vec<String> = (0..6).map(|index| format!("extra-{index}")).collect();
    let hits = vault.search_scoped("bersama", &scope).unwrap();
    assert_eq!(hits.len(), SEARCH_LIMIT);
    for hit in hits {
        assert!(hit.id.starts_with("extra-"));
    }
}

#[test]
fn inbox_listing_skips_broken_files_and_reports_them() {
    let (dir, vault) = setup();
    fs::write(dir.path().join("inbox/rusak.md"), "tidak valid").unwrap();
    fs::write(dir.path().join("inbox/abaikan.txt"), "bukan markdown").unwrap();
    let listing = vault.list_inbox().unwrap();
    assert!(listing.items.is_empty());
    assert_eq!(listing.skipped.len(), 1);
    assert!(listing.skipped[0].path.ends_with("rusak.md"));
}

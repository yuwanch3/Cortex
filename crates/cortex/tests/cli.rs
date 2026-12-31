use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

struct TestHome {
    dir: TempDir,
}

impl TestHome {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with_stdin(args, None)
    }

    fn run_with_stdin(&self, args: &[&str], input: Option<&str>) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cortex"));
        cmd.env("CORTEX_HOME", self.dir.path());
        cmd.args(args);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        if input.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        let mut child = cmd.spawn().expect("gagal menjalankan cortex");
        if let Some(input) = input {
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn assert_ok(output: &Output) {
    assert!(
        output.status.success(),
        "status: {:?}\nstdout: {}\nstderr: {}",
        output.status,
        out(output),
        err(output)
    );
}

#[test]
fn init_add_list_search_show_flow() {
    let home = TestHome::new();

    let init = home.run(&["init"]);
    assert_ok(&init);
    let text = out(&init);
    assert!(text.contains("Vault Cortex dibuat"));
    let token = text
        .lines()
        .find_map(|line| line.strip_prefix("Token: "))
        .expect("baris token tidak ditemukan")
        .trim()
        .to_string();
    assert_eq!(token.len(), 64);
    let config = fs::read_to_string(home.path().join("config.toml")).unwrap();
    assert!(config.contains(&token));
    assert!(config.contains("port = 17890"));
    assert!(home.path().join("profiles").is_dir());
    assert!(home.path().join("projects").is_dir());
    assert!(home.path().join("inbox").is_dir());
    assert!(home.path().join("index.db").is_file());

    let init_again = home.run(&["init"]);
    assert_ok(&init_again);
    let text = out(&init_again);
    assert!(text.contains("sudah ada"));
    assert!(text.contains(&token));

    let add = home.run(&[
        "add",
        "stack-react",
        "--title",
        "Aturan Stack React",
        "--tags",
        "react,coding",
        "--content",
        "- Pakai TypeScript.",
    ]);
    assert_ok(&add);
    assert!(out(&add).contains("stack-react"));
    assert!(home.path().join("profiles/stack-react.md").is_file());

    let add_project = home.run_with_stdin(
        &[
            "add",
            "snapback",
            "--type",
            "project",
            "--title",
            "Project Snapback",
        ],
        Some("Konteks project snapback."),
    );
    assert_ok(&add_project);
    assert!(home.path().join("projects/snapback.md").is_file());

    let list = home.run(&["list"]);
    assert_ok(&list);
    let text = out(&list);
    assert!(text.contains("stack-react"));
    assert!(text.contains("Aturan Stack React"));
    assert!(text.contains("snapback"));
    assert!(text.contains("project"));
    assert!(text.contains("react, coding"));

    let search = home.run(&["search", "typescript"]);
    assert_ok(&search);
    let text = out(&search);
    assert!(text.contains("stack-react — Aturan Stack React"));
    assert!(text.to_lowercase().contains("typescript"));

    let multi = home.run(&["search", "pakai", "typescript"]);
    assert_ok(&multi);
    assert!(out(&multi).contains("stack-react"));

    let none = home.run(&["search", "zzzz-tidak-ada"]);
    assert_ok(&none);
    assert!(out(&none).contains("Tidak ada hasil"));

    let show = home.run(&["show", "stack-react"]);
    assert_ok(&show);
    let text = out(&show);
    assert!(text.starts_with("---\n"));
    assert!(text.contains("title: Aturan Stack React"));
    assert!(text.contains("- Pakai TypeScript."));

    let duplicate = home.run(&[
        "add",
        "stack-react",
        "--title",
        "Duplikat",
        "--content",
        "x",
    ]);
    assert!(!duplicate.status.success());
    assert!(err(&duplicate).contains("sudah ada"));
}

#[test]
fn add_rejects_path_traversal_and_commands_need_init() {
    let home = TestHome::new();

    let list = home.run(&["list"]);
    assert!(!list.status.success());
    assert!(err(&list).contains("belum diinisialisasi"));

    assert_ok(&home.run(&["init"]));

    let bad = home.run(&["add", "../evil", "--content", "x"]);
    assert!(!bad.status.success());
    assert!(err(&bad).contains("id tidak valid"));
    assert!(!home.path().parent().unwrap().join("evil.md").exists());
    assert_eq!(
        fs::read_dir(home.path().join("profiles")).unwrap().count(),
        0
    );
}

#[test]
fn inbox_approve_and_reject_work_from_cli() {
    let home = TestHome::new();
    assert_ok(&home.run(&["init"]));

    {
        let vault = vault_core::Vault::open(home.path()).unwrap();
        vault
            .save_memory("Gaya santai", "Gunakan bahasa santai.", None)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        vault
            .save_memory(
                "Keputusan database",
                "Pakai SQLite dan FTS5.",
                Some("snapback"),
            )
            .unwrap();
    }

    let inbox = home.run(&["inbox"]);
    assert_ok(&inbox);
    let text = out(&inbox);
    assert!(text.contains("1. Gaya santai"));
    assert!(text.contains("2. Keputusan database"));
    assert!(text.contains("project: snapback"));
    assert!(text.contains("Gunakan bahasa santai."));

    let approve = home.run(&["approve", "1"]);
    assert_ok(&approve);
    assert!(out(&approve).contains("gaya-santai"));
    assert!(home.path().join("profiles/gaya-santai.md").is_file());

    let search = home.run(&["search", "santai"]);
    assert_ok(&search);
    assert!(out(&search).contains("gaya-santai"));

    let inbox = home.run(&["inbox"]);
    assert_ok(&inbox);
    let text = out(&inbox);
    assert!(!text.contains("Gaya santai"));
    assert!(text.contains("1. Keputusan database"));

    let reject = home.run(&["reject", "1"]);
    assert_ok(&reject);
    assert!(out(&reject).contains("Keputusan database"));
    assert!(!home.path().join("projects/keputusan-database.md").exists());

    let inbox = home.run(&["inbox"]);
    assert_ok(&inbox);
    assert!(out(&inbox).contains("Inbox kosong"));

    let invalid = home.run(&["approve", "9"]);
    assert!(!invalid.status.success());
    assert!(err(&invalid).contains("nomor inbox tidak valid"));
}

#[test]
fn reindex_cli_rebuilds_index_and_warns_about_bad_files() {
    let home = TestHome::new();
    assert_ok(&home.run(&["init"]));
    assert_ok(&home.run(&["add", "satu", "--title", "Satu", "--content", "isi penting"]));

    fs::remove_file(home.path().join("index.db")).unwrap();
    fs::write(home.path().join("profiles/rusak.md"), "bukan frontmatter").unwrap();

    let reindex = home.run(&["reindex"]);
    assert_ok(&reindex);
    let text = out(&reindex);
    assert!(text.contains("1 dokumen"));
    assert!(text.contains("1 file dilewati"));
    assert!(err(&reindex).contains("rusak.md"));

    let search = home.run(&["search", "penting"]);
    assert_ok(&search);
    assert!(out(&search).contains("satu"));
}

#[test]
fn pair_registers_extension_and_validates_input() {
    let home = TestHome::new();
    let extension = "abcdefghijklmnopabcdefghijklmnop";

    let before_init = home.run(&["pair", extension]);
    assert!(!before_init.status.success());
    assert!(err(&before_init).contains("belum diinisialisasi"));

    assert_ok(&home.run(&["init"]));

    let first = home.run(&["pair", extension]);
    assert_ok(&first);
    assert!(out(&first).contains("Extension terdaftar"));
    assert!(out(&first).contains("Total extension terdaftar: 1"));

    let second = home.run(&["pair", extension]);
    assert_ok(&second);
    assert!(out(&second).contains("sudah terdaftar"));
    assert!(out(&second).contains("Total extension terdaftar: 1"));

    let config = fs::read_to_string(home.path().join("config.toml")).unwrap();
    assert!(config.contains("allowed_extensions"));
    assert!(config.contains(extension));

    let invalid = home.run(&["pair", "Bad/Id"]);
    assert!(!invalid.status.success());
    assert!(err(&invalid).contains("id extension tidak valid"));
}

#[test]
fn serve_without_init_fails_cleanly() {
    let home = TestHome::new();
    let serve = home.run(&["serve"]);
    assert!(!serve.status.success());
    assert!(err(&serve).contains("belum diinisialisasi"));
}

#[test]
fn copy_writes_document_body_to_clipboard() {
    if arboard::Clipboard::new().is_err() {
        eprintln!("clipboard tidak tersedia di environment ini; test copy dilewati");
        return;
    }
    let home = TestHome::new();
    assert_ok(&home.run(&["init"]));
    assert_ok(&home.run(&[
        "add",
        "stack-react",
        "--title",
        "Aturan Stack React",
        "--content",
        "- Pakai TypeScript.",
    ]));

    let copy = home.run(&["copy", "stack-react"]);
    assert_ok(&copy);
    assert!(out(&copy).contains("Disalin ke clipboard: stack-react"));

    let mut clipboard = arboard::Clipboard::new().unwrap();
    assert_eq!(clipboard.get_text().unwrap(), "- Pakai TypeScript.");
}

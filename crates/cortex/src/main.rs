mod cli;
mod serve;

use std::io::{IsTerminal, Read};

use anyhow::{Context, Result};
use clap::Parser;
use vault_core::{default_root, init, pair_extension, DocType, NewDocument, SkippedFile, Vault};

use crate::cli::{Cli, Commands, KindArg};

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let root = default_root()?;

    match cli.command {
        Commands::Init => {
            let info = init(&root)?;
            print_skipped(&info.reindex.skipped);
            if info.created {
                println!("Vault Cortex dibuat: {}", info.root.display());
            } else {
                println!("Vault Cortex sudah ada: {}", info.root.display());
            }
            println!("Token: {}", info.config.token);
            println!("Port: {}", info.config.port);
            println!("Indeks: {} dokumen", info.reindex.indexed);
        }

        Commands::Pair { extension_id } => {
            let outcome = pair_extension(&root, &extension_id)?;
            if outcome.added {
                println!("Extension terdaftar: {extension_id}");
            } else {
                println!("Extension sudah terdaftar: {extension_id}");
            }
            println!(
                "Total extension terdaftar: {}",
                outcome.config.allowed_extensions.len()
            );
        }

        Commands::Add {
            id,
            title,
            kind,
            tags,
            content,
        } => {
            let kind = match kind {
                KindArg::Profile => DocType::Profile,
                KindArg::Project => DocType::Project,
            };
            let content = match content {
                Some(content) => content,
                None => read_stdin_if_piped()?,
            };
            let mut vault = Vault::open(&root)?;
            let doc = vault.add_document(NewDocument {
                id: id.clone(),
                title: title.unwrap_or(id),
                kind,
                tags,
                body: content,
                project: None,
            })?;
            println!(
                "Dokumen dibuat: {} ({}/{}.md)",
                doc.id,
                doc.kind.dir(),
                doc.id
            );
        }

        Commands::List => {
            let vault = Vault::open(&root)?;
            let docs = vault.list_documents()?;
            if docs.is_empty() {
                println!("Belum ada dokumen.");
                return Ok(());
            }
            for doc in docs {
                let mut line = format!("{}\t{}\t{}", doc.id, doc.kind, doc.title);
                if let Some(project) = &doc.project {
                    line.push_str(&format!("\tproject: {project}"));
                }
                if !doc.tags.is_empty() {
                    line.push_str(&format!("\t[{}]", doc.tags.join(", ")));
                }
                println!("{line}");
            }
        }

        Commands::Search { query } => {
            let vault = Vault::open(&root)?;
            let query = query.join(" ");
            let hits = vault.search(&query)?;
            if hits.is_empty() {
                println!("Tidak ada hasil untuk: {query}");
                return Ok(());
            }
            for hit in hits {
                println!("{} — {}", hit.id, hit.title);
                println!("  {}", hit.snippet);
            }
        }

        Commands::Show { id } => {
            let vault = Vault::open(&root)?;
            let raw = vault.document_markdown(&id)?;
            print!("{raw}");
            if !raw.ends_with('\n') {
                println!();
            }
        }

        Commands::Copy { id } => {
            let vault = Vault::open(&root)?;
            let doc = vault.read_context(&id)?;
            let mut clipboard =
                arboard::Clipboard::new().context("gagal mengakses clipboard sistem")?;
            clipboard
                .set_text(doc.body.clone())
                .context("gagal menyalin isi dokumen ke clipboard")?;
            println!("Disalin ke clipboard: {} ({})", doc.id, doc.title);
        }

        Commands::Inbox => {
            let vault = Vault::open(&root)?;
            let listing = vault.list_inbox()?;
            print_skipped(&listing.skipped);
            if listing.items.is_empty() {
                println!("Inbox kosong.");
                return Ok(());
            }
            for (index, item) in listing.items.iter().enumerate() {
                println!("{}. {}  [{}]", index + 1, item.title, item.id);
                match &item.project {
                    Some(project) => {
                        println!("   project: {project} · dibuat: {}", item.created);
                    }
                    None => println!("   dibuat: {}", item.created),
                }
                let preview = preview_text(&item.body, 120);
                if !preview.is_empty() {
                    println!("   {preview}");
                }
            }
        }

        Commands::Approve { n } => {
            let mut vault = Vault::open(&root)?;
            let doc = vault.approve_inbox(n)?;
            println!(
                "Disetujui: {} — {} ({}/{}.md)",
                doc.id,
                doc.title,
                doc.kind.dir(),
                doc.id
            );
        }

        Commands::Reject { n } => {
            let mut vault = Vault::open(&root)?;
            let item = vault.reject_inbox(n)?;
            println!("Ditolak: {} [{}]", item.title, item.id);
        }

        Commands::Reindex => {
            let mut vault = Vault::open(&root)?;
            let report = vault.reindex()?;
            print_skipped(&report.skipped);
            println!(
                "Indeks dibangun ulang: {} dokumen, {} file dilewati.",
                report.indexed,
                report.skipped.len()
            );
        }

        Commands::Serve => {
            serve::run(root).await?;
        }
    }

    Ok(())
}

fn read_stdin_if_piped() -> Result<String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(String::new());
    }
    let mut buffer = String::new();
    stdin
        .read_to_string(&mut buffer)
        .context("gagal membaca konten dari stdin")?;
    Ok(buffer)
}

fn print_skipped(skipped: &[SkippedFile]) {
    for file in skipped {
        eprintln!(
            "peringatan: {} dilewati: {}",
            file.path.display(),
            file.reason
        );
    }
}

fn preview_text(input: &str, max_chars: usize) -> String {
    let joined = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= max_chars {
        joined
    } else {
        let mut out: String = joined.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

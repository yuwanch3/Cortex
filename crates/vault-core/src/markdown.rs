use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::model::{DocType, Document, InboxItem};

/// Batas ukuran satu dokumen (file Markdown utuh, termasuk frontmatter).
pub const MAX_DOC_BYTES: usize = 32 * 1024;

/// Panjang maksimal id dokumen.
pub const MAX_ID_LEN: usize = 64;

/// Panjang maksimal nama project di Inbox.
const MAX_PROJECT_LEN: usize = 100;

#[derive(Debug, Serialize, Deserialize)]
struct DocumentFrontMatter {
    id: String,
    title: String,
    #[serde(rename = "type")]
    kind: DocType,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    updated: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct InboxFrontMatter {
    id: String,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    created: String,
    status: String,
}

/// Validasi id: hanya huruf kecil, angka, dan `-`; 1-64 karakter.
pub fn validate_id(id: &str) -> Result<(), Error> {
    let valid = !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidId(id.to_string()))
    }
}

pub fn is_valid_id(id: &str) -> bool {
    validate_id(id).is_ok()
}

/// Meringkas spasi beruntun (termasuk baris baru) menjadi satu spasi.
pub fn normalize_single_line(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Menyeragamkan akhir baris menjadi LF dan memangkas spasi di tepi.
pub(crate) fn normalize_body(input: &str) -> String {
    input
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

/// Mengubah judul bebas menjadi id yang valid.
pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;

    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }

    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > MAX_ID_LEN {
        out.truncate(MAX_ID_LEN);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        "untitled".to_string()
    } else {
        out
    }
}

/// Menormalkan nama project opsional untuk Inbox.
pub fn normalize_project(project: Option<&str>) -> Result<Option<String>, Error> {
    let Some(raw) = project else {
        return Ok(None);
    };
    let normalized = normalize_single_line(raw);
    if normalized.is_empty() {
        return Ok(None);
    }
    if normalized.chars().count() > MAX_PROJECT_LEN || normalized.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidProject(raw.to_string()));
    }
    Ok(Some(normalized))
}

fn split_front_matter(input: &str) -> Result<(&str, &str), Error> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let Some(first_nl) = input.find('\n') else {
        return Err(Error::InvalidFrontMatter(
            "penanda pembuka `---` tidak ditemukan".to_string(),
        ));
    };
    let first_line = input[..first_nl].trim_end_matches('\r');
    if first_line.trim() != "---" {
        return Err(Error::InvalidFrontMatter(
            "penanda pembuka `---` tidak ditemukan".to_string(),
        ));
    }

    let rest = &input[first_nl + 1..];
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let content = line.trim_end_matches('\n').trim_end_matches('\r');
        if content.trim() == "---" {
            let yaml = &rest[..offset];
            let body_start = offset + line.len();
            let body = &rest[body_start..];
            let body = body
                .strip_prefix("\r\n")
                .or_else(|| body.strip_prefix('\n'))
                .unwrap_or(body);
            return Ok((yaml, body));
        }
        offset += line.len();
    }

    Err(Error::InvalidFrontMatter(
        "penanda penutup `---` tidak ditemukan".to_string(),
    ))
}

fn yaml_block<T: Serialize>(value: &T) -> Result<String, Error> {
    let mut yaml = serde_yaml_ng::to_string(value)?;
    if let Some(rest) = yaml.strip_prefix("---\n") {
        yaml = rest.to_string();
    }
    if let Some(rest) = yaml.strip_suffix("...\n") {
        yaml = rest.to_string();
    }
    if !yaml.ends_with('\n') {
        yaml.push('\n');
    }
    Ok(yaml)
}

fn render_markdown(yaml: &str, body: &str) -> Result<String, Error> {
    let mut out = String::with_capacity(yaml.len() + body.len() + 16);
    out.push_str("---\n");
    out.push_str(yaml);
    out.push_str("---\n");
    if !body.is_empty() {
        out.push('\n');
        out.push_str(body);
        out.push('\n');
    }
    if out.len() > MAX_DOC_BYTES {
        return Err(Error::TooLarge { size: out.len() });
    }
    Ok(out)
}

pub fn parse_document(input: &str) -> Result<Document, Error> {
    if input.len() > MAX_DOC_BYTES {
        return Err(Error::TooLarge { size: input.len() });
    }
    let (yaml, body) = split_front_matter(input)?;
    let fm: DocumentFrontMatter = serde_yaml_ng::from_str(yaml)?;

    validate_id(&fm.id)?;
    let title = normalize_single_line(&fm.title);
    if title.is_empty() {
        return Err(Error::EmptyTitle);
    }
    let updated = fm.updated.trim().to_string();
    if updated.is_empty() {
        return Err(Error::InvalidFrontMatter(
            "field `updated` wajib diisi".to_string(),
        ));
    }

    let mut tags = Vec::with_capacity(fm.tags.len());
    for tag in fm.tags {
        let tag = normalize_single_line(&tag);
        if !tag.is_empty() {
            tags.push(tag);
        }
    }
    let project = normalize_project(fm.project.as_deref())?;

    Ok(Document {
        id: fm.id,
        title,
        kind: fm.kind,
        tags,
        updated,
        body: normalize_body(body),
        project,
    })
}

pub fn format_document(doc: &Document) -> Result<String, Error> {
    validate_id(&doc.id)?;
    let title = normalize_single_line(&doc.title);
    if title.is_empty() {
        return Err(Error::EmptyTitle);
    }
    let fm = DocumentFrontMatter {
        id: doc.id.clone(),
        title,
        kind: doc.kind,
        tags: doc.tags.clone(),
        project: doc.project.clone(),
        updated: doc.updated.clone(),
    };
    let yaml = yaml_block(&fm)?;
    render_markdown(&yaml, &normalize_body(&doc.body))
}

pub fn parse_inbox_item(input: &str) -> Result<InboxItem, Error> {
    if input.len() > MAX_DOC_BYTES {
        return Err(Error::TooLarge { size: input.len() });
    }
    let (yaml, body) = split_front_matter(input)?;
    let fm: InboxFrontMatter = serde_yaml_ng::from_str(yaml)?;

    validate_id(&fm.id)?;
    let title = normalize_single_line(&fm.title);
    if title.is_empty() {
        return Err(Error::EmptyTitle);
    }
    if fm.status.trim() != "pending" {
        return Err(Error::InvalidFrontMatter(format!(
            "status inbox tidak dikenal: {:?}",
            fm.status
        )));
    }
    let created = fm.created.trim().to_string();
    if created.is_empty() {
        return Err(Error::InvalidFrontMatter(
            "field `created` wajib diisi".to_string(),
        ));
    }
    let project = normalize_project(fm.project.as_deref())?;

    Ok(InboxItem {
        id: fm.id,
        title,
        project,
        created,
        body: normalize_body(body),
    })
}

pub fn format_inbox_item(item: &InboxItem) -> Result<String, Error> {
    validate_id(&item.id)?;
    let title = normalize_single_line(&item.title);
    if title.is_empty() {
        return Err(Error::EmptyTitle);
    }
    let fm = InboxFrontMatter {
        id: item.id.clone(),
        title,
        project: item.project.clone(),
        created: item.created.clone(),
        status: "pending".to_string(),
    };
    let yaml = yaml_block(&fm)?;
    render_markdown(&yaml, &normalize_body(&item.body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_doc() -> Document {
        Document {
            id: "stack-react".to_string(),
            title: "Aturan Stack React".to_string(),
            kind: DocType::Profile,
            tags: vec!["react".to_string(), "coding".to_string()],
            updated: "2026-12-31".to_string(),
            body: "- Pakai TypeScript.\n- Komponen fungsional saja.".to_string(),
            project: None,
        }
    }

    #[test]
    fn validate_id_follows_spec() {
        for ok in ["a", "stack-react", "abc123", "snapback-2", "123"] {
            assert!(validate_id(ok).is_ok(), "{ok:?} seharusnya valid");
        }
        let too_long = "a".repeat(MAX_ID_LEN + 1);
        for bad in [
            "",
            "Stack",
            "stack_react",
            "a/b",
            "../evil",
            "a b",
            "a.b",
            "id!",
            "café",
            too_long.as_str(),
        ] {
            assert!(
                matches!(validate_id(bad), Err(Error::InvalidId(_))),
                "{bad:?} seharusnya tidak valid"
            );
        }
    }

    #[test]
    fn slugify_produces_valid_ids() {
        assert_eq!(slugify("Aturan Stack React"), "aturan-stack-react");
        assert_eq!(slugify("  Hello,   World!  "), "hello-world");
        assert_eq!(slugify("!!!"), "untitled");
        assert_eq!(slugify("Café"), "caf");
        let long = slugify(&"kata ".repeat(40));
        assert!(is_valid_id(&long));
        assert!(long.len() <= MAX_ID_LEN);
        assert!(!long.ends_with('-'));
    }

    #[test]
    fn parses_spec_example_with_flow_tags() {
        let input = "---\nid: stack-react\ntitle: Aturan Stack React\ntype: profile\ntags: [react, coding]\nupdated: 2026-12-31\n---\n\n- Pakai TypeScript.\n- Komponen fungsional saja.\n";
        let doc = parse_document(input).unwrap();
        assert_eq!(doc, sample_doc());
    }

    #[test]
    fn format_and_parse_roundtrip() {
        let doc = sample_doc();
        let md = format_document(&doc).unwrap();
        assert!(md.starts_with("---\nid: stack-react\n"));
        assert_eq!(md.matches("\n---\n").count(), 1);
        let parsed = parse_document(&md).unwrap();
        assert_eq!(parsed, doc);
        assert_eq!(format_document(&parsed).unwrap(), md);
    }

    #[test]
    fn accepts_crlf_and_bom_and_trims_body() {
        let doc = sample_doc();
        let md = format_document(&doc).unwrap();
        let crlf = format!("\u{feff}{}", md.replace('\n', "\r\n"));
        let parsed = parse_document(&crlf).unwrap();
        assert_eq!(parsed, doc);
    }

    #[test]
    fn rejects_broken_front_matter() {
        assert!(matches!(
            parse_document("tanpa frontmatter"),
            Err(Error::InvalidFrontMatter(_))
        ));
        assert!(matches!(
            parse_document("---\nid: x\n"),
            Err(Error::InvalidFrontMatter(_))
        ));
        assert!(matches!(
            parse_document("---\nid: x\ntitle: [rusak\n---\n"),
            Err(Error::Yaml(_))
        ));
        let without_title = "---\nid: x\ntitle: '   '\ntype: profile\nupdated: 2026-12-31\n---\n";
        assert!(matches!(
            parse_document(without_title),
            Err(Error::EmptyTitle)
        ));
    }

    #[test]
    fn parses_optional_project_field() {
        let mut doc = sample_doc();
        doc.kind = DocType::Project;
        doc.project = Some("snapback".to_string());
        let md = format_document(&doc).unwrap();
        assert!(md.contains("project: snapback"));
        let parsed = parse_document(&md).unwrap();
        assert_eq!(parsed.project.as_deref(), Some("snapback"));
    }

    #[test]
    fn enforces_size_limit_on_format_and_parse() {
        let mut doc = sample_doc();
        doc.body = "a".repeat(MAX_DOC_BYTES);
        let err = format_document(&doc).unwrap_err();
        assert!(matches!(err, Error::TooLarge { .. }));

        let oversized = format!("{}\n", "a".repeat(MAX_DOC_BYTES));
        assert!(matches!(
            parse_document(&oversized),
            Err(Error::TooLarge { .. })
        ));
    }

    #[test]
    fn inbox_item_roundtrip_and_status_check() {
        let item = InboxItem {
            id: "1735600000000-abcd1234".to_string(),
            title: "Gaya santai".to_string(),
            project: Some("snapback".to_string()),
            created: "2026-12-31T10:00:00Z".to_string(),
            body: "Gunakan bahasa santai.".to_string(),
        };
        let md = format_inbox_item(&item).unwrap();
        assert!(md.contains("status: pending"));
        assert_eq!(parse_inbox_item(&md).unwrap(), item);

        let bad_status = md.replace("status: pending", "status: approved");
        assert!(matches!(
            parse_inbox_item(&bad_status),
            Err(Error::InvalidFrontMatter(_))
        ));
    }

    #[test]
    fn normalizes_title_and_project() {
        assert_eq!(normalize_single_line("  Gaya\n  santai  "), "Gaya santai");
        assert_eq!(normalize_project(Some("   ")).unwrap(), None);
        assert_eq!(
            normalize_project(Some(" snapback ")).unwrap().as_deref(),
            Some("snapback")
        );
        assert!(matches!(
            normalize_project(Some("\u{7}")),
            Err(Error::InvalidProject(_))
        ));
        let long = "p".repeat(MAX_PROJECT_LEN + 1);
        assert!(matches!(
            normalize_project(Some(&long)),
            Err(Error::InvalidProject(_))
        ));
    }
}

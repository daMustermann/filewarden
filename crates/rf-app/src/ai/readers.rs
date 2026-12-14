//! Text for the assistant that the plain-text tool cannot give: Office-family
//! documents, and the words in a picture (Windows OCR, on this PC only).
//!
//! Both run on the assistant's worker thread. A failure is a short sentence the
//! model can act on, not an error of the whole turn.

use std::path::Path;

/// A larger file is not read: a turn needs the beginning, not a whole archive.
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// The Office family: the kinds `rf_win::docs` turns into Markdown or HTML.
pub fn document_ext(ext: &str) -> bool {
    matches!(
        ext,
        "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "xltx" | "pptx" | "pptm" | "ppsx" | "potx" | "odt" | "ods" | "odp" | "ott"
            | "rtf" | "html" | "htm" | "xhtml" | "mht" | "mhtml"
    )
}

/// The text of an Office-family document, as Markdown or cleaned text.
pub fn document(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("{} is larger than 32 MB", path.display()));
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !document_ext(&ext) {
        return Err(format!("a .{ext} file has no Office text; use read_text for plain text"));
    }
    let mut head = [0u8; 512];
    let n = {
        use std::io::Read;
        std::fs::File::open(path)
            .and_then(|mut f| f.read(&mut head))
            .map_err(|e| format!("{}: {e}", path.display()))?
    };
    let kind = rf_win::docs::kind_of(&ext, &head[..n])
        .ok_or_else(|| format!("the content of {} is not a document this build reads", path.display()))?;
    let doc = rf_win::docs::read(path, kind, &|s| s.to_string()).map_err(|e| e.to_string())?;
    Ok(match doc {
        rf_win::docs::Doc::Markdown(md) => md,
        rf_win::docs::Doc::Html(html) => html_to_text(&html),
    })
}

/// The text in an image, read by Windows' own OCR engine.
pub fn image_text(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("{} is larger than 32 MB", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = rf_win::ocr::recognize_encoded(&bytes).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for line in &text.lines {
        if !out.is_empty() {
            out.push('\n');
        }
        for (i, word) in line.iter().enumerate() {
            if i > 0 && text.spaced {
                out.push(' ');
            }
            out.push_str(&word.text);
        }
    }
    if out.trim().is_empty() {
        return Err("no text was found in the image".into());
    }
    Ok(out)
}

/// Tags out, text in. Enough for a saved web page; entities stay as they are.
fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let mut lines: Vec<String> = out
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    // (a page of markup leaves many blank lines)
    lines.dedup();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn html_loses_its_tags_and_keeps_its_words() {
        let text = super::html_to_text("<h1>Rechnung</h1><p>Stadtwerke <b>2026</b></p>");
        assert!(text.contains("Rechnung"));
        assert!(text.contains("Stadtwerke 2026"));
        assert!(!text.contains('<'));
    }

    #[test]
    fn a_plain_text_file_is_not_a_document() {
        let dir = std::env::temp_dir().join(format!("fw-readers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("notes.txt");
        std::fs::write(&p, b"hello").unwrap();
        assert!(super::document(&p).unwrap_err().contains("read_text"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

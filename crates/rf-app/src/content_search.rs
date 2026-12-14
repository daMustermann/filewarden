//! Inhaltssuche: the words inside files, not only their names.
//!
//! The search box takes `inhalt:wort` (`content:` and `içerik:` work too). The
//! search then walks the folder, reads text files and, when the option is on,
//! Office-family documents with the same reader as the assistant. Windows OCR can
//! read text in pictures; it is off by default because it is slow.
//!
//! Nothing leaves the PC: the readers are local. A match gives one row per file
//! (the first matching line), not one row per line.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ai::readers;

/// The search reads at most this many files. A folder with more is cut short, and
/// the report says so.
pub const MAX_FILES: usize = 40_000;
/// A text file larger than this is not read: a search should not wait for a log of
/// gigabytes. The beginning of every smaller file is enough.
const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// How deep the walk goes. Deeper trees are rare; a cap keeps a junction-less
/// symlink loop from running forever.
const MAX_DEPTH: usize = 24;
/// How many files are looked at between two progress messages.
const PROGRESS_EVERY: usize = 64;

/// Folders that never hold the user's own text.
const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", "__pycache__", ".venv", "venv", "$RECYCLE.BIN", "System Volume Information"];

/// What the search may read besides plain text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Office-family documents and HTML/RTF.
    pub documents: bool,
    /// Text in pictures, with Windows OCR.
    pub ocr: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { documents: true, ocr: false }
    }
}

/// One matching file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// The first matching line, 1-based.
    pub line: usize,
    /// That line, trimmed and shortened for a tooltip.
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Files looked at, whatever their kind: binary files and kinds the search does
    /// not read count too, so the cap also stops a folder of pictures.
    pub scanned: usize,
    pub hits: usize,
    /// The walk stopped at [`MAX_FILES`].
    pub truncated: bool,
    pub cancelled: bool,
}

/// `key:rest` when `key` names the content search in one of the known languages.
fn rest_of(query: &str) -> Option<&str> {
    let q = query.trim_start();
    let (key, rest) = q.split_once(':')?;
    // (fold_case turns `İ` into `i` and dotless `ı` into `i`)
    let key = rf_core::entry::fold_case(key);
    matches!(key.as_str(), "inhalt" | "content" | "içerik" | "icerik").then_some(rest)
}

/// The text after `inhalt:`, if the query is an content search. Empty after the
/// prefix is no search at all (the field still shows the prefix).
pub fn needle(query: &str) -> Option<String> {
    let rest = rest_of(query)?.trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

/// A text file this search reads as plain text.
fn text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "markdown" | "log" | "csv" | "tsv" | "json" | "jsonl" | "xml" | "toml" | "ini" | "cfg" | "conf" | "yaml"
            | "yml" | "rs" | "py" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "cc" | "hpp" | "cs" | "java"
            | "kt" | "kts" | "go" | "rb" | "php" | "lua" | "sh" | "bash" | "ps1" | "bat" | "cmd" | "sql" | "css" | "scss" | "sass"
            | "less" | "vue" | "svelte" | "tex" | "r" | "swift" | "dart" | "asm" | "gradle" | "properties" | "cmake" | "mk" | "vhd"
            | "vhdl"
    )
}

fn image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "heic" | "heif")
}

fn ext_of(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The text of a file the search can read, or None when the kind is not searched
/// or the file cannot be read.
fn text_of(path: &Path, options: Options) -> Option<String> {
    let ext = ext_of(path);
    if options.documents && readers::document_ext(&ext) {
        return readers::document(path).ok();
    }
    if options.ocr && image_ext(&ext) {
        return readers::image_text(path).ok();
    }
    if text_ext(&ext) { text_file(path) } else { None }
}

/// Plain text: UTF-8 (with or without its mark) and UTF-16 with a mark. A NUL byte
/// means binary, and binary files are skipped.
fn text_file(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TEXT_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// The first line of `text` that holds `needle`, ignoring case.
fn first_line(text: &str, needle: &str) -> Option<(usize, String)> {
    let needle = needle.to_lowercase();
    for (i, line) in text.lines().enumerate() {
        if line.to_lowercase().contains(&needle) {
            let mut snippet: String = line.trim().chars().take(240).collect();
            if line.trim().chars().count() > 240 {
                snippet.push('…');
            }
            return Some((i + 1, snippet));
        }
    }
    None
}

/// Finds files under `root` whose text holds `needle`. Runs on a worker thread;
/// `cancel` stops it between files. `on_hit` gets each matching file once, as soon
/// as it is found.
pub fn find(
    root: &Path,
    needle: &str,
    options: Options,
    include_hidden: bool,
    cancel: &AtomicBool,
    on_hit: &mut dyn FnMut(Hit),
    // Called every few files and when the cap cuts the walk short.
    progress: &mut dyn FnMut(&Report),
) -> Report {
    let mut report = Report::default();
    if needle.trim().is_empty() || !root.is_dir() {
        return report;
    }
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                return report;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if depth < MAX_DEPTH && !SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s)) && !(!include_hidden && hidden(&path, &name)) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            if !include_hidden && hidden(&path, &entry.file_name().to_string_lossy()) {
                continue;
            }
            if report.scanned >= MAX_FILES {
                report.truncated = true;
                progress(&report);
                return report;
            }
            report.scanned += 1;
            if report.scanned % PROGRESS_EVERY == 0 {
                progress(&report);
            }
            let Some(text) = text_of(&path, options) else { continue };
            if let Some((line, snippet)) = first_line(&text, needle) {
                report.hits += 1;
                on_hit(Hit { path, line, text: snippet });
            }
        }
    }
    report
}

/// Windows' hidden attribute, or a name that starts with a dot.
fn hidden(path: &Path, name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return std::fs::symlink_metadata(path).map(|m| m.file_attributes() & 0x2 != 0).unwrap_or(false);
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn fixture(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("fw-content-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("notes.txt"), "Erste Zeile\nDie Rechnung ist bezahlt.\n").unwrap();
        std::fs::write(root.join("sub").join("log.md"), "nothing here\n").unwrap();
        std::fs::write(root.join("data.bin"), [0u8, 1, 2, 3]).unwrap();
        std::fs::write(root.join(".hidden.txt"), "geheim\n").unwrap();
        root
    }

    #[test]
    fn the_prefix_is_known_in_three_languages() {
        assert_eq!(needle("inhalt:Rechnung").as_deref(), Some("Rechnung"));
        assert_eq!(needle("  CONTENT: two words ").as_deref(), Some("two words"));
        assert_eq!(needle("içerik: fatura").as_deref(), Some("fatura"));
        assert_eq!(needle("inhalt:"), None);
        assert_eq!(needle("rechnung"), None);
        assert_eq!(needle("tag:rechnung"), None);
    }

    #[test]
    fn text_files_are_searched_case_insensitively_and_binary_files_are_skipped() {
        let root = fixture("basic");
        let cancel = AtomicBool::new(false);
        let mut hits = Vec::new();
        let report = find(&root, "rechnung", Options::default(), false, &cancel, &mut |h| hits.push(h), &mut |_| {});
        assert_eq!(report.hits, 1, "{report:?}");
        assert_eq!(hits[0].line, 2);
        assert!(hits[0].text.contains("Rechnung"));
        assert!(report.scanned >= 3, "every plain file is looked at, the binary one too");
        assert!(!hits.iter().any(|h| h.path.ends_with("data.bin")));

        // hidden files stay out unless asked for
        let mut all = Vec::new();
        find(&root, "geheim", Options::default(), true, &cancel, &mut |h| all.push(h), &mut |_| {});
        assert_eq!(all.len(), 1);
        let mut none = Vec::new();
        find(&root, "geheim", Options::default(), false, &cancel, &mut |h| none.push(h), &mut |_| {});
        assert!(none.is_empty());

        // a cancelled search says so and returns
        let stop = AtomicBool::new(true);
        let report = find(&root, "rechnung", Options::default(), false, &stop, &mut |_| panic!("no hit after cancel"), &mut |_| {});
        assert!(report.cancelled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn utf16_text_is_read() {
        let root = fixture("utf16");
        let mut bytes = vec![0xFF, 0xFE];
        for u in "Fatura ödendi".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(root.join("utf16.txt"), bytes).unwrap();
        let cancel = AtomicBool::new(false);
        let mut hits = Vec::new();
        find(&root, "fatura", Options::default(), false, &cancel, &mut |h| hits.push(h), &mut |_| {});
        assert_eq!(hits.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_searched_kinds_are_read() {
        assert!(text_ext("md") && text_ext("rs") && !text_ext("exe") && !text_ext("png"));
        assert!(image_ext("png") && !image_ext("txt"));
        assert!(readers::document_ext("docx") && !readers::document_ext("txt"));
    }
}

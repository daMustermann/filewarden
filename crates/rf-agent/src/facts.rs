//! What a file is, in the terms a person and a vision model use: the extension,
//! the real type from the first bytes, the kind, and how it can be previewed.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    pub ext: String,
    pub kind: &'static str,
    pub mime: String,
    pub size: u64,
    pub modified_ms: u64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub preview: &'static str,
    /// A raster image the endpoint may be shown (PNG, JPEG, GIF, WebP, BMP).
    pub viewable_image: bool,
}

impl Facts {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "ext": self.ext,
            "kind": self.kind,
            "mime": self.mime,
            "size": self.size,
            "size_human": super::size_text(self.size),
            "modified_ms": self.modified_ms,
            "is_dir": self.is_dir,
            "is_symlink": self.is_symlink,
            "preview": self.preview,
            "viewable_image": self.viewable_image,
        })
    }
}

/// Reads the facts of `p` (a symlink is followed for the metadata, and said so).
pub fn facts(p: &Path) -> std::io::Result<Facts> {
    let link = std::fs::symlink_metadata(p)?;
    let is_symlink = link.file_type().is_symlink();
    let meta = if is_symlink { std::fs::metadata(p)? } else { link };
    let is_dir = meta.is_dir();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let head = if is_dir { Vec::new() } else { head_bytes(p, 64).unwrap_or_default() };
    let mime = sniff_mime(&head, &ext).to_string();
    let kind = kind_of(&mime, &ext, is_dir);
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    let viewable_image = matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp");
    let preview = if is_dir {
        "icon"
    } else if viewable_image {
        "thumbnail"
    } else if mime == "application/pdf" {
        "page"
    } else if kind == "video" {
        "frame"
    } else if kind == "text" || kind == "code" {
        "text"
    } else {
        "icon"
    };
    Ok(Facts { name, ext, kind, mime, size: meta.len(), modified_ms, is_dir, is_symlink, preview, viewable_image })
}

fn head_bytes(p: &Path, n: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(p)?;
    let mut buf = vec![0u8; n];
    let got = f.read(&mut buf)?;
    buf.truncate(got);
    Ok(buf)
}

/// The type from the first bytes. The extension is only a hint.
pub fn sniff_mime(head: &[u8], ext: &str) -> &'static str {
    let starts = |sig: &[u8]| head.len() >= sig.len() && head.starts_with(sig);
    if starts(&[0x89, b'P', b'N', b'G']) {
        return "image/png";
    }
    if starts(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg";
    }
    if starts(b"GIF8") {
        return "image/gif";
    }
    if starts(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        return "image/webp";
    }
    if starts(b"BM") {
        return "image/bmp";
    }
    if starts(b"%PDF") {
        return "application/pdf";
    }
    if starts(&[0x37, 0x7A, 0xBC, 0xAF]) {
        return "application/x-7z-compressed";
    }
    if starts(b"Rar!") {
        return "application/vnd.rar";
    }
    if starts(b"PK\x03\x04") {
        return match ext {
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "epub" => "application/epub+zip",
            _ => "application/zip",
        };
    }
    if starts(b"ID3") {
        return "audio/mpeg";
    }
    if starts(b"fLaC") {
        return "audio/flac";
    }
    if starts(b"OggS") {
        return "audio/ogg";
    }
    if starts(b"RIFF") && head.get(8..12) == Some(b"WAVE") {
        return "audio/wav";
    }
    if head.get(4..8) == Some(b"ftyp") {
        return "video/mp4";
    }
    if starts(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return match ext {
            "webm" => "video/webm",
            _ => "video/x-matroska",
        };
    }
    if starts(b"MZ") {
        return "application/vnd.microsoft.portable-executable";
    }
    if starts(&[0x7F, b'E', b'L', b'F']) {
        return "application/x-elf";
    }
    by_ext(ext)
}

fn by_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "tar" | "gz" | "zst" | "xz" => "application/x-tar",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/aac",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "txt" | "md" | "log" | "rst" => "text/plain",
        "csv" | "tsv" => "text/csv",
        "json" | "jsonl" => "application/json",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" | "ts" => "text/javascript",
        "py" | "rs" | "go" | "c" | "h" | "cpp" | "cs" | "java" | "kt" | "swift" | "php" | "rb" | "sh" | "ps1" | "bat" | "cmd" => "text/plain",
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" => "text/plain",
        "exe" | "dll" => "application/vnd.microsoft.portable-executable",
        "iso" => "application/x-iso9660-image",
        _ => "application/octet-stream",
    }
}

pub fn kind_of(mime: &str, ext: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "folder";
    }
    if mime.starts_with("image/") {
        return "image";
    }
    if mime.starts_with("video/") {
        return "video";
    }
    if mime.starts_with("audio/") {
        return "audio";
    }
    if mime == "application/pdf" || mime.contains("wordprocessing") || mime.contains("spreadsheet") || mime.contains("presentation") || mime == "application/epub+zip" {
        return "document";
    }
    if mime.contains("zip") || mime.contains("rar") || mime.contains("7z") || mime == "application/x-tar" || mime.contains("iso9660") {
        return "archive";
    }
    if mime == "application/vnd.microsoft.portable-executable" || mime == "application/x-elf" {
        return "program";
    }
    if mime.starts_with("text/") || mime == "application/json" || mime == "application/xml" {
        return if matches!(ext, "py" | "rs" | "go" | "c" | "h" | "cpp" | "cs" | "java" | "kt" | "swift" | "php" | "rb" | "sh" | "ps1" | "bat" | "cmd" | "js" | "mjs" | "ts" | "css" | "html" | "toml" | "yaml" | "yml" | "ini") {
            "code"
        } else {
            "text"
        };
    }
    "other"
}

/// Human-readable size, in the German style the app also uses elsewhere: 1,4 MB.
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    let (v, unit) = if b < KB {
        return format!("{bytes} B");
    } else if b < KB * KB {
        (b / KB, "KB")
    } else if b < KB * KB * KB {
        (b / (KB * KB), "MB")
    } else {
        (b / (KB * KB * KB), "GB")
    };
    let s = format!("{v:.1}");
    format!("{} {unit}", s.replace('.', ","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_bytes_win_over_the_extension() {
        assert_eq!(sniff_mime(&[0x89, b'P', b'N', b'G', 0x0D], "jpg"), "image/png");
        assert_eq!(sniff_mime(&[0xFF, 0xD8, 0xFF, 0xE0], "png"), "image/jpeg");
        assert_eq!(sniff_mime(b"%PDF-1.7", "txt"), "application/pdf");
        assert_eq!(sniff_mime(b"PK\x03\x04", "docx"), "application/vnd.openxmlformats-officedocument.wordprocessingml.document");
        assert_eq!(sniff_mime(b"hello", "md"), "text/plain");
        assert_eq!(sniff_mime(b"hello", ""), "application/octet-stream");
    }

    #[test]
    fn kinds_and_previews_follow_the_type() {
        let f = Facts {
            name: "a.png".into(),
            ext: "png".into(),
            kind: kind_of("image/png", "png", false),
            mime: "image/png".into(),
            size: 2048,
            modified_ms: 0,
            is_dir: false,
            is_symlink: false,
            preview: "thumbnail",
            viewable_image: true,
        };
        assert_eq!(f.kind, "image");
        assert_eq!(f.to_json()["size_human"], "2,0 KB");
        assert_eq!(kind_of("video/mp4", "mp4", false), "video");
        assert_eq!(kind_of("text/plain", "rs", false), "code");
        assert_eq!(kind_of("application/octet-stream", "", true), "folder");
    }

    #[test]
    fn sizes_read_like_a_person_writes_them() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1024), "1,0 KB");
        assert_eq!(size_text(1024 * 1024 * 3 / 2), "1,5 MB");
    }
}

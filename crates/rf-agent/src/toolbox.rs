//! The tool loop's file side: reads run at once, writes become plan steps.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::facts;
use crate::plan::{check_name, Action, Guard, Plan};

const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", "__pycache__", ".venv", "venv", "$RECYCLE.BIN", "System Volume Information"];
const MAX_READ_BYTES: usize = 256 * 1024;

/// Reads text the app can get but this crate cannot: Office documents and the text in
/// an image. The app gives these, so `rf-agent` stays free of Windows code.
pub type TextReader = Arc<dyn Fn(&Path) -> Result<String, String> + Send + Sync>;

pub struct Toolbox {
    guard: Guard,
    actions: Vec<Action>,
    warnings: Vec<String>,
    document: Option<TextReader>,
    image_text: Option<TextReader>,
}

impl Toolbox {
    pub fn new(guard: Guard) -> Self {
        Self { guard, actions: Vec::new(), warnings: Vec::new(), document: None, image_text: None }
    }

    /// Lets `read_document` work (the app's Office/ODF/RTF/HTML reader).
    pub fn with_document_reader(mut self, reader: TextReader) -> Self {
        self.document = Some(reader);
        self
    }

    /// Lets `read_image_text` work (the app's Windows OCR).
    pub fn with_image_text_reader(mut self, reader: TextReader) -> Self {
        self.image_text = Some(reader);
        self
    }

    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    pub fn planned(&self) -> usize {
        self.actions.len()
    }

    /// Runs a read tool. Errors are for the model: a short sentence it can act on.
    pub fn read(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "list_folder" => self.list_folder(args),
            "find_files" => self.find_files(args),
            "search_text" => self.search_text(args),
            "file_info" => self.file_info(args),
            "read_text" => self.read_text(args),
            "read_document" => self.extra_text(args, self.document.as_ref(), "reading documents is off in the assistant's options"),
            "read_image_text" => self.extra_text(args, self.image_text.as_ref(), "reading text in images is off in the assistant's options"),
            "preview" => self.preview(args),
            "disk_usage" => self.disk_usage(args),
            "recent_changes" => self.recent_changes(args),
            other => Err(format!("there is no tool called {other}")),
        }
    }

    /// Turns a write call into plan steps. The same tool name is repeated as often
    /// as the model calls it; each call adds one step.
    pub fn write(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        let before = self.actions.len();
        match name {
            "create_folder" => {
                let p = self.write_path(args.get("path"))?;
                self.actions.push(Action::Mkdir { path: p });
            }
            "rename" => {
                let from = self.guard.resolve(&str_arg(args, "path")?)?;
                self.guard.check_writable(&from)?;
                let new_name = str_arg(args, "new_name")?;
                check_name(&new_name)?;
                let to = from.parent().ok_or("the item has no folder")?.join(new_name);
                if to.exists() {
                    self.warnings.push(format!("{} already exists; the rename will not run", crate::plan::clean(&to)));
                }
                self.actions.push(Action::Rename { from, to });
            }
            "move" | "copy" => {
                let sources = paths_arg(args, "paths")?;
                // (a folder a step above creates is allowed: the steps run in order)
                let dest = self.guard.resolve_for_write(&str_arg(args, "dest")?)?;
                if dest.exists() {
                    self.guard.check_dir(&dest)?;
                } else {
                    self.warnings.push(format!("{} does not exist yet; it must be created first", crate::plan::clean(&dest)));
                }
                for s in &sources {
                    let target = dest.join(s.file_name().ok_or("an item has no name")?);
                    if target.exists() {
                        self.warnings.push(format!("{} already exists; it will not be overwritten", crate::plan::clean(&target)));
                    }
                }
                if name == "move" {
                    self.actions.push(Action::Move { sources, dest });
                } else {
                    self.actions.push(Action::Copy { sources, dest });
                }
            }
            "trash" => {
                let sources = paths_arg(args, "paths")?;
                for s in &sources {
                    self.guard.check_writable(s)?;
                }
                self.actions.push(Action::Trash { paths: sources });
            }
            "write_text" => {
                let p = self.write_path(args.get("path"))?;
                let content = str_arg(args, "content")?;
                if p.exists() {
                    self.warnings.push(format!("{} already exists; the file will not run", crate::plan::clean(&p)));
                }
                self.actions.push(Action::WriteText { path: p, content });
            }
            other => return Err(format!("there is no tool called {other}")),
        }
        let step = self.actions.len() - before;
        Ok(json!({
            "planned": true,
            "step": step,
            "action": name,
            "note": "It is in the plan. The user applies the plan; do not claim it is done."
        }))
    }

    pub fn finish(self) -> Option<Plan> {
        if self.actions.is_empty() {
            return None;
        }
        let mut plan = Plan { actions: self.actions, warnings: self.warnings };
        if plan.items() > 5_000 {
            plan.warnings.push("more than 5000 items: split it into smaller plans".into());
        }
        Some(plan)
    }

    /// A new path for a write, inside the roots.
    fn write_path(&self, v: Option<&Value>) -> Result<PathBuf, String> {
        let raw = v.and_then(Value::as_str).ok_or("no path was given")?;
        let p = self.guard.resolve_for_write(raw)?;
        self.guard.check_writable(&p)?;
        Ok(p)
    }

    /// A tool whose text comes from the app (a document or an image).
    fn extra_text(&self, args: &Value, reader: Option<&TextReader>, off: &str) -> Result<Value, String> {
        let reader = reader.ok_or_else(|| off.to_string())?;
        let p = self.guard.resolve(&str_arg(args, "path")?)?;
        if !p.is_file() {
            return Err(format!("{} is not a file", crate::plan::clean(&p)));
        }
        let text = reader(&p)?;
        let max = args.get("max_chars").and_then(Value::as_u64).unwrap_or(20_000).clamp(1, 200_000) as usize;
        let count = text.chars().count();
        let (text, truncated) = if count > max {
            (text.chars().take(max).collect::<String>(), true)
        } else {
            (text, false)
        };
        Ok(json!({
            "path": crate::plan::clean(&p),
            "text": text,
            "chars": count,
            "truncated": truncated,
        }))
    }

    fn root(&self, args: &Value) -> Result<PathBuf, String> {
        match args.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            Some(p) => self.guard.resolve(p),
            None => self.guard.resolve(&self.guard.current().to_string_lossy()),
        }
    }

    fn list_folder(&self, args: &Value) -> Result<Value, String> {
        let root = self.root(args)?;
        self.guard.check_dir(&root)?;
        let depth = args.get("depth").and_then(Value::as_u64).unwrap_or(1).clamp(1, 3) as usize;
        let hidden = args.get("include_hidden").and_then(Value::as_bool).unwrap_or(false);
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(200).clamp(1, 500) as usize;
        let mut out = Vec::new();
        let mut total = 0usize;
        walk(&root, depth, hidden, &mut |p, m| {
            total += 1;
            if out.len() < limit {
                let rel = p.strip_prefix(&root).unwrap_or(p);
                let mut f = facts::facts(p).ok();
                if let Some(f) = f.as_mut() {
                    f.name = rel.to_string_lossy().replace('\\', "/");
                }
                out.push(f.map(|f| {
                    let mut v = f.to_json();
                    v["modified_ms"] = json!(m);
                    v
                }));
            }
            true
        });
        Ok(json!({
            "path": crate::plan::clean(&root),
            "entries": out.into_iter().flatten().collect::<Vec<_>>(),
            "seen": total,
            "truncated": total >= limit,
        }))
    }

    fn find_files(&self, args: &Value) -> Result<Value, String> {
        let root = self.root(args)?;
        self.guard.check_dir(&root)?;
        let pattern = str_arg(args, "pattern")?;
        let max_depth = args.get("max_depth").and_then(Value::as_u64).unwrap_or(6).clamp(1, 10) as usize;
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 300) as usize;
        let mut hits = Vec::new();
        walk(&root, max_depth, true, &mut |p, _| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if glob_ci(&name, &pattern) && hits.len() < limit {
                hits.push(json!({
                    "path": crate::plan::clean(p),
                    "rel": p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/"),
                    "is_dir": p.is_dir(),
                }));
            }
            true
        });
        Ok(json!({ "pattern": pattern, "matches": hits, "truncated": hits.len() >= limit }))
    }

    fn search_text(&self, args: &Value) -> Result<Value, String> {
        let root = self.root(args)?;
        self.guard.check_dir(&root)?;
        let needle = str_arg(args, "pattern")?;
        let glob = args.get("glob").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        let limit = args.get("max_hits").and_then(Value::as_u64).unwrap_or(40).clamp(1, 100) as usize;
        let needle_lower = needle.to_lowercase();
        let mut hits = Vec::new();
        walk_files(&root, 6, &mut |p| {
            if hits.len() >= limit {
                return false;
            }
            if let Some(g) = glob {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !glob_ci(&name, g) {
                    return true;
                }
            }
            let Ok(text) = read_text_lossy(p, MAX_READ_BYTES) else { return true };
            if text.as_bytes().iter().take(8192).any(|b| *b == 0) {
                return true;
            }
            for (i, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(&needle_lower) {
                    hits.push(json!({
                        "path": crate::plan::clean(p),
                        "rel": p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/"),
                        "line": i + 1,
                        "text": line.trim().chars().take(240).collect::<String>(),
                    }));
                    if hits.len() >= limit {
                        break;
                    }
                }
            }
            true
        });
        Ok(json!({ "pattern": needle, "hits": hits, "truncated": hits.len() >= limit }))
    }

    fn file_info(&self, args: &Value) -> Result<Value, String> {
        let p = self.guard.resolve(&str_arg(args, "path")?)?;
        facts::facts(&p)
            .map(|f| {
                let mut v = f.to_json();
                v["path"] = json!(crate::plan::clean(&p));
                v
            })
            .map_err(|e| format!("{}: {e}", crate::plan::clean(&p)))
    }

    fn read_text(&self, args: &Value) -> Result<Value, String> {
        let p = self.guard.resolve(&str_arg(args, "path")?)?;
        if p.is_dir() {
            return Err("that is a folder".into());
        }
        let max = args.get("max_bytes").and_then(Value::as_u64).unwrap_or(32_768).min(MAX_READ_BYTES as u64) as usize;
        let text = read_text_lossy(&p, max).map_err(|e| format!("{}: {e}", crate::plan::clean(&p)))?;
        if text.as_bytes().iter().take(8192).any(|b| *b == 0) {
            return Err("that file looks binary".into());
        }
        let truncated = std::fs::metadata(&p).map(|m| m.len() as usize > max).unwrap_or(false);
        Ok(json!({ "path": crate::plan::clean(&p), "text": text, "truncated": truncated }))
    }

    fn preview(&self, args: &Value) -> Result<Value, String> {
        let p = self.guard.resolve(&str_arg(args, "path")?)?;
        let f = facts::facts(&p).map_err(|e| format!("{}: {e}", crate::plan::clean(&p)))?;
        let mut excerpt = None;
        if f.kind == "text" || f.kind == "code" {
            excerpt = read_text_lossy(&p, 8 * 1024).ok().map(|t| t.chars().take(4_000).collect::<String>());
        }
        Ok(json!({
            "path": crate::plan::clean(&p),
            "facts": f.to_json(),
            "excerpt": excerpt,
            "image_attached": f.viewable_image,
            "note": if f.viewable_image {
                "The host attaches the image to this turn when the endpoint can see images."
            } else if excerpt.is_some() {
                "The text excerpt is above."
            } else {
                "No pixels are available for this type; the facts are what the host knows."
            }
        }))
    }

    fn disk_usage(&self, args: &Value) -> Result<Value, String> {
        let root = self.root(args)?;
        self.guard.check_dir(&root)?;
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 50) as usize;
        let mut sizes: Vec<(String, u64, bool)> = Vec::new();
        for entry in std::fs::read_dir(&root).map_err(|e| e.to_string())? {
            let Ok(entry) = entry else { continue };
            let p = entry.path();
            let is_dir = p.is_dir();
            let size = if is_dir { dir_size(&p, 50_000) } else { entry.metadata().map(|m| m.len()).unwrap_or(0) };
            sizes.push((entry.file_name().to_string_lossy().into_owned(), size, is_dir));
        }
        sizes.sort_by(|a, b| b.1.cmp(&a.1));
        let total: u64 = sizes.iter().map(|s| s.1).sum();
        let top: Vec<Value> = sizes
            .iter()
            .take(limit)
            .map(|(n, s, d)| json!({ "name": n, "bytes": s, "size": facts::size_text(*s), "is_dir": d }))
            .collect();
        Ok(json!({ "path": crate::plan::clean(&root), "total": total, "total_human": facts::size_text(total), "entries": top }))
    }

    fn recent_changes(&self, args: &Value) -> Result<Value, String> {
        let root = self.root(args)?;
        self.guard.check_dir(&root)?;
        let minutes = args.get("minutes").and_then(Value::as_u64).unwrap_or(1440).clamp(1, 10_080);
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, 100) as usize;
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0).saturating_sub(minutes * 60);
        let mut hits: Vec<(u64, String, u64)> = Vec::new();
        walk_files(&root, 6, &mut |p| {
            let Ok(meta) = std::fs::metadata(p) else { return true };
            let Ok(modi) = meta.modified() else { return true };
            let secs = modi.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            if secs >= since {
                hits.push((secs, crate::plan::clean(p), meta.len()));
            }
            true
        });
        hits.sort_by(|a, b| b.0.cmp(&a.0));
        hits.truncate(limit);
        Ok(json!({
            "path": crate::plan::clean(&root),
            "minutes": minutes,
            "changes": hits.iter().map(|(t, p, s)| json!({ "path": p, "changed_s": t, "bytes": s })).collect::<Vec<_>>()
        }))
    }
}

fn str_arg(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("the argument {key} is missing"))
}

fn paths_arg(args: &Value, key: &str) -> Result<Vec<PathBuf>, String> {
    let list = args.get(key).and_then(Value::as_array).ok_or_else(|| format!("the argument {key} is missing"))?;
    if list.is_empty() {
        return Err(format!("{key} is empty"));
    }
    if list.len() > 500 {
        return Err("more than 500 items at once: split it".into());
    }
    list.iter()
        .map(|v| v.as_str().ok_or_else(|| format!("{key} holds a value that is not a path")))
        .map(|r| r.and_then(|s| {
            let p = std::path::Path::new(s);
            Ok(p.to_path_buf())
        }))
        .collect::<Result<Vec<_>, String>>()
}

/// Walks folders to `depth` (1 lists the children). `each` returns whether to go on.
fn walk(root: &Path, depth: usize, hidden: bool, each: &mut dyn FnMut(&Path, u64) -> bool) {
    fn go(dir: &Path, level: usize, max: usize, hidden: bool, each: &mut dyn FnMut(&Path, u64) -> bool) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else { return true };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| {
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            (!is_dir, e.file_name().to_string_lossy().to_lowercase())
        });
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if !hidden && (name.starts_with('.') || name.starts_with('$')) {
                continue;
            }
            let p = e.path();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let m = e
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if !each(&p, m) {
                return false;
            }
            if is_dir && level < max && !SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(&name)) && go(&p, level + 1, max, hidden, each) == false {
                return false;
            }
        }
        true
    }
    let _ = go(root, 1, depth, hidden, each);
}

fn walk_files(root: &Path, depth: usize, each: &mut dyn FnMut(&Path) -> bool) {
    fn go(dir: &Path, level: usize, max: usize, each: &mut dyn FnMut(&Path) -> bool) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else { return true };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if level < max && !name.starts_with('.') && !SKIP_DIRS.iter().any(|s| s.eq_ignore_ascii_case(&name)) && !go(&p, level + 1, max, each) {
                    return false;
                }
            } else if ft.is_file() && !each(&p) {
                return false;
            }
        }
        true
    }
    let _ = go(root, 1, depth, each);
}

fn dir_size(dir: &Path, budget: usize) -> u64 {
    let mut total = 0;
    let mut left = budget;
    fn go(dir: &Path, total: &mut u64, left: &mut usize) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            if *left == 0 {
                return;
            }
            *left -= 1;
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                go(&p, total, left);
            } else {
                *total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    go(dir, &mut total, &mut left);
    total
}

/// `*` and `?`, case ignored. Enough for file names, without a regex engine.
pub fn glob_ci(name: &str, pattern: &str) -> bool {
    fn go(n: &[char], p: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => go(n, rest) || (!n.is_empty() && go(&n[1..], p)),
            Some(('?', rest)) => !n.is_empty() && go(&n[1..], rest),
            Some((c, rest)) => n.first().is_some_and(|x| x.eq_ignore_ascii_case(c)) && go(&n[1..], rest),
        }
    }
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    go(&n, &p)
}

/// UTF-8 (lossy), UTF-16 with a BOM, and Latin-1-ish bytes as a last resort.
pub fn read_text_lossy(p: &Path, max: usize) -> std::io::Result<String> {
    use std::io::Read;
    let f = std::fs::File::open(p)?;
    let mut buf = Vec::new();
    f.take(max as u64).read_to_end(&mut buf)?;
    if buf.starts_with(&[0xFF, 0xFE]) {
        let words: Vec<u16> = buf[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return Ok(String::from_utf16_lossy(&words));
    }
    if buf.starts_with(&[0xFE, 0xFF]) {
        let words: Vec<u16> = buf[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return Ok(String::from_utf16_lossy(&words));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fw-tools-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("notes.txt"), "alpha\nBeta\n").unwrap();
        std::fs::write(d.join("photo.PNG"), [0x89, b'P', b'N', b'G', 0, 0]).unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/deep.txt"), "beta deep").unwrap();
        std::fs::create_dir(d.join(".git")).unwrap();
        d
    }

    fn boxed(d: &Path) -> Toolbox {
        Toolbox::new(Guard::new(d.to_path_buf()))
    }

    #[test]
    fn a_listing_is_sorted_with_folders_first() {
        let root = fixture("list");
        let mut t = boxed(&root);
        let v = t.read("list_folder", &json!({})).unwrap();
        let names: Vec<String> = v["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names[0], "sub");
        assert!(names.contains(&"notes.txt".to_string()));
        assert!(names.contains(&"photo.PNG".to_string()));
        assert!(!names.iter().any(|n| n.contains(".git")), "hidden is off by default");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn find_and_search_reach_into_children() {
        let root = fixture("find");
        let mut t = boxed(&root);
        let v = t.read("find_files", &json!({ "pattern": "*.txt" })).unwrap();
        assert_eq!(v["matches"].as_array().unwrap().len(), 2);
        let v = t.read("search_text", &json!({ "pattern": "beta" })).unwrap();
        let hits = v["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h["line"] == 2));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn facts_and_previews_say_what_a_file_is() {
        let root = fixture("facts");
        let mut t = boxed(&root);
        let v = t.read("file_info", &json!({ "path": "photo.PNG" })).unwrap();
        assert_eq!(v["mime"], "image/png");
        assert_eq!(v["preview"], "thumbnail");
        let v = t.read("preview", &json!({ "path": "notes.txt" })).unwrap();
        assert!(v["excerpt"].as_str().unwrap().contains("alpha"));
        assert_eq!(v["image_attached"], false);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_write_call_becomes_a_step_and_the_plan_says_what_it_touches() {
        let root = fixture("plan");
        let mut t = boxed(&root);
        t.write("create_folder", &json!({ "path": "sorted" })).unwrap();
        t.write("rename", &json!({ "path": "notes.txt", "new_name": "notes alt.txt" })).unwrap();
        t.write("move", &json!({ "paths": ["photo.PNG"], "dest": "sorted" })).unwrap();
        let plan = t.finish().unwrap();
        assert_eq!(plan.actions.len(), 3);
        assert_eq!(plan.items(), 3);
        assert!(!plan.destructive());
        assert!(plan.to_json()["actions"][1]["to"].as_str().unwrap().ends_with("notes alt.txt"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn writes_outside_the_open_folder_never_become_steps() {
        let root = fixture("guard");
        let mut t = boxed(&root);
        assert!(t.write("create_folder", &json!({ "path": "../outside" })).is_err());
        assert!(t.write("trash", &json!({ "paths": ["C:\\Windows\\notepad.exe"] })).is_err());
        assert!(t.finish().is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_conflict_is_a_warning_and_the_user_still_decides() {
        let root = fixture("conflict");
        let mut t = boxed(&root);
        t.write("copy", &json!({ "paths": ["notes.txt"], "dest": "." })).unwrap();
        let plan = t.finish().unwrap();
        assert_eq!(plan.warnings.len(), 1);
        assert!(plan.warnings[0].contains("already exists"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn document_and_image_text_come_from_the_app_reader() {
        let root = fixture("readers");
        let mut t = boxed(&root)
            .with_document_reader(Arc::new(|_: &Path| Ok("doc text".into())))
            .with_image_text_reader(Arc::new(|_: &Path| Ok("ocr text".into())));
        let v = t.read("read_document", &json!({ "path": "notes.txt" })).unwrap();
        assert_eq!(v["text"], "doc text");
        assert_eq!(v["truncated"], false);
        let v = t.read("read_image_text", &json!({ "path": "photo.PNG" })).unwrap();
        assert_eq!(v["text"], "ocr text");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_turned_off_reader_says_so_and_reads_nothing() {
        let root = fixture("reader-off");
        let mut t = boxed(&root);
        let e = t.read("read_document", &json!({ "path": "notes.txt" })).unwrap_err();
        assert!(e.contains("off in the assistant's options"), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn globbing_ignores_case_and_uses_star() {
        assert!(glob_ci("Report.PDF", "*.pdf"));
        assert!(glob_ci("a.txt", "a?txt"));
        assert!(!glob_ci("ab.txt", "a?txt"));
        assert!(glob_ci("x", "*"));
    }
}

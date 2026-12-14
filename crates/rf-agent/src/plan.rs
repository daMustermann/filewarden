//! Plans and their path guard. A plan is a list of things the user can read before
//! anything happens. The guard makes sure a path from a model stays inside the
//! folders the user opened.

use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Mkdir { path: PathBuf },
    Rename { from: PathBuf, to: PathBuf },
    Move { sources: Vec<PathBuf>, dest: PathBuf },
    Copy { sources: Vec<PathBuf>, dest: PathBuf },
    Trash { paths: Vec<PathBuf> },
    WriteText { path: PathBuf, content: String },
}

impl Action {
    pub fn tool(&self) -> &'static str {
        match self {
            Action::Mkdir { .. } => "create_folder",
            Action::Rename { .. } => "rename",
            Action::Move { .. } => "move",
            Action::Copy { .. } => "copy",
            Action::Trash { .. } => "trash",
            Action::WriteText { .. } => "write_text",
        }
    }

    pub fn destructive(&self) -> bool {
        matches!(self, Action::Trash { .. })
    }

    /// The items the action touches.
    pub fn items(&self) -> usize {
        match self {
            Action::Mkdir { .. } | Action::Rename { .. } | Action::WriteText { .. } => 1,
            Action::Move { sources, .. } | Action::Copy { sources, .. } => sources.len(),
            Action::Trash { paths } => paths.len(),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Action::Mkdir { path } => json!({ "tool": "create_folder", "path": clean(path) }),
            Action::Rename { from, to } => json!({ "tool": "rename", "from": clean(from), "to": clean(to) }),
            Action::Move { sources, dest } => {
                json!({ "tool": "move", "paths": sources.iter().map(|p| clean(p)).collect::<Vec<_>>(), "dest": clean(dest) })
            }
            Action::Copy { sources, dest } => {
                json!({ "tool": "copy", "paths": sources.iter().map(|p| clean(p)).collect::<Vec<_>>(), "dest": clean(dest) })
            }
            Action::Trash { paths } => json!({ "tool": "trash", "paths": paths.iter().map(|p| clean(p)).collect::<Vec<_>>() }),
            Action::WriteText { path, content } => {
                json!({ "tool": "write_text", "path": clean(path), "bytes": content.len() })
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub actions: Vec<Action>,
    pub warnings: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    pub fn items(&self) -> usize {
        self.actions.iter().map(Action::items).sum()
    }

    pub fn destructive(&self) -> bool {
        self.actions.iter().any(Action::destructive)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "actions": self.actions.iter().map(Action::to_json).collect::<Vec<_>>(),
            "warnings": self.warnings,
            "items": self.items(),
        })
    }
}

/// Paths for a person: without Windows' `\\?\` prefix.
pub fn clean(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn lower(p: &Path) -> String {
    clean(p).to_lowercase().replace('/', "\\")
}

fn under(path: &Path, root: &Path) -> bool {
    if path == root {
        return true;
    }
    let (p, r) = (lower(path), lower(root));
    p.starts_with(&r) && (r.ends_with('\\') || p.as_bytes().get(r.len()) == Some(&b'\\'))
}

/// The folders a session may touch, and the rules for a path.
#[derive(Debug, Clone)]
pub struct Guard {
    roots: Vec<PathBuf>,
    current: PathBuf,
    system_dirs: Vec<PathBuf>,
}

impl Guard {
    pub fn new(current: PathBuf) -> Self {
        let mut guard = Self { roots: Vec::new(), current: current.clone(), system_dirs: Vec::new() };
        guard.add_root(current);
        guard.system_dirs = system_dirs();
        guard
    }

    pub fn add_root(&mut self, root: PathBuf) {
        let canonical = root.canonicalize().unwrap_or(root);
        if !self.roots.iter().any(|r| r == &canonical) {
            self.roots.push(canonical);
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn current(&self) -> &PathBuf {
        &self.current
    }

    /// A path the model gave: absolute, or relative to the open folder.
    fn absolute(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim().trim_matches('"');
        if raw.is_empty() {
            return Err("no path was given".into());
        }
        if raw.contains('\0') {
            return Err("the path holds a null byte".into());
        }
        let p = Path::new(raw);
        if p.components().any(|c| matches!(c, Component::Prefix(_)) && !p.is_absolute()) {
            return Err("the path is not absolute".into());
        }
        Ok(if p.is_absolute() { p.to_path_buf() } else { self.current.join(p) })
    }

    /// An existing item, resolved through symlinks and checked against the roots.
    pub fn resolve(&self, raw: &str) -> Result<PathBuf, String> {
        let p = self.absolute(raw)?;
        let real = p.canonicalize().map_err(|e| format!("{}: {e}", clean(&p)))?;
        self.check_inside(&real)?;
        Ok(real)
    }

    /// A place to create: the nearest existing ancestor is resolved, the rest is added.
    pub fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, String> {
        let p = self.absolute(raw)?;
        if p.exists() {
            let real = p.canonicalize().map_err(|e| e.to_string())?;
            self.check_inside(&real)?;
            return Ok(real);
        }
        let mut missing: Vec<std::ffi::OsString> = Vec::new();
        let mut at = p.clone();
        let base = loop {
            match at.parent() {
                Some(parent) => {
                    if let Some(name) = at.file_name() {
                        missing.push(name.to_os_string());
                    }
                    if parent.exists() {
                        break parent.canonicalize().map_err(|e| format!("{}: {e}", clean(parent)))?;
                    }
                    at = parent.to_path_buf();
                }
                None => return Err("the path has no folder that exists".into()),
            }
        };
        let mut out = base;
        for part in missing.iter().rev() {
            let s = part.to_string_lossy();
            check_name(&s)?;
            out.push(part);
        }
        self.check_inside(&out)?;
        Ok(out)
    }

    fn check_inside(&self, p: &Path) -> Result<(), String> {
        if self.roots.iter().any(|r| under(p, r)) {
            Ok(())
        } else {
            Err(format!("{} is outside the folders this assistant may touch", clean(p)))
        }
    }

    /// A place a plan may change: inside a root, not a root or drive itself, not a system folder.
    pub fn check_writable(&self, p: &Path) -> Result<(), String> {
        self.check_inside(p)?;
        if self.roots.iter().any(|r| r == p) {
            return Err("the open folder itself cannot be changed".into());
        }
        if p.parent().is_none() {
            return Err("a drive cannot be changed".into());
        }
        for sys in &self.system_dirs {
            if under(p, sys) {
                return Err(format!("{} is a system folder", clean(p)));
            }
        }
        Ok(())
    }

    pub fn check_dir(&self, p: &Path) -> Result<(), String> {
        if p.is_dir() {
            Ok(())
        } else {
            Err(format!("{} is not a folder", clean(p)))
        }
    }
}

/// A file name that Windows and Linux both accept, and that cannot climb out.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name == "." || name == ".." {
        return Err("a name is empty or not allowed".into());
    }
    if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(format!("the name {name:?} holds a character a file name cannot"));
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(format!("the name {name:?} ends with a space or a dot"));
    }
    if name.len() > 255 {
        return Err("the name is longer than 255 characters".into());
    }
    let upper = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err(format!("the name {name:?} is a device name on Windows"));
    }
    Ok(())
}

fn system_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for key in ["SystemRoot", "windir", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Some(p) = std::env::var_os(key) {
            let p = PathBuf::from(p);
            if let Ok(c) = p.canonicalize() {
                v.push(c);
            }
        }
    }
    v
}

/// Where "trash" goes. The app uses the Recycle Bin; the tests use a folder.
pub trait TrashSink {
    fn trash(&self, paths: &[PathBuf]) -> Result<(), String>;
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub done: usize,
    pub errors: Vec<String>,
}

impl Report {
    pub fn failed(&self) -> bool {
        !self.errors.is_empty()
    }
}

/// Runs a plan. Nothing is overwritten: a target that exists is an error, not a choice.
pub fn apply(plan: &Plan, trash: &dyn TrashSink) -> Report {
    let mut report = Report::default();
    for action in &plan.actions {
        let result = match action {
            Action::Mkdir { path } => std::fs::create_dir(path).map_err(|e| format!("{}: {e}", clean(path))),
            Action::Rename { from, to } => {
                if to.exists() {
                    Err(format!("{} already exists", clean(to)))
                } else {
                    std::fs::rename(from, to).map_err(|e| format!("{}: {e}", clean(from)))
                }
            }
            Action::Move { sources, dest } => move_all(sources, dest),
            Action::Copy { sources, dest } => copy_all(sources, dest),
            Action::Trash { paths } => trash.trash(paths),
            Action::WriteText { path, content } => write_new(path, content),
        };
        match result {
            Ok(()) => report.done += 1,
            Err(e) => report.errors.push(e),
        }
    }
    report
}

fn move_all(sources: &[PathBuf], dest: &Path) -> Result<(), String> {
    for src in sources {
        let name = src.file_name().ok_or_else(|| format!("{} has no name", clean(src)))?;
        let target = dest.join(name);
        if target.exists() {
            return Err(format!("{} already exists", clean(&target)));
        }
        std::fs::rename(src, &target).map_err(|e| format!("{}: {e}", clean(src)))?;
    }
    Ok(())
}

fn copy_all(sources: &[PathBuf], dest: &Path) -> Result<(), String> {
    for src in sources {
        let name = src.file_name().ok_or_else(|| format!("{} has no name", clean(src)))?;
        let target = dest.join(name);
        if target.exists() {
            return Err(format!("{} already exists", clean(&target)));
        }
        copy_tree(src, &target)?;
    }
    Ok(())
}

fn copy_tree(src: &Path, target: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(src).map_err(|e| format!("{}: {e}", clean(src)))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{} is a link; plans do not copy links", clean(src)));
    }
    if meta.is_dir() {
        std::fs::create_dir(target).map_err(|e| format!("{}: {e}", clean(target)))?;
        for entry in std::fs::read_dir(src).map_err(|e| format!("{}: {e}", clean(src)))? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(src, target).map(|_| ()).map_err(|e| format!("{}: {e}", clean(src)))
    }
}

fn write_new(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    if path.exists() {
        return Err(format!("{} already exists", clean(path)));
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", clean(path)))?;
    f.write_all(content.as_bytes()).map_err(|e| format!("{}: {e}", clean(path)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct TestTrash(Mutex<Vec<PathBuf>>);
    impl TrashSink for TestTrash {
        fn trash(&self, paths: &[PathBuf]) -> Result<(), String> {
            for p in paths {
                let name = p.file_name().ok_or("no name")?;
                let dest = std::env::temp_dir().join(format!("fw-trash-{}-{}", std::process::id(), name.to_string_lossy()));
                std::fs::rename(p, &dest).map_err(|e| e.to_string())?;
                self.0.lock().unwrap().push(dest);
            }
            Ok(())
        }
    }

    fn fixture(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fw-plan-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_guard_stops_a_path_that_climbs_out() {
        let root = fixture("guard");
        std::fs::create_dir_all(root.join("in")).unwrap();
        let g = Guard::new(root.join("in"));
        assert!(g.resolve(".").is_ok());
        let err = g.resolve("..").unwrap_err();
        assert!(err.contains("outside"), "{err}");
        assert!(g.resolve_for_write("..\\escape.txt").is_err());
        assert!(g.resolve_for_write("deep\\new.txt").is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn names_windows_cannot_write_are_refused() {
        for bad in ["..", "a\\b", "a/b", "CON", "nul.txt", "trailing.", "trailing ", ""] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        for good in ["a b.txt", "Übersicht.md", "photo (1).png", "archive.tar.gz"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
    }

    #[test]
    fn a_plan_moves_and_copies_without_overwriting() {
        let root = fixture("apply");
        std::fs::write(root.join("a.txt"), b"a").unwrap();
        std::fs::create_dir(root.join("dest")).unwrap();
        let plan = Plan {
            actions: vec![
                Action::Copy { sources: vec![root.join("a.txt")], dest: root.join("dest") },
                Action::Rename { from: root.join("a.txt"), to: root.join("b.txt") },
                Action::Mkdir { path: root.join("new") },
                Action::WriteText { path: root.join("note.txt"), content: "hi".into() },
            ],
            warnings: vec![],
        };
        let report = apply(&plan, &TestTrash(Mutex::new(vec![])));
        assert!(!report.failed(), "{report:?}");
        assert_eq!(report.done, 4);
        assert!(root.join("dest/a.txt").exists());
        assert!(root.join("b.txt").exists());
        assert!(root.join("new").is_dir());
        // a second run fails on every target that now exists, and overwrites nothing
        let again = apply(&plan, &TestTrash(Mutex::new(vec![])));
        assert_eq!(again.done, 0);
        assert_eq!(again.errors.len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_goes_through_the_sink() {
        let root = fixture("trash");
        std::fs::write(root.join("old.txt"), b"x").unwrap();
        let sink = TestTrash(Mutex::new(vec![]));
        let plan = Plan { actions: vec![Action::Trash { paths: vec![root.join("old.txt")] }], warnings: vec![] };
        assert_eq!(apply(&plan, &sink).done, 1);
        assert!(!root.join("old.txt").exists());
        for p in sink.0.lock().unwrap().iter() {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

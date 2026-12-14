//! Applying a plan. Moves and copies go through the app's own shell engine, so
//! Explorer's undo record knows them; deletes go to the Recycle Bin. Nothing is
//! overwritten: a target that exists is an error.
//!
//! Every successful step is collected into one `UndoOp::Plan`: the panel's
//! "Undo" and one Ctrl+Z take the whole plan back, and never a newer operation.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rf_agent::{Action, Plan, Report};
use rf_win::fileops::{Tracker, Transfer};

use crate::undo::{self, UndoOp};

/// A silent progress sink: the assistant's steps run without a card of their own,
/// and its tracker keeps what each step did.
fn tracker() -> Arc<Tracker> {
    Arc::new(Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false))))
}

/// Runs every step in order. A failed step does not stop the rest, and every error
/// is kept for the panel. All steps that changed something become one undo entry.
#[cfg(test)]
pub fn apply(plan: &Plan) -> Report {
    apply_recorded(plan).0
}

/// [`apply`], and the id of its one undo entry (None: nothing was changed).
pub fn apply_recorded(plan: &Plan) -> (Report, Option<u64>) {
    // The shell engine (IFileOperation) needs an apartment on this thread.
    #[cfg(windows)]
    rf_win::shell::ensure_com();
    let mut report = Report::default();
    let mut done_ops: Vec<UndoOp> = Vec::new();
    for action in &plan.actions {
        let result = match action {
            Action::Mkdir { path } => std::fs::create_dir(path).map_err(|e| format!("{}: {e}", path.display())).map(|_| {
                done_ops.push(UndoOp::Created { path: path.clone() });
            }),
            Action::Rename { from, to } => rename(from, to).map(|_| {
                done_ops.push(UndoOp::Renamed { from: from.clone(), to: to.clone() });
            }),
            Action::Move { sources, dest } => transfer(Transfer::Move, sources, dest).map(|op| {
                if let Some(op) = op {
                    done_ops.push(op);
                }
            }),
            Action::Copy { sources, dest } => transfer(Transfer::Copy, sources, dest).map(|op| {
                if let Some(op) = op {
                    done_ops.push(op);
                }
            }),
            Action::Trash { paths } => trash(paths).map(|op| {
                if let Some(op) = op {
                    done_ops.push(op);
                }
            }),
            Action::WriteText { path, content } => write_new(path, content).map(|_| {
                done_ops.push(UndoOp::Created { path: path.clone() });
            }),
        };
        match result {
            Ok(()) => report.done += 1,
            Err(e) => report.errors.push(e),
        }
    }
    let undo_id = if done_ops.is_empty() { None } else { Some(undo::push_plan(done_ops)) };
    (report, undo_id)
}

/// A move or a copy through the shell engine, with its (source, result) pairs kept.
fn transfer(kind: Transfer, sources: &[PathBuf], dest: &Path) -> Result<Option<UndoOp>, String> {
    let t = tracker();
    let done = rf_win::fileops::transfer_tracked(kind, sources, dest, t.clone()).map_err(|e| e.to_string())?;
    if !done {
        return Err("the copy or move was cancelled".into());
    }
    let pairs = t.results.lock().map(|r| r.clone()).unwrap_or_default();
    Ok(if pairs.is_empty() { None } else { Some(UndoOp::Transferred { kind, pairs }) })
}

/// To the Recycle Bin, with the (original, bin) pairs the shell reported.
fn trash(paths: &[PathBuf]) -> Result<Option<UndoOp>, String> {
    let t = tracker();
    let done = rf_win::fileops::delete_tracked(paths, false, t.clone()).map_err(|e| e.to_string())?;
    if !done {
        return Err("the move to the Recycle Bin was cancelled".into());
    }
    let pairs = t.results.lock().map(|r| r.clone()).unwrap_or_default();
    Ok(if pairs.is_empty() { None } else { Some(UndoOp::Recycled { pairs }) })
}

fn rename(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} already exists", to.display()));
    }
    let Some(name) = to.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Err("the new name is empty".into());
    };
    match rf_win::fileops::rename(from, &name) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{} could not be renamed", from.display())),
        Err(e) => Err(e.to_string()),
    }
}

fn write_new(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(content.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fw-exec-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), b"a").unwrap();
        d
    }

    #[test]
    fn a_write_and_a_rename_land_and_nothing_is_overwritten() {
        let root = fixture("write");
        let plan = Plan {
            actions: vec![
                Action::Mkdir { path: root.join("sorted") },
                Action::WriteText { path: root.join("note.txt"), content: "hi".into() },
                Action::Rename { from: root.join("a.txt"), to: root.join("b.txt") },
            ],
            warnings: vec![],
        };
        let (r, id) = apply_recorded(&plan);
        assert!(!r.failed(), "{r:?}");
        assert!(root.join("sorted").is_dir());
        assert_eq!(std::fs::read_to_string(root.join("note.txt")).unwrap(), "hi");
        assert!(root.join("b.txt").exists());
        // the steps are one undo entry, not one per step
        assert_eq!(crate::undo::plan_len(id.expect("an undo entry")), Some(3));
        let again = apply(&plan);
        assert_eq!(again.done, 0);
        assert_eq!(again.errors.len(), 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_step_is_not_recorded_for_undo() {
        let root = fixture("failed");
        let plan = Plan {
            actions: vec![
                Action::Mkdir { path: root.join("new") },
                Action::Mkdir { path: root.join("a.txt") },
            ],
            warnings: vec![],
        };
        let (r, id) = apply_recorded(&plan);
        assert_eq!(r.done, 1);
        assert_eq!(r.errors.len(), 1);
        // only the folder that was made is in the plan entry
        assert_eq!(crate::undo::plan_len(id.expect("an undo entry")), Some(1));
        let _ = std::fs::remove_dir_all(&root);
    }
}

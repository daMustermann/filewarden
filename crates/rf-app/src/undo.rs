//! Undo (Ctrl+Z) and redo (Ctrl+Y) for operations done in rustyfiles. The shell's own undo
//! stack is not scriptable, so we record what each operation did and run the inverse.

use crate::t;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::*;
use parking_lot::Mutex;
use rf_win::fileops::Transfer;

#[derive(Debug, Clone)]
pub enum UndoOp {
    Renamed { from: PathBuf, to: PathBuf },
    Created { path: PathBuf },
    /// Several items made by one command (the shortcuts of "Paste shortcut" or "Create shortcut"): one Ctrl+Z takes them all away.
    CreatedAll { paths: Vec<PathBuf> },
    /// (source, result) pairs reported by the shell.
    Transferred { kind: Transfer, pairs: Vec<(PathBuf, PathBuf)> },
    /// (original path, path inside the Recycle Bin)
    Recycled { pairs: Vec<(PathBuf, PathBuf)> },
    /// "Flatten folder" on `dir`.
    Flattened { dir: PathBuf, rec: crate::ops::Flattened },
    /// One run of the folder organizer (all its moves, renames and recycled files).
    Organized { rec: crate::organizer::Record },
    /// One applied assistant plan: its successful steps, oldest first. Undo takes them all
    /// back as one operation, and only while this plan is the newest entry.
    Plan { id: u64, ops: Vec<UndoOp> },
}

static STACK: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());
static REDO: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());
static NEXT_PLAN: AtomicU64 = AtomicU64::new(1);
const MAX: usize = 50;

/// Records an applied assistant plan as one undo entry and gives it an id.
pub fn push_plan(ops: Vec<UndoOp>) -> u64 {
    let id = NEXT_PLAN.fetch_add(1, Ordering::Relaxed);
    push(UndoOp::Plan { id, ops });
    id
}

/// Takes the plan back if it is still the newest entry. False leaves the stack as it
/// was: a newer action (or another window's plan) must not be undone by its button.
pub fn undo_plan(id: u64, cx: &mut App) -> bool {
    let op = {
        let mut s = STACK.lock();
        if top_is_plan(&s, id) { s.pop() } else { None }
    };
    match op {
        Some(op) => {
            undo_op(op, cx);
            true
        }
        None => false,
    }
}

/// Whether the newest entry is the plan the panel's button was made for.
fn top_is_plan(stack: &[UndoOp], id: u64) -> bool {
    matches!(stack.last(), Some(UndoOp::Plan { id: top, .. }) if *top == id)
}

/// The steps of a plan on the stack, for tests (a failed step must not be in it).
#[cfg(test)]
pub(crate) fn plan_len(id: u64) -> Option<usize> {
    STACK.lock().iter().rev().find_map(|op| match op {
        UndoOp::Plan { id: held, ops } if *held == id => Some(ops.len()),
        _ => None,
    })
}

/// Records a new user operation (a new operation drops whatever could be redone).
pub fn push(op: UndoOp) {
    REDO.lock().clear();
    let mut s = STACK.lock();
    s.push(op);
    if s.len() > MAX {
        s.remove(0);
    }
}

/// A short name for what an operation did, for a menu entry that says what it would undo ("Geri al: Silme").
fn label(op: &UndoOp) -> &'static str {
    match op {
        UndoOp::Renamed { .. } => t!("Yeniden adlandırma"),
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => t!("Oluşturma"),
        UndoOp::Transferred { kind: Transfer::Copy, .. } => t!("Kopyalama"),
        UndoOp::Transferred { kind: Transfer::Move, .. } => t!("Taşıma"),
        UndoOp::Recycled { .. } => t!("Silme"),
        UndoOp::Flattened { .. } => t!("Klasörü düzleştirme"),
        UndoOp::Organized { .. } => t!("Düzenleme"),
        UndoOp::Plan { .. } => t!("Plan"),
    }
}

/// What Ctrl+Z would undo now and what Ctrl+Y would redo (`None`: nothing).
pub fn next_labels() -> (Option<&'static str>, Option<&'static str>) {
    (STACK.lock().last().map(label), REDO.lock().last().map(label))
}

/// Reverses the most recent operation (in the background, through the Status Center).
pub fn undo(cx: &mut App) {
    let Some(op) = STACK.lock().pop() else { return };
    undo_op(op, cx);
}

/// Whether the most recent operation is a copy, move or recycle that made `path` (a copy or
/// move's new item, or the item's place in the Recycle Bin). The cards that offer "Geri al" ask
/// this: the button undoes the top of the stack, so it must be their own operation's record.
pub fn last_made(path: &std::path::Path) -> bool {
    top_made(&STACK.lock(), path)
}

fn top_made(stack: &[UndoOp], path: &std::path::Path) -> bool {
    match stack.last() {
        Some(UndoOp::Transferred { pairs, .. } | UndoOp::Recycled { pairs }) => pairs.iter().any(|(_, made)| made == path),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    // (not `use super::*`: the toolkit's glob brings an attribute named `test` that shadows the real one)
    use super::{PathBuf, Transfer, UndoOp, top_made};

    #[test]
    fn the_undo_button_of_a_card_needs_its_own_record_on_top_of_the_stack() {
        let made = PathBuf::from(r"C:\rf-test-card\made.bin");
        let copy = UndoOp::Transferred { kind: Transfer::Copy, pairs: vec![(PathBuf::from(r"C:\rf-test-card\src.bin"), made.clone())] };
        let bin = UndoOp::Recycled { pairs: vec![(PathBuf::from(r"C:\rf-test-card\gone.bin"), PathBuf::from(r"C:\$Recycle.Bin\S-1\$R123.bin"))] };
        assert!(!top_made(&[], &made), "an empty stack");
        assert!(top_made(&[copy.clone()], &made));
        assert!(!top_made(&[copy.clone()], std::path::Path::new(r"C:\rf-test-card\src.bin")), "the source is not what the copy made");
        assert!(top_made(std::slice::from_ref(&bin), std::path::Path::new(r"C:\$Recycle.Bin\S-1\$R123.bin")));
        // a newer operation on top: the button would undo that one instead
        assert!(!top_made(&[copy.clone(), UndoOp::Created { path: PathBuf::from(r"C:\rf-test-card\other") }], &made));
        assert!(top_made(&[bin, copy], &made));
    }

    #[test]
    fn a_plan_button_is_dead_once_something_else_is_on_top() {
        let plan = UndoOp::Plan { id: 7, ops: vec![UndoOp::Created { path: PathBuf::from(r"C:\x") }] };
        assert!(super::top_is_plan(std::slice::from_ref(&plan), 7));
        assert!(!super::top_is_plan(std::slice::from_ref(&plan), 8), "another plan's id");
        assert!(!super::top_is_plan(&[plan, UndoOp::Created { path: PathBuf::from(r"C:\y") }], 7), "a newer action");
    }
}

/// Takes one folder organizer run off the undo stack (the "Geri al" button of its Status Center row
/// undoes it itself) and keeps it for Ctrl+Y. False when it is not on the stack: it ran by itself, or
/// 50 newer operations have pushed it off, or it was undone already.
pub fn forget_organized(token: u64) -> bool {
    // (one lock for the search and the removal: a push from another thread cannot slip in between)
    let op = {
        let mut s = STACK.lock();
        let at = s.iter().rposition(|op| matches!(op, UndoOp::Organized { rec } if rec.token == token));
        at.map(|i| s.remove(i))
    };
    match op {
        Some(op) => {
            REDO.lock().push(op);
            true
        }
        None => false,
    }
}

fn undo_op(op: UndoOp, cx: &mut App) {
    // creating an item can't be replayed (its contents may have changed), everything else can
    if !matches!(op, UndoOp::Created { .. } | UndoOp::CreatedAll { .. }) {
        REDO.lock().push(op.clone());
    }
    run_undo(op, cx);
}

/// The inverse of one record, without touching the stacks: a plan calls it for every step.
fn run_undo(op: UndoOp, cx: &mut App) {
    match op {
        UndoOp::Renamed { from, to } => {
            let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            crate::status_center::start(cx, format!("{} {name}", t!("Geri alınıyor: yeniden adlandırma →")), move |_| {
                rf_win::fileops::rename(&to, &name)
            });
        }
        UndoOp::Created { path } => crate::status_center::delete_ex(cx, vec![path], false, false),
        UndoOp::CreatedAll { paths } => crate::status_center::delete_ex(cx, paths, false, false),
        UndoOp::Transferred { kind: Transfer::Copy, pairs } => {
            crate::status_center::delete_ex(cx, pairs.into_iter().map(|(_, dst)| dst).collect(), false, false)
        }
        UndoOp::Transferred { kind: Transfer::Move, pairs } => {
            // Move everything back, grouped by original folder.
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
            for (src, dst) in pairs {
                if let Some(parent) = src.parent() {
                    groups.entry(parent.to_path_buf()).or_default().push(dst);
                }
            }
            for (dir, items) in groups {
                crate::status_center::transfer_ex(cx, Transfer::Move, items, dir, false);
            }
        }
        UndoOp::Recycled { pairs } => {
            let n = pairs.len();
            crate::status_center::start(cx, format!("{} {}", t!("Geri dönüşüm kutusundan geri yükleniyor:"), crate::i18n::items(n)), move |t| {
                // each item moved back by us, one at a time and cancellable (issue 571: the shell's verb could wait for ever)
                let cancel = t.cancel.clone();
                let r = rf_win::recycle::restore_moved(&pairs, &|| cancel.load(std::sync::atomic::Ordering::Relaxed));
                // an item whose old place is taken goes to the shell's restore, which asks what to do
                if !r.taken.is_empty() {
                    let wanted: Vec<String> = r.taken.iter().map(|(_, bin)| bin.to_string_lossy().into_owned()).collect();
                    // (the items are found from the paths themselves; listing the whole bin asked the file system for every item, issue 2113)
                    let items = rf_win::recycle::items_by_keys(&wanted)?;
                    anyhow::ensure!(items.len() == wanted.len(), t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                    rf_win::recycle::restore(&items)?;
                }
                anyhow::ensure!(r.done > 0 || !r.taken.is_empty() || r.gone == 0, t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                Ok(true)
            });
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            crate::status_center::start(cx, format!("{} {name}", t!("Geri alınıyor: düzleştirme →")), move |_| crate::ops::unflatten(&rec));
        }
        UndoOp::Organized { rec } => crate::organizer::undo_run(rec, None, cx),
        UndoOp::Plan { ops, .. } => undo_plan_steps(ops, cx),
    }
}

/// One ordered job for a plan's inverse: a move back must finish before the folder it
/// came from is deleted. The Status Center shows one card for the whole plan.
fn undo_plan_steps(ops: Vec<UndoOp>, cx: &mut App) {
    crate::status_center::start(cx, format!("{} {}", t!("Geri al"), t!("Plan")), move |_| {
        #[cfg(windows)]
        rf_win::shell::ensure_com();
        for step in ops.into_iter().rev() {
            undo_step_now(step)?;
        }
        Ok(true)
    });
}

/// The inverse of one plan step, on the job's own thread, in order.
fn undo_step_now(step: UndoOp) -> anyhow::Result<()> {
    match step {
        UndoOp::Renamed { from, to } => {
            let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            anyhow::ensure!(rf_win::fileops::rename(&to, &name)?, "the rename could not be taken back");
        }
        UndoOp::Created { path } => {
            rf_win::fileops::delete(&[path], false)?;
        }
        UndoOp::CreatedAll { paths } => {
            rf_win::fileops::delete(&paths, false)?;
        }
        UndoOp::Transferred { kind: Transfer::Copy, pairs } => {
            let made: Vec<PathBuf> = pairs.into_iter().map(|(_, dst)| dst).collect();
            rf_win::fileops::delete(&made, false)?;
        }
        UndoOp::Transferred { kind: Transfer::Move, pairs } => {
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
            for (src, dst) in pairs {
                if let Some(parent) = src.parent() {
                    groups.entry(parent.to_path_buf()).or_default().push(dst);
                }
            }
            for (dir, items) in groups {
                anyhow::ensure!(rf_win::fileops::transfer(Transfer::Move, &items, &dir)?, "a move could not be taken back");
            }
        }
        UndoOp::Recycled { pairs } => {
            let r = rf_win::recycle::restore_moved(&pairs, &|| false);
            if !r.taken.is_empty() {
                let wanted: Vec<String> = r.taken.iter().map(|(_, bin)| bin.to_string_lossy().into_owned()).collect();
                let items = rf_win::recycle::items_by_keys(&wanted)?;
                anyhow::ensure!(items.len() == wanted.len(), "the items were not found in the Recycle Bin");
                rf_win::recycle::restore(&items)?;
            }
            anyhow::ensure!(r.done > 0 || !r.taken.is_empty() || r.gone == 0, "the items were not found in the Recycle Bin");
        }
        UndoOp::Flattened { .. } | UndoOp::Organized { .. } => {
            anyhow::bail!("this kind of step is not undone inside a plan")
        }
        UndoOp::Plan { ops, .. } => {
            for step in ops.into_iter().rev() {
                undo_step_now(step)?;
            }
        }
    }
    Ok(())
}

/// Repeats the last undone operation.
pub fn redo(cx: &mut App) {
    let Some(op) = REDO.lock().pop() else { return };
    // it becomes undoable again
    STACK.lock().push(op.clone());
    run_redo(op, cx);
}

/// The forward direction of one record, without touching the stacks.
fn run_redo(op: UndoOp, cx: &mut App) {
    match op {
        UndoOp::Renamed { from, to } => {
            let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            crate::status_center::start(cx, format!("{} {name}", t!("Yineleniyor: yeniden adlandırma →")), move |_| {
                rf_win::fileops::rename(&from, &name)
            });
        }
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => {}
        UndoOp::Transferred { kind, pairs } => {
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
            for (src, dst) in pairs {
                if let Some(parent) = dst.parent() {
                    groups.entry(parent.to_path_buf()).or_default().push(src);
                }
            }
            for (dir, items) in groups {
                crate::status_center::transfer_ex(cx, kind, items, dir, false);
            }
        }
        UndoOp::Recycled { pairs } => {
            crate::status_center::delete_ex(cx, pairs.into_iter().map(|(orig, _)| orig).collect(), false, false)
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            crate::status_center::start(cx, format!("{} {name}", t!("Yineleniyor: düzleştirme →")), move |_| crate::ops::reflatten(&rec));
        }
        UndoOp::Organized { rec } => crate::organizer::redo_run(rec, cx),
        UndoOp::Plan { ops, .. } => redo_plan_steps(ops, cx),
    }
}

/// The forward direction of a whole plan as one ordered job.
fn redo_plan_steps(ops: Vec<UndoOp>, cx: &mut App) {
    crate::status_center::start(cx, format!("{} {}", t!("Yinele"), t!("Plan")), move |_| {
        #[cfg(windows)]
        rf_win::shell::ensure_com();
        for step in ops {
            redo_step_now(step)?;
        }
        Ok(true)
    });
}

fn redo_step_now(step: UndoOp) -> anyhow::Result<()> {
    match step {
        UndoOp::Renamed { from, to } => {
            let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            anyhow::ensure!(rf_win::fileops::rename(&from, &name)?, "the rename could not be repeated");
        }
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => {}
        UndoOp::Transferred { kind, pairs } => {
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
            for (src, dst) in pairs {
                if let Some(parent) = dst.parent() {
                    groups.entry(parent.to_path_buf()).or_default().push(src);
                }
            }
            for (dir, items) in groups {
                anyhow::ensure!(rf_win::fileops::transfer(kind, &items, &dir)?, "a copy or move could not be repeated");
            }
        }
        UndoOp::Recycled { pairs } => {
            let paths: Vec<PathBuf> = pairs.into_iter().map(|(orig, _)| orig).collect();
            rf_win::fileops::delete(&paths, false)?;
        }
        UndoOp::Flattened { .. } | UndoOp::Organized { .. } => {
            anyhow::bail!("this kind of step is not repeated inside a plan")
        }
        UndoOp::Plan { ops, .. } => {
            for step in ops {
                redo_step_now(step)?;
            }
        }
    }
    Ok(())
}

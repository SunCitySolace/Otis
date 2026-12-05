//! Undo and redo for the workspace.
//!
//! Edits are not recorded one frame at a time: a run of changes (a drag, a
//! held key, typing) settles into a single step once it has been quiet for
//! [`SETTLE`].

use crate::model::Workspace;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const STEPS: usize = 50;
/// Edits closer together than this collapse into one undo step.
pub const SETTLE: Duration = Duration::from_millis(400);

pub struct History {
    /// The workspace as of the last recorded step.
    committed: Workspace,
    /// The workspace as last seen by [`History::track`], to time the settle.
    last_seen: Workspace,
    last_change: Instant,
    undo: VecDeque<Workspace>,
    redo: VecDeque<Workspace>,
}

impl History {
    pub fn new(workspace: &Workspace) -> Self {
        History {
            committed: workspace.clone(),
            last_seen: workspace.clone(),
            last_change: Instant::now(),
            undo: VecDeque::new(),
            redo: VecDeque::new(),
        }
    }

    /// Forget every step; `workspace` becomes the new starting point.
    pub fn reset(&mut self, workspace: &Workspace) {
        *self = History::new(workspace);
    }

    /// Record `workspace` as a step, if it differs from the last one.
    fn commit(&mut self, workspace: &Workspace) {
        if *workspace != self.committed {
            self.undo.push_back(std::mem::replace(&mut self.committed, workspace.clone()));
            if self.undo.len() > STEPS {
                self.undo.pop_front();
            }
            self.redo.clear();
        }
    }

    /// Undo (`back`) or redo from `current`. Returns the workspace to show,
    /// or `None` when there is nothing to step to.
    pub fn step(&mut self, current: &Workspace, back: bool) -> Option<Workspace> {
        // Unsettled edits become a step of their own first, so undo reverts them.
        self.commit(current);
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let workspace = from.pop_back()?;
        to.push_back(std::mem::replace(&mut self.committed, workspace.clone()));
        self.last_seen = workspace.clone();
        Some(workspace)
    }

    /// Call once per frame with the current workspace. Commits it once it has
    /// stopped changing for [`SETTLE`] and the user is not mid-edit (`editing`).
    /// Returns true while an edit is waiting to settle, so the caller can
    /// schedule a repaint to look again.
    pub fn track(&mut self, workspace: &Workspace, editing: bool, now: Instant) -> bool {
        if *workspace == self.committed {
            return false;
        }
        if *workspace != self.last_seen {
            self.last_seen = workspace.clone();
            self.last_change = now;
        }
        if !editing && now.duration_since(self.last_change) >= SETTLE {
            self.commit(workspace);
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Band;

    fn with_bands(n: usize) -> Workspace {
        Workspace { bands: (0..n).map(|i| Band::peak(100.0 * (i + 1) as f64)).collect(), ..Workspace::default() }
    }

    #[test]
    fn edits_settle_into_one_step() {
        let start = Instant::now();
        let mut history = History::new(&with_bands(0));
        // A burst of edits, then quiet: one step.
        assert!(history.track(&with_bands(1), false, start));
        assert!(history.track(&with_bands(2), false, start + SETTLE / 2));
        assert!(history.track(&with_bands(2), true, start + SETTLE * 2), "held while editing");
        assert!(!history.track(&with_bands(2), false, start + SETTLE * 2));

        assert_eq!(history.step(&with_bands(2), true), Some(with_bands(0)));
        assert_eq!(history.step(&with_bands(0), true), None);
        assert_eq!(history.step(&with_bands(0), false), Some(with_bands(2)));
        assert_eq!(history.step(&with_bands(2), false), None);
    }

    #[test]
    fn undo_reverts_unsettled_edits_and_new_edits_clear_redo() {
        let mut history = History::new(&with_bands(0));
        // Never tracked as settled: undo still reverts it.
        assert_eq!(history.step(&with_bands(1), true), Some(with_bands(0)));
        // A new edit after undoing drops the redo step.
        assert_eq!(history.step(&with_bands(3), false), None);
        assert_eq!(history.step(&with_bands(3), true), Some(with_bands(0)));
    }

    #[test]
    fn keeps_a_bounded_number_of_steps() {
        let mut history = History::new(&with_bands(0));
        let mut current = with_bands(0);
        for n in 1..=STEPS + 10 {
            current = with_bands(n);
            history.commit(&current);
        }
        let mut undone = 0;
        while let Some(previous) = history.step(&current, true) {
            current = previous;
            undone += 1;
        }
        assert_eq!(undone, STEPS);
        assert_eq!(current, with_bands(10));
    }

    #[test]
    fn reset_forgets_everything() {
        let mut history = History::new(&with_bands(0));
        history.commit(&with_bands(1));
        history.reset(&with_bands(5));
        assert_eq!(history.step(&with_bands(5), true), None);
    }
}

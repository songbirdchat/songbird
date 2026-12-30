//! An update can arrive while a read is waiting on the session actor. Keep one
//! outstanding read, with a single trailing read that supersedes a stale result.

use super::Item;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Load {
    /// An unsolicited event should never change the audience or disable editing.
    Feed,
    /// Initial load or user action. Also read settings and close friends.
    Full,
}

#[derive(Default)]
pub(super) struct Reader {
    active: Option<Load>,
    pending: Option<Load>,
}

impl Reader {
    pub(super) fn start(&mut self, kind: Load) -> bool {
        if let Some(active) = self.active {
            if self.pending != Some(Load::Full) {
                self.pending = Some(if kind == Load::Full { kind } else { active });
            }
            return false;
        }
        self.active = Some(kind);
        true
    }

    /// Returns the next required read, if the completed result has gone stale.
    pub(super) fn finish(&mut self) -> Option<Load> {
        self.active = None;
        self.pending.take()
    }
}

pub(super) fn removed(viewing: Option<([u8; 16], [u8; 16])>, frames: &[Item]) -> bool {
    viewing.is_some_and(|key| !frames.iter().any(|f| (f.author, f.id) == key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrival_during_initial_load_coalesces_and_retains_the_full_request() {
        let mut reader = Reader::default();
        assert!(reader.start(Load::Full));
        for _ in 0..100 {
            assert!(!reader.start(Load::Feed));
        }
        assert_eq!(reader.finish(), Some(Load::Full));
        assert!(reader.start(Load::Full));
        assert_eq!(reader.finish(), None);
    }

    #[test]
    fn a_manual_refresh_supersedes_a_background_read_and_cannot_be_downgraded() {
        let mut reader = Reader::default();
        assert!(reader.start(Load::Feed));
        assert!(!reader.start(Load::Full));
        assert!(!reader.start(Load::Feed));
        assert_eq!(reader.finish(), Some(Load::Full));
        assert!(reader.start(Load::Full));
        assert_eq!(reader.finish(), None);
        assert!(reader.start(Load::Feed));
        assert!(!reader.start(Load::Feed));
        assert_eq!(reader.finish(), Some(Load::Feed));
    }

    #[test]
    fn another_authors_matching_id_or_a_new_post_cannot_keep_stale_media_open() {
        let frame = |by, id| Item {
            id: [id; 16],
            author: [by; 16],
            text: String::new(),
            palette: 0,
            font: 0,
            end: 100,
            mime: "image/jpeg".into(),
            likes: false,
            replies: false,
            liked: false,
            seen: false,
        };
        let open = Some(([2; 16], [3; 16]));
        assert!(!removed(open, &[frame(2, 4), frame(2, 3)]));
        assert!(removed(open, &[frame(2, 4), frame(1, 3)]));
        assert!(removed(open, &[]));
        assert!(!removed(None, &[frame(2, 3)]));
    }
}

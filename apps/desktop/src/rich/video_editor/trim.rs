//! All times in the editor are absolute milliseconds in the original video.
use super::{Crop, Edit, Filter};

pub(super) const STEP: u32 = 100;
pub(super) const STORY_MS: u32 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    End,
    Cursor,
}

pub(super) fn initial(duration: u32, story: bool) -> Edit {
    Edit {
        start_ms: 0,
        end_ms: if story {
            duration.min(STORY_MS)
        } else {
            duration
        },
        turns: 0,
        crop: Crop::Original,
        filter: Filter::None,
        muted: false,
    }
}

/// Dragging an endpoint beyond the allowed duration moves the other handle.
/// This lets a long video start anywhere instead of trapping it in minute one.
pub(super) fn trim(edit: &mut Edit, edge: Edge, at: u32, duration: u32, story: bool) -> u32 {
    let min = duration.min(250);
    let span = if story { STORY_MS } else { duration };
    match edge {
        Edge::Start => {
            edit.start_ms = at.min(duration - min);
            edit.end_ms = edit.end_ms.clamp(
                edit.start_ms + min,
                edit.start_ms.saturating_add(span).min(duration),
            );
            edit.start_ms
        }
        Edge::End => {
            edit.end_ms = at.clamp(min, duration);
            edit.start_ms = edit
                .start_ms
                .clamp(edit.end_ms.saturating_sub(span), edit.end_ms - min);
            // Give the decoder room for the last frame before the exclusive end.
            edit.end_ms.saturating_sub(STEP).max(edit.start_ms)
        }
        Edge::Cursor => at.clamp(edit.start_ms, edit.end_ms - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_handles_can_reach_any_section_of_a_long_story() {
        let duration = 180_000;
        let mut clip = initial(duration, true);
        assert_eq!((clip.start_ms, clip.end_ms), (0, 60_000));
        trim(&mut clip, Edge::End, duration, duration, true);
        assert_eq!((clip.start_ms, clip.end_ms), (120_000, 180_000));
        trim(&mut clip, Edge::Start, 50_000, duration, true);
        assert_eq!((clip.start_ms, clip.end_ms), (50_000, 110_000));
        trim(&mut clip, Edge::End, 58_000, duration, true);
        assert_eq!((clip.start_ms, clip.end_ms), (50_000, 58_000));
        assert_eq!(initial(duration, false).end_ms, duration);
    }
    #[test]
    fn repeated_drags_never_cross_or_exceed_the_upload_limit() {
        for duration in [1, 90, 249, 250, 901, 60_000, 60_001, 7_200_000] {
            for story in [true, false] {
                let mut clip = initial(duration, story);
                for at in [0, 1, 100, 251, 59_999, 60_000, duration, u32::MAX, 0] {
                    for edge in [Edge::End, Edge::Start, Edge::Cursor] {
                        let head = trim(&mut clip, edge, at, duration, story);
                        assert!(clip.start_ms <= head && head < clip.end_ms);
                        assert!(clip.end_ms <= duration);
                        let span = clip.end_ms - clip.start_ms;
                        assert!(span >= duration.min(250));
                        assert!(!story || span <= STORY_MS);
                    }
                }
            }
        }
    }
}

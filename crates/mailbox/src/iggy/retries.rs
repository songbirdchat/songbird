//! The sends one partition remembers so that a retry is recognised (no I/O here).
//!
//! A retry nearly always follows within seconds, so the last [`WHOLE_FOR`] of sends are kept
//! whole. Older ones, for the rest of the idempotency window, are kept as 12 bytes each: the
//! first 8 bytes of the send's tag and which message of the idempotency topic holds the rest
//! ([`super::replay_idem`] reads that topic at start, so nothing new is stored anywhere). The
//! 8 bytes only say where to look: a send is called a retry when the whole tag matches, never
//! before. A send that is not in the topic yet stays whole, however old it is.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// An idempotency tag (HMAC-SHA-256 under the nodes' secret).
pub(crate) type Tag = [u8; 32];

/// How long a send is kept whole.
pub(crate) const WHOLE_FOR: Duration = Duration::from_mins(5);

/// Sends accepted within this long share one [`Page`]: a window of 6 hours is 13 pages, and a
/// lookup searches each.
const PAGE_SPAN_MS: u64 = 30 * 60 * 1000;

/// A send's idempotency record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Idem {
    /// Keyed fingerprint of the send's whole recipient set.
    pub(crate) fp: [u8; 16],
    /// When the send was accepted (ms).
    pub(crate) at_ms: u64,
    /// Offset of this partition's store record of the send.
    pub(crate) offset: u64,
}

/// What is known about a tag.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Not sent within the window.
    No,
    /// Sent before.
    Yes(Idem),
    /// The idempotency topic's messages at these offsets (oldest first) may hold it.
    Look(Vec<u64>),
}

#[derive(Debug, Clone, Copy)]
struct Whole {
    idem: Idem,
    /// Offset of the idempotency topic's message holding it, once it is durable there.
    place: Option<u64>,
}

/// Older sends, sorted by the first 8 bytes of their tags.
#[derive(Debug)]
struct Page {
    oldest_ms: u64,
    newest_ms: u64,
    /// `places` count from this offset.
    base: u64,
    heads: Vec<u64>,
    places: Vec<u32>,
}

/// The sends of one partition.
#[derive(Debug, Default)]
pub(crate) struct Retries {
    whole: HashMap<Tag, Whole>,
    /// Oldest first.
    pages: VecDeque<Page>,
}

fn head(tag: &Tag) -> u64 {
    let mut b = [0; 8];
    b.copy_from_slice(tag.split_at(8).0);
    u64::from_be_bytes(b)
}

impl Page {
    /// Sorted, exactly as large as it needs to be. `items`: (head, topic offset).
    fn new(oldest_ms: u64, newest_ms: u64, base: u64, mut items: Vec<(u64, u32)>) -> Self {
        items.sort_by_key(|(h, _)| *h); // Stable: joins runs already in order in one pass.
        Self {
            oldest_ms,
            newest_ms,
            base,
            heads: items.iter().map(|(h, _)| *h).collect(),
            places: items.iter().map(|(_, p)| *p).collect(),
        }
    }

    fn items(&self) -> impl Iterator<Item = (u64, u32)> + '_ {
        self.heads.iter().copied().zip(self.places.iter().copied())
    }

    fn find(&self, head: u64) -> impl Iterator<Item = u64> + '_ {
        let start = self.heads.partition_point(|h| *h < head);
        self.items()
            .skip(start)
            .take_while(move |(h, _)| *h == head)
            .map(|(_, p)| self.base + u64::from(p))
    }
}

impl Retries {
    /// Remembers a send (the first one wins). `place`: where the idempotency topic holds it.
    /// Returns whether it was new.
    pub(crate) fn add(&mut self, tag: Tag, idem: Idem, place: Option<u64>) -> bool {
        match self.whole.entry(tag) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                let w = e.get_mut();
                w.place = w.place.or(place);
                false
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(Whole { idem, place });
                true
            }
        }
    }

    /// The idempotency topic's message at `place` holds these sends now.
    pub(crate) fn placed(&mut self, tags: impl Iterator<Item = Tag>, place: u64) {
        for t in tags {
            if let Some(w) = self.whole.get_mut(&t) {
                w.place = w.place.or(Some(place));
            }
        }
    }

    /// Looks a tag up. Sends accepted before `cutoff_ms` are outside the window.
    pub(crate) fn seen(&self, tag: &Tag, cutoff_ms: u64) -> Seen {
        if let Some(w) = self.whole.get(tag) {
            return if w.idem.at_ms >= cutoff_ms {
                Seen::Yes(w.idem)
            } else {
                Seen::No
            };
        }
        let head = head(tag);
        let mut look: Vec<u64> = self
            .pages
            .iter()
            .filter(|p| p.newest_ms >= cutoff_ms)
            .flat_map(|p| p.find(head))
            .collect();
        if look.is_empty() {
            return Seen::No;
        }
        look.sort_unstable();
        look.dedup();
        Seen::Look(look)
    }

    /// Whether the send is held whole here (`false` may also mean "ask the topic").
    pub(crate) fn holds_whole(&self, tag: &Tag) -> bool {
        self.whole.contains_key(tag)
    }

    /// Moves sends accepted before `before_ms` that the topic holds into pages.
    pub(crate) fn fold(&mut self, before_ms: u64) {
        let mut old: Vec<(u64, u64, u64)> = Vec::new();
        self.whole.retain(|t, w| match w.place {
            Some(p) if w.idem.at_ms < before_ms => {
                old.push((w.idem.at_ms, head(t), p));
                false
            }
            _ => true,
        });
        // The table keeps the size of its busiest moment otherwise.
        if self.whole.capacity() > 4 * self.whole.len().max(64) {
            self.whole.shrink_to(2 * self.whole.len());
        }
        old.sort_unstable();
        let mut rest = old.as_slice();
        while let Some(&(first, _, _)) = rest.first() {
            // The last page takes them while it spans less than `PAGE_SPAN_MS`.
            let open = self
                .pages
                .back()
                .map(|p| p.oldest_ms.min(first))
                .filter(|start| first < start.saturating_add(PAGE_SPAN_MS));
            let start = open.unwrap_or(first);
            let n = rest.partition_point(|(at, _, _)| *at < start.saturating_add(PAGE_SPAN_MS));
            let (mine, later) = rest.split_at(n.max(1));
            rest = later;
            let page = open.and_then(|_| self.pages.pop_back());
            self.pages.extend(merged(page, start, mine));
        }
    }

    /// Forgets sends accepted before `cutoff_ms` (a page goes when its newest does; until then
    /// [`Self::seen`] and the time in the topic keep the window exact).
    pub(crate) fn prune(&mut self, cutoff_ms: u64) {
        self.whole.retain(|_, w| w.idem.at_ms >= cutoff_ms);
        self.pages.retain(|p| p.newest_ms >= cutoff_ms);
    }

    /// Sends kept only as an index of the topic.
    pub(crate) fn indexed(&self) -> usize {
        self.pages.iter().map(|p| p.heads.len()).sum()
    }

    /// Sends remembered, and about the memory they take (bytes; a table that sends have left
    /// may be somewhat larger).
    pub(crate) fn size(&self) -> (usize, usize) {
        // hashbrown: one control byte per slot, and at most 7 of 8 slots used.
        let slot = size_of::<(Tag, Whole)>() + 1;
        let (n, bytes) = self.pages.iter().fold((0, 0), |(n, b), p| {
            (
                n + p.heads.len(),
                b + p.heads.capacity() * 8 + p.places.capacity() * 4,
            )
        });
        (
            n + self.whole.len(),
            bytes + self.whole.capacity() * 8 / 7 * slot,
        )
    }
}

/// `page` with `more` (accepted at, head, topic offset) added: one page, unless topic offsets are
/// further apart than a page can say.
fn merged(page: Option<Page>, start: u64, more: &[(u64, u64, u64)]) -> Vec<Page> {
    let newest = more.last().map_or(start, |(at, _, _)| *at);
    let mut by_place: Vec<(u64, u64)> = more.iter().map(|(_, h, p)| (*p, *h)).collect();
    by_place.sort_unstable();
    let mut out: Vec<Page> = Vec::new();
    // What the page being built holds: its first offset, and (head, offset from it).
    let (mut base, mut items) = page.as_ref().map_or((None, Vec::new()), |p| {
        let mut items = Vec::with_capacity(p.heads.len() + more.len());
        items.extend(p.items());
        (Some(p.base), items)
    });
    let (oldest, newest) = page.map_or((start, newest), |p| {
        (p.oldest_ms.min(start), p.newest_ms.max(newest))
    });
    for (place, head) in by_place {
        let near = base.and_then(|b| u32::try_from(place.checked_sub(b)?).ok());
        if let Some(offset) = near {
            items.push((head, offset));
        } else {
            if let Some(b) = base {
                out.push(Page::new(oldest, newest, b, std::mem::take(&mut items)));
            }
            base = Some(place);
            items.push((head, 0));
        }
    }
    if let Some(b) = base {
        out.push(Page::new(oldest, newest, b, items));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;
    const WINDOW: u64 = 6 * HOUR;

    /// A tag as an HMAC gives one: evenly spread.
    fn tag(n: u64) -> Tag {
        let mut out = [0; 32];
        let d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &n.to_be_bytes());
        out.copy_from_slice(d.as_ref());
        out
    }

    fn idem(at_ms: u64) -> Idem {
        Idem {
            fp: [1; 16],
            at_ms,
            offset: at_ms,
        }
    }

    #[test]
    fn the_first_send_wins_and_ages_out() {
        let mut r = Retries::default();
        assert!(r.add(tag(1), idem(10), None));
        assert!(r.add(tag(2), idem(20), None));
        assert!(!r.add(tag(1), idem(99), None));
        assert_eq!(r.seen(&tag(1), 0), Seen::Yes(idem(10)));
        assert_eq!(r.seen(&tag(1), 11), Seen::No, "outside the window");
        r.prune(15);
        assert_eq!(r.size().0, 1);
        assert_eq!(r.seen(&tag(1), 0), Seen::No);
    }

    #[test]
    fn a_send_the_topic_does_not_hold_yet_stays_whole() {
        let mut r = Retries::default();
        r.add(tag(1), idem(10), None);
        r.add(tag(2), idem(10), None);
        r.placed([tag(2)].into_iter(), 7);
        r.fold(HOUR);
        assert_eq!(r.seen(&tag(1), 0), Seen::Yes(idem(10)));
        assert_eq!(r.seen(&tag(2), 0), Seen::Look(vec![7]));
        r.placed([tag(1)].into_iter(), 8);
        r.fold(HOUR);
        assert_eq!(r.seen(&tag(1), 0), Seen::Look(vec![8]));
        assert_eq!(r.seen(&tag(3), 0), Seen::No);
    }

    #[test]
    fn every_place_with_the_same_head_is_named_oldest_first() {
        let mut other = tag(1);
        other[31] ^= 1;
        let mut r = Retries::default();
        r.add(tag(1), idem(HOUR), Some(9));
        r.add(other, idem(10), Some(3));
        r.fold(2 * HOUR);
        assert_eq!(r.seen(&tag(1), 0), Seen::Look(vec![3, 9]));
        assert_eq!(r.seen(&other, 0), Seen::Look(vec![3, 9]));
    }

    #[test]
    fn offsets_too_far_apart_for_one_page_are_still_found() {
        let mut r = Retries::default();
        let far = u64::from(u32::MAX) + 10;
        r.add(tag(1), idem(1), Some(5));
        r.fold(HOUR);
        r.add(tag(2), idem(2), Some(5 + far));
        // Older than what the page already covers, and at a lower offset.
        r.add(tag(3), idem(0), Some(1));
        r.fold(HOUR);
        for (n, at) in [(1, 5), (2, 5 + far), (3, 1)] {
            assert_eq!(r.seen(&tag(n), 0), Seen::Look(vec![at]), "tag {n}");
        }
    }

    /// Fourteen hours of steady sends, compacted every minute: the memory grows for the length
    /// of the window, then stays where it is, and every send of the window is still found.
    #[test]
    fn memory_levels_off_after_the_window() {
        const PER_MINUTE: u64 = 500;
        let mut r = Retries::default();
        let whole = u64::try_from(WHOLE_FOR.as_millis()).unwrap();
        let (mut at_window, mut most_later) = (0, 0);
        for minute in 0..14 * 60 {
            let now = minute * 60_000;
            for i in 0..PER_MINUTE {
                r.add(tag(minute * PER_MINUTE + i), idem(now), Some(minute));
            }
            r.prune(now.saturating_sub(WINDOW));
            r.fold(now.saturating_sub(whole));
            let (sends, bytes) = r.size();
            if minute == 7 * 60 {
                at_window = bytes;
                // 12 each, and the table of the last minutes.
                assert!(
                    bytes < sends * 17,
                    "{} bytes a send",
                    bytes.checked_div(sends).unwrap()
                );
            } else if minute > 7 * 60 {
                most_later = most_later.max(bytes);
            }
        }
        // The table of the last minutes may be one doubling larger at one moment than at another:
        // when it grows depends on where random hashes fall. Nothing may add up over the hours.
        assert!(
            most_later <= at_window * 5 / 4,
            "{at_window} at the window's end, {most_later} later"
        );
        let now = (14 * 60 - 1) * 60_000;
        for minute in (14 * 60 - 360)..14 * 60 {
            let t = tag(minute * PER_MINUTE);
            match r.seen(&t, now - WINDOW) {
                Seen::Yes(i) => assert_eq!(i.at_ms, minute * 60_000),
                Seen::Look(at) => assert_eq!(at, vec![minute]),
                Seen::No => panic!("the send of minute {minute} is forgotten"),
            }
        }
    }
}

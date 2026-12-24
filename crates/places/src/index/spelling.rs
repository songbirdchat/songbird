//! Bounded dictionary traversal with insertions, deletions, substitutions and
//! adjacent transpositions. The short typo branch needs only one machine word
//! per edit level instead of allocating a dense transition table per query.
use tantivy_fst::Automaton;

pub(super) struct Spelling<'a> {
    pattern: &'a str,
    ascii: [u64; 128],
    edits: usize,
    accept_bit: u64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    // Bit j denotes a reachable pattern prefix of length j. Pending stores
    // the first step of a transposition, which must finish on the next char.
    row: [u64; 3],
    pending: [u64; 2],
    utf8: [u8; 4],
    used: u8,
}

impl<'a> Spelling<'a> {
    pub fn new(pattern: &'a str, edits: u8) -> super::Result<Self> {
        let len = pattern.chars().count();
        if len > 62 || !(1..=2).contains(&edits) {
            return Err("unsupported spelling pattern".into());
        }
        let mut ascii = [0; 128];
        for (i, c) in pattern.chars().enumerate() {
            if c.is_ascii() {
                ascii[c as usize] |= 1 << i;
            }
        }
        Ok(Self {
            pattern,
            ascii,
            edits: usize::from(edits),
            accept_bit: 1 << len,
        })
    }
}

impl Automaton for Spelling<'_> {
    type State = State;
    fn start(&self) -> State {
        // Before input, at most e initial pattern characters may be deleted.
        State {
            row: [1, 3, 7],
            ..State::default()
        }
    }
    fn is_match(&self, s: &State) -> bool {
        s.used == 0 && s.row[self.edits] & self.accept_bit != 0
    }
    fn can_match(&self, s: &State) -> bool {
        s.row[self.edits] & ((self.accept_bit << 1) - 1) != 0
    }
    fn accept(&self, s: &State, b: u8) -> State {
        let matching = if b.is_ascii() && s.used == 0 {
            self.ascii[b as usize]
        } else {
            // The FST streams bytes. Charge one edit per Unicode scalar.
            let mut next = *s;
            next.utf8[usize::from(next.used)] = b;
            next.used += 1;
            match std::str::from_utf8(&next.utf8[..usize::from(next.used)]) {
                Ok(scalar) => {
                    let ch = scalar.chars().next();
                    self.pattern.chars().enumerate().fold(0, |mask, (i, c)| {
                        if Some(c) == ch { mask | 1 << i } else { mask }
                    })
                }
                Err(e) if next.used < 4 && e.error_len().is_none() => return next,
                Err(_) => return State::default(),
            }
        };
        let mut next = State::default();
        next.row[0] = (s.row[0] & matching) << 1;
        for e in 1..=self.edits {
            next.pending[e - 1] = s.row[e - 1] & (matching >> 1);
            next.row[e] = ((s.row[e]&matching)<<1) // match
                |s.row[e-1] // insertion
                |((s.row[e-1]|next.row[e-1])<<1) // substitution or deletion
                |((s.pending[e-1]&matching)<<2); // transposition
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantivy::{Term, query::FuzzyTermQuery, schema::Field};
    use tantivy_fst::Automaton;

    fn accepted(a: &impl Automaton, word: &str) -> bool {
        let mut state = a.start();
        for b in word.bytes() {
            if !a.can_match(&state) {
                return false;
            }
            state = a.accept(&state, b);
        }
        a.is_match(&state)
    }

    #[test]
    fn equivalent_to_tantivy_transpositions() {
        let chars = ['a', 'b', '中', '🙂'];
        for edits in [1, 2] {
            for key in ["n:aba", "n:abbba", "n:中a中b", "n:🙂🙂ab", "n:中🙂ab"] {
                let target = Term::from_field_text(Field::from_field_id(0), key);
                let reference = FuzzyTermQuery::new(target, edits, true)
                    .automaton()
                    .unwrap();
                let native = Spelling::new(key, edits).unwrap();
                for len in 0..=6 {
                    for i in 0..4usize.pow(len) {
                        let mut word = "n:".to_owned();
                        for j in 0..len {
                            word.push(chars[(i >> (2 * j)) & 3]);
                        }
                        assert_eq!(
                            accepted(&native, &word),
                            accepted(&reference, &word),
                            "{key}, {word}, edits={edits}"
                        );
                    }
                }
            }
        }
    }
}

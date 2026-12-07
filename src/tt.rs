//! Transposition table.

use crate::board::Move;

pub const TT_EXACT: u8 = 1;
pub const TT_LOWER: u8 = 2;
pub const TT_UPPER: u8 = 3;

#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub key: u64,
    pub mv: u32,
    pub score: i32,
    pub depth: i8,
    pub flag: u8,
    /// Search the entry belongs to; an entry from an older search is treated as absent.
    generation: u8,
}

pub struct Tt {
    entries: Vec<Entry>,
    mask: usize,
    megabytes: usize,
    generation: u8,
}

impl Tt {
    pub fn new(megabytes: usize) -> Tt {
        let bytes = megabytes.max(1) * 1024 * 1024;
        let per = std::mem::size_of::<Entry>().max(1);
        let mut count = (bytes / per).max(1024);
        count = count.next_power_of_two();
        Tt {
            entries: vec![Entry::default(); count],
            mask: count - 1,
            megabytes: megabytes.max(1),
            generation: 0,
        }
    }

    /// The size this table was built for, so a cached table of the wrong size is replaced.
    pub fn megabytes(&self) -> usize {
        self.megabytes
    }

    /// Start a new search. Entries from older generations are ignored, so this is exactly
    /// equivalent to zeroing the table but costs one byte instead of the whole buffer.
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // The stamp wrapped: retire every entry, then resume from a non-default stamp
            // so the zeroed entries still look stale.
            self.entries.fill(Entry::default());
            self.generation = 1;
        }
    }

    fn index(&self, key: u64) -> usize {
        (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as usize & self.mask
    }

    pub fn probe(&self, key: u64) -> Option<Entry> {
        let e = self.entries[self.index(key)];
        if e.generation == self.generation && e.flag != 0 && e.key == key {
            Some(e)
        } else {
            None
        }
    }

    pub fn store(&mut self, key: u64, mv: Move, score: i32, depth: i32, flag: u8) {
        let generation = self.generation;
        let idx = self.index(key);
        let e = &mut self.entries[idx];
        // Only a current, deeper, same-position entry resists the overwrite; a stale slot
        // is free, exactly as it would be in a freshly cleared table.
        if e.generation == generation
            && e.flag != 0
            && e.key == key
            && e.depth as i32 > depth
            && flag != TT_EXACT
        {
            return;
        }
        *e = Entry {
            key,
            mv: mv.0,
            score,
            depth: depth.clamp(-128, 127) as i8,
            flag,
            generation,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_hides_earlier_entries_and_frees_their_slots() {
        let mut tt = Tt::new(1);
        tt.clear();
        let key = 0x1234;
        tt.store(key, Move::normal(1, 2), 10, 3, TT_EXACT);
        assert!(tt.probe(key).is_some());

        tt.clear();
        assert!(tt.probe(key).is_none(), "a cleared entry must be invisible");

        // The stale slot must not block a shallower store for the same key.
        tt.store(key, Move::normal(3, 4), 5, 1, TT_EXACT);
        let entry = tt.probe(key).expect("the store must land");
        assert_eq!(entry.mv, Move::normal(3, 4).0);
    }
}

//! Transposition table: search results by position, shared by all search
//! threads without locks.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::types::{Move, Piece, Square};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub mv: Option<Move>,
    pub score: i16,
    pub depth: i8,
    pub bound: Bound,
}

impl Entry {
    /// Packs the entry into 42 bits. Never zero, so an empty slot reads as empty.
    fn pack(self) -> u64 {
        let mv = self.mv.map_or(0, |m| {
            let promo = m.promotion.map_or(0, |p| p as u64 + 1);
            1 | (m.from.index() as u64) << 1 | (m.to.index() as u64) << 7 | promo << 13
        });
        let bound = match self.bound {
            Bound::Exact => 1,
            Bound::Lower => 2,
            Bound::Upper => 3,
        };
        mv | (self.score as u16 as u64) << 16 | (self.depth as u8 as u64) << 32 | bound << 40
    }

    fn unpack(data: u64) -> Entry {
        let mv = (data & 1 == 1).then(|| Move {
            from: Square::from_index((data >> 1 & 63) as usize),
            to: Square::from_index((data >> 7 & 63) as usize),
            promotion: match data >> 13 & 7 {
                0 => None,
                p => Some(Piece::ALL[p as usize - 1]),
            },
        });
        let bound = match data >> 40 & 3 {
            1 => Bound::Exact,
            2 => Bound::Lower,
            _ => Bound::Upper,
        };
        Entry { mv, score: (data >> 16) as u16 as i16, depth: (data >> 32) as u8 as i8, bound }
    }
}

/// Transposition table, shared by all search threads without locks. A slot
/// holds the key XORed with the data, so a slot that two threads wrote at the
/// same time fails the key check instead of giving another position's data.
pub(crate) struct Table {
    slots: Vec<[AtomicU64; 2]>,
}

impl Table {
    pub fn new(mb: usize) -> Table {
        let slots = (0..tt_len(mb)).map(|_| [AtomicU64::new(0), AtomicU64::new(0)]).collect();
        Table { slots }
    }

    pub fn clear(&self) {
        for slot in &self.slots {
            slot[0].store(0, Ordering::Relaxed);
            slot[1].store(0, Ordering::Relaxed);
        }
    }

    fn slot(&self, key: u64) -> &[AtomicU64; 2] {
        &self.slots[key as usize & (self.slots.len() - 1)]
    }

    /// Asks the processor to fetch the slot of a key, so that it does not have to wait
    /// when `load` needs it soon after. It does nothing on other processors.
    pub fn prefetch(&self, key: u64) {
        #[cfg(target_arch = "x86_64")]
        {
            use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
            // Safety: a prefetch is only a hint, and the slot is a valid reference.
            unsafe { _mm_prefetch::<_MM_HINT_T0>(std::ptr::from_ref(self.slot(key)).cast()) };
        }
        #[cfg(target_arch = "aarch64")]
        // Safety: a prefetch is only a hint, and the slot is a valid reference.
        unsafe {
            std::arch::asm!(
                "prfm pldl1keep, [{}]",
                in(reg) std::ptr::from_ref(self.slot(key)),
                options(nostack, preserves_flags, readonly)
            )
        };
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let _ = key;
    }

    pub fn load(&self, key: u64) -> Option<Entry> {
        let slot = self.slot(key);
        let data = slot[1].load(Ordering::Relaxed);
        (data != 0 && slot[0].load(Ordering::Relaxed) ^ data == key).then(|| Entry::unpack(data))
    }

    pub fn store(&self, key: u64, entry: Entry) {
        let slot = self.slot(key);
        let data = entry.pack();
        slot[0].store(key ^ data, Ordering::Relaxed);
        slot[1].store(data, Ordering::Relaxed);
    }
}

fn tt_len(mb: usize) -> usize {
    let n = (mb.max(1) << 20) / size_of::<[AtomicU64; 2]>();
    // Round down to a power of two so a mask can index the table.
    1 << n.ilog2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_entries_survive_packing() {
        for mv in ["e2e4", "a7a8q", "h2h1n", "e1g1"] {
            for (score, depth, bound) in [(0, 0, Bound::Exact), (-29_990, 127, Bound::Lower), (31_000, -1, Bound::Upper)] {
                let e = Entry { mv: Some(mv.parse().unwrap()), score, depth, bound };
                let u = Entry::unpack(e.pack());
                assert_eq!((u.mv, u.score, u.depth), (e.mv, score, depth));
                assert!(u.bound == bound);
            }
        }
        let table = Table::new(1);
        assert!(table.load(12345).is_none());
        table.store(12345, Entry { mv: None, score: 7, depth: 3, bound: Bound::Exact });
        assert_eq!(table.load(12345).unwrap().score, 7);
        assert!(table.load(12345 + (1 << 40)).is_none());
    }
}

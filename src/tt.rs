//! Transposition table: search results by position, shared by all search
//! threads without locks.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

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
    /// Packs the entry into 42 bits; the table adds its age above them. Never zero, so an empty slot reads as empty.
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
    buckets: Vec<Bucket>,
    /// Counts the searches, so that entries of earlier ones can be told apart.
    age: AtomicU8,
}

/// The slots where the entry of a position can be: together one cache line, so looking
/// at all of them costs only one wait for the memory.
#[repr(align(64))]
#[derive(Default)]
struct Bucket([[AtomicU64; 2]; 4]);

/// Where the age is in the data of a slot.
const AGE_SHIFT: u32 = 42;
/// A new entry replaces one that is this much deeper, for each search since that was stored.
const DEPTH_PER_AGE: i32 = 4;

impl Table {
    pub fn new(mb: usize) -> Table {
        Table { buckets: (0..tt_len(mb)).map(|_| Bucket::default()).collect(), age: AtomicU8::new(0) }
    }

    pub fn clear(&self) {
        self.age.store(0, Ordering::Relaxed);
        for slot in self.buckets.iter().flat_map(|bucket| &bucket.0) {
            slot[0].store(0, Ordering::Relaxed);
            slot[1].store(0, Ordering::Relaxed);
        }
    }

    /// Makes all entries one search older. Call it once before each search.
    pub fn new_search(&self) {
        self.age.fetch_add(1, Ordering::Relaxed);
    }

    fn bucket(&self, key: u64) -> &Bucket {
        &self.buckets[key as usize & (self.buckets.len() - 1)]
    }

    /// Asks the processor to fetch the bucket of a key, so that it does not have to wait
    /// when `load` needs it soon after. It does nothing on other processors.
    pub fn prefetch(&self, key: u64) {
        #[cfg(target_arch = "x86_64")]
        {
            use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
            // Safety: a prefetch is only a hint, and the bucket is a valid reference.
            unsafe { _mm_prefetch::<_MM_HINT_T0>(std::ptr::from_ref(self.bucket(key)).cast()) };
        }
        #[cfg(target_arch = "aarch64")]
        // Safety: a prefetch is only a hint, and the bucket is a valid reference.
        unsafe {
            std::arch::asm!(
                "prfm pldl1keep, [{}]",
                in(reg) std::ptr::from_ref(self.bucket(key)),
                options(nostack, preserves_flags, readonly)
            )
        };
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let _ = key;
    }

    pub fn load(&self, key: u64) -> Option<Entry> {
        self.bucket(key).0.iter().find_map(|slot| {
            let data = slot[1].load(Ordering::Relaxed);
            (data != 0 && slot[0].load(Ordering::Relaxed) ^ data == key).then(|| Entry::unpack(data))
        })
    }

    /// Stores the entry in the slot that has this position already, or else in the place of
    /// the least useful one: empty, shallow or from an earlier search.
    pub fn store(&self, key: u64, entry: Entry) {
        let age = self.age.load(Ordering::Relaxed);
        let worth = |slot: &[AtomicU64; 2]| {
            let data = slot[1].load(Ordering::Relaxed);
            if data == 0 {
                return i32::MIN;
            }
            let searches = age.wrapping_sub((data >> AGE_SHIFT) as u8);
            Entry::unpack(data).depth as i32 - DEPTH_PER_AGE * searches as i32
        };
        let bucket = &self.bucket(key).0;
        // The position itself comes before an empty slot, so that it is never there twice.
        let own = bucket.iter().find(|slot| {
            slot[0].load(Ordering::Relaxed) ^ slot[1].load(Ordering::Relaxed) == key
        });
        let slot = own.unwrap_or_else(|| bucket.iter().min_by_key(|slot| worth(slot)).unwrap());
        let data = entry.pack() | (age as u64) << AGE_SHIFT;
        slot[0].store(key ^ data, Ordering::Relaxed);
        slot[1].store(data, Ordering::Relaxed);
    }
}

fn tt_len(mb: usize) -> usize {
    let n = (mb.max(1) << 20) / size_of::<Bucket>();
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

    #[test]
    fn a_full_bucket_replaces_the_least_useful_entry() {
        let table = Table::new(1);
        let entry = |depth| Entry { mv: None, score: 1, depth, bound: Bound::Exact };
        // These keys share a bucket.
        let key = |n: u64| 5 | n << 40;
        for (n, depth) in [(1, 9), (2, 3), (3, 7), (4, 8)] {
            table.store(key(n), entry(depth));
        }
        let depths = || [1, 2, 3, 4, 5, 6].map(|n| table.load(key(n)).map(|e| e.depth));
        assert_eq!(depths(), [Some(9), Some(3), Some(7), Some(8), None, None]);
        table.store(key(5), entry(1));
        assert_eq!(depths(), [Some(9), None, Some(7), Some(8), Some(1), None]);
        // The same position stays in one slot, also with less depth.
        table.store(key(1), entry(6));
        assert_eq!(depths(), [Some(6), None, Some(7), Some(8), Some(1), None]);
        // After two searches, 8 plies count less than 1 ply of now.
        table.new_search();
        table.new_search();
        table.store(key(5), entry(1));
        table.store(key(3), entry(7));
        table.store(key(1), entry(6));
        table.store(key(6), entry(2));
        assert_eq!(depths(), [Some(6), None, Some(7), None, Some(1), Some(2)]);
        // The age starts again at zero after 256 searches.
        (0..254).for_each(|_| table.new_search());
        table.store(key(2), entry(0));
        assert_eq!(table.load(key(2)).unwrap().depth, 0);
        table.clear();
        assert_eq!(depths(), [None; 6]);
    }
}

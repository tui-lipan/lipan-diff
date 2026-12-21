//! Exact LCS within a bounded gap. Reuse storage across all gaps of one
//! comparison. Only the slot lookup depends on the original ID domain.
use crate::align;

#[derive(Default)]
pub(super) struct Trace {
    slots: Vec<u16>,
    masks: Vec<u64>,
    rows: Vec<u64>,
    matches: Vec<(u16, u16)>,
}

impl Trace {
    pub(super) fn small(n: usize, m: usize) -> bool {
        n.min(m) <= 256 && Self::fits(n, m)
    }

    pub(super) fn fits(n: usize, m: usize) -> bool {
        // At most 32 words per row and 2,048 rows. Both coordinates
        // fit in u16. Only distinct IDs need masks.
        n.max(m) <= 2048
    }

    pub(super) fn align(
        &mut self,
        x: &[u32],
        y: &[u32],
        domain: usize,
        mut emit: impl FnMut(usize, usize),
    ) {
        debug_assert!(Self::fits(x.len(), y.len()));
        let swap = x.len() > y.len();
        let (short, long) = if swap { (y, x) } else { (x, y) };
        let mut pair = |i: usize, j: usize| {
            if swap { emit(j, i) } else { emit(i, j) }
        };
        // Filtering can turn a mixed change into a pure insertion.
        // Verify it before allocating masks or a trace.
        if long.len() - short.len() >= 2 && align::subsequence(short, long) {
            let mut j = 0;
            for (i, &id) in short.iter().enumerate() {
                while long[j] != id {
                    j += 1;
                }
                pair(i, j);
                j += 1;
            }
        } else {
            self.slots.resize(domain, 0);
            match short.len().div_ceil(64) {
                1 => bit_matches::<1>(short, long, self, pair),
                2 => bit_matches::<2>(short, long, self, pair),
                3..=4 => bit_matches::<4>(short, long, self, pair),
                5..=8 => bit_matches::<8>(short, long, self, pair),
                9..=16 => bit_matches::<16>(short, long, self, pair),
                17..=24 => bit_matches::<24>(short, long, self, pair),
                _ => bit_matches::<32>(short, long, self, pair),
            }
        }
    }
}

// A zero bit marks a column where the LCS length increases. Within
// each run of ones, adding the matching bits carries from the first hit
// through the next zero. OR restores the other ones. Propagate the carry
// across word boundaries and discard overflow beyond the final column.
fn bit_matches<const N: usize>(
    short: &[u32],
    long: &[u32],
    scratch: &mut Trace,
    mut emit: impl FnMut(usize, usize),
) {
    let Trace {
        slots: slot,
        masks,
        rows,
        matches,
    } = scratch;
    // Slot zero gives an empty mask to every ID absent on the short side.
    let mut used = 1;
    for &id in short {
        let entry = &mut slot[id as usize];
        if *entry == 0 {
            *entry = used;
            used += 1;
        }
    }
    masks.clear();
    masks.reserve_exact(used as usize * N);
    masks.resize(used as usize * N, 0);
    let (masks, _) = masks.as_chunks_mut::<N>();
    for (i, &id) in short.iter().enumerate() {
        masks[slot[id as usize] as usize][i / 64] |= 1 << (i % 64);
    }
    let mut state = [u64::MAX; N];
    rows.clear();
    rows.reserve_exact(long.len() * N);
    for &id in long {
        let index = slot[id as usize] as usize;
        let mask = &masks[index];
        let mut carry = false;
        for k in 0..N {
            let hits = state[k] & mask[k];
            let (sum, next) = state[k].carrying_add(hits, carry);
            carry = next;
            state[k] = sum | (state[k] ^ hits);
        }
        rows.extend_from_slice(&state);
    }
    // Skip columns beyond the last increase. At that column, take an
    // equal pair or skip the row if the increase came from a prior row.
    let mut limit = short.len();
    matches.clear();
    matches.reserve_exact(short.len());
    for (j, row) in rows.as_chunks::<N>().0.iter().enumerate().rev() {
        let id = long[j];
        while limit > 0 {
            let k = (limit - 1) / 64;
            let active = !row[k] & (u64::MAX >> (63 - (limit - 1) % 64));
            if active == 0 {
                limit = k * 64;
                continue;
            }
            let i = k * 64 + 63 - active.leading_zeros() as usize;
            if short[i] == id {
                matches.push((i as u16, j as u16));
                limit = i;
            }
            break;
        }
        if limit == 0 {
            break;
        }
    }
    for &id in short {
        slot[id as usize] = 0;
    }
    for &(i, j) in matches.iter().rev() {
        emit(i as usize, j as usize);
    }
}

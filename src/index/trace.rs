//! Exact LCS within a bounded gap. Reuse storage across all gaps of one
//! comparison. Only the slot lookup depends on the original ID domain.
use crate::align;

#[derive(Default)]
pub(super) struct Trace {
    slots: Vec<u8>,
    masks: Vec<u128>,
    rows: Vec<u128>,
    matches: Vec<(u8, u16)>,
}

impl Trace {
    pub(super) fn fits(n: usize, m: usize) -> bool {
        // One word for up to 1,024 rows or two for up to 512. The largest
        // short-side index is 255, so slots and stored columns fit in u8.
        let (short, long) = (n.min(m), n.max(m));
        (short <= 128 && long <= 1024) || (short <= 256 && long <= 512)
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
            if short.len() <= 128 {
                bit_matches::<1>(short, long, self, pair);
            } else {
                bit_matches::<2>(short, long, self, pair);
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
    masks.clear();
    masks.reserve_exact(short.len() * N);
    masks.resize(short.len() * N, 0);
    let (masks, _) = masks.as_chunks_mut::<N>();
    // A token's last column names its mask. An ID absent from this gap
    // can still have a slot from an earlier gap, so check the ID on read.
    for (i, &id) in short.iter().enumerate() {
        slot[id as usize] = i as u8;
    }
    for (i, &id) in short.iter().enumerate() {
        masks[slot[id as usize] as usize][i / 128] |= 1 << (i % 128);
    }
    let mut state = [u128::MAX; N];
    rows.clear();
    rows.reserve_exact(long.len() * N);
    for &id in long {
        let index = slot[id as usize] as usize;
        let mask = if short.get(index) == Some(&id) {
            masks[index]
        } else {
            [0; N]
        };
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
        while limit > 0 {
            let k = (limit - 1) / 128;
            let active = !row[k] & (u128::MAX >> (127 - (limit - 1) % 128));
            if active == 0 {
                limit = k * 128;
                continue;
            }
            let i = k * 128 + 127 - active.leading_zeros() as usize;
            if short[i] == long[j] {
                matches.push((i as u8, j as u16));
                limit = i;
            }
            break;
        }
        if limit == 0 {
            break;
        }
    }
    for &(i, j) in matches.iter().rev() {
        emit(i as usize, j as usize);
    }
}

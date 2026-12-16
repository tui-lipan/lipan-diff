//! Replay byte edits prepared by scripts/prepare-trace.py. One latency
//! sample includes all the patches in a transaction and a simulated read.
use lipan_diff::{Document, lines};
use std::{hint::black_box, ops::Range, sync::Arc, time::Instant};

struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn number(&mut self) -> usize {
        u32::from_le_bytes(self.0.split_off(..4).unwrap().try_into().unwrap()) as usize
    }

    fn text(&mut self) -> &'a str {
        let n = self.number();
        str::from_utf8(self.0.split_off(..n).unwrap()).unwrap()
    }
}

struct Patch<'a> {
    range: Range<usize>,
    text: &'a str,
}

fn verify(doc: &Document, expected: &str) {
    assert_eq!(doc.current(), expected);
    let old = lines(doc.baseline());
    let new = lines(expected);
    assert_eq!(doc.line_counts(), (old.len(), new.len()));
    let (mut x, mut y) = (0, 0);
    for e in doc.edits() {
        assert_eq!(&old[x..e.old.start], &new[y..e.new.start]);
        (x, y) = (e.old.end, e.new.end);
    }
    assert_eq!(&old[x..], &new[y..]);
    assert!(doc.edits_in(0..usize::MAX).eq(doc.edits().iter().cloned()));
    assert!(
        new.iter()
            .enumerate()
            .all(|(i, l)| doc.new_line(i) == Some(*l))
    );
}

// Nearest rank, including rare pauses. Keep the maximum separately.
fn percentile(sorted: &[u128], permille: usize) -> u128 {
    sorted[(sorted.len() * permille).div_ceil(1000) - 1]
}

pub fn run(path: &str, mode: &str) {
    let source = std::fs::read(path).unwrap();
    let mut input = Input(source.strip_prefix(b"LDT1").expect("expected LDT1 trace"));
    let initial = input.text();
    let count = input.number();
    assert!(count > 0);
    let mut patches = Vec::new();
    let mut txns = Vec::new();
    for _ in 0..count {
        let first = patches.len();
        for _ in 0..input.number() {
            patches.push(Patch {
                range: input.number()..input.number(),
                text: input.text(),
            });
        }
        txns.push(first..patches.len());
    }
    let final_text = input.text();
    assert!(input.0.is_empty());
    if mode == "verify" {
        // Check every intermediate state separately from the timed passes.
        let mut text = initial.to_owned();
        let mut doc = Document::new(initial, initial);
        for (i, txn) in txns.iter().enumerate() {
            if i == count / 4 {
                let base: Arc<str> = text.as_str().into();
                doc = Document::new(base.clone(), base);
            }
            for patch in &patches[txn.clone()] {
                let before = text.clone();
                text.replace_range(patch.range.clone(), patch.text);
                let dirty = doc.replace_range(patch.range.clone(), patch.text).unwrap();
                let mut prior = lines(&before);
                let next = lines(&text);
                prior.splice(dirty.old, next[dirty.new].iter().copied());
                assert_eq!(prior, next);
                verify(&doc, &text);
            }
        }
        assert_eq!(text, final_text);
        println!("verified,{count},{}", patches.len());
        return;
    }
    let mut saved = initial.to_owned();
    let start = if mode == "empty" { 0 } else { count / 4 };
    let skip = txns[start].start;
    for patch in &patches[..skip] {
        saved.replace_range(patch.range.clone(), patch.text);
    }
    let base: Arc<str> = saved.into();
    let mut doc = Document::new(base.clone(), base);
    let mut samples = Vec::with_capacity(count - start);
    for (i, txn) in txns[start..].iter().enumerate() {
        let now = Instant::now();
        let mut row = 0;
        for patch in &patches[txn.clone()] {
            let dirty = doc.replace_range(patch.range.clone(), patch.text).unwrap();
            row = dirty.new.start;
            black_box(dirty);
        }
        match mode {
            "empty" | "local" | "periodic" => {
                let top = row.saturating_sub(20);
                for e in doc.edits_in(top..top + 40) {
                    black_box(e);
                }
                if mode == "periodic" && (i + 1) % 256 == 0 {
                    black_box(doc.current());
                    black_box(doc.edits());
                }
            }
            "full" => {
                black_box(doc.current());
                black_box(doc.edits());
            }
            _ => panic!("expected verify, empty, local, periodic or full"),
        }
        black_box(doc.new_line(row));
        samples.push(now.elapsed().as_nanos());
    }
    let bytes = doc.index_bytes();
    verify(&doc, final_text);
    let worst = samples
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| *v)
        .unwrap()
        .0
        + start;
    samples.sort_unstable();
    println!(
        "{mode},{},{},{},{},{},{},{},{},{},{}",
        samples.len(),
        patches.len() - skip,
        percentile(&samples, 500),
        percentile(&samples, 950),
        percentile(&samples, 990),
        percentile(&samples, 999),
        samples.last().unwrap(),
        worst,
        bytes,
        doc.edits().len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_rank_includes_the_rare_slow_step() {
        let sorted: Vec<_> = (1..=1001).collect();
        assert_eq!(percentile(&sorted, 500), 501);
        assert_eq!(percentile(&sorted, 990), 991);
        assert_eq!(percentile(&sorted, 999), 1000);
        assert_eq!(percentile(&[17], 999), 17);
    }
}

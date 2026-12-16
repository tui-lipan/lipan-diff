//! Sustained reversible edits and retention of nearly deleted pastes.
use lipan_diff::Document;
use std::{fmt::Write, hint::black_box, sync::Arc};

#[cfg(feature = "stats_alloc")]
fn retained(region: &stats_alloc::Region<'_, std::alloc::System>) -> usize {
    let stats = region.change();
    stats.bytes_allocated - stats.bytes_deallocated
}

pub fn run(case: &str, rounds: usize) {
    assert!(rounds > 0);
    let mut base = String::new();
    for row in 0..32768 {
        writeln!(base, "let item_{row:05} = {row:05};").unwrap();
    }
    let stride = base.len() / 32768;
    let base: Arc<str> = base.into();
    let paste = "kept\n".to_owned() + &"123456789abcdef\n".repeat(16384);
    let long = "x".repeat(262144);
    let mut expected = base.to_string();
    if case == "cycle" {
        for row in (0..32768).step_by(8) {
            let at = row * stride + 4;
            expected.replace_range(at..at + 4, "name");
        }
    }
    // Keep input, reporting and oracle allocations outside the region.
    #[cfg(feature = "stats_alloc")]
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    #[cfg(feature = "stats_alloc")]
    let region = stats_alloc::Region::new(crate::ALLOC);
    let mut doc = Document::new(base.clone(), base.clone());
    if case == "cycle" {
        for row in (0..32768).step_by(8) {
            let at = row * stride + 4;
            doc.replace_range(at..at + 4, "name").unwrap();
        }
    }
    let mut checkpoints = [(0, 0, 0, 0); 10];
    let mut peak = 0;
    for i in 0..rounds {
        match case {
            "cycle" => {
                let row = (i.wrapping_mul(2654435761) & 4095) * 8;
                let (at, text) = match (i / 4096) % 4 {
                    0 => (row * stride + 5, "\n"),
                    1 => (row * stride + 5, "π"),
                    2 => ((row + 4) * stride, "temp\r\n"),
                    _ => (row * stride + 5, "\r\n"),
                };
                doc.replace_range(at..at, text).unwrap();
                for edit in doc.edits_in(row..row + 40) {
                    black_box(edit);
                }
                doc.replace_range(at..at + text.len(), "").unwrap();
                if i % 257 == 0 {
                    black_box(doc.edits());
                }
                if i % 8192 == 0 {
                    assert_eq!(doc.current(), expected);
                }
            }
            "paste" => {
                doc.replace_range(0..0, &paste).unwrap();
                doc.replace_range(5..paste.len(), "").unwrap();
            }
            "line" => {
                assert!(i < 32768);
                let at = i * stride + 4;
                doc.replace_range(at..at + 4, "name").unwrap();
                doc.replace_range(at + 1..at + 1, &long).unwrap();
                doc.replace_range(at + 1..at + 1 + long.len(), "").unwrap();
            }
            _ => panic!("unknown soak workload"),
        }
        #[cfg(feature = "stats_alloc")]
        let live = retained(&region);
        #[cfg(not(feature = "stats_alloc"))]
        let live = 0;
        peak = peak.max(live);
        if (i + 1) % rounds.div_ceil(10) == 0 || i + 1 == rounds {
            checkpoints[i / rounds.div_ceil(10)] =
                (i + 1, doc.current_byte_len(), doc.index_bytes(), live);
        }
    }
    if case == "paste" {
        assert_eq!(doc.current_byte_len(), base.len() + 5 * rounds);
        assert!(doc.current().ends_with(&*base));
        assert!(
            doc.current().as_bytes()[..5 * rounds]
                .as_chunks::<5>()
                .0
                .iter()
                .all(|s| s == b"kept\n")
        );
    } else if case == "line" {
        for row in 0..rounds {
            let at = row * stride + 4;
            expected.replace_range(at..at + 4, "name");
        }
        assert_eq!(doc.current(), expected);
    } else {
        assert_eq!(doc.current(), expected);
        assert_eq!(doc.edits().len(), 4096);
    }
    drop(doc);
    #[cfg(feature = "stats_alloc")]
    assert_eq!(retained(&region), 0);
    for (n, bytes, index, live) in checkpoints {
        if n > 0 {
            println!("{case},{n},{bytes},{index},{live},{peak}");
        }
    }
}

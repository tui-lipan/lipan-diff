//! Reversible editing sessions. Keep the byte edit, line edit and complete
//! snapshot available so each consumer can use its native input.
use crate::cases;
use imara_diff::{Algorithm, Diff, InternedInput};
use lipan_diff::{Change, Document, compare_lines};
use std::{hint::black_box, ops::Range, sync::Arc, time::Instant};

struct Step {
    bytes: Range<usize>,
    replacement: String,
    next: Arc<str>,
    old_rows: Range<usize>,
    new_bytes: Range<usize>,
}

fn session(base: &Arc<str>, case: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut text = base.to_string();
    let mut undo = Vec::new();
    let count = if case == "undo" { 1 } else { 12 };
    for i in 0..count {
        let row = if case == "distant" {
            700 + i * 1500
        } else {
            10000
        };
        let loc = if case == "typing" {
            base.find("item_10000 ").unwrap() + i
        } else {
            text.find(&format!("item_{row} ")).unwrap()
        };
        let (bytes, input) = match case {
            "undo" => (loc..loc + 4, "name".to_owned()),
            "typing" => (loc + 5..loc + 5, "x".to_owned()),
            "distant" => (loc..loc + 4, format!("changed_{i}")),
            "lines" | "stream" => (loc - 4..loc - 4, format!("let added_{i} = 42;\n")),
            _ => panic!("unknown session"),
        };
        undo.push((
            bytes.start..bytes.start + input.len(),
            text[bytes.clone()].to_owned(),
        ));
        steps.push(step(&mut text, bytes, input));
    }
    for (bytes, input) in undo.into_iter().rev() {
        steps.push(step(&mut text, bytes, input));
    }
    assert_eq!(text, base.as_ref());
    steps.last_mut().unwrap().next = base.clone();
    steps
}

fn step(text: &mut String, bytes: Range<usize>, replacement: String) -> Step {
    let start = text[..bytes.start].rfind('\n').map_or(0, |i| i + 1);
    let tail = text[bytes.end..].split_once('\n').unwrap().1.len();
    let row = text[..start].lines().count();
    let end = row + text[start..text.len() - tail].lines().count();
    text.replace_range(bytes.clone(), &replacement);
    Step {
        bytes,
        replacement,
        next: Arc::from(text.as_str()),
        old_rows: row..end,
        new_bytes: start..text.len() - tail,
    }
}

fn replay(doc: &Document, s: &Step) {
    assert_eq!(doc.current(), s.next.as_ref());
    let a: Vec<_> = doc.baseline().split_inclusive('\n').collect();
    let b: Vec<_> = s.next.split_inclusive('\n').collect();
    let (mut x, mut y) = (0, 0);
    for e in doc.edits() {
        assert_eq!(&a[x..e.old.start], &b[y..e.new.start]);
        (x, y) = (e.old.end, e.new.end);
    }
    assert_eq!(&a[x..], &b[y..]);
    assert!(
        b.iter()
            .enumerate()
            .all(|(i, &line)| doc.new_line(i) == Some(line))
    );
}

fn patch<'a>(input: &mut InternedInput<&'a str>, diff: &mut Diff, s: &'a Step) -> usize {
    let ids = s.next[s.new_bytes.clone()]
        .split_inclusive('\n')
        .map(|t| input.interner.intern(t));
    input.after.splice(s.old_rows.clone(), ids);
    diff.compute_with(
        Algorithm::Myers,
        &input.before,
        &input.after,
        input.interner.num_tokens(),
    );
    diff.hunks().map(|h| h.before.len() + h.after.len()).sum()
}

fn run_doc(doc: &mut Document, engine: &str, step: &Step) -> usize {
    let dirty = match engine {
        "snapshot" => doc.update(step.next.clone()),
        "range" | "joined" => doc
            .replace_range(step.bytes.clone(), &step.replacement)
            .unwrap(),
        _ => panic!("unknown engine"),
    };
    black_box(dirty);
    if engine == "joined" {
        black_box(doc.current());
    }
    doc.edits().iter().map(|e| e.old.len() + e.new.len()).sum()
}

fn measure<'a>(
    case: &str,
    engine: &str,
    steps: &'a [Step],
    mut run: impl FnMut(&'a Step) -> usize,
) {
    let mut sample = || {
        let mut sum = 0;
        for s in steps {
            sum += black_box(run(s));
        }
        sum
    };
    let expected = sample();
    #[cfg(feature = "stats_alloc")]
    {
        let region = stats_alloc::Region::new(crate::ALLOC);
        assert_eq!(sample(), expected);
        let d = region.change();
        println!(
            "heap,{case},{engine},{},{},{}",
            d.allocations, d.reallocations, d.bytes_allocated
        );
    }
    let mut times = [0; 25];
    for ns in &mut times {
        let now = Instant::now();
        let total = sample();
        *ns = now.elapsed().as_nanos();
        assert_eq!(total, expected);
    }
    times.sort_unstable();
    println!(
        "{case},{engine},{},{:.1},{expected}",
        steps.len(),
        times[12] as f64 / steps.len() as f64
    );
}

pub fn run(case: &str, engine: &str) {
    let base: Arc<str> = cases::base().into();
    let initial: Arc<str> = if case == "stream" {
        let start = base.find("let item_10000 ").unwrap();
        let mut text = base.to_string();
        text.insert_str(start, &"generated();\n".repeat(4096));
        text.into()
    } else {
        base.clone()
    };
    let steps = session(&initial, case);
    #[cfg(feature = "stats_alloc")]
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    #[cfg(feature = "stats_alloc")]
    let retained = stats_alloc::Region::new(crate::ALLOC);
    match engine {
        "init" => measure(case, engine, &steps[..1], |_| {
            black_box(Document::new(base.clone(), base.clone()))
                .line_counts()
                .0
        }),
        "imara-init" => measure(case, engine, &steps[..1], |_| {
            black_box(InternedInput::new(base.as_ref(), base.as_ref()))
                .before
                .len()
        }),
        "imara" => {
            let mut input = InternedInput::new(base.as_ref(), initial.as_ref());
            let mut diff = Diff::default();
            for s in &steps {
                patch(&mut input, &mut diff, s);
                assert!(
                    input
                        .after
                        .iter()
                        .map(|&id| input.interner[id])
                        .eq(s.next.split_inclusive('\n'))
                );
                let (mut x, mut y) = (0, 0);
                for h in diff.hunks() {
                    assert_eq!(
                        &input.before[x..h.before.start as usize],
                        &input.after[y..h.after.start as usize]
                    );
                    (x, y) = (h.before.end as usize, h.after.end as usize);
                }
                assert_eq!(&input.before[x..], &input.after[y..]);
            }
            measure(case, engine, &steps, |s| patch(&mut input, &mut diff, s));
            #[cfg(feature = "stats_alloc")]
            {
                for s in &steps[..steps.len() / 2] {
                    patch(&mut input, &mut diff, s);
                }
                let d = retained.change();
                println!(
                    "retained,{case},{engine},{}",
                    d.bytes_allocated - d.bytes_deallocated
                );
            }
        }
        "fresh" => {
            for s in &steps {
                crate::engines::verify("lipan-diff", &base, &s.next);
            }
            measure(case, engine, &steps, |s| {
                let mut changes = 0;
                compare_lines(&base, &s.next, |tag, _| {
                    changes += usize::from(tag != Change::Equal)
                });
                changes
            });
        }
        _ => {
            let mut doc = Document::new(base.clone(), initial.clone());
            for s in &steps {
                run_doc(&mut doc, engine, s);
                replay(&doc, s);
            }
            measure(case, engine, &steps, |s| run_doc(&mut doc, engine, s));
            #[cfg(feature = "stats_alloc")]
            {
                for s in &steps[..steps.len() / 2] {
                    run_doc(&mut doc, engine, s);
                }
                let d = retained.change();
                println!(
                    "retained,{case},{engine},{}",
                    d.bytes_allocated - d.bytes_deallocated
                );
            }
        }
    }
}

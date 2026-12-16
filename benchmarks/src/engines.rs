use imara_diff::{Algorithm, Diff, InternedInput};
use lipan_diff::{Change, compare_lines};
use similar::{ChangeTag, TextDiff};

pub const ENGINES: [&str; 4] = ["lipan-diff", "similar", "imara-histogram", "imara-myers"];

// Start each comparison from source strings. Each implementation provides
// the same stream to the verifier and to the timed consumer.
pub fn visit(engine: &str, a: &str, b: &str, mut emit: impl FnMut(Change, &str)) {
    match engine {
        "lipan-diff" => compare_lines(a, b, emit),
        "similar" => {
            for change in TextDiff::from_lines(a, b).iter_all_changes() {
                let tag = match change.tag() {
                    ChangeTag::Equal => Change::Equal,
                    ChangeTag::Insert => Change::Insert,
                    ChangeTag::Delete => Change::Delete,
                };
                emit(tag, change.value());
            }
        }
        "imara-histogram" | "imara-myers" => {
            let algorithm = if engine == "imara-histogram" {
                Algorithm::Histogram
            } else {
                Algorithm::Myers
            };
            let input = InternedInput::new(a, b);
            let diff = Diff::compute(algorithm, &input);
            let mut cursor = 0;
            for hunk in diff.hunks() {
                let removed = hunk.before.start as usize..hunk.before.end as usize;
                let added = hunk.after.start as usize..hunk.after.end as usize;
                for &id in &input.before[cursor..removed.start] {
                    emit(Change::Equal, input.interner[id]);
                }
                cursor = removed.end;
                for &id in &input.before[removed] {
                    emit(Change::Delete, input.interner[id]);
                }
                for &id in &input.after[added] {
                    emit(Change::Insert, input.interner[id]);
                }
            }
            for &id in &input.before[cursor..] {
                emit(Change::Equal, input.interner[id]);
            }
        }
        _ => panic!("unknown engine {engine}"),
    }
}

pub fn verify(engine: &str, old: &str, new: &str) -> usize {
    let (mut a, mut b) = (old, new);
    let mut changes = 0;
    visit(engine, old, new, |kind, line| {
        assert!(!line.is_empty());
        if kind != Change::Insert {
            a = a.strip_prefix(line).expect("old line mismatch");
        }
        if kind != Change::Delete {
            b = b.strip_prefix(line).expect("new line mismatch");
        }
        changes += usize::from(kind != Change::Equal);
    });
    assert!(a.is_empty() && b.is_empty());
    changes
}

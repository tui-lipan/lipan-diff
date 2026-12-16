#![no_main]
//! Exercise long histories in which local reads keep the relative index
//! active. Use an eager document and a flat string as independent checks.
use lipan_diff::Document;
use std::sync::OnceLock;

fn seed() -> &'static (Document, String) {
    static INITIAL: OnceLock<(Document, String)> = OnceLock::new();
    INITIAL.get_or_init(|| {
        let base: String = (0..3072).map(|row| format!("row {row:04}\r\n")).collect();
        let mut text = base.clone();
        for row in (0..3072).step_by(8) {
            let at = row * 10;
            text.replace_range(at..at + 3, "new");
        }
        let doc = Document::new(base.as_str(), text.as_str());
        assert_eq!(doc.edits_in(0..usize::MAX).count(), 384);
        (doc, text)
    })
}

libfuzzer_sys::fuzz_target!(|input: &[u8]| {
    let (mut indexed, mut text) = seed().clone();
    let mut eager = indexed.clone();
    // Force a shift across the promotion threshold on the first update.
    for op in [[0, 0, 0, 1]]
        .into_iter()
        .chain(input.as_chunks::<4>().0.iter().take(32).copied())
    {
        let pos = usize::from(u16::from_le_bytes([op[0], op[1]])) % (text.len() + 1);
        let start = text.floor_char_boundary(pos);
        let end = text.ceil_char_boundary((pos + op[2] as usize).min(text.len()));
        let value = [
            "",
            "\n",
            "\r",
            "\r\n",
            "é\r\n新",
            "x",
            "a\nb\n",
            "row 0000\r\n",
        ][op[3] as usize % 8];
        text.replace_range(start..end, value);
        std::hint::black_box(eager.edits());
        let dirty = indexed.replace_range(start..end, value).unwrap();
        assert_eq!(dirty, eager.replace_range(start..end, value).unwrap());
        let row = dirty.new.start.saturating_sub(5);
        assert!(
            indexed.edits_in(row..row + 20).eq(eager
                .edits()
                .iter()
                .filter(|e| { (e.new.end > row || e.new.start == row) && e.new.start < row + 20 })
                .cloned())
        );
        if op[3] & 16 != 0 {
            assert_eq!(indexed.edits(), eager.edits());
        }
        if op[3] & 32 != 0 {
            assert_eq!(indexed.current(), text);
        }
    }
    assert!(
        indexed
            .edits_in(0..usize::MAX)
            .eq(eager.edits().iter().cloned())
    );
    assert_eq!(indexed.current(), text);
});

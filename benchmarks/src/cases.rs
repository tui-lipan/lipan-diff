//! Exercise the edit-distance boundary and inputs where matching by row fails.
use std::fmt::Write as _;

// OpenCode's 4,096-line Rust fixture. Row zero changes with each revision.
fn rust_source(replacements: usize) -> String {
    const ROWS: usize = 4096;
    let mut text = String::new();
    let mut changed = (0..replacements)
        .map(|i| i * ROWS / replacements)
        .peekable();
    for row in 0..ROWS {
        let value = match changed.next_if_eq(&row) {
            None => row,
            Some(0) => 1,
            Some(_) => row + 100_000,
        };
        writeln!(text, "let item_{row:04} = {value:06}; // café").unwrap();
    }
    text
}

pub fn base() -> String {
    (0..20000)
        .map(|i| format!("let item_{i} = {i};\n"))
        .collect()
}

pub fn run(mut sample: impl FnMut(&str, &str, &str)) {
    let base = base();
    sample(
        "single edit",
        &base,
        &base.replace("item_10000 ", "fixed_10000 "),
    );
    sample(
        "200 separated edits",
        &base,
        &base.replace("17;\n", "19;\n"),
    );
    let source = rust_source(0);
    for count in [128, 129, 512] {
        sample(
            &format!("{count} replacements"),
            &source,
            &rust_source(count),
        );
    }

    let mut variable = String::new();
    let mut shifted = String::new();
    for (row, line) in source.split_inclusive('\n').enumerate() {
        if row % 23 == 0 {
            writeln!(variable, "let item_{row:04} = lookup({row})?;").unwrap();
        } else {
            variable.push_str(line);
        }
        // Keep the row count constant while displacing half of the source.
        if row % 16 == 0 {
            writeln!(shifted, "trace!({row});").unwrap();
        }
        if row % 16 != 8 {
            shifted.push_str(line);
        }
    }
    sample("variable-width replacements", &source, &variable);
    sample("256 insertions and 256 deletions", &source, &shifted);

    let mut rows: Vec<_> = source.split_inclusive('\n').collect();
    rows.rotate_left(256);
    sample("move first 256 lines to end", &source, &rows.concat());

    let mut handlers = String::new();
    for id in 0..512 {
        writeln!(handlers, "fn handle_{id}(req: &Request) -> Result<()> {{").unwrap();
        handlers.push_str("    if req.cancelled() {\n        return Ok(());\n    }\n");
        writeln!(handlers, "    dispatch({id}, req)?;").unwrap();
        handlers.push_str("    Ok(())\n}\n\n");
    }
    let revised = handlers.replace("    dispatch(", "    req.validate()?;\n    dispatch(");
    sample("insert validation in 512 handlers", &handlers, &revised);
    sample("all changed", &"old\n".repeat(4096), &"new\n".repeat(4096));
}

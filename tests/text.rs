use lipan_diff::{Edit, Granularity, TokenError, Unified, inline, inline_tokens};

#[test]
fn code_and_custom_token_boundaries() {
    let a = "π.map(value, 3.14)";
    let b = "π.map(value, 3.15)";
    let e = inline(a, b, Granularity::Code);
    assert_eq!(e.len(), 1);
    assert_eq!(&a[e[0].old.clone()], "14");
    let start = a.find("3.").unwrap();
    let number = start..start + 4;
    let expected = Edit {
        old: number.clone(),
        new: number.clone(),
    };
    let tokens = inline_tokens(
        a,
        b,
        std::iter::once(number.clone()),
        std::iter::once(number),
    )
    .unwrap();
    assert_eq!(tokens, [expected]);
    assert_eq!(
        inline_tokens(a, b, [0..1, 2..3], []),
        Err(TokenError::Old(0))
    );
    assert_eq!(
        inline_tokens(a, b, [], [0..3, 2..3]),
        Err(TokenError::New(1))
    );
    assert_eq!(
        inline_tokens(a, b, [], [0..3, 3..3]),
        Err(TokenError::New(1))
    );
    assert_eq!(
        inline_tokens(a, b, [0..3, 5..usize::MAX], []),
        Err(TokenError::Old(1))
    );
}

#[cfg(feature = "graphemes")]
#[test]
fn grapheme_alignment_keeps_clusters_whole() {
    let old = "hi e\u{301} and 👩‍💻";
    let new = "hi e and 👨‍💻";
    let parts = inline(old, new, Granularity::Graphemes);
    let spans: Vec<_> = parts
        .into_iter()
        .map(|e| (&old[e.old], &new[e.new]))
        .collect();
    assert_eq!(spans, [("e\u{301}", "e"), ("👩‍💻", "👨‍💻")]);
}

#[test]
fn unified_missing_newlines_and_hunk_boundaries() {
    assert_eq!(Unified::new("x", "x").to_string(), "");
    assert_eq!(
        Unified::new("", "x").to_string(),
        "--- a/file\n+++ b/file\n@@ -0,0 +1 @@\n+x\n\\ No newline at end of file\n"
    );
    assert_eq!(
        Unified::new("x\n", "").to_string(),
        "--- a/file\n+++ b/file\n@@ -1 +0,0 @@\n-x\n"
    );
    assert!(Unified::new("a", "b").labels("a/x", "b/x\n@@").is_err());
    let a = "1\n2\n3\n4\n5";
    let b = "x\n2\n3\n4\ny";
    assert_eq!(
        Unified::new(a, b)
            .context(1)
            .to_string()
            .matches("@@ -")
            .count(),
        2
    );
    assert_eq!(
        Unified::new(a, b)
            .context(2)
            .to_string()
            .matches("@@ -")
            .count(),
        1
    );
    assert_eq!(
        Unified::new(a, b).context(usize::MAX).to_string(),
        Unified::new(a, b).to_string()
    );
}

#[test]
fn git_applies_records_byte_for_byte_in_disposable_directories() {
    use std::{fs, process::Command, time::SystemTime};
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("lipan-diff-{}-{now}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("file");
    for (a, b) in [
        ("", "only"),
        ("only", ""),
        ("one\n2\n3\n4\n5", "A\n2\n3\n4\nB"),
        ("一\r\nα\r\n", "二\r\nα\r\n終"),
        ("Z\nx\n", "0\nZ\ny\nx\nend\n"),
        ("-- text\n", "++ text\n"),
    ] {
        for context in [0, 1, 3] {
            fs::write(&path, a).unwrap();
            let patch = Unified::new(a, b).context(context).to_string();
            fs::write(dir.join("test.patch"), &patch).unwrap();
            let result = Command::new("git")
                .current_dir(&dir)
                .args([
                    // Preserve fixture bytes even if Git defaults to CRLF checkout.
                    "-c",
                    "core.autocrlf=false",
                    "apply",
                    "--unidiff-zero",
                    "--whitespace=nowarn",
                    "test.patch",
                ])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}\n{patch}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), b);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

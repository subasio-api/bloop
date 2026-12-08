use super::*;

#[test]
fn hostile_names_are_made_safe() {
    let cases = [
        ("report.pdf", "report.pdf"),
        (".bashrc", ".bashrc"),
        ("a..b", "a..b"),
        ("..", "_"),
        (".", "_"),
        ("...", "_"),
        ("", "_"),
        ("   ", "_"),
        ("name. . .", "name"),
        ("trailing.  ", "trailing"),
        ("  leading", "leading"),
        ("a/b", "a_b"),
        ("a\\b", "a_b"),
        ("C:\\Windows\\System32", "C__Windows_System32"),
        ("/etc/passwd", "_etc_passwd"),
        ("../../evil", ".._.._evil"),
        ("file.txt::$DATA", "file.txt__$DATA"),
        ("what?.txt", "what_.txt"),
        ("x*y|z<>\"", "x_y_z___"),
        ("tab\there\nnew", "tab_here_new"),
        ("nul\0byte", "nul_byte"),
        ("del\u{7f}", "del_"),
        ("invoice\u{202E}fdp.exe", "invoicefdp.exe"),
        ("\u{2067}x\u{2069}\u{200F}", "x"),
        ("CON", "_CON"),
        ("con.txt", "_con.txt"),
        ("Nul.tar.gz", "_Nul.tar.gz"),
        ("aux ", "_aux"),
        ("PRN .log", "_PRN .log"),
        ("COM1", "_COM1"),
        ("lpt9.doc", "_lpt9.doc"),
        ("COM¹.txt", "_COM¹.txt"),
        ("CONIN$", "_CONIN$"),
        ("conout$.x", "_conout$.x"),
        ("CONSOLE.txt", "CONSOLE.txt"),
        ("COM10", "COM10"),
        ("conx", "conx"),
        ("Ünïcödé 名前 🎉.txt", "Ünïcödé 名前 🎉.txt"),
    ];
    for (hostile, safe) in cases {
        assert_eq!(clean_name(hostile), safe, "{hostile:?}");
    }
}

#[test]
fn every_clean_name_is_one_plain_name() {
    let tricky = ["..", ".", "a/..", "..\\..", " ..", ".. ", "C:", "\\\\server\\share", "~", "/", "\0"];
    for name in tricky {
        let clean = clean_name(name);
        let mut parts = std::path::Path::new(&clean).components();
        assert!(matches!(parts.next(), Some(std::path::Component::Normal(_))), "{name:?} → {clean:?}");
        assert!(parts.next().is_none(), "{name:?} → {clean:?}");
    }
}

#[test]
fn long_names_are_cut_on_a_character_keeping_the_extension() {
    let long = format!("{}.pdf", "a".repeat(300));
    let clean = clean_name(&long);
    assert_eq!(clean.len(), MAX_SAVED_NAME);
    assert!(clean.ends_with("a.pdf"));

    let wide = "é".repeat(200);
    let clean = clean_name(&wide);
    assert!(clean.len() <= MAX_SAVED_NAME && clean.chars().all(|c| c == 'é'));

    let odd = format!("{}.{}", "b".repeat(250), "x".repeat(40));
    assert!(clean_name(&odd).len() <= MAX_SAVED_NAME);
    // A cut that would end on a dot or space loses it.
    let dotted = format!("{}. {}", "c".repeat(MAX_SAVED_NAME - 2), "d".repeat(20));
    assert!(!clean_name(&dotted).ends_with(['.', ' ']));
}

#[test]
fn taken_names_get_a_number() {
    assert_eq!(numbered("photo.jpg", 0, true), "photo.jpg");
    assert_eq!(numbered("photo.jpg", 1, true), "photo (1).jpg");
    assert_eq!(numbered("archive.tar.gz", 2, true), "archive.tar (2).gz");
    assert_eq!(numbered(".bashrc", 3, true), ".bashrc (3)");
    assert_eq!(numbered("README", 1, true), "README (1)");
    assert_eq!(numbered("My.Folder", 1, false), "My.Folder (1)");
    let longest = clean_name(&"z".repeat(400));
    assert!(numbered(&longest, 99_999, true).len() <= 255);
}

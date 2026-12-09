//! Code ↔ design: `creativity-cli code` writes the interface as declarative
//! Luau; `--apply` takes the edited file back into the document.

use std::process::Command;

#[test]
fn code_goes_both_ways_and_errors_change_nothing() {
    let dir = std::env::temp_dir().join(format!("crt-code-{}", uuid::Uuid::new_v4()));
    let cli = env!("CARGO_BIN_EXE_creativity-cli");
    let run = |args: &[&str]| Command::new(cli).args(args).arg(&dir).output().unwrap();
    assert!(run(&["new"]).status.success());

    let out = run(&["code"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let file = dir.join("code").join("ui.luau");
    let src = std::fs::read_to_string(&file).unwrap();
    assert!(src.contains("return UI.ScreenGui("), "{src}");

    // A new button written by hand, with a comment.
    let edited = src
        .replacen("Name = ", "-- mi botón\n\t\tName = ", 1)
        .replacen("}, {\n", "}, {\n\tUI.TextButton({ Name = \"Jugar\", Size = UDim2.fromOffset(220, 56) }),\n", 1);
    std::fs::write(&file, &edited).unwrap();
    let out = run(&["code", "--apply"]);
    assert!(out.status.success(), "{}\n{edited}", String::from_utf8_lossy(&out.stderr));
    let doc = creativity_document::Project::open(&dir).unwrap().first_document().unwrap();
    let b = doc.find_by_name("Jugar").unwrap();
    assert_eq!(b.class, "TextButton");
    let back = std::fs::read_to_string(&file).unwrap();
    assert!(back.contains(&format!("id = \"{}\"", b.id)) && back.contains("-- mi botón"), "{back}");

    // An error names the line and leaves the document alone.
    std::fs::write(&file, back.replace("fromOffset(220, 56)", "fromOffset(220,")).unwrap();
    let out = run(&["code", "--apply"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("ui.luau:"), "{}", String::from_utf8_lossy(&out.stderr));
    let again = creativity_document::Project::open(&dir).unwrap().first_document().unwrap();
    assert_eq!(again.revision, doc.revision);
    std::fs::remove_dir_all(&dir).ok();
}

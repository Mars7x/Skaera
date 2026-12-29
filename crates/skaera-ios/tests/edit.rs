// The keyboard's offsets can be checked without UIKit.
#[path = "../src/edit.rs"]
mod edit;

#[test]
fn expected_text_keeps_the_caret_in_utf16_units() {
    let mut text = String::from("abc");
    assert_eq!(edit::replace(&mut text, 1..2, "🌱"), 3..3);
    assert_eq!(text, "a🌱c");
    assert_eq!(edit::replace(&mut text, 1..3, "木"), 2..2);
    assert_eq!(text, "a木c");
    assert_eq!(edit::replace(&mut text, 1..usize::MAX, ""), 1..1);
    assert_eq!(edit::replace(&mut text, 8..12, "b"), 2..2);
    assert_eq!(text, "ab");
}

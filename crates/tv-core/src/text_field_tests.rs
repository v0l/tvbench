use super::text_field::{Edit, TextField};

fn field(s: &str) -> TextField {
    let mut f = TextField::new(64);
    f.apply(Edit::Insert(s.into()));
    f
}

fn ins(f: &mut TextField, s: &str) {
    f.apply(Edit::Insert(s.into()));
}

#[test]
fn insert_appends_at_the_caret() {
    let mut f = field("ac");
    f.apply(Edit::Left {
        word: false,
        extend: false,
    });
    ins(&mut f, "b");
    assert_eq!(f.text(), "abc");
    assert_eq!(f.caret(), 2);
}

#[test]
fn backspace_and_delete_remove_one_character() {
    let mut f = field("abc");
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "ab");
    f.apply(Edit::Home { extend: false });
    f.apply(Edit::Delete { word: false });
    assert_eq!(f.text(), "b");
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "b");
}

#[test]
fn selection_is_replaced_by_typing_and_removed_by_backspace() {
    let mut f = field("hello world");
    f.apply(Edit::SelectAll);
    assert_eq!(f.selected_text(), Some("hello world".to_string()));
    ins(&mut f, "x");
    assert_eq!(f.text(), "x");
    let mut f = field("hello world");
    f.apply(Edit::Left {
        word: true,
        extend: true,
    });
    assert_eq!(f.selected_text(), Some("world".to_string()));
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "hello ");
}

#[test]
fn shift_arrows_grow_and_shrink_the_selection() {
    let mut f = field("abcd");
    f.apply(Edit::Left {
        word: false,
        extend: true,
    });
    f.apply(Edit::Left {
        word: false,
        extend: true,
    });
    assert_eq!(f.selected_text(), Some("cd".to_string()));
    f.apply(Edit::Right {
        word: false,
        extend: true,
    });
    assert_eq!(f.selected_text(), Some("d".to_string()));
    f.apply(Edit::Left {
        word: false,
        extend: false,
    });
    assert_eq!(f.selection(), None);
    assert_eq!(f.caret(), 3);
}

#[test]
fn plain_arrows_collapse_a_selection_to_its_edge() {
    let mut f = field("abcd");
    f.apply(Edit::SelectAll);
    f.apply(Edit::Left {
        word: false,
        extend: false,
    });
    assert_eq!(f.caret(), 0);
    f.apply(Edit::SelectAll);
    f.apply(Edit::Right {
        word: false,
        extend: false,
    });
    assert_eq!(f.caret(), 4);
}

#[test]
fn word_jumps_skip_spaces_and_punctuation() {
    let mut f = field("one two, three");
    f.apply(Edit::Left {
        word: true,
        extend: false,
    });
    assert_eq!(f.caret(), 9);
    f.apply(Edit::Left {
        word: true,
        extend: false,
    });
    assert_eq!(f.caret(), 4);
    f.apply(Edit::Left {
        word: true,
        extend: false,
    });
    assert_eq!(f.caret(), 0);
    f.apply(Edit::Right {
        word: true,
        extend: false,
    });
    assert_eq!(f.caret(), 3);
    f.apply(Edit::Right {
        word: true,
        extend: false,
    });
    assert_eq!(f.caret(), 7);
}

#[test]
fn ctrl_backspace_deletes_the_previous_word() {
    let mut f = field("one two");
    f.apply(Edit::Backspace { word: true });
    assert_eq!(f.text(), "one ");
    f.apply(Edit::Home { extend: false });
    f.apply(Edit::Delete { word: true });
    assert_eq!(f.text(), " ");
}

#[test]
fn home_and_end_move_the_caret() {
    let mut f = field("abc");
    f.apply(Edit::Home { extend: false });
    assert_eq!(f.caret(), 0);
    f.apply(Edit::End { extend: true });
    assert_eq!(f.selected_text(), Some("abc".to_string()));
}

#[test]
fn copy_cut_and_paste_use_the_selection() {
    let mut f = field("hello world");
    f.apply(Edit::Left {
        word: true,
        extend: true,
    });
    assert_eq!(f.copy_text(), Some("world".to_string()));
    assert_eq!(f.text(), "hello world");
    assert_eq!(f.cut_text(), Some("world".to_string()));
    assert_eq!(f.text(), "hello ");
    f.apply(Edit::Paste("moon".into()));
    assert_eq!(f.text(), "hello moon");
    assert_eq!(f.copy_text(), None);
}

#[test]
fn paste_drops_line_breaks_and_control_characters() {
    let mut f = TextField::new(64);
    f.apply(Edit::Paste("a\r\nb\tc\u{7}d".into()));
    assert_eq!(f.text(), "abcd");
}

#[test]
fn the_length_cap_counts_characters_not_bytes() {
    let mut f = TextField::new(3);
    ins(&mut f, "千と千尋");
    assert_eq!(f.text(), "千と千");
}

#[test]
fn cjk_text_is_edited_by_character() {
    let mut f = field("千と千尋");
    assert_eq!(f.caret(), "千と千尋".len());
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "千と千");
    f.apply(Edit::Left {
        word: false,
        extend: false,
    });
    ins(&mut f, "の");
    assert_eq!(f.text(), "千との千");
}

#[test]
fn an_emoji_with_modifiers_is_one_character() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let mut f = field(&format!("a{family}b"));
    f.apply(Edit::Left {
        word: false,
        extend: false,
    });
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "ab");
    let mut f = field("e\u{301}");
    f.apply(Edit::Backspace { word: false });
    assert_eq!(f.text(), "");
}

#[test]
fn ime_preedit_is_shown_but_not_committed() {
    let mut f = field("ab");
    f.apply(Edit::Preedit {
        text: "にほん".into(),
        cursor: Some((0, 9)),
    });
    assert_eq!(f.text(), "ab");
    assert!(f.composing());
    let d = f.display();
    assert_eq!(d.text, "abにほん");
    assert_eq!(d.preedit, Some((2, 11)));
    f.apply(Edit::Insert("日本".into()));
    assert!(!f.composing());
    assert_eq!(f.text(), "ab日本");
}

#[test]
fn an_empty_preedit_clears_the_composition() {
    let mut f = field("ab");
    f.apply(Edit::Preedit {
        text: "x".into(),
        cursor: None,
    });
    f.apply(Edit::Preedit {
        text: String::new(),
        cursor: None,
    });
    assert!(!f.composing());
    assert_eq!(f.display().text, "ab");
}

#[test]
fn ime_commit_replaces_the_selection() {
    let mut f = field("hello");
    f.apply(Edit::SelectAll);
    f.apply(Edit::Preedit {
        text: "你好".into(),
        cursor: None,
    });
    f.apply(Edit::Insert("你好".into()));
    assert_eq!(f.text(), "你好");
}

#[test]
fn secret_fields_mask_one_dot_per_character_until_revealed() {
    let mut f = TextField::new(64).secret();
    ins(&mut f, "pa\u{1F600}s");
    assert_eq!(f.display().text, "\u{2022}\u{2022}\u{2022}\u{2022}");
    assert_eq!(f.display().caret, 4 * 3);
    f.reveal = true;
    assert_eq!(f.display().text, "pa\u{1F600}s");
}

#[test]
fn the_caret_can_be_placed_by_index_and_extended() {
    let mut f = field("abcdef");
    f.apply(Edit::Caret {
        index: 2,
        extend: false,
    });
    assert_eq!(f.caret(), 2);
    f.apply(Edit::Caret {
        index: 5,
        extend: true,
    });
    assert_eq!(f.selected_text(), Some("cde".to_string()));
    f.apply(Edit::Caret {
        index: 99,
        extend: false,
    });
    assert_eq!(f.caret(), 6);
}

#[test]
fn a_caret_index_inside_a_character_snaps_to_its_edge() {
    let mut f = field("千と");
    f.apply(Edit::Caret {
        index: 1,
        extend: false,
    });
    assert_eq!(f.caret(), 0);
}

#[test]
fn display_offsets_map_back_to_text_offsets_when_masked() {
    let mut f = TextField::new(64).secret();
    ins(&mut f, "a😀b");
    assert_eq!(f.index_from_display(3), 1);
    assert_eq!(f.index_from_display(6), 5);
    assert_eq!(f.index_from_display(99), 6);
    f.reveal = true;
    assert_eq!(f.index_from_display(1), 1);
}

#[test]
fn double_click_selects_a_word() {
    let mut f = field("one two three");
    f.apply(Edit::Caret {
        index: 5,
        extend: false,
    });
    f.apply(Edit::SelectWord);
    assert_eq!(f.selected_text(), Some("two".to_string()));
}

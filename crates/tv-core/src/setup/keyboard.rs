use crate::focus::{Action, FocusGrid, Key, RowSpec};
use crate::text_field::{Edit, TextField};

pub const ROWS: [&str; 5] = [
    "1234567890",
    "qwertyuiop",
    "asdfghjkl-",
    "zxcvbnm._@",
    "!#$%&*+/:?",
];
pub const COLS: usize = 10;
pub const ACTION_ROW: usize = ROWS.len();
pub const ACTION_CELLS: [Cell; 5] = [
    Cell::Shift,
    Cell::Toggle,
    Cell::Space,
    Cell::Delete,
    Cell::Done,
];
pub const MAX_LEN: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Char(char),
    Shift,
    Toggle,
    Space,
    Delete,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Done,
    Back,
}

#[derive(Clone, Debug)]
pub struct Keyboard {
    pub field: TextField,
    pub shift: bool,
    pub done_label: &'static str,
    grid: FocusGrid,
}

impl Keyboard {
    pub fn new(secret: bool, done_label: &'static str) -> Keyboard {
        let mut specs: Vec<RowSpec> = (0..ROWS.len()).map(|_| RowSpec::strip(COLS)).collect();
        specs.push(RowSpec::strip(ACTION_CELLS.len()));
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(1, 0);
        Keyboard {
            field: if secret {
                TextField::new(MAX_LEN).secret()
            } else {
                TextField::new(MAX_LEN)
            },
            shift: false,
            done_label,
            grid,
        }
    }

    pub fn with_text(mut self, text: &str) -> Keyboard {
        self.field.set_text(text);
        self
    }

    pub fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    pub fn focus(&self) -> (usize, usize) {
        let f = self.grid.focus();
        (f.row, f.col)
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<Cell> {
        if row == ACTION_ROW {
            return ACTION_CELLS.get(col).copied();
        }
        let c = ROWS.get(row)?.chars().nth(col)?;
        Some(Cell::Char(if self.shift {
            c.to_ascii_uppercase()
        } else {
            c
        }))
    }

    pub fn label(&self, cell: Cell) -> String {
        match cell {
            Cell::Char(c) => c.to_string(),
            Cell::Shift => "Shift".into(),
            Cell::Space => "Space".into(),
            Cell::Delete => "Delete".into(),
            Cell::Toggle if self.field.is_secret() => {
                if self.field.reveal { "Hide" } else { "Show" }.into()
            }
            Cell::Toggle => "Clear".into(),
            Cell::Done => self.done_label.into(),
        }
    }

    pub fn text(&self) -> &str {
        self.field.text()
    }

    pub fn shown(&self) -> String {
        self.field.display().text
    }

    pub fn focus_cell(&mut self, row: usize, col: usize) -> bool {
        self.grid.focus_at(row, col)
    }

    pub fn navigate(&mut self, n: crate::focus::Nav) -> bool {
        self.grid.navigate(n)
    }

    pub fn press(&mut self, key: Key) -> Outcome {
        match self.grid.press(key) {
            Action::Back => Outcome::Back,
            Action::Select => {
                let (r, c) = self.focus();
                match self.cell(r, c) {
                    Some(Cell::Done) => Outcome::Done,
                    Some(cell) => {
                        self.apply(cell);
                        Outcome::None
                    }
                    None => Outcome::None,
                }
            }
            _ => Outcome::None,
        }
    }

    fn apply(&mut self, cell: Cell) {
        match cell {
            Cell::Char(c) => {
                self.push(c);
                self.shift = false;
            }
            Cell::Shift => self.shift = !self.shift,
            Cell::Space => self.push(' '),
            Cell::Delete => self.backspace(),
            Cell::Toggle if self.field.is_secret() => self.field.reveal = !self.field.reveal,
            Cell::Toggle => self.field.clear(),
            Cell::Done => {}
        }
    }

    fn push(&mut self, c: char) {
        self.field.apply(Edit::Insert(c.to_string()));
    }

    pub fn type_char(&mut self, c: char) {
        self.push(c);
    }

    pub fn edit(&mut self, e: Edit) {
        self.field.apply(e);
    }

    pub fn backspace(&mut self) {
        self.field.apply(Edit::Backspace { word: false });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select_at(k: &mut Keyboard, row: usize, col: usize) -> Outcome {
        k.grid.set_focus(row, col);
        k.press(Key::Select)
    }

    #[test]
    fn letters_digits_and_symbols_are_typed_with_select() {
        let mut k = Keyboard::new(false, "Next");
        select_at(&mut k, 1, 0);
        select_at(&mut k, 0, 3);
        select_at(&mut k, 4, 0);
        assert_eq!(k.text(), "q4!");
    }

    #[test]
    fn shift_applies_to_one_letter_then_resets() {
        let mut k = Keyboard::new(false, "Next");
        select_at(&mut k, ACTION_ROW, 0);
        assert!(k.shift);
        select_at(&mut k, 1, 0);
        select_at(&mut k, 1, 0);
        assert_eq!(k.text(), "Qq");
        assert!(!k.shift);
    }

    #[test]
    fn secret_text_is_masked_until_shown() {
        let mut k = Keyboard::new(true, "Join").with_text("abc");
        assert_eq!(k.shown(), "\u{2022}\u{2022}\u{2022}");
        select_at(&mut k, ACTION_ROW, 1);
        assert_eq!(k.shown(), "abc");
        assert_eq!(k.label(Cell::Toggle), "Hide");
    }

    #[test]
    fn plain_fields_clear_instead_of_reveal() {
        let mut k = Keyboard::new(false, "Next").with_text("abc");
        assert_eq!(k.label(Cell::Toggle), "Clear");
        select_at(&mut k, ACTION_ROW, 1);
        assert!(k.text().is_empty());
    }

    #[test]
    fn delete_removes_and_done_and_back_are_reported() {
        let mut k = Keyboard::new(false, "Next").with_text("ab");
        select_at(&mut k, ACTION_ROW, 3);
        assert_eq!(k.text(), "a");
        assert_eq!(select_at(&mut k, ACTION_ROW, 4), Outcome::Done);
        assert_eq!(k.press(Key::Back), Outcome::Back);
    }

    #[test]
    fn typed_characters_keep_unicode_drop_controls_and_are_capped() {
        let mut k = Keyboard::new(false, "Next");
        k.type_char('a');
        k.type_char('\n');
        k.type_char('\u{e9}');
        k.type_char(' ');
        assert_eq!(k.text(), "a\u{e9} ");
        for _ in 0..200 {
            k.type_char('x');
        }
        assert_eq!(k.text().chars().count(), MAX_LEN);
    }

    #[test]
    fn arrows_move_between_rows_and_the_action_row() {
        let mut k = Keyboard::new(false, "Next");
        assert_eq!(k.focus(), (1, 0));
        k.press(Key::Right);
        k.press(Key::Down);
        assert_eq!(k.focus(), (2, 0));
        for _ in 0..4 {
            k.press(Key::Down);
        }
        assert_eq!(k.focus().0, ACTION_ROW);
        assert_eq!(k.press(Key::Down), Outcome::None);
    }
}

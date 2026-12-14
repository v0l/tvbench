pub use glass_bench_core::keyboard::{Cell, KeyLayout, Keyboard, MAX_LEN, Outcome};

pub fn qwerty() -> KeyLayout {
    KeyLayout::qwerty()
}

pub fn action_row() -> usize {
    qwerty().action_row()
}

pub fn cols() -> usize {
    qwerty().cols()
}

pub fn letter_rows() -> usize {
    qwerty().row_count()
}

pub fn action_cells() -> Vec<Cell> {
    qwerty().actions.iter().map(|a| a.0).collect()
}

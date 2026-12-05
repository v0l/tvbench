use unicode_segmentation::UnicodeSegmentation;

const MASK: char = '\u{2022}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Insert(String),
    Paste(String),
    Backspace {
        word: bool,
    },
    Delete {
        word: bool,
    },
    Left {
        word: bool,
        extend: bool,
    },
    Right {
        word: bool,
        extend: bool,
    },
    Home {
        extend: bool,
    },
    End {
        extend: bool,
    },
    SelectAll,
    SelectWord,
    Caret {
        index: usize,
        extend: bool,
    },
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    pub text: String,
    pub caret: usize,
    pub selection: Option<(usize, usize)>,
    pub preedit: Option<(usize, usize)>,
}

impl Display {
    pub fn boundaries(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.text.grapheme_indices(true).map(|(i, _)| i).collect();
        v.push(self.text.len());
        v
    }
}

#[derive(Clone, Debug)]
pub struct TextField {
    text: String,
    caret: usize,
    anchor: usize,
    preedit: Option<(String, Option<(usize, usize)>)>,
    max: usize,
    secret: bool,
    pub reveal: bool,
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

impl TextField {
    pub fn new(max: usize) -> TextField {
        TextField {
            text: String::new(),
            caret: 0,
            anchor: 0,
            preedit: None,
            max,
            secret: false,
            reveal: false,
        }
    }

    pub fn secret(mut self) -> TextField {
        self.secret = true;
        self
    }

    pub fn with_text(mut self, text: &str) -> TextField {
        self.set_text(text);
        self
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    pub fn masked(&self) -> bool {
        self.secret && !self.reveal
    }

    pub fn set_text(&mut self, text: &str) {
        self.text = clean(text).chars().take(self.max).collect();
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.preedit = None;
    }

    pub fn clear(&mut self) {
        self.set_text("");
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.caret != self.anchor)
            .then(|| (self.caret.min(self.anchor), self.caret.max(self.anchor)))
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection().map(|(a, b)| self.text[a..b].to_string())
    }

    pub fn copy_text(&self) -> Option<String> {
        if self.masked() {
            return None;
        }
        self.selected_text()
    }

    pub fn cut_text(&mut self) -> Option<String> {
        let t = self.copy_text()?;
        self.delete_selection();
        Some(t)
    }

    pub fn composing(&self) -> bool {
        self.preedit.is_some()
    }

    fn delete_selection(&mut self) -> bool {
        match self.selection() {
            Some((a, b)) => {
                self.text.replace_range(a..b, "");
                self.caret = a;
                self.anchor = a;
                true
            }
            None => false,
        }
    }

    fn prev_boundary(&self, from: usize) -> usize {
        self.text[..from]
            .grapheme_indices(true)
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_boundary(&self, from: usize) -> usize {
        self.text[from..]
            .graphemes(true)
            .next()
            .map(|g| from + g.len())
            .unwrap_or(from)
    }

    fn word_before(&self, from: usize) -> usize {
        let mut at = from;
        let segs: Vec<(usize, &str)> = self.text[..from].split_word_bound_indices().collect();
        for (i, s) in segs.iter().rev() {
            at = *i;
            if s.chars().any(|c| c.is_alphanumeric()) {
                return at;
            }
        }
        at
    }

    fn word_after(&self, from: usize) -> usize {
        for (i, s) in self.text[from..].split_word_bound_indices() {
            if s.chars().any(|c| c.is_alphanumeric()) {
                return from + i + s.len();
            }
        }
        self.text.len()
    }

    fn snap(&self, index: usize) -> usize {
        if index >= self.text.len() {
            return self.text.len();
        }
        self.text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .take_while(|i| *i <= index)
            .last()
            .unwrap_or(0)
    }

    pub fn index_from_display(&self, shown: usize) -> usize {
        if !self.masked() {
            return self.snap(shown);
        }
        let k = shown / MASK.len_utf8();
        self.text
            .grapheme_indices(true)
            .nth(k)
            .map(|(i, _)| i)
            .unwrap_or(self.text.len())
    }

    fn move_to(&mut self, to: usize, extend: bool) {
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
    }

    fn insert(&mut self, s: &str) {
        let s = clean(s);
        self.preedit = None;
        self.delete_selection();
        let room = self.max.saturating_sub(self.text.chars().count());
        let s: String = s.chars().take(room).collect();
        self.text.insert_str(self.caret, &s);
        self.caret += s.len();
        self.anchor = self.caret;
    }

    pub fn apply(&mut self, e: Edit) {
        match e {
            Edit::Insert(s) | Edit::Paste(s) => self.insert(&s),
            Edit::Backspace { word } => {
                if self.delete_selection() {
                    return;
                }
                let from = if word {
                    self.word_before(self.caret)
                } else {
                    self.prev_boundary(self.caret)
                };
                self.text.replace_range(from..self.caret, "");
                self.move_to(from, false);
            }
            Edit::Delete { word } => {
                if self.delete_selection() {
                    return;
                }
                let to = if word {
                    self.word_after(self.caret)
                } else {
                    self.next_boundary(self.caret)
                };
                self.text.replace_range(self.caret..to, "");
            }
            Edit::Left { word, extend } => {
                if !extend && let Some((a, _)) = self.selection() {
                    self.move_to(a, false);
                    return;
                }
                let to = if word {
                    self.word_before(self.caret)
                } else {
                    self.prev_boundary(self.caret)
                };
                self.move_to(to, extend);
            }
            Edit::Right { word, extend } => {
                if !extend && let Some((_, b)) = self.selection() {
                    self.move_to(b, false);
                    return;
                }
                let to = if word {
                    self.word_after(self.caret)
                } else {
                    self.next_boundary(self.caret)
                };
                self.move_to(to, extend);
            }
            Edit::Home { extend } => self.move_to(0, extend),
            Edit::End { extend } => self.move_to(self.text.len(), extend),
            Edit::SelectAll => {
                self.anchor = 0;
                self.caret = self.text.len();
            }
            Edit::SelectWord => {
                let at = self.caret;
                for (i, s) in self.text.split_word_bound_indices() {
                    if at >= i && at <= i + s.len() && s.chars().any(|c| c.is_alphanumeric()) {
                        self.anchor = i;
                        self.caret = i + s.len();
                        return;
                    }
                }
            }
            Edit::Caret { index, extend } => {
                let to = self.snap(index);
                self.move_to(to, extend);
            }
            Edit::Preedit { text, cursor } => {
                self.preedit = if text.is_empty() {
                    None
                } else {
                    Some((text, cursor))
                };
            }
        }
    }

    pub fn display(&self) -> Display {
        let start = self.selection().map(|s| s.0).unwrap_or(self.caret);
        let (mut text, mut caret, mut selection, mut preedit) = match &self.preedit {
            Some((p, cursor)) => {
                let end = self.selection().map(|s| s.1).unwrap_or(self.caret);
                let mut t = String::with_capacity(self.text.len() + p.len());
                t.push_str(&self.text[..start]);
                t.push_str(p);
                t.push_str(&self.text[end..]);
                let c = start + cursor.map(|c| c.1.min(p.len())).unwrap_or(p.len());
                (t, c, None, Some((start, start + p.len())))
            }
            None => (self.text.clone(), self.caret, self.selection(), None),
        };
        if self.masked() {
            let count = |s: &str, to: usize| s[..to].graphemes(true).count() * MASK.len_utf8();
            let (c, sel, pre) = (caret, selection, preedit);
            caret = count(&text, c);
            selection = sel.map(|(a, b)| (count(&text, a), count(&text, b)));
            preedit = pre.map(|(a, b)| (count(&text, a), count(&text, b)));
            text = MASK.to_string().repeat(text.graphemes(true).count());
        }
        Display {
            text,
            caret,
            selection,
            preedit,
        }
    }
}

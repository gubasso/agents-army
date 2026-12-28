//! Rows for a person in a terminal, or for a program that reads lines.

use std::env;
use std::fmt::Write as _;
use std::io::{self, IsTerminal as _};

use crate::domain::text::visible;

#[derive(Clone, Copy, Debug)]
pub enum Color {
    Red,
    Green,
    Yellow,
    Blue,
    Gray,
}

impl Color {
    const fn code(self) -> u8 {
        match self {
            Self::Red => 31,
            Self::Green => 32,
            Self::Yellow => 33,
            Self::Blue => 34,
            Self::Gray => 90,
        }
    }
}

/// One value, with no control character in it.
#[derive(Debug)]
pub struct Cell {
    text: String,
    color: Option<Color>,
}

impl Cell {
    pub fn plain(text: &str) -> Self {
        Self {
            text: visible(text),
            color: None,
        }
    }

    pub fn colored(text: &str, color: Color) -> Self {
        Self {
            color: Some(color),
            ..Self::plain(text)
        }
    }
}

/// Whether stdout is a terminal.
pub fn is_for_a_person() -> bool {
    io::stdout().is_terminal()
}

/// The rows for stdout: columns with color in a terminal, and else one tab
/// between two values.
pub fn table(rows: &[Vec<Cell>]) -> String {
    if !is_for_a_person() {
        return lines(rows);
    }
    let no_color = env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    columns(rows, !no_color)
}

fn lines(rows: &[Vec<Cell>]) -> String {
    let line = |row: &Vec<Cell>| {
        let texts: Vec<&str> = row.iter().map(|cell| cell.text.as_str()).collect();
        texts.join("\t") + "\n"
    };
    rows.iter().map(line).collect()
}

fn columns(rows: &[Vec<Cell>], with_color: bool) -> String {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = |column: usize| {
        let cells = rows.iter().filter_map(|row| row.get(column));
        cells
            .map(|cell| cell.text.chars().count())
            .max()
            .unwrap_or(0)
    };
    let widths: Vec<usize> = (0..count).map(width).collect();
    let mut text = String::new();
    for row in rows {
        for (number, cell) in row.iter().enumerate() {
            match cell.color.filter(|_| with_color) {
                Some(color) => {
                    let _ = write!(text, "\u{1b}[{}m{}\u{1b}[0m", color.code(), cell.text);
                }
                None => text += &cell.text,
            }
            if number + 1 < row.len() {
                let own = cell.text.chars().count();
                text += &" ".repeat(widths[number] - own + 2);
            }
        }
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_has_columns_or_tabs() {
        let row = |one: &str, two: &str| vec![Cell::colored(one, Color::Red), Cell::plain(two)];
        let rows = [row("a", "x\u{1b}"), row("abc", "y")];
        assert_eq!(columns(&rows, false), "a    x\\u001b\nabc  y\n");
        let colored = columns(&rows, true);
        assert!(
            colored.starts_with("\u{1b}[31ma\u{1b}[0m    x"),
            "{colored}"
        );
        assert_eq!(lines(&rows), "a\tx\\u001b\nabc\ty\n");
    }
}

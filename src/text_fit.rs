// SPDX-License-Identifier: MIT
//! Fitting text into a fixed number of lines, for UI that can't grow to fit it (the overlay).
//!
//! A character budget alone overflows: word wrap leaves gaps at line ends, so 2 lines of
//! 16 characters can't always hold 32 characters. This wraps first, then cuts:
//!
//! ```text
//!   "Call Marta Kowalczyk - Quarterly taxes", 16 per line, 2 lines:
//!   Call Marta
//!   Kowalczyk -…
//! ```

/// Narrower lines than this can't show a word and an ellipsis.
const MIN_LINE_CHARS: usize = 4;
const ELLIPSIS: char = '…';

/// The text word-wrapped to `per_line` characters, cut to `lines` lines with "…" if it
/// didn't fit. Lines are joined with '\n', so the UI breaks exactly where this did.
pub fn elide_to_lines(s: &str, per_line: usize, lines: usize) -> String {
    let per_line = per_line.max(MIN_LINE_CHARS);
    let mut wrapped = wrap(s, per_line);
    if wrapped.len() <= lines.max(1) {
        return wrapped.join("\n");
    }

    wrapped.truncate(lines.max(1));
    if let Some(last) = wrapped.last_mut() {
        // Room for the ellipsis on the last line.
        while last.chars().count() + 1 > per_line {
            last.pop();
        }
        *last = format!("{}{ELLIPSIS}", last.trim_end());
    }
    wrapped.join("\n")
}

/// Greedy word wrap. A word longer than a whole line is broken across lines.
fn wrap(s: &str, per_line: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();

    for word in s.split_whitespace() {
        let len = word.chars().count();
        let used = line.chars().count();

        // Fits beside what's there: "Call" + " Marta".
        if used > 0 && used + 1 + len <= per_line {
            line.push(' ');
            line.push_str(word);
            continue;
        }
        if used > 0 {
            out.push(std::mem::take(&mut line));
        }

        // Starts a line, in pieces if it's wider than one.
        let mut rest: Vec<char> = word.chars().collect();
        while rest.len() > per_line {
            out.push(rest.drain(..per_line).collect());
        }
        line = rest.into_iter().collect();
    }

    if !line.is_empty() {
        out.push(line);
    }
    out
}

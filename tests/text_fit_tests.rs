// SPDX-License-Identifier: MIT
//! Overlay titles: word wrap must never need more lines than the row has room for.

use remindme::text_fit::elide_to_lines;

/// Shaped like the title that overflowed: a long second word forces an early wrap.
const TITLE: &str = "Call Marta Kowalczyk - Quarterly taxes form for the accountant";
const PER_LINE: usize = 16;

fn assert_fits(out: &str, lines: usize) {
    assert!(
        out.lines().count() <= lines,
        "{out:?} needs more than {lines} lines"
    );
    for line in out.lines() {
        assert!(
            line.chars().count() <= PER_LINE,
            "{line:?} is wider than {PER_LINE}"
        );
    }
}

#[test]
fn a_wrapping_title_is_cut_to_its_lines() {
    // Word wrap gives "Call Marta" / "Kowalczyk -" / ...: a character budget of
    // 2 x 16 still spills onto a third line.
    let out = elide_to_lines(TITLE, PER_LINE, 2);
    assert_fits(&out, 2);
    assert!(out.ends_with('…'), "{out:?}");
    assert!(out.starts_with("Call Marta"));
}

#[test]
fn one_line_rows_get_one_line() {
    let out = elide_to_lines(TITLE, PER_LINE, 1);
    assert_fits(&out, 1);
    assert_eq!(out, "Call Marta…");
}

#[test]
fn a_title_that_fits_is_unchanged() {
    assert_eq!(elide_to_lines("Drink water", PER_LINE, 2), "Drink water");
    assert_eq!(
        elide_to_lines("  Drink   water ", PER_LINE, 1),
        "Drink water"
    );
}

#[test]
fn a_word_longer_than_a_line_is_broken() {
    let out = elide_to_lines("Pneumonoultramicroscopic checkup", PER_LINE, 2);
    assert_fits(&out, 2);
    assert!(out.starts_with("Pneumonoultramic"));
}

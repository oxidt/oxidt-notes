//! Three-way merge of a long text (a page's or a row's body): when two people edit one body
//! at once, their changes to different lines both stay, and only changes to the same lines
//! need a person to choose (`conflict::of_text`). Titles and single values are never merged:
//! they are short, and a merge of two titles is neither person's title.
//!
//! The merge is line-based, which suits Markdown: a paragraph, a list item or a heading is a
//! line. Line ends are read as `\n` (a `\r\n` counts as `\n`, as `tree::body` stores it), and
//! the result always uses `\n`.
//!
//! Two changes conflict when they touch the same lines, and also when they touch lines right
//! next to each other (one changes line 2, the other line 3), as in Git: with nothing
//! unchanged between them there is no way to tell that one did not mean to rewrite the other's
//! line, and in Markdown neighbouring lines are often one paragraph or one table. Whether the
//! text ends with a line break is not a line of its own: the side that changed it wins.

/// What merging two edits of one text came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merged {
    /// Both edits fit together: the text with both.
    Clean(String),
    /// Both changed the same lines (or neighbouring ones): a person chooses.
    Conflict,
}

/// Merges `mine` (what the writer sends) and `theirs` (what is stored now), both edited from
/// `base` (what the writer started from).
#[must_use]
pub fn merge(base: &str, theirs: &str, mine: &str) -> Merged {
    let (base, theirs, mine) = (lf(base), lf(theirs), lf(mine));
    if mine == base || mine == theirs {
        return Merged::Clean(theirs);
    }
    if theirs == base {
        return Merged::Clean(mine);
    }
    // The final line break is merged apart, so adding or removing it does not touch the last
    // line's text: each text is merged with one.
    let ends = |text: &str| text.ends_with('\n');
    let ended = if ends(&mine) == ends(&base) {
        ends(&theirs)
    } else {
        ends(&mine)
    };
    let closed = |text: String| if ends(&text) { text } else { text + "\n" };
    match diffy::merge(&closed(base), &closed(theirs), &closed(mine)) {
        Ok(mut text) => {
            if !ended {
                text.pop();
            }
            Merged::Clean(text)
        }
        Err(_) => Merged::Conflict,
    }
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> Merged {
        Merged::Clean(text.to_owned())
    }

    const BASE: &str = "one\ntwo\nthree\nfour\nfive\n";

    #[test]
    fn edits_of_different_lines_both_stay() {
        assert_eq!(
            merge(
                BASE,
                "ONE\ntwo\nthree\nfour\nfive\n",
                "one\ntwo\nthree\nfour\nFIVE\n"
            ),
            clean("ONE\ntwo\nthree\nfour\nFIVE\n")
        );
        // Lines added and removed on both sides, apart from each other.
        assert_eq!(
            merge(
                BASE,
                "zero\none\ntwo\nthree\nfour\nfive\n",
                "one\ntwo\nthree\nfive\nsix\n"
            ),
            clean("zero\none\ntwo\nthree\nfive\nsix\n")
        );
    }

    #[test]
    fn edits_of_one_line_conflict() {
        assert_eq!(
            merge(
                BASE,
                "one\ntwo\nTHREE\nfour\nfive\n",
                "one\ntwo\nThree!\nfour\nfive\n"
            ),
            Merged::Conflict
        );
    }

    #[test]
    fn deleting_a_line_the_other_edited_conflicts() {
        assert_eq!(
            merge(
                BASE,
                "one\ntwo\nTHREE\nfour\nfive\n",
                "one\ntwo\nfour\nfive\n"
            ),
            Merged::Conflict
        );
    }

    #[test]
    fn one_side_unchanged_gives_the_other() {
        let edited = "one\ntwo\nthree, more\nfour\nfive\n";
        assert_eq!(merge(BASE, edited, BASE), clean(edited));
        assert_eq!(merge(BASE, BASE, edited), clean(edited));
    }

    #[test]
    fn the_same_change_on_both_sides_is_made_once() {
        let edited = "one\ntwo\nTHREE\nfour\nfive\n";
        assert_eq!(merge(BASE, edited, edited), clean(edited));
        // The same line changed alike among other changes.
        assert_eq!(
            merge(
                BASE,
                "ONE\ntwo\nTHREE\nfour\nfive\n",
                "one\ntwo\nTHREE\nfour\nFIVE\n"
            ),
            clean("ONE\ntwo\nTHREE\nfour\nFIVE\n")
        );
    }

    #[test]
    fn edits_at_the_start_and_the_end() {
        assert_eq!(
            merge(
                BASE,
                "# Title\none\ntwo\nthree\nfour\nfive\n",
                "one\ntwo\nthree\nfour\nfive\nsix\n"
            ),
            clean("# Title\none\ntwo\nthree\nfour\nfive\nsix\n")
        );
    }

    #[test]
    fn neighbouring_lines_conflict() {
        assert_eq!(
            merge(
                BASE,
                "one\nTWO\nthree\nfour\nfive\n",
                "one\ntwo\nTHREE\nfour\nfive\n"
            ),
            Merged::Conflict
        );
        // One unchanged line between them is enough.
        assert_eq!(
            merge(
                BASE,
                "one\nTWO\nthree\nfour\nfive\n",
                "one\ntwo\nthree\nFOUR\nfive\n"
            ),
            clean("one\nTWO\nthree\nFOUR\nfive\n")
        );
    }

    #[test]
    fn the_final_line_break_is_not_a_change_to_the_last_line() {
        let base = "one\ntwo\nthree\nfour\nfive";
        // Mine adds the final break, theirs edits the first line.
        assert_eq!(
            merge(base, "ONE\ntwo\nthree\nfour\nfive", &format!("{base}\n")),
            clean("ONE\ntwo\nthree\nfour\nfive\n")
        );
        // Theirs adds it, mine edits the first line.
        assert_eq!(
            merge(base, &format!("{base}\n"), "ONE\ntwo\nthree\nfour\nfive"),
            clean("ONE\ntwo\nthree\nfour\nfive\n")
        );
        // Mine removes it while theirs edits the last line: the last line's edit stays.
        assert_eq!(
            merge(BASE, "one\ntwo\nthree\nfour\nFIVE\n", base),
            clean("one\ntwo\nthree\nfour\nFIVE")
        );
        // Without a final break anywhere, edits far apart merge and none is added.
        assert_eq!(
            merge(
                base,
                "ONE\ntwo\nthree\nfour\nfive",
                "one\ntwo\nthree\nfour\nFIVE"
            ),
            clean("ONE\ntwo\nthree\nfour\nFIVE")
        );
    }

    #[test]
    fn crlf_reads_as_lf() {
        assert_eq!(
            merge(
                "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n",
                "ONE\ntwo\nthree\nfour\nfive\n",
                "one\r\ntwo\r\nthree\r\nfour\r\nFIVE\r\n"
            ),
            clean("ONE\ntwo\nthree\nfour\nFIVE\n")
        );
        // A side that only changed its line ends changed nothing.
        assert_eq!(
            merge(
                BASE,
                &BASE.replace('\n', "\r\n"),
                "ONE\ntwo\nthree\nfour\nfive\n"
            ),
            clean("ONE\ntwo\nthree\nfour\nfive\n")
        );
    }

    #[test]
    fn an_empty_base() {
        assert_eq!(merge("", "theirs\n", "mine\n"), Merged::Conflict);
        assert_eq!(merge("", "", "mine\n"), clean("mine\n"));
        assert_eq!(merge("", "theirs", ""), clean("theirs"));
        assert_eq!(merge("", "same", "same"), clean("same"));
    }
}

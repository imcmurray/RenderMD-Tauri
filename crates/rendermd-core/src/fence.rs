//! Top-level fenced code block tracking (CommonMark rules), shared by the
//! markdown preprocessing passes so they leave code samples alone. Fences
//! nested in list items or blockquotes are not parsed.

/// Where a line sits relative to top-level fenced code blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FenceLine {
    Outside, // not part of a fence
    Open,    // the opening fence line
    Inside,  // content of an open fence
    Close,   // the closing fence line
}

#[derive(Debug, Default)]
pub(crate) struct FenceTracker {
    // The open fence's character and run length, if any.
    open: Option<(char, usize)>,
}

impl FenceTracker {
    /// Classify the next line and update the state. Lines must be fed in order.
    /// `line` may or may not still carry its `\n` / `\r\n` ending.
    pub(crate) fn classify(&mut self, line: &str) -> FenceLine {
        let run = fence_run(strip_line_ending(line));
        match self.open {
            Some((open_char, open_len)) => match run {
                Some((c, len, rest))
                    if c == open_char
                        && len >= open_len
                        && rest.chars().all(|c| c == ' ' || c == '\t') =>
                {
                    self.open = None;
                    FenceLine::Close
                }
                _ => FenceLine::Inside,
            },
            None => match run {
                // A backtick in a backtick fence's info string makes the line
                // inline code, not an opener.
                Some((c, len, info)) if c != '`' || !info.contains('`') => {
                    self.open = Some((c, len));
                    FenceLine::Open
                }
                _ => FenceLine::Outside,
            },
        }
    }
}

/// Drop a line's `\n` or `\r\n` ending, the same way `str::lines` does.
pub(crate) fn strip_line_ending(line: &str) -> &str {
    match line.strip_suffix('\n') {
        Some(body) => body.strip_suffix('\r').unwrap_or(body),
        None => line,
    }
}

// Split a line that starts (after at most 3 spaces) with a run of three or
// more backticks or tildes into (character, run length, rest of line).
fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let unindented = line.trim_start_matches(' ');
    if line.len() - unindented.len() > 3 {
        return None;
    }
    let c = unindented.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let rest = unindented.trim_start_matches(c);
    let len = unindented.len() - rest.len();
    (len >= 3).then_some((c, len, rest))
}

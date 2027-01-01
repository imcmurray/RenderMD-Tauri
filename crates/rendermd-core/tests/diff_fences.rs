//! Change tracking must recognise top-level code fences by the same CommonMark
//! rules as the preprocessing passes.

use percent_encoding::utf8_percent_encode;
use rendermd_core::diff::{
    block_starts_with_fence, build_code_block_diff_html, compute_changed_lines,
    inject_change_markers, split_top_level_blocks, PendingChanges, URI_COMPONENT_ENCODE,
};

const MARKER: &str = "<div class=\"rmd-changed-marker\"";
const NESTED: &str = "````\n```\na\n\nb\n```\n````\n\nafter\n";

fn assert_split(text: &str, expected: &[(usize, usize)]) {
    assert_eq!(split_top_level_blocks(text), expected, "input: {text:?}");
}

fn inject(old_text: &str, text: &str) -> String {
    let changes = PendingChanges {
        changed_lines: compute_changed_lines(old_text, text),
        old_text: old_text.to_string(),
        reload_ts: 1234,
    };
    inject_change_markers(text, &changes, false)
}

/// Exactly one marker, placed first, with the document left unbroken after it.
fn assert_single_leading_marker(old_text: &str, text: &str) {
    let out = inject(old_text, text);
    assert_eq!(out.matches(MARKER).count(), 1, "output: {out}");
    assert!(out.starts_with(MARKER), "output: {out}");
    assert!(out.contains(text), "output: {out}");
}

#[test]
fn c1_longer_outer_fence_stays_one_block() {
    assert_split(NESTED, &[(1, 7), (9, 9)]);
}

#[test]
fn c2_tilde_and_backtick_mixes() {
    assert_split("~~~\n```\n\nx\n~~~\n\nafter\n", &[(1, 5), (7, 7)]);
    assert_split("```\n~~~\n\nx\n```\n\nafter\n", &[(1, 5), (7, 7)]);
}

#[test]
fn c3_info_string_line_does_not_close_fence() {
    assert_split("```\n```rust\n\nx\n```\n\nafter\n", &[(1, 5), (7, 7)]);
}

#[test]
fn c4_indentation_when_splitting() {
    assert_split("   ```\na\n\nb\n   ```\n\nafter\n", &[(1, 5), (7, 7)]);
    assert_split(
        "    ```\na\n\nb\n    ```\n\nafter\n",
        &[(1, 2), (4, 5), (7, 7)],
    );
    assert_split("```\n    ```\n\nx\n```\n\nafter\n", &[(1, 5), (7, 7)]);
}

#[test]
fn c5_backtick_in_info_string() {
    assert_split("```a`b\nx\n\ny\n", &[(1, 2), (4, 4)]);
    assert_split("~~~a`b\nx\n\ny\n~~~\n", &[(1, 5)]);
}

#[test]
fn c6_longer_closing_run_closes() {
    assert_split("```\na\n\nb\n`````\n\nafter\n", &[(1, 5), (7, 7)]);
}

#[test]
fn c7_unclosed_fence_runs_to_last_line() {
    assert_split("para\n\n```\na\n\nb\n", &[(1, 1), (3, 6)]);
    assert_split("```\na\n\n", &[(1, 3)]);
}

#[test]
fn c8_crlf_gives_same_ranges() {
    assert_split(&NESTED.replace('\n', "\r\n"), &[(1, 7), (9, 9)]);
    assert_split(
        &"para\n\n```\na\n\nb\n".replace('\n', "\r\n"),
        &[(1, 1), (3, 6)],
    );
    assert_split(&"```\na\n\n".replace('\n', "\r\n"), &[(1, 3)]);
}

#[test]
fn c9_empty_input_has_no_blocks() {
    assert_split("", &[]);
    assert_split("\n\n", &[]);
}

#[test]
fn b2_adjacent_text_stays_with_fence() {
    assert_split(
        "before\n```\na\n\nb\n```\nbehind\n\nafter\n",
        &[(1, 7), (9, 9)],
    );
}

#[test]
fn c10_block_starts_with_fence_true() {
    for s in ["```", "~~~ rust", "   ```rust", "```\r\na", "~~~a`b"] {
        assert!(block_starts_with_fence(s), "input: {s:?}");
    }
}

#[test]
fn c10_block_starts_with_fence_false() {
    for s in ["", "    ```", "\t```", "```a`b", "para\n```", "\n```"] {
        assert!(!block_starts_with_fence(s), "input: {s:?}");
    }
}

#[test]
fn c11_identical_code_block_bodies() {
    let cases = [
        ("````\n```\na\n```\n````", "```\na\n```\n"),
        ("````\na\n```", "a\n```\n"),
        ("~~~\na\n```", "a\n```\n"),
        ("```\na\n```rust", "a\n```rust\n"),
        ("```\na\n`````", "a\n"),
        ("```\na\n```\ntext", "a\ntext\n"),
        ("    ```\na\n    ```", "    ```\na\n    ```\n"),
        ("```\r\na\r\n```\r\n", "a\n"),
        ("```", ""),
    ];
    for (s, body) in cases {
        assert_eq!(
            build_code_block_diff_html(s, s),
            format!("<pre><code>{body}</code></pre>"),
            "input: {s:?}"
        );
    }
}

#[test]
fn b5_every_fence_of_a_block_is_dropped() {
    let s = "```\na\n```\nmid\n~~~\nb\n~~~\n```\nc\n```";
    assert_eq!(
        build_code_block_diff_html(s, s),
        "<pre><code>a\nmid\nb\nc\n</code></pre>"
    );
}

#[test]
fn c12_changed_fence_like_content_shows_in_diff() {
    let out = build_code_block_diff_html("````\na\n````", "````\na\n```\n````");
    assert!(
        out.contains("<span class=\"rmd-diff-w-add\">```</span>"),
        "output: {out}"
    );
}

#[test]
fn b6_crlf_gives_same_diff_output() {
    let old = "````\n```\nold\n```\n````";
    let new = "````\n```\nnew\n```\n````";
    assert_eq!(
        build_code_block_diff_html(&old.replace('\n', "\r\n"), &new.replace('\n', "\r\n")),
        build_code_block_diff_html(old, new)
    );

    let old_text = NESTED.replacen("\nb\n", "\nold\n", 1);
    assert_eq!(
        inject(
            &old_text.replace('\n', "\r\n"),
            &NESTED.replace('\n', "\r\n")
        ),
        inject(&old_text, NESTED)
    );
}

#[test]
fn c13_no_marker_inside_nested_fence() {
    let old_text = NESTED.replacen("\nb\n", "\nold\n", 1);
    assert_single_leading_marker(&old_text, NESTED);
}

#[test]
fn c13_nested_fence_marker_carries_code_diff() {
    let old_text = NESTED.replacen("\nb\n", "\nold\n", 1);
    let prev = build_code_block_diff_html(
        "````\n```\na\n\nold\n```\n````",
        "````\n```\na\n\nb\n```\n````",
    );
    let expected = format!(
        "{MARKER} data-prev-html=\"{}\" data-age-ts=\"1234\"></div>\n\n{NESTED}",
        utf8_percent_encode(&prev, URI_COMPONENT_ENCODE)
    );
    let out = inject(&old_text, NESTED);
    assert!(out.starts_with(&expected), "output: {out}");
}

#[test]
fn goal_no_marker_inside_mixed_fence() {
    let text = "~~~\n```\n\nx\n~~~\n";
    assert_single_leading_marker("~~~\n```\n\nold\n~~~\n", text);
}

#[test]
fn goal_no_marker_inside_unclosed_fence() {
    let text = "````\n```\na\n\nb\n```\n\nc\n";
    assert_single_leading_marker("````\n```\na\n\nold\n```\n\nolder\n", text);
}

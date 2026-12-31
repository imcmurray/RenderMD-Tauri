//! Contract tests for fence-aware markdown preprocessing.

use rendermd_core::emoji::preprocess_emoji;
use rendermd_core::preprocess::{preprocess_alerts, preprocess_mermaid_blocks};
use rendermd_core::render::render_markdown_to_html;

// The tracker is crate-private, so compile its source into this test crate.
// It has no dependencies on the rest of the crate.
#[path = "../src/fence.rs"]
mod fence;

use fence::{FenceLine, FenceTracker};
use FenceLine::{Close, Inside, Open, Outside};

fn classify(lines: &[&str]) -> Vec<FenceLine> {
    let mut tracker = FenceTracker::default();
    lines.iter().map(|l| tracker.classify(l)).collect()
}

// ---- criterion 1: openers ----

#[test]
fn tracker_opens_with_zero_to_three_spaces() {
    for marker in ["```", "~~~", "`````", "~~~~"] {
        for indent in 0..=3 {
            let line = format!("{}{}", " ".repeat(indent), marker);
            assert_eq!(classify(&[&line]), [Open], "{line:?}");
        }
    }
}

#[test]
fn tracker_rejects_non_openers() {
    for line in [
        "    ```",
        "    ~~~",
        "\t```",
        " \t```",
        "``",
        "~~",
        "``~",
        "```a`b",
        "``` a`b",
        "text ```",
        "> ```",
        "- ```",
        "\u{a0}```",
        "",
        "\n",
        "é```",
    ] {
        assert_eq!(classify(&[line, "x"]), [Outside, Outside], "{line:?}");
    }
}

#[test]
fn tracker_info_strings() {
    for line in [
        "```rust",
        "``` rust \n",
        "```rust\r\n",
        "~~~ a~b",
        "~~~ a`b",
        "~~~`",
    ] {
        assert_eq!(classify(&[line]), [Open], "{line:?}");
    }
}

// ---- criterion 2: closers ----

#[test]
fn tracker_closes_with_equal_or_longer_run() {
    for closer in [
        "```",
        "`````",
        "```  ",
        "```\t",
        "```\n",
        "```\r\n",
        "``` \t\r\n",
        "   ```",
    ] {
        assert_eq!(
            classify(&["```\n", "a\n", closer, "after"]),
            [Open, Inside, Close, Outside],
            "{closer:?}"
        );
    }
    assert_eq!(classify(&["~~~", "~~~~"]), [Open, Close]);
    assert_eq!(classify(&["  ~~~", "~~~"]), [Open, Close]);
}

#[test]
fn tracker_keeps_non_closers_inside() {
    for line in [
        "```",
        "~~~~",
        "```` x",
        "````rust",
        "    ````",
        "\t````",
        "````\u{a0}",
        "",
        "text",
    ] {
        assert_eq!(
            classify(&["````", line, "x", "````"]),
            [Open, Inside, Inside, Close],
            "{line:?}"
        );
    }
    assert_eq!(classify(&["~~~", "```", "~~~"]), [Open, Inside, Close]);
}

#[test]
fn tracker_unclosed_and_successive_fences() {
    assert_eq!(
        classify(&["```", "a", "", "b"]),
        [Open, Inside, Inside, Inside]
    );
    assert_eq!(
        classify(&["```", "```", "x", "~~~", "~~~", "```", "```"]),
        [Open, Close, Outside, Open, Close, Open, Close]
    );
}

// ---- criteria 3, 4: emoji ----

#[test]
fn emoji_skips_both_fence_kinds_and_resumes() {
    for f in ["```", "~~~"] {
        let input = format!(":rocket:\n{f}\n:rocket:\n{f}\n:rocket:\n");
        assert_eq!(
            preprocess_emoji(&input),
            format!("🚀\n{f}\n:rocket:\n{f}\n🚀\n")
        );
    }
}

#[test]
fn emoji_fence_not_ended_by_other_marker_or_info_line() {
    for input in [
        "~~~\n```\n:rocket:\n~~~\n",
        "```\n```rust\n:rocket:\n```\n",
        "````\n```\n:rocket:\n````\n",
        "```\n    ```\n:rocket:\n```\n",
    ] {
        assert_eq!(preprocess_emoji(input), input);
    }
}

#[test]
fn emoji_info_string_and_non_openers() {
    let fenced = "``` :rocket:\nx\n```\n";
    assert_eq!(preprocess_emoji(fenced), fenced);
    assert_eq!(preprocess_emoji("``` a`b\n:rocket:\n"), "``` a`b\n🚀\n");
    assert_eq!(preprocess_emoji("    ```\n:rocket:\n"), "    ```\n🚀\n");
}

// ---- criterion 5: alerts ----

#[test]
fn alerts_left_alone_in_fences_and_converted_after() {
    for f in ["```", "~~~"] {
        let fenced = format!("{f}\n> [!NOTE]\n> body\n{f}\n");
        assert_eq!(preprocess_alerts(&fenced), fenced);

        let out = preprocess_alerts(&format!("{fenced}\n> [!NOTE]\n> real\n"));
        assert!(out.starts_with(&fenced), "{out}");
        assert_eq!(out.matches("<div class=\"alert alert-").count(), 1, "{out}");
        assert!(out.contains("real"));
    }
}

#[test]
fn alerts_fence_directly_after_alert_is_tracked() {
    let fenced = "```\n> [!TIP]\n> sample\n```\n";
    let out = preprocess_alerts(&format!("> [!NOTE]\n> body\n{fenced}"));
    assert_eq!(out.matches("<div class=\"alert alert-").count(), 1, "{out}");
    assert!(out.ends_with(fenced), "{out}");
}

#[test]
fn alerts_crlf_alert_outside_fence_still_converts() {
    let out = preprocess_alerts("> [!NOTE]\r\n> body\r\n");
    assert!(out.contains("<div class=\"alert alert-note\">"));
    assert!(!out.contains('\r'), "{out:?}");
}

// ---- criteria 6, 7: mermaid ----

#[test]
fn mermaid_example_inside_other_fence_is_unchanged() {
    for f in ["````", "~~~"] {
        let input = format!("{f}\n```mermaid\nflowchart TD\n```\n{f}\n");
        assert_eq!(preprocess_mermaid_blocks(&input), (input.clone(), false));
    }
}

#[test]
fn mermaid_converts_with_zero_to_three_spaces() {
    for n in 0..=3 {
        let pad = " ".repeat(n);
        let input = format!("{pad}```mermaid\n{pad}A --> B\n\n  C\n{pad}```\n");
        let expected = format!("\n<pre class=\"mermaid\">\n{pad}A --&gt; B\n\n  C\n</pre>\n\n");
        assert_eq!(preprocess_mermaid_blocks(&input), (expected, true));
    }
}

#[test]
fn mermaid_four_spaces_or_tab_is_not_a_diagram() {
    for pad in ["    ", "\t"] {
        let input = format!("{pad}```mermaid\n{pad}A\n{pad}```\n");
        assert_eq!(preprocess_mermaid_blocks(&input), (input.clone(), false));
    }
}

#[test]
fn mermaid_longer_or_crlf_closer_ends_diagram() {
    let expected = "\n<pre class=\"mermaid\">\nA\n</pre>\n\nafter\n";
    for input in [
        "```mermaid\nA\n````\nafter\n",
        "```mermaid\r\nA\r\n```\r\nafter\r\n",
        "```mermaid \nA\n``` \t\nafter",
    ] {
        assert_eq!(
            preprocess_mermaid_blocks(input),
            (expected.to_string(), true),
            "{input:?}"
        );
    }
}

#[test]
fn mermaid_other_spellings_stay_code() {
    for input in [
        "~~~mermaid\nA\n~~~\n",
        "``` mermaid\nA\n```\n",
        "````mermaid\nA\n````\n",
    ] {
        assert_eq!(preprocess_mermaid_blocks(input), (input.to_string(), false));
    }
}

#[test]
fn mermaid_two_diagrams_do_not_share_source() {
    let (out, had) = preprocess_mermaid_blocks("```mermaid\nA\n```\n```mermaid\nB\n```\n");
    assert!(had);
    assert_eq!(
        out,
        "\n<pre class=\"mermaid\">\nA\n</pre>\n\n\n<pre class=\"mermaid\">\nB\n</pre>\n\n"
    );
}

// ---- criterion 8: unclosed fences ----

#[test]
fn unclosed_fences_are_returned_unchanged_by_every_pass() {
    for tail in [
        "```\n> [!NOTE]\n> :rocket:  \r\n",
        "~~~\n```mermaid\n:rocket:\n```\n",
        "  ```mermaid\r\n  A --> :rocket:  \r\n> [!NOTE]",
        "  ```mermaid",
    ] {
        let input = format!("before\n{tail}");
        assert_eq!(preprocess_emoji(&input), input);
        assert_eq!(preprocess_alerts(&input), input);
        assert_eq!(preprocess_mermaid_blocks(&input), (input.clone(), false));
    }
}

#[test]
fn unclosed_mermaid_after_closed_one_keeps_flag() {
    let (out, had) = preprocess_mermaid_blocks("```mermaid\nA\n```\n  ```mermaid\n  B");
    assert!(had);
    assert_eq!(
        out,
        "\n<pre class=\"mermaid\">\nA\n</pre>\n\n  ```mermaid\n  B"
    );
}

// ---- criteria 8, 9 and items 7, 8: bytes and endings ----

#[test]
fn fenced_block_is_preserved_byte_for_byte() {
    for input in [
        "```text  \r\n> [!NOTE]  \r\n  :rocket:  \r\n\r\n```  ",
        "  ~~~ x \r\n:rocket:\t\r\n```mermaid\r\n  ~~~~ \t",
    ] {
        assert_eq!(preprocess_emoji(input), input);
        assert_eq!(preprocess_alerts(input), input);
        assert_eq!(preprocess_mermaid_blocks(input), (input.to_string(), false));
    }
}

#[test]
fn outside_lines_are_normalised() {
    let input = "a  \r\n\r\nb";
    let expected = "a  \n\nb\n";
    assert_eq!(preprocess_emoji(input), expected);
    assert_eq!(preprocess_alerts(input), expected);
    assert_eq!(
        preprocess_mermaid_blocks(input),
        (expected.to_string(), false)
    );
}

#[test]
fn empty_input() {
    assert_eq!(preprocess_emoji(""), "");
    assert_eq!(preprocess_alerts(""), "");
    assert_eq!(preprocess_mermaid_blocks(""), (String::new(), false));
}

// ---- criterion 11: end to end ----

const EXAMPLES: &str = "```\n> [!NOTE]\n> body :rocket:\n```\n\n\
````\n```mermaid\nflowchart TD\n  A --> B\n```\n````\n";

#[test]
fn end_to_end_fenced_examples_are_not_converted() {
    let html = render_markdown_to_html(EXAMPLES, None, false, "doc");
    assert!(html.contains("[!NOTE]"));
    assert!(html.contains(":rocket:"));
    assert!(!html.contains("<div class=\"alert"));
    assert!(!html.contains('🚀'));
    assert!(!html.contains("mermaid.run()"));
}

#[test]
fn end_to_end_real_constructs_after_fences_are_converted() {
    let input = format!(
        "{EXAMPLES}\n> [!NOTE]\n> real\n\nShip :rocket:\n\n```mermaid\nflowchart TD\n  A --> B\n```\n"
    );
    let html = render_markdown_to_html(&input, None, false, "doc");
    assert!(html.contains("<div class=\"alert alert-note\">"));
    assert!(html.contains('🚀'));
    assert!(html.contains("mermaid.run()"));
}

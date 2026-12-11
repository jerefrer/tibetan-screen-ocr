//! Release notes (the Markdown of `CHANGELOG.md`, carried by `latest.json`) as plain blocks of text for
//! the update window, which builds them with `textContent`: nothing from the notes is ever parsed as HTML.
//!
//! Only the subset the changelog uses is understood: `#` headings, `-`/`*` lists, `>` quotes, paragraphs,
//! `**bold**` and `` `code` ``. A link keeps its text and loses its address: the window opens no URL.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Span {
    Text { text: String },
    Strong { text: String },
    Code { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Block {
    Heading { spans: Vec<Span> },
    Paragraph { spans: Vec<Span> },
    Quote { spans: Vec<Span> },
    List { items: Vec<Vec<Span>> },
}

/// The block a line belongs to, while lines are being gathered.
enum Open {
    Paragraph(String),
    Quote(String),
    List(Vec<String>),
}

pub fn parse(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open: Option<Open> = None;
    for raw in markdown.lines() {
        let line = raw.trim();
        if line.is_empty() {
            close(&mut blocks, open.take());
            continue;
        }
        if let Some(rest) = heading_text(line) {
            close(&mut blocks, open.take());
            blocks.push(Block::Heading { spans: spans(rest) });
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            match &mut open {
                Some(Open::List(items)) => items.push(rest.to_string()),
                _ => {
                    close(&mut blocks, open.take());
                    open = Some(Open::List(vec![rest.to_string()]));
                }
            }
        } else if let Some(rest) = line.strip_prefix('>') {
            let rest = rest.trim_start();
            match &mut open {
                Some(Open::Quote(text)) => join_line(text, rest),
                _ => {
                    close(&mut blocks, open.take());
                    open = Some(Open::Quote(rest.to_string()));
                }
            }
        } else {
            // A plain line continues whatever is open: a wrapped list item, quote or paragraph.
            match &mut open {
                Some(Open::List(items)) => join_line(items.last_mut().expect("a list has an item"), line),
                Some(Open::Quote(text) | Open::Paragraph(text)) => join_line(text, line),
                None => open = Some(Open::Paragraph(line.to_string())),
            }
        }
    }
    close(&mut blocks, open);
    blocks
}

/// The text of a `#` to `######` heading line.
fn heading_text(line: &str) -> Option<&str> {
    let hashes = line.len() - line.trim_start_matches('#').len();
    let rest = &line[hashes..];
    ((1..=6).contains(&hashes) && rest.starts_with(' ')).then(|| rest.trim())
}

fn join_line(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(line);
}

fn close(blocks: &mut Vec<Block>, open: Option<Open>) {
    match open {
        None => {}
        Some(Open::Paragraph(text)) => blocks.push(Block::Paragraph { spans: spans(&text) }),
        Some(Open::Quote(text)) => blocks.push(Block::Quote { spans: spans(&text) }),
        Some(Open::List(items)) => blocks.push(Block::List {
            items: items.iter().map(|item| spans(item)).collect(),
        }),
    }
}

/// Inline marks of one block. An opening mark with no closing one is kept as text.
fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((inner, after)) = enclosed(rest, "**", "**") {
            flush(&mut out, &mut plain);
            out.push(Span::Strong {
                text: link_texts(inner),
            });
            rest = after;
        } else if let Some((inner, after)) = enclosed(rest, "`", "`") {
            flush(&mut out, &mut plain);
            out.push(Span::Code {
                text: inner.to_string(),
            });
            rest = after;
        } else if let Some((label, after)) = link(rest) {
            plain.push_str(label);
            rest = after;
        } else {
            let c = rest.chars().next().expect("rest is not empty");
            plain.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    flush(&mut out, &mut plain);
    out
}

fn flush(out: &mut Vec<Span>, plain: &mut String) {
    if !plain.is_empty() {
        out.push(Span::Text {
            text: std::mem::take(plain),
        });
    }
}

/// `open…close` at the start of `text`, non-empty and not starting with a space: (inside, after).
fn enclosed<'a>(text: &'a str, open: &str, close: &str) -> Option<(&'a str, &'a str)> {
    let body = text.strip_prefix(open)?;
    if body.starts_with(' ') {
        return None;
    }
    let end = body.find(close)?;
    (end > 0).then(|| (&body[..end], &body[end + close.len()..]))
}

/// `[label](address)` at the start of `text`: (label, after).
fn link(text: &str) -> Option<(&str, &str)> {
    let (label, after) = enclosed(text, "[", "]")?;
    let (_, after) = enclosed(after, "(", ")")?;
    Some((label, after))
}

/// Links inside bold text, reduced to their labels.
fn link_texts(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((label, after)) = link(rest) {
            out.push_str(label);
            rest = after;
        } else {
            let c = rest.chars().next().expect("rest is not empty");
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Span {
        Span::Text { text: t.into() }
    }

    fn strong(t: &str) -> Span {
        Span::Strong { text: t.into() }
    }

    #[test]
    fn should_return_no_blocks_when_notes_are_empty() {
        assert_eq!(parse(""), vec![]);
        assert_eq!(parse("  \n\n "), vec![]);
    }

    #[test]
    fn should_join_wrapped_lines_into_one_paragraph_when_no_blank_line_separates_them() {
        assert_eq!(
            parse("First line\nstill the same paragraph.\n\nSecond."),
            vec![
                Block::Paragraph {
                    spans: vec![text("First line still the same paragraph.")]
                },
                Block::Paragraph {
                    spans: vec![text("Second.")]
                },
            ]
        );
    }

    #[test]
    fn should_read_headings_and_list_items_when_marked() {
        assert_eq!(
            parse("## What's in it\n\n- **Capture** from the menu bar\n* Wylie output\n  on two lines"),
            vec![
                Block::Heading {
                    spans: vec![text("What's in it")]
                },
                Block::List {
                    items: vec![
                        vec![strong("Capture"), text(" from the menu bar")],
                        vec![text("Wylie output on two lines")],
                    ]
                },
            ]
        );
    }

    #[test]
    fn should_merge_quoted_lines_when_a_quote_spans_several_lines() {
        assert_eq!(
            parse("> **Not ready.** The model\n> is not published."),
            vec![Block::Quote {
                spans: vec![strong("Not ready."), text(" The model is not published.")]
            }]
        );
    }

    #[test]
    fn should_keep_link_text_and_drop_the_address_when_notes_have_links() {
        assert_eq!(
            parse("Runs in [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT)."),
            vec![Block::Paragraph {
                spans: vec![text("Runs in llama.cpp (MIT).")]
            }]
        );
    }

    #[test]
    fn should_mark_code_when_backticks_surround_it() {
        assert_eq!(
            parse("A log in `~/Library/Caches`."),
            vec![Block::Paragraph {
                spans: vec![
                    text("A log in "),
                    Span::Code {
                        text: "~/Library/Caches".into()
                    },
                    text(".")
                ]
            }]
        );
    }

    #[test]
    fn should_keep_markers_as_text_when_they_are_not_closed() {
        assert_eq!(
            parse("2 ** 3 and a ` tick and [a bracket"),
            vec![Block::Paragraph {
                spans: vec![text("2 ** 3 and a ` tick and [a bracket")]
            }]
        );
    }

    #[test]
    fn should_keep_html_as_plain_text_when_notes_contain_tags() {
        assert_eq!(
            parse("<img src=x onerror=alert(1)>"),
            vec![Block::Paragraph {
                spans: vec![text("<img src=x onerror=alert(1)>")]
            }]
        );
    }
}

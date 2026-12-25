//! What happens to the model's answer before it reaches the user: cleanup, line joining, Wylie.

/// Options the user picks for the copied text.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutputOptions {
    pub wylie: bool,
    pub join_lines: bool,
}

/// The model's answer, trimmed; `None` when it found no text.
pub fn clean_output(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.eq_ignore_ascii_case(NO_TEXT_ANSWER) || !text.chars().any(is_tibetan_letter) {
        return None;
    }
    Some(text.to_owned())
}

/// The model's raw answer without the copies of a line it gave twice. Only when the image holds a single
/// line of ink, and every line of the answer is the same but for its closing marks: then the others are
/// certainly repetitions.
pub fn without_repeated_line(raw: &str, ink_lines: usize) -> &str {
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else { return raw };
    let words = |l: &str| l.trim_end_matches(['\u{0F0B}', '\u{0F0D}', ' ']).to_owned();
    let mut others = lines.peekable();
    if ink_lines == 1 && others.peek().is_some() && others.all(|l| words(l) == words(first)) {
        first
    } else {
        raw
    }
}

/// The answers for all strips of one page: each cleaned on its own (a strip without text must not leave
/// "empty page" in the middle), those without text dropped, the rest joined by newlines.
/// `None` when no strip has text.
pub fn clean_strips<S: AsRef<str>>(raws: &[S]) -> Option<String> {
    let kept: Vec<String> = raws.iter().filter_map(|r| clean_output(r.as_ref())).collect();
    if kept.is_empty() { None } else { Some(kept.join("\n")) }
}

/// What the model answers when it sees no text.
const NO_TEXT_ANSWER: &str = "empty page";

fn is_tibetan_letter(c: char) -> bool {
    ('\u{0F40}'..='\u{0FBC}').contains(&c)
}

fn ends_with_tsheg(line: &str) -> bool {
    line.ends_with('\u{0F0B}') || line.ends_with('\u{0F0C}')
}

/// One line of text: no separator after a tsheg, one space otherwise.
pub fn join_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !out.is_empty() && !ends_with_tsheg(&out) {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// Extended Wylie transliteration; line breaks are kept.
pub fn to_wylie(text: &str) -> String {
    ewts::unicode_to_ewts(text).ewts
}

/// Apply the options: join first, then transliterate.
pub fn format_output(text: &str, opts: OutputOptions) -> String {
    let text = if opts.join_lines {
        join_lines(text)
    } else {
        text.to_owned()
    };
    if opts.wylie { to_wylie(&text) } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_drop_strips_without_text_when_cleaning_several_strips() {
        assert_eq!(clean_strips(&["ཀ", "empty page", " ཁ \n"]).as_deref(), Some("ཀ\nཁ"));
        assert_eq!(clean_strips(&["empty page", "hello"]), None);
        assert_eq!(clean_strips(&["བཀྲ་ཤིས།"]), clean_output("བཀྲ་ཤིས།"));
    }

    #[test]
    fn should_keep_a_line_once_when_the_image_has_one_line_and_the_answer_repeats_it() {
        assert_eq!(without_repeated_line("བཀྲ་ཤིས་\nབཀྲ་ཤིས་\nབཀྲ་ཤིས།", 1), "བཀྲ་ཤིས་");
    }

    #[test]
    fn should_keep_repeated_lines_when_the_image_has_several() {
        assert_eq!(without_repeated_line("བཀྲ་ཤིས།\nབཀྲ་ཤིས།", 2), "བཀྲ་ཤིས།\nབཀྲ་ཤིས།");
    }

    #[test]
    fn should_keep_different_lines_when_the_image_seems_to_have_one() {
        assert_eq!(without_repeated_line("བཀྲ་ཤིས།\nབདེ་ལེགས།", 1), "བཀྲ་ཤིས།\nབདེ་ལེགས།");
        assert_eq!(without_repeated_line("བཀྲ་ཤིས།", 1), "བཀྲ་ཤིས།");
    }

    #[test]
    fn should_return_none_when_model_answers_empty_page() {
        assert_eq!(clean_output("empty page"), None);
        assert_eq!(clean_output("Empty page\n"), None);
    }

    #[test]
    fn should_return_none_when_output_has_no_tibetan_letters() {
        assert_eq!(clean_output("hello"), None);
        assert_eq!(clean_output("༄༅། །"), None);
    }

    #[test]
    fn should_trim_surrounding_whitespace() {
        assert_eq!(clean_output("\n བཀྲ་ཤིས།  \n").as_deref(), Some("བཀྲ་ཤིས།"));
    }

    #[test]
    fn should_keep_inner_line_breaks() {
        assert_eq!(clean_output("བཀྲ་ཤིས།\nབདེ་ལེགས།").as_deref(), Some("བཀྲ་ཤིས།\nབདེ་ལེགས།"));
    }

    #[test]
    fn should_join_without_space_after_tsheg() {
        assert_eq!(join_lines("བཀྲ་\nཤིས།"), "བཀྲ་ཤིས།");
    }

    #[test]
    fn should_join_without_space_after_non_breaking_tsheg() {
        assert_eq!(join_lines("བཀྲ༌\nཤིས།"), "བཀྲ༌ཤིས།");
    }

    #[test]
    fn should_join_with_space_after_shad() {
        assert_eq!(join_lines("བདེ་ལེགས།\nབཀྲ"), "བདེ་ལེགས། བཀྲ");
    }

    #[test]
    fn should_drop_blank_lines_when_joining() {
        assert_eq!(join_lines("ཀ་\n\n  \nཁ"), "ཀ་ཁ");
    }

    #[test]
    fn should_convert_to_wylie() {
        assert_eq!(to_wylie("བཀྲ་ཤིས་བདེ་ལེགས།"), "bkra shis bde legs/");
    }

    #[test]
    fn should_keep_line_breaks_in_wylie() {
        assert_eq!(to_wylie("བཀྲ་ཤིས།\nབདེ་ལེགས།"), "bkra shis/\nbde legs/");
    }

    #[test]
    fn should_join_then_convert_when_both_options_set() {
        let opts = OutputOptions {
            wylie: true,
            join_lines: true,
        };
        assert_eq!(format_output("བཀྲ་\nཤིས།", opts), "bkra shis/");
    }

    #[test]
    fn should_leave_text_unchanged_with_default_options() {
        assert_eq!(format_output("བཀྲ་\nཤིས།", OutputOptions::default()), "བཀྲ་\nཤིས།");
    }
}

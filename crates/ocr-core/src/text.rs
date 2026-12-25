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

/// How many times in a row a sign is written before the answer counts as a loop.
const LOOP_LENGTH: usize = 8;

/// Whether an answer cannot be what the image shows: more lines than its `ink_lines`, one sign written over
/// and over, or the same words twice and nothing else. A true text can look like this too (dots that lead to
/// a page number, a mantra): it is a reason to check, not to throw the text away.
pub fn looks_invented(raw: &str, ink_lines: usize) -> bool {
    let lines = raw.lines().filter(|l| !l.trim().is_empty()).count();
    if lines > ink_lines.max(1) {
        return true;
    }
    let (mut last, mut run) = (None, 0);
    for c in raw.chars().filter(|c| !c.is_whitespace()) {
        run = if last == Some(c) { run + 1 } else { 1 };
        last = Some(c);
        if run >= LOOP_LENGTH {
            return true;
        }
    }
    let mut words = raw.split_whitespace();
    let first = words.next();
    let mut others = words.peekable();
    others.peek().is_some() && others.all(|w| Some(w) == first)
}

/// An answer with more lines than the image's `ink_lines`, without its lines that hold no letter or start with
/// a sign written over and over, nor such a sign at the end of a line. Lines with letters all stay: the count of ink lines can
/// be short, when two lines touch.
pub fn without_loose_signs(raw: &str, ink_lines: usize) -> String {
    let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    let is_letter = |c: char| ('\u{0F40}'..='\u{0F6C}').contains(&c);
    if lines.len() <= ink_lines.max(1) {
        return raw.to_owned();
    }
    let starts_with_loop = |l: &str| {
        let mut signs = l.chars().filter(|c| !c.is_whitespace());
        let first = signs.next();
        signs.take_while(|c| Some(*c) == first).count() + 1 >= LOOP_LENGTH
    };
    let kept: Vec<&str> = lines
        .into_iter()
        .filter(|l| l.contains(is_letter) && !starts_with_loop(l))
        .map(without_final_loop)
        .collect();
    kept.join("\n")
}

/// `line` without the sign repeated [`LOOP_LENGTH`] times or more at its end.
fn without_final_loop(line: &str) -> &str {
    let line = line.trim_end();
    let Some(last) = line.chars().next_back() else {
        return line;
    };
    let start = line.trim_end_matches([last, ' ']);
    if line[start.len()..].matches(last).count() >= LOOP_LENGTH {
        start
    } else {
        line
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
    fn should_doubt_an_answer_when_the_image_cannot_hold_it() {
        for (raw, ink_lines) in [
            ("སེམས་ཅན་ ༤\nསེམས་ ༥", 1),
            ("སེམས་ཅན་྾྾྾྾྾྾྾྾྾྾", 1),
            ("སེམས་ཅན་ ༈ ༈ ༈ ༈ ༈ ༈ ༈ ༈", 1),
            ("སྡུག་བསྔལ་དང་ སྡུག་བསྔལ་དང་", 1),
            ("ཀ\nཁ\nག", 2),
        ] {
            assert!(looks_invented(raw, ink_lines), "{raw}");
        }
    }

    #[test]
    fn should_drop_lines_of_mere_signs_when_the_answer_has_too_many_lines() {
        let looped = "གཉི\n་་་་་་་་་།་་་་་་་་ ་་་་་་་";
        assert_eq!(without_loose_signs(looped, 1), "གཉི");
        assert_eq!(without_loose_signs(&format!("{looped}ད"), 1), "གཉི");
        assert_eq!(without_loose_signs("སེམས་ཅན་྾྾྾྾ ྾྾྾྾\n༈ ༈ ༈", 1), "སེམས་ཅན་");
    }

    #[test]
    fn should_keep_every_line_with_letters_when_dropping_signs() {
        assert_eq!(without_loose_signs("ཀ་\nཁ།།", 1), "ཀ་\nཁ།།");
        assert_eq!(without_loose_signs("དཀར་ཆག་་་་་་་་་", 1), "དཀར་ཆག་་་་་་་་་");
    }

    #[test]
    fn should_trust_an_answer_when_it_fits_the_image() {
        for (raw, ink_lines) in [
            ("སེམས་ཅན་", 1),
            ("སེམས་ཅན་ཐམས་ཅད །", 1),
            ("ཀ\n\nཁ\n", 2),
            ("ཀ", 0),
            ("༄༅། །ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ།", 1),
            ("empty page", 1),
            ("", 1),
        ] {
            assert!(!looks_invented(raw, ink_lines), "{raw}");
        }
    }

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

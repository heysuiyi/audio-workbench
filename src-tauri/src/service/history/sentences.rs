/// Shared display/alignment boundaries. Preserve original punctuation and inner whitespace.
pub(crate) fn split_sentences(text: &str) -> Vec<String> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut result = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let (offset, c) = chars[i];
        if c == '\r' || c == '\n' {
            push(&mut result, &text[start..offset]);
            i += 1;
            if c == '\r' && chars.get(i).is_some_and(|(_, c)| *c == '\n') { i += 1; }
            start = chars.get(i).map_or(text.len(), |(p, _)| *p);
            continue;
        }
        let run = chars[i..].iter().take_while(|(_, x)| *x == c).count();
        let boundary = matches!(c, '。' | '！' | '？' | '!' | '?')
            || (c == '…' && run >= 2) || (c == '.' && run >= 3)
            || (c == '.' && run == 1 && dot_boundary(text, &chars, i));
        if !boundary { i += 1; continue; }
        i += if c == '.' || c == '…' { run } else { 1 };
        while i < chars.len() && matches!(chars[i].1, '。' | '！' | '？' | '!' | '?' | '.' | '…') { i += 1; }
        while i < chars.len() && "”’」』）)]\"'".contains(chars[i].1) { i += 1; }
        let end = chars.get(i).map_or(text.len(), |(p, _)| *p);
        push(&mut result, &text[start..end]);
        start = end;
    }
    push(&mut result, &text[start..]);
    result
}

fn push(result: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if !text.is_empty() { result.push(text.to_owned()); }
}

fn dot_boundary(text: &str, chars: &[(usize, char)], i: usize) -> bool {
    let next = chars.get(i + 1).map(|(_, c)| *c);
    if next.is_some_and(|c| !c.is_whitespace()) { return false; }
    if i > 0 && chars[i - 1].1.is_ascii_digit() && next.is_some_and(|c| c.is_ascii_digit()) { return false; }
    let before = &text[..chars[i].0];
    let token = before.rsplit(|c: char| !c.is_ascii_alphabetic() && c != '.').next().unwrap_or("");
    if token.len() == 1 && token.as_bytes()[0].is_ascii_alphabetic() { return false; }
    !["mr", "mrs", "ms", "dr", "prof", "sr", "jr", "vs", "e.g", "i.e"].iter().any(|s| token.eq_ignore_ascii_case(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries_preserve_source() {
        for (text, expected) in [
            ("第一句。第二句！", vec!["第一句。", "第二句！"]),
            ("版本 3.14 很稳定。下一句", vec!["版本 3.14 很稳定。", "下一句"]),
            ("Dr. Smith is here. Next.", vec!["Dr. Smith is here.", "Next."]),
            ("甲\r\n乙\n\n丙", vec!["甲", "乙", "丙"]),
            ("“你好！？”下一句……最后...", vec!["“你好！？”", "下一句……", "最后..."]),
            (" \r\n\t", vec![]),
            ("A. Person; e.g. example. Done!", vec!["A. Person; e.g. example.", "Done!"]),
        ] { assert_eq!(split_sentences(text), expected, "{text}"); }
    }
}

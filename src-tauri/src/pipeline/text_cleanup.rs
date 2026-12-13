use std::sync::OnceLock;

use regex::Regex;

const NON_REDUPLICABLE_THAI: &[&str] = &[
    "ผม", "ฉัน", "ดิฉัน", "หนู", "คุณ", "เธอ", "เขา", "เค้า", "มัน", "เรา", "พวก", "พี่", "น้อง",
    "ที่", "ซึ่ง", "อัน", "ว่า", "ก็", "จะ", "ได้", "ไม่", "ให้", "กับ", "และ", "หรือ", "แต่", "เพราะ",
    "ถ้า", "หาก", "เมื่อ", "ตอน", "แล้ว", "อยู่", "คือ", "เป็น", "มี", "ใน", "ของ", "จาก", "ถึง",
    "ไป", "มา", "เอา", "ทำ", "ต้อง", "ควร", "อาจ", "ยัง", "เคย", "เพิ่ง", "กำลัง", "แบบ", "อย่าง",
    "เรื่อง", "อันนี้", "อันนั้น", "ตรงนี้", "ตรงนั้น", "นี่", "นั่น", "โน่น", "นี้", "นั้น",
    "ครับ", "ค่ะ", "คะ", "จ้า", "จ๊ะ", "นะ", "น่ะ", "เถอะ", "เหอะ", "สิ", "ซิ", "ล่ะ", "ละ", "หรอก",
    "มั้ง", "เนอะ", "เนาะ", "ไหม", "มั้ย", "เหรอ", "หรือเปล่า",
];

// Sorted longest-first (by char count).
const GLUED_REDUPLICABLE_THAI: &[&str] = &[
    "เปรี้ยว", "เหมือน", "คล้าย", "เรื่อย", "ปกติ", "เงียบ", "หน่อย", "คร่าว", "สบาย", "หวาน",
    "กรอบ", "นิ่ง", "เค็ม", "เผ็ด", "ร้อน", "เย็น", "อุ่น", "นุ่ม", "สวย", "แพง", "ถูก", "งั้น",
    "เร็ว", "มาก", "เยอะ", "น้อย", "เล็ก", "ใหญ่", "ใกล้", "ไกล", "บ่อย", "ค่อย", "จริง", "ง่าย",
    "ยาก", "สั้น", "ยาว", "เดิม", "ใหม่", "ต่าง", "อื่น", "ชัด", "ตรง", "ซ้ำ", "เฉย", "ทุก", "หลาย",
    "นิด", "สู้", "รัว", "ช้า", "เบา", "ดัง", "ดี", "สด",
];

fn is_edge_punct(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | '.' | '!' | '?' | ';' | ':'
            | '…' | '“' | '”' | '‘' | '’'
    )
}

fn is_thai_redup_char(c: char) -> bool {
    let code = c as u32;
    (0x0E01..=0x0E3A).contains(&code)
        || (0x0E40..=0x0E45).contains(&code)
        || (0x0E47..=0x0E4E).contains(&code)
}

fn is_thai_char(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

fn is_eligible_thai_redup(core: &str) -> bool {
    if core.is_empty() || !core.chars().all(is_thai_redup_char) {
        return false;
    }
    let len = core.chars().count();
    if !(2..=8).contains(&len) {
        return false;
    }
    !NON_REDUPLICABLE_THAI.contains(&core)
}

struct ParsedToken<'a> {
    raw: &'a str,
    is_ws: bool,
    prefix: &'a str,
    core: &'a str,
    suffix: &'a str,
}

fn split_edge_punct(raw: &str) -> (&str, &str, &str) {
    let mut start = 0;
    for (idx, ch) in raw.char_indices() {
        if is_edge_punct(ch) {
            start = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    let mut end = raw.len();
    for (idx, ch) in raw[start..].char_indices().rev() {
        if is_edge_punct(ch) {
            end = start + idx;
        } else {
            break;
        }
    }
    (&raw[..start], &raw[start..end], &raw[end..])
}

fn apply_space_delimited_mai_yamok(text: &str) -> String {
    let mut tokens: Vec<ParsedToken<'_>> = Vec::new();
    let mut word_indices: Vec<usize> = Vec::new();

    let mut last = 0;
    let mut in_ws: Option<bool> = None;
    for (idx, ch) in text.char_indices() {
        let ws = ch.is_whitespace();
        if let Some(prev_ws) = in_ws {
            if prev_ws != ws {
                let slice = &text[last..idx];
                if prev_ws {
                    tokens.push(ParsedToken {
                        raw: slice,
                        is_ws: true,
                        prefix: "",
                        core: "",
                        suffix: "",
                    });
                } else {
                    let (prefix, core, suffix) = split_edge_punct(slice);
                    word_indices.push(tokens.len());
                    tokens.push(ParsedToken {
                        raw: slice,
                        is_ws: false,
                        prefix,
                        core,
                        suffix,
                    });
                }
                last = idx;
                in_ws = Some(ws);
            }
        } else {
            in_ws = Some(ws);
        }
    }
    if last < text.len() {
        let slice = &text[last..];
        if in_ws == Some(true) {
            tokens.push(ParsedToken {
                raw: slice,
                is_ws: true,
                prefix: "",
                core: "",
                suffix: "",
            });
        } else {
            let (prefix, core, suffix) = split_edge_punct(slice);
            word_indices.push(tokens.len());
            tokens.push(ParsedToken {
                raw: slice,
                is_ws: false,
                prefix,
                core,
                suffix,
            });
        }
    }

    let mut out = String::with_capacity(text.len());
    let mut wi = 0;
    let mut ti = 0;

    while ti < tokens.len() {
        if tokens[ti].is_ws {
            out.push_str(tokens[ti].raw);
            ti += 1;
            continue;
        }

        if wi + 1 < word_indices.len() {
            let idx1 = word_indices[wi];
            let idx2 = word_indices[wi + 1];
            if idx2 == idx1 + 2 && tokens[idx1 + 1].is_ws {
                let ws = tokens[idx1 + 1].raw;
                let horizontal_only = ws.chars().all(|c| c == ' ' || c == '\t');
                let t1 = &tokens[idx1];
                let t2 = &tokens[idx2];
                let prev_core = if wi > 0 {
                    tokens[word_indices[wi - 1]].core
                } else {
                    ""
                };
                let next_core = if wi + 2 < word_indices.len() {
                    tokens[word_indices[wi + 2]].core
                } else {
                    ""
                };

                if horizontal_only
                    && t1.suffix.is_empty()
                    && t2.prefix.is_empty()
                    && t1.core == t2.core
                    && is_eligible_thai_redup(t1.core)
                    && prev_core != t1.core
                    && next_core != t1.core
                {
                    out.push_str(t1.prefix);
                    out.push_str(t1.core);
                    out.push('ๆ');
                    out.push_str(t2.suffix);
                    ti = idx2 + 1;
                    wi += 2;
                    continue;
                }
            }
        }

        out.push_str(tokens[ti].raw);
        ti += 1;
        wi += 1;
    }

    out
}

fn apply_glued_mai_yamok(text: &str) -> String {
    let mut current = text.to_string();
    for &w in GLUED_REDUPLICABLE_THAI {
        let ww = format!("{w}{w}");
        if !current.contains(&ww) {
            continue;
        }

        let mut out = String::with_capacity(current.len());
        let mut i = 0;
        while i < current.len() {
            if let Some(rel) = current[i..].find(&ww) {
                let idx = i + rel;
                let before = &current[..idx];
                let after = &current[idx + ww.len()..];
                let next_is_mai_yamok = after.starts_with('ๆ');
                let prev_is_same = before.ends_with(w);
                let next_is_same = after.starts_with(w);

                if !next_is_mai_yamok && !prev_is_same && !next_is_same {
                    out.push_str(&current[i..idx]);
                    out.push_str(w);
                    out.push('ๆ');
                    i = idx + ww.len();
                } else {
                    let step = current[idx..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1);
                    out.push_str(&current[i..idx + step]);
                    i = idx + step;
                }
            } else {
                out.push_str(&current[i..]);
                break;
            }
        }
        current = out;
    }
    current
}

pub fn apply_thai_mai_yamok(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    apply_glued_mai_yamok(&apply_space_delimited_mai_yamok(text))
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)(?:https?://|www\.)[^\s)\]}'"<>]+"#).unwrap())
}

fn find_url_spans(text: &str) -> Vec<(usize, usize)> {
    url_regex()
        .find_iter(text)
        .filter_map(|m| {
            let mut end = m.end();
            while end > m.start() {
                let tail = &text[m.start()..end];
                if tail.ends_with('?') {
                    end -= 1;
                } else if tail.ends_with('？') {
                    end -= '？'.len_utf8();
                } else {
                    break;
                }
            }
            if end > m.start() {
                Some((m.start(), end))
            } else {
                None
            }
        })
        .collect()
}

fn is_query_left(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '.' | '-')
}

fn is_query_right(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '=' | '&')
}

pub fn strip_question_marks(text: &str) -> String {
    if text.is_empty() || (!text.contains('?') && !text.contains('？')) {
        return text.to_string();
    }

    let url_spans = find_url_spans(text);
    let mut span_idx = 0;
    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < text.len() {
        while span_idx < url_spans.len() && url_spans[span_idx].1 <= i {
            span_idx += 1;
        }
        if span_idx < url_spans.len() && i >= url_spans[span_idx].0 && i < url_spans[span_idx].1 {
            out.push_str(&text[url_spans[span_idx].0..url_spans[span_idx].1]);
            i = url_spans[span_idx].1;
            continue;
        }

        let ch = text[i..].chars().next().unwrap();
        if ch == '?' || ch == '？' {
            let prev = out.chars().last();
            let next = text[i + ch.len_utf8()..].chars().next();
            if prev.is_some_and(is_query_left) && next.is_some_and(is_query_right) {
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }

            let mut j = i + ch.len_utf8();
            while j < text.len() {
                let next_ch = text[j..].chars().next().unwrap();
                if next_ch == '?' || next_ch == '？' {
                    j += next_ch.len_utf8();
                } else {
                    break;
                }
            }

            while out.ends_with(' ') || out.ends_with('\t') {
                out.pop();
            }
            let out_last = out.chars().last();
            let after_char = text[j..].chars().next();
            if out_last.is_some_and(is_thai_char) && after_char.is_some_and(is_thai_char) {
                out.push(' ');
            }
            i = j;
            continue;
        }

        out.push(ch);
        i += ch.len_utf8();
    }

    static MULTI_SPACE: OnceLock<Regex> = OnceLock::new();
    let multi = MULTI_SPACE.get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap());
    out.split('\n')
        .map(|line| {
            let collapsed = multi.replace_all(line, " ");
            collapsed.trim_end_matches([' ', '\t']).to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::fillers::normalize_thai_spacing;

    #[test]
    fn mai_yamok_pairs_glued_and_preserves_space() {
        assert_eq!(apply_thai_mai_yamok("งั้น งั้น"), "งั้นๆ");
        assert_eq!(normalize_thai_spacing(&apply_thai_mai_yamok("ดี ดี นะ")), "ดีๆ นะ");
        assert_eq!(normalize_thai_spacing(&apply_thai_mai_yamok("เร็ว เร็ว หน่อย")), "เร็วๆ หน่อย");
        assert_eq!(apply_thai_mai_yamok("ดีดี"), "ดีๆ");
        assert_eq!(apply_thai_mai_yamok("งั้นงั้น"), "งั้นๆ");
        assert_eq!(apply_thai_mai_yamok("เร็วเร็ว"), "เร็วๆ");
    }

    #[test]
    fn mai_yamok_guards_stutter_and_real_words() {
        assert_eq!(apply_thai_mai_yamok("ผม ผมคิดว่า"), "ผม ผมคิดว่า");
        assert_eq!(apply_thai_mai_yamok("จะ จะไป"), "จะ จะไป");
        assert_eq!(apply_thai_mai_yamok("ที่ ที่บอก"), "ที่ ที่บอก");
        assert_eq!(apply_thai_mai_yamok("ครับ ครับ"), "ครับ ครับ");
        assert_eq!(apply_thai_mai_yamok("ดี ดี ดี"), "ดี ดี ดี");
        assert_eq!(apply_thai_mai_yamok("ไป ไป ไป"), "ไป ไป ไป");
        assert_eq!(apply_thai_mai_yamok("ดีดีดี"), "ดีดีดี");
        assert_eq!(apply_thai_mai_yamok("นานาชาติ"), "นานาชาติ");
        assert_eq!(apply_thai_mai_yamok("บรรทัด"), "บรรทัด");
        assert_eq!(apply_thai_mai_yamok("สรรหา"), "สรรหา");
        assert_eq!(apply_thai_mai_yamok("กกต."), "กกต.");
    }

    #[test]
    fn mai_yamok_is_idempotent() {
        let once = apply_thai_mai_yamok("ดี ดี นะ เร็วเร็ว");
        assert_eq!(once, "ดีๆ นะ เร็วๆ");
        assert_eq!(apply_thai_mai_yamok(&once), once);
    }

    #[test]
    fn strip_question_marks_preserves_urls_and_separates_thai_clauses() {
        assert_eq!(strip_question_marks("วันนี้กินอะไรดี?"), "วันนี้กินอะไรดี");
        assert_eq!(strip_question_marks("ใช่ไหม???"), "ใช่ไหม");
        assert_eq!(strip_question_marks("จริงเหรอ？"), "จริงเหรอ");
        assert_eq!(strip_question_marks("ไปไหม ?"), "ไปไหม");
        assert_eq!(strip_question_marks("ไปไหม?เดี๋ยวรอนะ"), "ไปไหม เดี๋ยวรอนะ");
        assert_eq!(
            strip_question_marks("ดูที่ https://example.com/search?q=openpood&v=2 ได้ไหม?"),
            "ดูที่ https://example.com/search?q=openpood&v=2 ได้ไหม"
        );
        assert_eq!(strip_question_marks("https://example.com?"), "https://example.com");
    }
}

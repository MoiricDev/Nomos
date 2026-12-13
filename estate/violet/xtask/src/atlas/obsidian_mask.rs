//! Code-block, inline-code, escaped-delimiter, and LaTeX math masking for Markdown wikilinks.

pub(crate) fn mask_code_and_math(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    let mut fence: Option<(u8, usize)> = None;
    let mut at_line_start = true;

    while i < bytes.len() {
        let b = bytes[i];
        if at_line_start {
            let mut j = i;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'`' | b'~') {
                let marker = bytes[j];
                let mut k = j;
                while k < bytes.len() && bytes[k] == marker {
                    k += 1;
                }
                let run = k - j;
                if run >= 3 {
                    match fence {
                        None => fence = Some((marker, run)),
                        Some((m, min_len)) if m == marker && run >= min_len => fence = None,
                        _ => {}
                    }
                    let line_end = bytes[i..].iter().position(|&c| c == b'\n').map_or(bytes.len(), |p| i + p);
                    out.extend(std::iter::repeat_n(b' ', line_end - i));
                    i = line_end;
                    if i < bytes.len() {
                        out.push(b'\n');
                        i += 1;
                    }
                    at_line_start = true;
                    continue;
                }
            }
        }
        if fence.is_some() {
            out.push(if b == b'\n' { b'\n' } else { b' ' });
            at_line_start = b == b'\n';
            i += 1;
            continue;
        }
        if b == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii() {
            out.push(b' ');
            out.push(b' ');
            at_line_start = false;
            i += 2;
            continue;
        }
        if b == b'`' {
            let mut run = 0usize;
            while i + run < bytes.len() && bytes[i + run] == b'`' {
                run += 1;
            }
            let close_end = find_backtick_close(bytes, i + run, run).unwrap_or(bytes.len());
            for &ch in &bytes[i..close_end] {
                out.push(if ch == b'\n' { b'\n' } else { b' ' });
            }
            at_line_start = close_end > 0 && bytes[close_end - 1] == b'\n';
            i = close_end;
            continue;
        }
        if b == b'$' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                if let Some(end) = find_display_math_close(bytes, i + 2) {
                    for &ch in &bytes[i..end] {
                        out.push(if ch == b'\n' { b'\n' } else { b' ' });
                    }
                    at_line_start = end > 0 && bytes[end - 1] == b'\n';
                    i = end;
                    continue;
                }
            } else if let Some(end) = find_inline_math_close(bytes, i + 1) {
                out.extend(std::iter::repeat_n(b' ', end - i));
                at_line_start = false;
                i = end;
                continue;
            }
        }
        out.push(b);
        at_line_start = b == b'\n';
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn find_backtick_close(bytes: &[u8], start: usize, run: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut k = 0usize;
            while i + k < bytes.len() && bytes[i + k] == b'`' {
                k += 1;
            }
            if k == run {
                return Some(i + k);
            }
            i += k;
        } else {
            i += 1;
        }
    }
    None
}

fn find_display_math_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' && i + 2 < bytes.len() && bytes[i + 1].is_ascii() {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' && bytes[i + 1] == b'$' {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

fn find_inline_math_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() && bytes[i] != b'\n' {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii() {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::obsidian_parse::extract_wikilinks;

    #[test]
    fn skips_code_math_and_escaped_brackets_while_keeping_real_links() {
        let md = "Real [[Notes/Lab Map|Lab Map]] and [[Home]]!\n\
                  Escaped \\[[Fake Escaped]] and inline math $H=[[\\,]]$ or $$[[\\,]]$$.\n\
                  Inline code `[[1,2],[-1,0]]` and fenced:\n```json\n{\"clauses\":[[1,2],[-1]]}\n```\n";
        let links = extract_wikilinks(md);
        let targets: Vec<&str> = links.iter().map(|l| l.raw_target.as_str()).collect();
        assert_eq!(targets, vec!["Notes/Lab Map", "Home"]);
    }
}

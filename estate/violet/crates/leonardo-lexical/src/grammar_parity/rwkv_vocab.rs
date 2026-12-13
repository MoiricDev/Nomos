//! RWKV World vocabulary loader for LLGuidance / TokTrie.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use llguidance::toktrie::{TokEnv, TokRxInfo, TokTrie};

use super::StaticTokEnv;

pub fn load_rwkv_world_tok_env(vocab_path: &Path) -> Result<(TokEnv, usize, u32)> {
    let raw = fs::read_to_string(vocab_path)
        .with_context(|| format!("reading {}", vocab_path.display()))?;
    let mut words: Vec<Vec<u8>> = vec![Vec::new(); 65_536];
    // Token 0 is RWKV EOS / end-of-document.
    words[0] = vec![TokTrie::SPECIAL_TOKEN_MARKER, b'<', b'e', b'o', b's', b'>'];
    for line in raw.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let Some(first_sp) = line.find(' ') else {
            continue;
        };
        let Some(last_sp) = line.rfind(' ') else {
            continue;
        };
        if last_sp <= first_sp {
            continue;
        }
        let id: usize = line[..first_sp]
            .parse()
            .with_context(|| format!("parsing RWKV vocab id in line: {line}"))?;
        let lit = &line[first_sp + 1..last_sp];
        let bytes = parse_python_vocab_literal(lit)?;
        if id >= words.len() {
            words.resize(id + 1, Vec::new());
        }
        words[id] = bytes;
    }
    let vocab_size = words.len();
    let eos_id = 0u32;
    let info = TokRxInfo::new(vocab_size as u32, eos_id);
    let trie = TokTrie::from(&info, &words);
    Ok((Arc::new(StaticTokEnv { trie }), vocab_size, eos_id))
}

fn parse_python_vocab_literal(lit: &str) -> Result<Vec<u8>> {
    let (is_bytes, inner) = if let Some(rest) = lit.strip_prefix("b'") {
        (true, rest.strip_suffix('\'').ok_or_else(|| anyhow!("bad b'' literal: {lit}"))?)
    } else if let Some(rest) = lit.strip_prefix("b\"") {
        (true, rest.strip_suffix('"').ok_or_else(|| anyhow!("bad b\"\" literal: {lit}"))?)
    } else if let Some(rest) = lit.strip_prefix('\'') {
        (false, rest.strip_suffix('\'').ok_or_else(|| anyhow!("bad '' literal: {lit}"))?)
    } else if let Some(rest) = lit.strip_prefix('"') {
        (false, rest.strip_suffix('"').ok_or_else(|| anyhow!("bad \"\" literal: {lit}"))?)
    } else {
        bail!("unsupported RWKV vocab literal: {lit}");
    };

    let mut out = Vec::with_capacity(inner.len());
    let chars: Vec<char> = inner.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '\\' {
            if is_bytes {
                out.push(chars[i] as u8);
            } else {
                let mut buf = [0u8; 4];
                out.extend_from_slice(chars[i].encode_utf8(&mut buf).as_bytes());
            }
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            break;
        }
        match chars[i] {
            'n' => {
                out.push(b'\n');
                i += 1;
            }
            'r' => {
                out.push(b'\r');
                i += 1;
            }
            't' => {
                out.push(b'\t');
                i += 1;
            }
            '\\' => {
                out.push(b'\\');
                i += 1;
            }
            '\'' => {
                out.push(b'\'');
                i += 1;
            }
            '"' => {
                out.push(b'"');
                i += 1;
            }
            'a' => {
                out.push(0x07);
                i += 1;
            }
            'b' => {
                out.push(0x08);
                i += 1;
            }
            'f' => {
                out.push(0x0c);
                i += 1;
            }
            'v' => {
                out.push(0x0b);
                i += 1;
            }
            'x' if i + 2 < chars.len() => {
                let hex: String = chars[i + 1..i + 3].iter().collect();
                let byte = u8::from_str_radix(&hex, 16)?;
                out.push(byte);
                i += 3;
            }
            'u' if i + 4 < chars.len() => {
                let hex: String = chars[i + 1..i + 5].iter().collect();
                let cp = u32::from_str_radix(&hex, 16)?;
                if let Some(ch) = char::from_u32(cp) {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                i += 5;
            }
            'U' if i + 8 < chars.len() => {
                let hex: String = chars[i + 1..i + 9].iter().collect();
                let cp = u32::from_str_radix(&hex, 16)?;
                if let Some(ch) = char::from_u32(cp) {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                i += 9;
            }
            other => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                i += 1;
            }
        }
    }
    Ok(out)
}


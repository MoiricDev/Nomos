//! In-tree `ring` Ed25519 `.narinfo` signing and verification using [`crate::TmpfsKeyGuard`].

use std::fmt;
use std::fs;

use nomos_core::nix::narinfo::NarInfoFingerprint;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use zeroize::Zeroize;

use crate::TmpfsKeyGuard;

/// Errors returned during Ed25519 `.narinfo` signing or verification.
#[derive(Debug)]
pub enum SignError {
    /// Key specification is not formatted as `<key-name>:<base64>`.
    InvalidKeyFormat,
    /// Base64 key or signature payload could not be decoded.
    InvalidBase64,
    /// Key material is neither a 32-byte seed, 64-byte Nix Ed25519 secret key, nor PKCS#8 DER.
    InvalidKeyMaterial,
    /// Signature verification failed or key name mismatched.
    SignatureMismatch,
    /// Filesystem I/O error reading the [`TmpfsKeyGuard`] file.
    Io(std::io::Error),
}

impl fmt::Display for SignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKeyFormat => {
                f.write_str("signing key must be formatted as <name>:<base64>")
            }
            Self::InvalidBase64 => f.write_str("invalid base64 in nix signing key or signature"),
            Self::InvalidKeyMaterial => f.write_str("invalid Ed25519 key material"),
            Self::SignatureMismatch => f.write_str("Ed25519 narinfo signature verification failed"),
            Self::Io(err) => write!(f, "failed to read tmpfs signing key: {err}"),
        }
    }
}

impl std::error::Error for SignError {}

impl From<std::io::Error> for SignError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// Signs `fingerprint` using the `key-name:<base64-seed-or-pkcs8>` secret stored in `guard`.
///
/// Returns a `.narinfo` `Sig:` value formatted as `<key-name>:<base64-signature>`.
/// Zeroizes the temporary secret buffer immediately after loading the `ring` keypair.
///
/// Complexity: $O(\lvert K \rvert + \lvert F \rvert)$ time in key length $\lvert K \rvert$ and
/// fingerprint length $\lvert F \rvert$; $O(\lvert K \rvert)$ auxiliary space.
pub fn sign_narinfo_with_guard(
    guard: &TmpfsKeyGuard,
    fingerprint: &NarInfoFingerprint,
) -> Result<String, SignError> {
    let mut raw_text = fs::read_to_string(guard.path())?;
    let res = sign_narinfo_with_spec(raw_text.trim(), fingerprint);
    raw_text.zeroize();
    res
}

/// Signs `fingerprint` using an in-memory `key-name:<base64-seed-or-pkcs8>` secret string.
///
/// Complexity: $O(\lvert K \rvert + \lvert F \rvert)$ time and $O(\lvert K \rvert)$ auxiliary space.
pub fn sign_narinfo_with_spec(
    key_spec: &str,
    fingerprint: &NarInfoFingerprint,
) -> Result<String, SignError> {
    let (key_name, b64) = key_spec
        .trim()
        .split_once(':')
        .ok_or(SignError::InvalidKeyFormat)?;
    if key_name.is_empty() || key_name.bytes().any(|b| b.is_ascii_whitespace()) {
        return Err(SignError::InvalidKeyFormat);
    }

    let mut decoded = base64_decode(b64.trim())?;
    let keypair_res = match decoded.len() {
        32 => Ed25519KeyPair::from_seed_unchecked(&decoded),
        64 => {
            let pair = Ed25519KeyPair::from_seed_unchecked(&decoded[..32]);
            match pair {
                Ok(p) if p.public_key().as_ref() == &decoded[32..64] => Ok(p),
                _ => {
                    decoded.zeroize();
                    return Err(SignError::InvalidKeyMaterial);
                }
            }
        }
        _ => Ed25519KeyPair::from_pkcs8(&decoded),
    };
    decoded.zeroize();

    let keypair = keypair_res.map_err(|_| SignError::InvalidKeyMaterial)?;
    let msg = fingerprint.to_fingerprint_string();
    let sig = keypair.sign(msg.as_bytes());
    let sig_b64 = base64_encode(sig.as_ref());
    Ok(format!("{key_name}:{sig_b64}"))
}

/// Verifies a `<key-name>:<base64-sig>` `.narinfo` signature against a
/// `<key-name>:<base64-pubkey>` public key and [`NarInfoFingerprint`].
///
/// Complexity: $O(\lvert F \rvert)$ time in fingerprint length $\lvert F \rvert$; $O(1)$ auxiliary space.
pub fn verify_narinfo_signature(
    public_key_spec: &str,
    fingerprint: &NarInfoFingerprint,
    sig_line: &str,
) -> Result<(), SignError> {
    let (pk_name, pk_b64) = public_key_spec
        .trim()
        .split_once(':')
        .ok_or(SignError::InvalidKeyFormat)?;
    let (sig_name, sig_b64) = sig_line
        .trim()
        .split_once(':')
        .ok_or(SignError::InvalidKeyFormat)?;
    if pk_name != sig_name {
        return Err(SignError::SignatureMismatch);
    }
    let pk_bytes = base64_decode(pk_b64.trim())?;
    let sig_bytes = base64_decode(sig_b64.trim())?;
    if pk_bytes.len() != 32 || sig_bytes.len() != 64 {
        return Err(SignError::SignatureMismatch);
    }
    let msg = fingerprint.to_fingerprint_string();
    UnparsedPublicKey::new(&ED25519, &pk_bytes)
        .verify(msg.as_bytes(), &sig_bytes)
        .map_err(|_| SignError::SignatureMismatch)
}

/// Formats a `<key-name>:<base64-pubkey>` public key string from a `ring` [`Ed25519KeyPair`].
///
/// Complexity: $O(1)$ time and $O(1)$ auxiliary space.
pub fn format_public_key_spec(key_name: &str, keypair: &Ed25519KeyPair) -> String {
    format!(
        "{key_name}:{}",
        base64_encode(keypair.public_key().as_ref())
    )
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `input` as standard RFC 4648 base64 with `=` padding.
///
/// Complexity: $O(\lvert D \rvert)$ time and $O(\lvert D \rvert)$ auxiliary space.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(byte: u8) -> Result<u32, SignError> {
    match byte {
        b'A'..=b'Z' => Ok(u32::from(byte - b'A')),
        b'a'..=b'z' => Ok(u32::from(byte - b'a' + 26)),
        b'0'..=b'9' => Ok(u32::from(byte - b'0' + 52)),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(SignError::InvalidBase64),
    }
}

/// Decodes standard RFC 4648 base64 into raw bytes.
///
/// Complexity: $O(\lvert S \rvert)$ time and $O(\lvert S \rvert)$ auxiliary space.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, SignError> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return Err(SignError::InvalidBase64);
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = (idx + 1) * 4 == bytes.len();
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (!is_last && (pad2 || pad3)) || (pad2 && !pad3) {
            return Err(SignError::InvalidBase64);
        }
        let v0 = b64_val(chunk[0])?;
        let v1 = b64_val(chunk[1])?;
        let v2 = if pad2 { 0 } else { b64_val(chunk[2])? };
        let v3 = if pad3 { 0 } else { b64_val(chunk[3])? };
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xff) as u8);
        if !pad2 {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if !pad3 {
            out.push((triple & 0xff) as u8);
        }
    }
    Ok(out)
}

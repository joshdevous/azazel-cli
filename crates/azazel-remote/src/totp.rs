//! Time-based one-time codes (RFC 6238, HMAC-SHA1, six digits, 30 seconds), as authenticator apps
//! compute them.

use std::time::{SystemTime, UNIX_EPOCH};

use ring::hmac;

/// Seconds one code lasts.
pub(crate) const STEP_SECS: u64 = 30;

/// The code for `step` (the time in seconds divided by [`STEP_SECS`]).
pub(crate) fn code(secret: &[u8], step: u64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let bytes = tag.as_ref();
    let offset = usize::from(bytes[bytes.len() - 1] & 0x0f);
    let number = u32::from_be_bytes([
        bytes[offset] & 0x7f,
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]);
    format!("{:06}", number % 1_000_000)
}

/// The secret as the base32 text authenticator apps take.
pub(crate) fn base32(secret: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut bits, mut have, mut out) = (0u32, 0u32, String::new());
    for byte in secret {
        bits = (bits << 8 | u32::from(*byte)) & 0xfff;
        have += 8;
        while have >= 5 {
            have -= 5;
            out.push(char::from(ALPHABET[(bits >> have & 31) as usize]));
        }
    }
    if have > 0 {
        out.push(char::from(ALPHABET[(bits << (5 - have) & 31) as usize]));
    }
    out
}

/// The `otpauth://` link that authenticator apps read from a QR code.
pub(crate) fn uri(secret: &[u8], user: &str) -> String {
    let base32 = base32(secret);
    let user: String = user
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("otpauth://totp/Azazel:{user}?secret={base32}&issuer=Azazel&algorithm=SHA1&digits=6&period=30")
}

/// Equal contents, compared without stopping at the first difference.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// The step `typed` is the code of at `now`, allowing one step of drift either way, when it is
/// later than `last_step`, the last one accepted: a code works once.
pub(crate) fn verify(secret: &[u8], typed: &str, now: SystemTime, last_step: Option<u64>) -> Option<u64> {
    let typed: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
    let current = now.duration_since(UNIX_EPOCH).ok()?.as_secs() / STEP_SECS;
    let mut found = None;
    // Every candidate is compared, so that the time taken does not tell which step matched.
    for step in [current.saturating_sub(1), current, current + 1] {
        let matches = same(code(secret, step).as_bytes(), typed.as_bytes());
        if matches && last_step.is_none_or(|last| step > last) {
            found = found.max(Some(step));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn the_codes_of_rfc_6238_for_sha1_are_reproduced() {
        // The RFC lists eight digits; six are the last six of them.
        for (time, eight) in [
            (59u64, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ] {
            assert_eq!(code(SECRET, time / STEP_SECS), eight[2..], "at {time}");
        }
    }

    #[test]
    fn a_code_of_the_step_before_or_after_is_taken_and_a_further_one_is_not() {
        let at = |secs: u64| UNIX_EPOCH + Duration::from_secs(secs);
        let step = 1_111_111_111 / STEP_SECS;
        for drift in [step - 1, step, step + 1] {
            assert_eq!(
                verify(SECRET, &code(SECRET, drift), at(1_111_111_111), None),
                Some(drift)
            );
        }
        for far in [step - 2, step + 2] {
            assert_eq!(verify(SECRET, &code(SECRET, far), at(1_111_111_111), None), None);
        }
        assert_eq!(verify(SECRET, "12345", at(1_111_111_111), None), None);
    }

    #[test]
    fn a_code_is_not_taken_twice_nor_an_older_one_after_a_newer() {
        let now = UNIX_EPOCH + Duration::from_secs(1_111_111_111);
        let step = 1_111_111_111 / STEP_SECS;
        let first = verify(SECRET, &code(SECRET, step), now, None);
        assert_eq!(first, Some(step));
        assert_eq!(verify(SECRET, &code(SECRET, step), now, first), None);
        assert_eq!(verify(SECRET, &code(SECRET, step - 1), now, first), None);
        // Spaces as an app shows the code are fine.
        let spaced = format!(
            "{} {}",
            &code(SECRET, step + 1)[..3],
            &code(SECRET, step + 1)[3..]
        );
        assert_eq!(verify(SECRET, &spaced, now, first), Some(step + 1));
    }
}

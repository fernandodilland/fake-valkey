//! Patterns such as `user:*`.

/// Whether a text matches a pattern with `*`, `?`, `[a-z]`, `[^a]` and `\`.
pub(crate) fn matches(mut pattern: &[u8], mut text: &[u8]) -> bool {
    // Where to continue if what follows the last `*` does not match.
    let mut retry: Option<(&[u8], &[u8])> = None;
    loop {
        if let Some(rest) = pattern.strip_prefix(b"*") {
            retry = Some((rest, text));
            pattern = rest;
            continue;
        }
        if let Some((&byte, rest)) = text.split_first() {
            if let Some(next) = matches_one(pattern, byte) {
                (pattern, text) = (next, rest);
                continue;
            }
        } else if pattern.is_empty() {
            return true;
        }
        match retry {
            Some((after, [_, rest @ ..])) => {
                retry = Some((after, rest));
                (pattern, text) = (after, rest);
            }
            _ => return false,
        }
    }
}

/// Compares one byte. Returns the rest of the pattern if it matches.
fn matches_one(pattern: &[u8], byte: u8) -> Option<&[u8]> {
    match pattern {
        [b'?', rest @ ..] => Some(rest),
        [b'[', rest @ ..] => {
            let (not, mut rest) = match rest {
                [b'^', rest @ ..] => (true, rest),
                _ => (false, rest),
            };
            let mut found = false;
            loop {
                match rest {
                    [b'\\', one, next @ ..] => {
                        found |= *one == byte;
                        rest = next;
                    }
                    [b']', next @ ..] => {
                        rest = next;
                        break;
                    }
                    [from, b'-', to, next @ ..] => {
                        found |= (*from.min(to)..=*from.max(to)).contains(&byte);
                        rest = next;
                    }
                    [one, next @ ..] => {
                        found |= *one == byte;
                        rest = next;
                    }
                    [] => break,
                }
            }
            (found != not).then_some(rest)
        }
        [b'\\', one, rest @ ..] | [one, rest @ ..] => (*one == byte).then_some(rest),
        [] => None,
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn patterns() {
        for (pattern, text, expected) in [
            ("", "", true),
            ("*", "", true),
            ("a*c", "abcbc", true),
            ("a*c", "abcb", false),
            ("*a*b*", "xxaxxbxx", true),
            ("a?c", "abc", true),
            ("a?", "a", false),
            ("[a-c]x", "bx", true),
            ("[c-a]x", "bx", true),
            ("[^a-c]x", "bx", false),
            (r"\*", "*", true),
            (r"\*", "a", false),
            (r"[\]]", "]", true),
        ] {
            assert_eq!(
                matches(pattern.as_bytes(), text.as_bytes()),
                expected,
                "{pattern} {text}"
            );
        }
    }

    #[test]
    fn many_stars_are_not_slow() {
        assert!(!matches(
            &b"*a".repeat(50),
            &[&b"a".repeat(10_000)[..], b"b"].concat()
        ));
    }
}

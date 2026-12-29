//! Numbers, read and written exactly as the server does.

/// Reads an integer in its only valid form: `+1`, `01` and `-0` are not.
pub(crate) fn parse_int(bytes: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let digits = text.strip_prefix('-').unwrap_or(text);
    let strict = text == "0" || matches!(digits.as_bytes().first(), Some(b'1'..=b'9'));
    text.parse().ok().filter(|_| strict)
}

pub(crate) fn parse_double(bytes: &[u8]) -> Option<f64> {
    let number: f64 = std::str::from_utf8(bytes).ok()?.parse().ok()?;
    (!number.is_nan()).then_some(number)
}

/// Writes a number with as few digits as possible.
pub(crate) fn format_double(number: f64) -> String {
    if number.is_infinite() || number.is_nan() || number == 0.0 {
        return number.to_string().to_ascii_lowercase();
    }
    if number.fract() == 0.0 && number.abs() < 4_611_686_018_427_387_904.0 {
        #[allow(clippy::cast_possible_truncation)] // It has just been checked.
        return (number as i64).to_string();
    }
    let text = format!("{number:e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    let digits = i32::try_from(digits).unwrap_or(0);
    let last = exponent - digits + 1;
    if (last >= 0 && exponent < digits + 7) || (last < 0 && (last > -7 || exponent.abs() < 4)) {
        return number.to_string();
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{}", exponent.abs())
}

/// Adds two numbers in decimal if possible, so that 0.1 + 0.2 is 0.3. Returns
/// nothing if the result is not finite.
pub(crate) fn add_decimal(a: &str, b: &str) -> Option<String> {
    if let (Some((a, a_places)), Some((b, b_places))) = (decimal(a), decimal(b)) {
        let places = a_places.max(b_places);
        let scale = |n: i128, by: u32| n.checked_mul(10_i128.checked_pow(places - by)?);
        let sum = scale(a, a_places).zip(scale(b, b_places));
        if let Some(sum) = sum.and_then(|(a, b)| a.checked_add(b)) {
            return Some(write_decimal(sum, places));
        }
    }
    let sum = a.parse::<f64>().ok()? + b.parse::<f64>().ok()?;
    sum.is_finite().then(|| sum.to_string())
}

/// Reads a number as an integer and how many of its digits are decimals.
fn decimal(text: &str) -> Option<(i128, u32)> {
    let (text, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let number: i128 = format!("{whole}{fraction}").parse().ok()?;
    let places = i32::try_from(fraction.len())
        .ok()?
        .checked_sub(exponent.parse().ok()?)?;
    match u32::try_from(places) {
        Ok(places) => (places <= 17).then_some((number, places)),
        Err(_) => Some((
            number.checked_mul(10_i128.checked_pow(places.unsigned_abs())?)?,
            0,
        )),
    }
}

fn write_decimal(number: i128, places: u32) -> String {
    let places = places as usize;
    let sign = if number < 0 { "-" } else { "" };
    let digits = format!("{:0>1$}", number.unsigned_abs(), places + 1);
    let (whole, fraction) = digits.split_at(digits.len() - places);
    let fraction = fraction.trim_end_matches('0');
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{whole}{point}{fraction}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_have_a_single_form() {
        assert_eq!(parse_int(b"-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_int(b"0"), Some(0));
        for bad in [
            "",
            "-",
            "+1",
            "01",
            "-0",
            " 1",
            "1 ",
            "9223372036854775808",
            "1.0",
        ] {
            assert_eq!(parse_int(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn doubles_are_short() {
        for (number, text) in [
            (3.0, "3"),
            (-0.5, "-0.5"),
            (0.1, "0.1"),
            (1e15, "1000000000000000"),
            (1e17, "100000000000000000"),
            (100_000_000_000_000_992.0, "100000000000000992"),
            (1e21, "1e+21"),
            (1.5e300, "1.5e+300"),
            (1e-7, "1e-7"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            assert_eq!(format_double(number), text);
        }
    }

    #[test]
    fn decimals_are_exact() {
        for (a, b, sum) in [
            ("0.1", "0.2", "0.3"),
            ("10.50", "0.1", "10.6"),
            ("-0.05", "0.05", "0"),
            ("1", "-1.25", "-0.25"),
            ("5.0e3", "200", "5200"),
            ("4.5", "1e17", "100000000000000004.5"),
            ("1.5e-3", "1", "1.0015"),
        ] {
            assert_eq!(add_decimal(a, b).as_deref(), Some(sum));
        }
        assert_eq!(add_decimal("1e308", "1e308"), None);
    }
}

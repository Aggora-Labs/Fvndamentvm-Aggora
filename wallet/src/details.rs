//! Story 22.14 (D-836, L16): **`--details-stdin`.** A command's arguments are visible to every other user of the machine while it runs (`ps`) and a shell may keep
//! them. For `send` (`to`, `amount`, `city`) and `award-pk` (`c`) the details come instead from standard input, one `KEY VALUE` line each, after the passphrase.
//! This module only parses; reading standard input is the CLI's. A refusal names the line's NUMBER and key, never its value (a value may be an address or an amount).
use zeroize::Zeroizing;

/// The details a command read from standard input. Each value is wiped when it is dropped.
#[derive(Default)]
pub struct Details {
    pub to: Option<Zeroizing<String>>,
    pub amount: Option<Zeroizing<String>>,
    pub city: Option<Zeroizing<String>>,
    pub c: Option<Zeroizing<String>>,
}

/// A `Debug` that shows which lines were given and never a value.
impl std::fmt::Debug for Details {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Details {{ to: {}, amount: {}, city: {}, c: {} }}", self.to.is_some(), self.amount.is_some(), self.city.is_some(), self.c.is_some())
    }
}

/// The keys `cmd` takes: (key, required).
fn keys_of(cmd: &str) -> Option<&'static [(&'static str, bool)]> {
    match cmd {
        "send" => Some(&[("to", true), ("amount", true), ("city", false)]),
        "award-pk" => Some(&[("c", true)]),
        _ => None,
    }
}

/// A key that may be printed back: short and made of the characters a key is made of. Anything else is probably a value pasted without its key.
fn printable(key: &str) -> Option<&str> {
    (key.len() <= 12 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')).then_some(key)
}

/// Parses the lines of `text` for the command `cmd` (`send` or `award-pk`). Reading stops at the first empty line. One space separates the key from its value.
pub fn parse_details(cmd: &str, text: &str) -> Result<Details, String> {
    let keys = keys_of(cmd).ok_or_else(|| "--details-stdin applies only to send and award-pk".to_string())?;
    let mut out = Details::default();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        let Some((key, value)) = line.split_once(' ') else {
            return Err(format!("--details-stdin: line {n} is not `KEY VALUE` (one space between the key and its value); its text is not shown"));
        };
        let shown = printable(key);
        let named = || shown.map_or_else(|| "an unknown key".to_string(), |k| format!("key `{k}`"));
        if !keys.iter().any(|(k, _)| *k == key) {
            return Err(format!("--details-stdin: line {n} has {} that {cmd} does not take (it takes: {})", named(), keys.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")));
        }
        if value.is_empty() {
            return Err(format!("--details-stdin: line {n}: key `{key}` has an empty value"));
        }
        let slot = match key {
            "to" => &mut out.to,
            "amount" => &mut out.amount,
            "city" => &mut out.city,
            _ => &mut out.c,
        };
        if slot.is_some() {
            return Err(format!("--details-stdin: line {n}: key `{key}` is given twice"));
        }
        *slot = Some(Zeroizing::new(value.to_string()));
    }
    for (key, required) in keys {
        let present = match *key {
            "to" => out.to.is_some(),
            "amount" => out.amount.is_some(),
            "city" => out.city.is_some(),
            _ => out.c.is_some(),
        };
        if *required && !present {
            return Err(format!("--details-stdin: no line for key `{key}`, which {cmd} needs"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_lines_are_read_and_city_is_optional() {
        let d = parse_details("send", "to agc1abc\namount 100\ncity 3\n").unwrap();
        assert_eq!(d.to.as_deref().map(String::as_str), Some("agc1abc"));
        assert_eq!(d.city.as_deref().map(String::as_str), Some("3"));
        assert!(parse_details("send", "to x\namount 1").unwrap().city.is_none());
    }

    #[test]
    fn reading_stops_at_an_empty_line() {
        let d = parse_details("send", "to x\namount 1\n\nbogus line").unwrap();
        assert_eq!(d.amount.as_deref().map(String::as_str), Some("1"));
    }

    #[test]
    fn each_refusal_names_its_line_and_never_its_value() {
        let secret = "UNIQUEMARKER";
        for text in [
            format!("to {secret}\nto {secret}\namount 1"),
            format!("to {secret}\nbogus {secret}\namount 1"),
            format!("to {secret}\n{secret} 1\namount 1"),
            format!("to {secret}\n{secret}"),
            format!("to {secret}"),
            "to \namount 1".to_string(),
        ] {
            let e = parse_details("send", &text).unwrap_err();
            assert!(!e.contains(secret), "{e}");
        }
        assert!(parse_details("send", "to x\nto y\namount 1").unwrap_err().contains("line 2"));
        assert!(parse_details("send", "amount 1").unwrap_err().contains("`to`"));
        assert!(parse_details("award-pk", "to x").unwrap_err().contains("line 1"));
        assert!(parse_details("status", "").unwrap_err().contains("applies only to send and award-pk"));
    }

    #[test]
    fn award_pk_takes_c() {
        assert_eq!(parse_details("award-pk", "c ab12").unwrap().c.as_deref().map(String::as_str), Some("ab12"));
    }
}

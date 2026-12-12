//! Phone-number normalization shared by adapters and the index writer.
//!
//! Old phonebooks store the same person as `01515997771897`,
//! `+551111999990000`, `997771897` or `5511999990000`. These helpers produce
//! one canonical form plus the lookup variants needed to match contact maps.

/// Digits only (drops `+`, spaces, dashes, parentheses...).
pub fn phone_digits(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Canonical Phone number: country-coded when the input looks Brazilian
/// (`10`/`11` local digits get the `55` prefix, overlong phonebook variants are
/// reduced to their last 11 digits).
pub fn canonical_phone(raw: &str) -> Option<String> {
    let digits = phone_digits(raw);
    if digits.is_empty() {
        return None;
    }
    let had_trunk_prefix = digits.starts_with('0');
    let stripped = digits.trim_start_matches('0');
    let stripped = if stripped.is_empty() {
        digits.as_str()
    } else {
        stripped
    };
    // `0` + area code + full local number (old phonebook style) -> keep the local number.
    if had_trunk_prefix && stripped.len() > 11 {
        let tail = &stripped[stripped.len() - 11..];
        return Some(format!("55{}", tail));
    }
    if stripped.len() == 12 || stripped.len() == 13 {
        return Some(stripped.to_string());
    }
    if stripped.len() == 10 || stripped.len() == 11 {
        return Some(format!("55{}", stripped));
    }
    if stripped.len() > 13 {
        if stripped.starts_with("55") {
            let tail = &stripped[stripped.len() - 11..];
            return Some(format!("55{}", tail));
        }
        // Not a Brazilian number (e.g. a LID or an international number): keep as-is.
        return Some(stripped.to_string());
    }
    Some(stripped.to_string())
}

/// All keys a contact map may be stored under for `raw`: the canonical
/// number, the local number (without `55`), and the last 8/9 digits.
pub fn phone_variants(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let digits = phone_digits(raw);
    if digits.is_empty() {
        return out;
    }
    let stripped = digits.trim_start_matches('0').to_string();
    for key in [digits.clone(), stripped.clone()] {
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    if let Some(canon) = canonical_phone(raw) {
        if !out.contains(&canon) {
            out.push(canon.clone());
        }
        if let Some(local) = canon.strip_prefix("55")
            && !out.contains(&local.to_string())
        {
            out.push(local.to_string());
        }
    }
    let last = out
        .iter()
        .max_by_key(|k| k.len())
        .cloned()
        .unwrap_or_default();
    for n in [8usize, 9] {
        if last.len() > n {
            let tail = last[last.len() - n..].to_string();
            if !out.contains(&tail) {
                out.push(tail);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canonical_phone_variants() {
        for raw in [
            "01111999990000",
            "+551111999990000",
            "+55 11 99999-0000",
            "5511999990000",
            "11999990000",
        ] {
            assert_eq!(
                canonical_phone(raw).as_deref(),
                Some("5511999990000"),
                "{raw}"
            );
        }
        assert_eq!(canonical_phone("27547").as_deref(), Some("27547"));
        assert_eq!(canonical_phone("abc"), None);

        let variants = phone_variants("01111999990000");
        assert!(variants.contains(&"5511999990000".to_string()));
        assert!(variants.contains(&"11999990000".to_string()));
        assert!(variants.contains(&"99990000".to_string()));
    }
}

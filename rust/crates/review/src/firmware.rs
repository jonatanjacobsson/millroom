//! The version in a MASSO software text: `5-Axis v5.09`, `v5.110`, `6.00.04b`.

/// The first number with a decimal point, as (major, minor, patch). `5-Axis` alone is not a version.
pub fn version(text: &str) -> Option<[u32; 3]> {
    let is_part = |s: &str| !s.is_empty() && s.len() < 9;
    for word in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        let parts: Vec<&str> = word.trim_end_matches('.').split('.').collect();
        if parts.len() >= 2 && parts.iter().all(|p| is_part(p)) {
            let n = |i: usize| parts.get(i).and_then(|p| p.parse().ok()).unwrap_or(0);
            return Some([n(0), n(1), n(2)]);
        }
    }
    None
}

/// Unknown software does not count as V6.
pub fn is_v6(text: &str) -> bool {
    version(text).is_some_and(|v| v[0] >= 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_from_every_known_text() {
        for (text, want) in [
            ("5-Axis v5.09", Some([5, 9, 0])),
            ("@5-Axis v5.09", Some([5, 9, 0])),
            ("v5.110", Some([5, 110, 0])),
            ("6.00.04b", Some([6, 0, 4])),
            ("5-Axis v6.00.04b PUBLIC BETA", Some([6, 0, 4])),
            ("5-Axis", None),
            ("6", None),
            ("v6.", None),
            ("", None),
        ] {
            assert_eq!(version(text), want, "{text}");
        }
        assert!(version("v5.13") > version("v5.09") && version("v5.100b") > version("v5.13"));
        assert!(is_v6("6.00.04b") && !is_v6("5-Axis v5.110") && !is_v6("6-Axis"));
    }
}

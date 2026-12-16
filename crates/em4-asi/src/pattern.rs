//! Wildcard byte signatures and the "exactly one hit" discipline.
//!
//! Every anchor the recogniser relies on is a signature of the compiler's
//! output for one engine function. Searches are limited to executable
//! sections so data that happens to look like code is never matched, and a
//! signature must hit **exactly once**: zero means "not this build", more than
//! one means the code is ambiguous. Either way the caller refuses to patch.

use crate::error::{Error, Result};
use crate::image::Image;

/// A signature such as `"A1 ?? ?? ?? ?? 68 AB AA AA 3F"`; `??` matches any byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    items: Vec<Option<u8>>,
}

impl Pattern {
    /// Parses a space separated hex signature. Panics on malformed input:
    /// signatures are compile-time constants, so a typo is a programming error
    /// caught by the unit tests, never a runtime condition.
    pub fn new(signature: &str) -> Self {
        let items = signature
            .split_whitespace()
            .map(|t| match t {
                "??" => None,
                hex => Some(u8::from_str_radix(hex, 16).expect("invalid hex byte in signature")),
            })
            .collect::<Vec<_>>();
        assert!(!items.is_empty(), "empty signature");
        assert!(
            items[0].is_some(),
            "a signature must start with a concrete byte"
        );
        Self { items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Whether the signature matches `data` starting at index `at`.
    pub fn matches_at(&self, data: &[u8], at: usize) -> bool {
        match data.get(at..at + self.items.len()) {
            Some(window) => self
                .items
                .iter()
                .zip(window)
                .all(|(want, got)| want.is_none_or(|w| w == *got)),
            None => false,
        }
    }

    /// RVAs of every match inside the image's executable sections, ascending.
    pub fn find_all(&self, image: &Image) -> Vec<u32> {
        let first = self.items[0].unwrap_or(0);
        let mut hits = Vec::new();
        for section in image.sections().iter().filter(|s| s.executable()) {
            let Ok(data) = image.slice(section.rva, section.size as usize) else {
                continue;
            };
            let last = data.len().saturating_sub(self.items.len());
            if data.len() < self.items.len() {
                continue;
            }
            for at in 0..=last {
                if data[at] == first && self.matches_at(data, at) {
                    hits.push(section.rva + at as u32);
                }
            }
        }
        hits.sort_unstable();
        hits.dedup();
        hits
    }
}

/// Reduces a list of candidate hits to the single one, or explains why not.
pub fn exactly_one(what: &str, mut hits: Vec<u32>) -> Result<u32> {
    hits.sort_unstable();
    hits.dedup();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(Error::not_recognised(format!("{what}: no match"))),
        many => Err(Error::not_recognised(format!(
            "{what}: {} matches (ambiguous)",
            many.len()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_match_any_byte() {
        let p = Pattern::new("A1 ?? 68");
        assert!(p.matches_at(&[0xA1, 0x77, 0x68], 0));
        assert!(!p.matches_at(&[0xA1, 0x77, 0x69], 0));
        assert!(!p.matches_at(&[0xA1, 0x77], 0));
        assert_eq!(p.len(), 3);
    }

    #[test]
    fn exactly_one_rejects_zero_and_many() {
        assert_eq!(exactly_one("x", vec![5, 5]).unwrap(), 5);
        assert!(exactly_one("x", vec![]).is_err());
        let err = exactly_one("x", vec![1, 2]).unwrap_err();
        assert!(err.message.contains("ambiguous"));
    }

    #[test]
    #[should_panic]
    fn leading_wildcard_is_rejected() {
        Pattern::new("?? 90");
    }
}

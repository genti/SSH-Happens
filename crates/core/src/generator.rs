//! Random passwords and passphrases, with their exact entropy.

use rand::RngExt;
use zeroize::Zeroizing;

use crate::{Result, Secret, error::invalid};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
const AMBIGUOUS: &str = "0O1lI|`'\"";

/// EFF large wordlist (CC BY 3.0 US), see `assets/README.md`.
const WORDLIST: &str = include_str!("../assets/eff_large_wordlist.txt");

pub const LENGTH_RANGE: std::ops::RangeInclusive<usize> = 4..=256;
pub const WORDS_RANGE: std::ops::RangeInclusive<usize> = 3..=20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasswordOptions {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
}

impl Default for PasswordOptions {
    fn default() -> Self {
        Self {
            length: 20,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassphraseOptions {
    pub words: usize,
    pub separator: String,
    pub capitalize: bool,
    /// Appends a digit to one word.
    pub digit: bool,
}

impl Default for PassphraseOptions {
    fn default() -> Self {
        Self {
            words: 6,
            separator: "-".into(),
            capitalize: false,
            digit: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Generated {
    pub value: Secret,
    pub entropy_bits: f64,
}

impl PasswordOptions {
    fn sets(&self) -> Vec<Vec<char>> {
        [
            (self.lowercase, LOWER),
            (self.uppercase, UPPER),
            (self.digits, DIGITS),
            (self.symbols, SYMBOLS),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, set)| {
            set.chars()
                .filter(|c| !self.exclude_ambiguous || !AMBIGUOUS.contains(*c))
                .collect()
        })
        .collect()
    }
}

/// log2 of the number of strings of `length` that use every set at least once
/// (inclusion-exclusion over the missing sets).
fn entropy_bits(sizes: &[usize], length: usize) -> f64 {
    let total: usize = sizes.iter().sum();
    let fraction: f64 = (0..1u32 << sizes.len())
        .map(|mask| {
            let missing: usize = (0..sizes.len())
                .filter(|i| mask & (1 << i) != 0)
                .map(|i| sizes[i])
                .sum();
            let sign = if mask.count_ones() % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            sign * ((total - missing) as f64 / total as f64).powi(length as i32)
        })
        .sum();
    length as f64 * (total as f64).log2() + fraction.log2()
}

/// A password that contains at least one character of each selected set.
pub fn password(options: &PasswordOptions) -> Result<Generated> {
    let sets = options.sets();
    if sets.is_empty() {
        return Err(invalid("choose at least one character set"));
    }
    if !LENGTH_RANGE.contains(&options.length) {
        return Err(invalid("the length must be between 4 and 256"));
    }
    let pool: Vec<char> = sets.concat();
    let mut rng = rand::rng();
    // Rejecting whole candidates keeps the valid passwords equally likely.
    let value = loop {
        let mut candidate = Zeroizing::new(String::with_capacity(options.length));
        for _ in 0..options.length {
            candidate.push(pool[rng.random_range(0..pool.len())]);
        }
        if sets
            .iter()
            .all(|s| candidate.chars().any(|c| s.contains(&c)))
        {
            break candidate;
        }
    };
    let sizes: Vec<usize> = sets.iter().map(Vec::len).collect();
    Ok(Generated {
        value: Secret::new(value.as_str()),
        entropy_bits: entropy_bits(&sizes, options.length),
    })
}

pub fn passphrase(options: &PassphraseOptions) -> Result<Generated> {
    if !WORDS_RANGE.contains(&options.words) {
        return Err(invalid("the number of words must be between 3 and 20"));
    }
    let list: Vec<&str> = WORDLIST.lines().collect();
    let mut rng = rand::rng();
    let digit_at = options.digit.then(|| rng.random_range(0..options.words));
    let mut value = Zeroizing::new(String::new());
    for index in 0..options.words {
        if index > 0 {
            value.push_str(&options.separator);
        }
        let word = list[rng.random_range(0..list.len())];
        if options.capitalize {
            let mut chars = word.chars();
            value.extend(chars.next().map(|c| c.to_ascii_uppercase()));
            value.push_str(chars.as_str());
        } else {
            value.push_str(word);
        }
        if digit_at == Some(index) {
            value.push(char::from(b'0' + rng.random_range(0..10u8)));
        }
    }
    let mut bits = options.words as f64 * (list.len() as f64).log2();
    if options.digit {
        bits += (10.0 * options.words as f64).log2();
    }
    Ok(Generated {
        value: Secret::new(value.as_str()),
        entropy_bits: bits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_respects_options() {
        let options = PasswordOptions {
            length: 8,
            exclude_ambiguous: true,
            ..Default::default()
        };
        for _ in 0..200 {
            let p = password(&options).unwrap().value;
            let p = p.expose();
            assert_eq!(p.chars().count(), 8);
            assert!(p.chars().any(|c| c.is_ascii_lowercase()));
            assert!(p.chars().any(|c| c.is_ascii_uppercase()));
            assert!(p.chars().any(|c| c.is_ascii_digit()));
            assert!(p.chars().any(|c| c.is_ascii_punctuation()));
            assert!(!p.chars().any(|c| AMBIGUOUS.contains(c)));
        }
    }

    #[test]
    fn invalid_options() {
        let none = PasswordOptions {
            lowercase: false,
            uppercase: false,
            digits: false,
            symbols: false,
            ..Default::default()
        };
        assert!(password(&none).is_err());
        let short = PasswordOptions {
            length: 3,
            ..Default::default()
        };
        assert!(password(&short).is_err());
    }

    #[test]
    fn entropy_counts_only_valid_passwords() {
        // One set: exactly length * log2(size).
        assert!((entropy_bits(&[10], 6) - 6.0 * 10f64.log2()).abs() < 1e-9);
        // Two sets of 1 char, length 2: only "ab" and "ba".
        assert!((entropy_bits(&[1, 1], 2) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn passphrase_words_and_entropy() {
        assert_eq!(WORDLIST.lines().count(), 7776);
        let options = PassphraseOptions {
            words: 5,
            separator: " ".into(),
            capitalize: true,
            digit: true,
        };
        let g = passphrase(&options).unwrap();
        let words: Vec<&str> = g.value.expose().split(' ').collect();
        assert_eq!(words.len(), 5);
        assert!(
            words
                .iter()
                .all(|w| w.starts_with(|c: char| c.is_ascii_uppercase()))
        );
        assert_eq!(
            g.value
                .expose()
                .chars()
                .filter(char::is_ascii_digit)
                .count(),
            1
        );
        assert!(g.entropy_bits > 5.0 * 12.9);
    }
}

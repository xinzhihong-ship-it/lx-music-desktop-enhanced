//! Finds effects by what somebody half remembers: a few letters, initials, the maker, the kind in Chinese, or
//! a word with a wrong letter. `lx-shell-web/src/fuzzy.js` does the same for the page, `fuzzy-cases.tsv` holds
//! for both.

const KINDS: &str = include_str!("../assets/effect-kinds.tsv");

/// Letters and digits in small letters, with a mark where a word begins.
fn letters(s: &str) -> Vec<(char, bool)> {
    let mut all = vec![];
    let mut last = ' ';
    for c in s.chars() {
        if c.is_alphanumeric() {
            let first = !last.is_alphanumeric() || (c.is_uppercase() && !last.is_uppercase()) || (c.is_numeric() != last.is_numeric());
            all.extend(c.to_lowercase().enumerate().map(|(i, c)| (c, first && i == 0)));
        }
        last = c;
    }
    all
}
/// Every letter follows the one before it or begins a word.
fn initials(word: &[char], text: &[(char, bool)]) -> bool {
    let [first, rest @ ..] = word else { return true };
    if text.first().is_none_or(|t| t.0 != *first) {
        return false;
    }
    let text = &text[1..];
    initials(rest, text) || (1..text.len()).any(|i| text[i].1 && initials(rest, &text[i..]))
}
/// All letters in their order, not far apart.
fn scattered(word: &[char], text: &[(char, bool)]) -> bool {
    let mut left = word.iter();
    let mut next = left.next();
    for t in text.iter().take(word.len() * 2 + 1) {
        if next == Some(&t.0) {
            next = left.next();
        }
    }
    next.is_none()
}
/// The fewest wrong, missing or extra letters anywhere in the text.
fn wrong(word: &[char], text: &[(char, bool)]) -> usize {
    let mut row: Vec<usize> = (0..=word.len()).collect();
    let mut best = word.len();
    for t in text {
        let mut corner = 0;
        for i in 1..row.len() {
            let here = (corner + usize::from(word[i - 1] != t.0)).min(row[i] + 1).min(row[i - 1] + 1);
            corner = std::mem::replace(&mut row[i], here);
        }
        best = best.min(row[word.len()]);
    }
    best
}
fn one(word: &[char], text: &[(char, bool)]) -> Option<u32> {
    let whole = text.windows(word.len()).enumerate().filter(|(_, w)| w.iter().map(|t| &t.0).eq(word)).map(|(i, w)| if i == 0 { 0 } else if w[0].1 { 1 } else { 2 }).min();
    let from = |test: fn(&[char], &[(char, bool)]) -> bool| (0..text.len()).any(|i| text[i].1 && test(word, &text[i..]));
    whole.or_else(|| match word.len() {
        2.. if from(initials) => Some(4),
        3.. if from(scattered) => Some(6),
        5.. if wrong(word, text) <= word.len() / 5 => Some(8),
        _ => None,
    })
}
/// How well this fits: 0 is best, `None` does not fit. Every word has to be found somewhere.
pub fn fuzzy(looked_for: &str, name: &str, maker: &str, kind: &str) -> Option<u32> {
    let [name, maker, kind] = [name, maker, kind].map(letters);
    let mut sum = 0;
    for word in looked_for.split_whitespace() {
        let word: Vec<char> = letters(word).into_iter().map(|c| c.0).collect();
        if word.is_empty() {
            continue;
        }
        let said: String = word.iter().collect();
        let meant = || {
            let other = KINDS.lines().filter_map(|l| l.split_once('\t')).filter(|(chinese, _)| chinese.starts_with(&said)).flat_map(|(_, words)| words.split(','));
            other.map(|w| w.chars().collect::<Vec<_>>()).any(|w| [&name, &kind].iter().any(|t| one(&w, t).is_some_and(|n| n < 2))).then_some(5)
        };
        sum += [one(&word, &name), one(&word, &maker).map(|n| n + 3), one(&word, &kind).filter(|n| *n < 2).map(|n| n + 3), meant()].into_iter().flatten().min()?;
    }
    Some(sum)
}

#[test]
fn finds_what_was_meant() {
    for case in include_str!("../assets/fuzzy-cases.tsv").lines() {
        let [looked_for, name, maker, kind, yes] = case.split('\t').collect::<Vec<_>>()[..] else { panic!("{case}") };
        assert_eq!(fuzzy(looked_for, name, maker, kind).is_some(), yes == "y", "{case}");
    }
    // The name itself comes before a longer one, and before the maker.
    assert!(fuzzy("echo", "Echo", "", "") < fuzzy("echo", "Tape Echo", "", ""));
    assert!(fuzzy("echo", "Tape Echo", "", "") < fuzzy("echo", "Delay", "Echo Labs", ""));
}

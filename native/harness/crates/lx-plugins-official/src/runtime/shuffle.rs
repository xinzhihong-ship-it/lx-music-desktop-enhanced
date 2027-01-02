//! Shuffled playing: every song once before any comes again, and a way back.

#[derive(Clone, Default)]
pub(super) struct Shuffle {
    list: (String, usize),
    /// Played places of the list, in order.
    past: Vec<usize>,
    /// Which of them plays now.
    at: usize,
    planned: Option<usize>,
}
/// Where the song at `at` is after the one at `from` went to `to`.
pub(super) fn shifted(at: usize, from: usize, to: usize) -> usize {
    match at {
        _ if at == from => to,
        _ if from < at && at <= to => at - 1,
        _ if to <= at && at < from => at + 1,
        _ => at,
    }
}
impl Shuffle {
    /// Places of the list that played, in order.
    pub fn past(&self) -> &[usize] {
        &self.past
    }
    /// A song of a list begins.
    pub fn played(&mut self, list: &str, len: usize, index: usize) {
        self.planned = None;
        if self.list.0 != list || self.list.1 != len {
            *self = Self { list: (list.into(), len), past: vec![index], ..Default::default() };
        } else if self.past.get(self.at) == Some(&index) {
        } else if self.past.get(self.at + 1) == Some(&index) {
            self.at += 1;
        } else if self.at > 0 && self.past[self.at - 1] == index {
            self.at -= 1;
        } else {
            self.past.truncate(self.at + 1);
            self.past.push(index);
            self.at = self.past.len() - 1;
        }
    }
    /// A song went from one place to another. What was played stays played.
    pub fn moved(&mut self, list: &str, from: usize, to: usize) {
        self.list.0 = list.into();
        let shift = |at: &mut usize| *at = shifted(*at, from, to);
        self.past.iter_mut().for_each(shift);
        self.planned.iter_mut().for_each(shift);
    }
    /// The place that comes next. It stays the same until something is played.
    pub fn next(&mut self, current: usize, len: usize, random: impl FnOnce(usize) -> usize) -> usize {
        if let Some(next) = self.planned.filter(|i| *i < len) {
            return next;
        }
        let next = match self.past.get(self.at + 1).filter(|i| **i < len) {
            Some(next) => *next,
            None => {
                let mut left: Vec<usize> = {
                    let gone: std::collections::HashSet<_> = self.past.iter().collect();
                    (0..len).filter(|i| *i != current && !gone.contains(i)).collect()
                };
                if left.is_empty() {
                    self.past = vec![current];
                    self.at = 0;
                    left = (0..len).filter(|i| *i != current).collect();
                }
                match left.len() {
                    0 => current,
                    n => left[random(n) % n],
                }
            }
        };
        self.planned = Some(next);
        next
    }
    pub fn back(&self) -> Option<usize> {
        self.at.checked_sub(1).map(|i| self.past[i])
    }
}

#[test]
fn every_song_once_and_back_again() {
    let mut s = Shuffle::default();
    s.played("a", 5, 2);
    let mut heard = vec![2];
    for turn in 0..4 {
        let next = s.next(*heard.last().unwrap(), 5, |n| turn % n);
        assert_eq!(next, s.next(0, 5, |_| 0), "planned");
        s.played("a", 5, next);
        heard.push(next);
    }
    let mut all = heard.clone();
    all.sort();
    assert_eq!(all, [0, 1, 2, 3, 4]);
    // Back two songs and forward again.
    for i in [3, 2] {
        let back = s.back().unwrap();
        assert_eq!(back, heard[i]);
        s.played("a", 5, back);
    }
    assert_eq!(s.next(heard[2], 5, |_| 0), heard[3]);
    s.played("a", 5, heard[3]);
    s.played("a", 5, heard[4]);
    // All were heard, so it begins again with another one.
    let next = s.next(heard[4], 5, |_| 0);
    assert_ne!(next, heard[4]);
    s.played("b", 1, 0);
    assert_eq!((s.back(), s.next(0, 1, |_| 0)), (None, 0));
}

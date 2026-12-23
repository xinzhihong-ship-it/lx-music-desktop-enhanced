//! The same song on other platforms, by the rules of the original `musicSdk.findMusic`.
use super::find;
use crate::library::Song;

pub(crate) fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !"'.,，&\"、()（）`~-<>|/][!！".contains(*c)).collect::<String>().to_lowercase()
}
pub(crate) fn singers(text: &str) -> String {
    let mut all = text.split(['、', '&', ';', '；', '/', ',', '，', '|']).collect::<Vec<_>>();
    all.sort();
    plain(&all.join("、"))
}
pub(crate) fn seconds(text: &str) -> u64 {
    text.split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or(0))
}
struct Shape {
    name: String,
    singer: String,
    album: String,
    length: u64,
}
impl Shape {
    fn of(song: &Song) -> Self {
        Self { name: plain(&song.name), singer: singers(&song.artist), album: plain(&song.album), length: seconds(&song.length) }
    }
    fn like_name(&self, o: &Self) -> bool {
        self.name.contains(&o.name) || o.name.contains(&self.name)
    }
    fn like_singer(&self, o: &Self) -> bool {
        self.singer.is_empty() || self.singer.contains(&o.singer) || o.singer.contains(&self.singer)
    }
    /// The best of one platform's results.
    fn pick(&self, songs: Vec<Song>) -> Option<(Shape, Song)> {
        // An unknown length fits everything.
        let near = |o: &Shape| self.length == 0 || o.length == 0 || self.length.abs_diff(o.length) < 5;
        let mut all = songs.into_iter().map(|s| (Shape::of(&s), s)).filter(|(o, _)| near(o) && !o.name.is_empty()).collect::<Vec<_>>();
        let at = all
            .iter()
            .position(|(o, _)| o.name == self.name && self.like_singer(o))
            .or_else(|| all.iter().position(|(o, _)| o.singer == self.singer && self.like_name(o)))
            .or_else(|| all.iter().position(|(o, _)| (self.album.is_empty() || o.album == self.album) && self.like_singer(o) && self.like_name(o)))?;
        Some(all.swap_remove(at))
    }
    /// Smaller is closer.
    fn distance(&self, o: &Self) -> usize {
        let (name, singer, album, length) = (o.name == self.name, o.singer == self.singer, o.album == self.album, o.length == self.length);
        [singer && name && length, singer && name && album, singer && name, name && length, singer && length, length, name, singer, album]
            .iter()
            .position(|fits| *fits)
            .unwrap_or(9)
    }
}

/// At most one song per platform, the closest first. Blocks.
pub fn same_songs(song: &Song, platforms: &[String]) -> Vec<Song> {
    let shape = Shape::of(song);
    // Some platforms answer an empty search with their hits.
    if shape.name.is_empty() {
        return Vec::new();
    }
    let text = format!("{} {}", song.name.trim(), song.artist);
    let mut found = std::thread::scope(|s| {
        let all = platforms.iter().map(|p| s.spawn(|| find(p, text.trim(), 1).ok())).collect::<Vec<_>>();
        all.into_iter().filter_map(|t| shape.pick(t.join().ok()??.items)).collect::<Vec<_>>()
    });
    found.sort_by_key(|(o, _)| shape.distance(o));
    found.into_iter().map(|(_, song)| song).collect()
}

/// The same recording on one platform, or none if it is not sure: name and singer have to be right. Blocks.
pub fn surely_same(song: &Song, platform: &str) -> Option<Song> {
    same_songs(song, &[platform.into()]).into_iter().find(|found| sure(song, found))
}
fn sure(song: &Song, found: &Song) -> bool {
    let (want, have) = (Shape::of(song), Shape::of(found));
    !want.singer.is_empty() && want.distance(&have) <= 2
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(name: &str, artist: &str, length: &str, album: &str) -> Song {
        Song::from_info(serde_json::json!({"id": "kw_1", "source": "kw", "name": name, "singer": artist, "interval": length, "meta": {"songId": 1, "albumName": album}})).unwrap()
    }
    #[test]
    fn picks_the_song_and_not_a_cover_of_it() {
        let want = Shape::of(&song("起风了 (Live)", "周深、买辣椒", "05:12", "专辑"));
        let list = || vec![
            song("起风了", "周深", "03:00", ""),
            song("另一首", "周深", "05:12", ""),
            song("起风了Live", "别人", "05:12", ""),
            song("起风了（Live）", "买辣椒/周深", "05:10", ""),
        ];
        assert_eq!(want.pick(list()).unwrap().1.artist, "买辣椒/周深");
        assert_eq!(want.distance(&want.pick(list()).unwrap().0), 2);
        assert!(want.pick(list()[..3].to_vec()).is_none());
        assert_eq!(want.pick(vec![song("起风了", "周深", "05:11", "专辑")]).unwrap().1.name, "起风了");
        assert!(same_songs(&song("  ", "", "", ""), &["wy".into()]).is_empty());
    }
    #[test]
    fn only_the_same_recording_is_kept_elsewhere() {
        let want = song("起风了", "周深", "05:12", "专辑");
        assert!(sure(&want, &song("起风了", "周深", "05:11", "")));
        assert!(!sure(&want, &song("起风了 (Live)", "周深", "05:12", "专辑")));
        assert!(!sure(&want, &song("起风了", "别人", "05:12", "专辑")));
        assert!(!sure(&song("起风了", "", "05:12", ""), &song("起风了", "", "05:12", "")));
    }
    /// Live.
    #[test]
    #[ignore]
    fn finds_a_song_everywhere() {
        let all = ["wy", "tx", "kg", "kw", "mg"].map(String::from);
        for s in same_songs(&song("孤勇者", "陈奕迅", "04:16", ""), &all) {
            println!("{} {} - {} {}", s.info().unwrap()["source"], s.name, s.artist, s.length);
        }
        for platform in ["wy", "tx", "kg"] {
            println!("{platform} {:?}", surely_same(&song("孤勇者", "陈奕迅", "04:16", ""), platform).map(|s| s.name));
        }
    }
}

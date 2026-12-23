//! Numbers of playlists. Some platforms have larger ones than a page in a browser can count to, those travel as text.
use serde::{de::Error, Deserialize, Deserializer, Serializer};

const EXACT: u64 = 1 << 53;

pub fn serialize<S: Serializer>(id: &u64, s: S) -> Result<S::Ok, S::Error> {
    if *id < EXACT { s.serialize_u64(*id) } else { s.serialize_str(&id.to_string()) }
}
pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Number(u64),
        Text(String),
    }
    match Either::deserialize(d)? {
        Either::Number(id) => Ok(id),
        Either::Text(id) => id.parse().map_err(|_| D::Error::custom("not a number of a playlist")),
    }
}
#[test]
fn large_numbers_travel_as_text() {
    #[derive(serde::Serialize, Deserialize)]
    struct One(#[serde(with = "self")] u64);
    for (id, text) in [(7, "7"), (7195446751825002507, "\"7195446751825002507\"")] {
        assert_eq!(serde_json::to_string(&One(id)).unwrap(), text);
        assert_eq!(serde_json::from_str::<One>(text).unwrap().0, id);
    }
    assert!(serde_json::from_str::<One>("\"x\"").is_err());
}

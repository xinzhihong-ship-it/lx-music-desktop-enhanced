// rustc --edition=2021 --test assets/hevc/test-mpv.rs
#[path = "../../crates/lx-shell-web/src/clip_mpv.rs"]
#[allow(dead_code)]
mod clip_mpv;

#[test]
fn only_complete_video_fragments() {
    let mut data = Vec::new();
    for atom in [b"ftyp".as_slice(), b"moovhvcC", b"moof", b"mdat"] {
        data.extend(((atom.len() + 4) as u32).to_be_bytes());
        data.extend(atom);
    }
    assert!(clip_mpv::is_fragment(&data));
    for n in 0..data.len() {
        assert!(!clip_mpv::is_fragment(&data[..n]));
    }
    data.push(0);
    assert!(!clip_mpv::is_fragment(&data));
    data.pop();
    data[16] = 0;
    assert!(!clip_mpv::is_fragment(&data));
}

#[test]
fn bounds_before_decoder_load() {
    for (w, h, n) in [(0, 1, 1), (1920, 1080, 1), (160, 96, 241), (160, 96, 0)] {
        assert!(clip_mpv::decode(b"0000ftyp", w, h, n, |_| panic!()).is_err());
    }
}

// Point LX_MPV_TEST_CLIP at the synthetic 75-frame 160x96 HEVC test pattern.
#[test]
#[ignore]
fn backpressure_preserves_frames() {
    let data = std::fs::read(std::env::var("LX_MPV_TEST_CLIP").unwrap()).unwrap();
    let mut frames = std::collections::HashSet::new();
    clip_mpv::decode(&data, 160, 96, 75, |rgba| {
        assert_eq!(rgba.len(), 160 * 96 * 4);
        assert!(frames.insert(rgba.to_vec()));
        if frames.len() == 4 {
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
        true
    }).unwrap();
    assert_eq!(frames.len(), 75);
}

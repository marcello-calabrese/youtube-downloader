//! Rules R1 to R4: reading links.

use youtube_downloader::error::AppError;
use youtube_downloader::link::parse_link;

const ID: &str = "jNQXAC9IVRw";

/// Asserts that `input` is read as the video `ID`.
fn assert_video(input: &str) {
    match parse_link(input) {
        Ok(id) => assert_eq!(id.as_str(), ID, "input: {input}"),
        Err(error) => panic!("{input} was rejected: {error:?}"),
    }
}

/// Asserts that every input is rejected with `Invalid`.
fn assert_invalid(inputs: &[&str]) {
    for input in inputs {
        assert_eq!(parse_link(input), Err(AppError::Invalid), "input: {input}");
    }
}

#[test]
fn rule_1_accepts_spaces_any_case_and_a_missing_scheme() {
    for input in [
        "  https://www.youtube.com/watch?v=jNQXAC9IVRw \r\n",
        "http://www.youtube.com/watch?v=jNQXAC9IVRw",
        "HTTPS://WWW.YouTube.COM/watch?v=jNQXAC9IVRw",
        "youtube.com/watch?v=jNQXAC9IVRw",
    ] {
        assert_video(input);
    }
}

#[test]
fn rule_1_rejects_other_schemes_userinfo_and_ports() {
    assert_invalid(&[
        "ftp://www.youtube.com/watch?v=jNQXAC9IVRw",
        "file://youtu.be/jNQXAC9IVRw",
        "https://user@www.youtube.com/watch?v=jNQXAC9IVRw",
        "https://user:pass@www.youtube.com/watch?v=jNQXAC9IVRw",
        "https://www.youtube.com:443/watch?v=jNQXAC9IVRw",
    ]);
}

#[test]
fn rule_2_accepts_every_host_and_path() {
    for host in [
        "youtube.com",
        "www.youtube.com",
        "m.youtube.com",
        "music.youtube.com",
    ] {
        for path in ["watch?v=", "shorts/", "embed/", "live/"] {
            assert_video(&format!("https://{host}/{path}{ID}"));
        }
    }
    assert_video("https://youtu.be/jNQXAC9IVRw");
    assert_video("https://www.youtu.be/jNQXAC9IVRw");
}

#[test]
fn rule_2_ignores_other_parameters_and_the_fragment() {
    for input in [
        "https://www.youtube.com/watch?list=PL1&v=jNQXAC9IVRw",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&list=PL1&index=2&t=3&si=abc",
        "https://youtu.be/jNQXAC9IVRw?list=RDx&t=3",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw#t=3",
        "https://youtu.be/jNQXAC9IVRw#v=other",
    ] {
        assert_video(input);
    }
}

#[test]
fn rule_2_ignores_a_parameter_holding_a_url_when_the_scheme_is_missing() {
    // R1 allows a missing scheme, so this "://" belongs to an ignored parameter.
    assert_video("youtube.com/watch?v=jNQXAC9IVRw&next=https://example.com");
}

#[test]
fn rule_2_first_v_parameter_wins() {
    assert_video("https://www.youtube.com/watch?v=jNQXAC9IVRw&v=dQw4w9WgXcQ");
    assert_invalid(&["https://www.youtube.com/watch?v=short&v=jNQXAC9IVRw"]);
}

#[test]
fn rule_2_allows_only_one_trailing_slash() {
    assert_video("https://youtu.be/jNQXAC9IVRw/");
    assert_video("https://www.youtube.com/shorts/jNQXAC9IVRw/");
    assert_invalid(&[
        "https://youtu.be/jNQXAC9IVRw//",
        "https://www.youtube.com/shorts/jNQXAC9IVRw/extra",
    ]);
}

#[test]
fn rule_2_rejects_ids_of_the_wrong_shape() {
    assert_invalid(&[
        "https://youtu.be/jNQXAC9IVR",
        "https://youtu.be/jNQXAC9IVRwx",
        "https://youtu.be/jNQXAC9IVR.",
        "https://youtu.be/jNQXAC9IVR%",
        // 11 bytes, but the last character is not ASCII.
        "https://youtu.be/jNQXAC9IVè",
    ]);
}

#[test]
fn rule_3_url_is_always_the_canonical_one() {
    let id = parse_link("youtube.com/shorts/aqz-KE-bpKQ?si=tracking").expect("a valid link");

    assert_eq!(id.as_str(), "aqz-KE-bpKQ");
    assert_eq!(id.url(), "https://www.youtube.com/watch?v=aqz-KE-bpKQ");
}

#[test]
fn rule_4_blank_text_is_empty() {
    for input in ["", "   ", "\r\n\t"] {
        assert_eq!(parse_link(input), Err(AppError::Empty));
    }
}

#[test]
fn rule_4_playlist_links_have_their_own_error() {
    for input in [
        "https://www.youtube.com/playlist?list=PL1",
        "https://music.youtube.com/playlist?list=PL1",
        "https://www.youtube.com/watch?list=PL1",
    ] {
        assert_eq!(parse_link(input), Err(AppError::Playlist), "input: {input}");
    }
}

#[test]
fn rule_4_everything_else_is_invalid() {
    assert_invalid(&[
        "https://www.youtube.com/watch?v=short",
        "https://youtube.com.evil.com/watch?v=jNQXAC9IVRw",
        "https://evil.com/youtu.be/jNQXAC9IVRw",
        "--version",
        "jNQXAC9IVRw",
        "https://www.youtube.com/",
        "https://www.youtube.com/watch",
        "https://www.youtube.com/@channel",
        "https://vimeo.com/playlist?list=PL1",
    ]);
}

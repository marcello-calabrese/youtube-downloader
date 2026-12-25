//! Rule R33: which controls are enabled in each state (also R17 and R20).

use youtube_downloader::state::{Controls, Phase, controls};

/// All combinations of `audio_only` and `has_subtitles`.
const FLAGS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];

const ALL_OFF: Controls = Controls {
    link: false,
    paste: false,
    name: false,
    folder: false,
    quality: false,
    audio: false,
    subtitles: false,
    download: false,
    cancel: false,
};

#[test]
fn rule_33_everything_is_off_without_tools_and_while_cancelling() {
    for (audio_only, has_subtitles) in FLAGS {
        for phase in [Phase::ToolsMissing, Phase::Cancelling] {
            let actual = controls(phase, audio_only, has_subtitles);
            assert_eq!(actual, ALL_OFF, "{phase:?}");
        }
    }
}

#[test]
fn rule_33_and_22_only_cancel_works_while_downloading() {
    let expected = Controls {
        cancel: true,
        ..ALL_OFF
    };

    for (audio_only, has_subtitles) in FLAGS {
        let actual = controls(Phase::Downloading, audio_only, has_subtitles);
        assert_eq!(actual, expected);
    }
}

#[test]
fn rule_33_empty_and_loading_allow_the_general_options() {
    for (audio_only, has_subtitles) in FLAGS {
        let expected = Controls {
            link: true,
            paste: true,
            folder: true,
            quality: !audio_only,
            audio: true,
            ..ALL_OFF
        };
        for phase in [Phase::Empty, Phase::Loading] {
            let actual = controls(phase, audio_only, has_subtitles);
            assert_eq!(actual, expected, "{phase:?}");
        }
    }
}

#[test]
fn rule_33_ready_allows_everything_but_cancel() {
    for (audio_only, has_subtitles) in FLAGS {
        let expected = Controls {
            link: true,
            paste: true,
            name: true,
            folder: true,
            // R17: no quality choice for audio. R20: no switch without tracks.
            quality: !audio_only,
            audio: true,
            subtitles: has_subtitles,
            download: true,
            cancel: false,
        };
        let actual = controls(Phase::Ready, audio_only, has_subtitles);
        assert_eq!(actual, expected);
    }
}

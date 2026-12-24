//! The Download page: link bar, preview, options and action bar.

use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    progress::Progress as ProgressBar,
    select::Select,
    skeleton::Skeleton,
    switch::Switch,
    tooltip::Tooltip,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, FontWeight, ObjectFit, SharedString, Window, black, div, img, px, white,
};
use youtube_downloader::command::Quality;
use youtube_downloader::media::format_duration;
use youtube_downloader::state::{Controls, Phase};

use super::{Downloader, Status};

/// Width of the options card.
const OPTIONS_WIDTH: f32 = 360.;

const QUALITIES: [(Quality, &str, &str); 4] = [
    (Quality::Best, "quality-best", "Best"),
    (Quality::P1080, "quality-1080", "1080p"),
    (Quality::P720, "quality-720", "720p"),
    (Quality::P480, "quality-480", "480p"),
];

/// An empty card: white (or dark) surface with a thin border.
fn card(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .bg(theme.group_box)
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius_lg)
}

/// A small semibold caption above a control.
fn field(label: &'static str, control: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_1p5()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(control)
}

/// A label with a switch at the right.
fn switch_row(label: &'static str, switch: Switch) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .child(label)
        .child(switch.accessibility_label(label))
}

impl Downloader {
    pub(super) fn download_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let controls = self.controls();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(self.link_bar(controls, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_4()
                    .child(self.preview(window, cx))
                    .child(self.options(controls, cx)),
            )
            .child(self.action_bar(controls, cx))
    }

    fn link_bar(&self, controls: Controls, cx: &mut Context<Self>) -> Div {
        card(cx)
            .h(px(56.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .child(Icon::new(IconName::Globe).text_color(cx.theme().muted_foreground))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.url)
                        .appearance(false)
                        .cleanable(controls.link)
                        .disabled(!controls.link),
                ),
            )
            .child(
                Button::new("paste")
                    .outline()
                    .icon(IconName::Copy)
                    .label("Paste")
                    .disabled(!controls.paste)
                    .on_click(cx.listener(|this, _, window, cx| this.paste(window, cx))),
            )
    }

    fn preview(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        // A 16:9 picture as wide as the card; it shrinks if the window is too low.
        let width = window.viewport_size().width - px(OPTIONS_WIDTH + 48. + 16. + 32. + 2.);
        let height = width * (9. / 16.);
        let picture = div()
            .w_full()
            .h(height)
            .min_h_0()
            .relative()
            .rounded(px(10.))
            .overflow_hidden();
        let base = card(cx)
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .overflow_hidden();
        let play = || {
            Icon::new(IconName::Play)
                .with_size(px(40.))
                .text_color(theme.muted_foreground)
        };

        if let Some(info) = &self.info {
            let thumbnail = match &self.thumbnail {
                Some(image) => picture.child(
                    img(image.clone())
                        .size_full()
                        .rounded(px(10.))
                        .object_fit(ObjectFit::Cover),
                ),
                None => picture
                    .bg(theme.muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(play()),
            };
            let badge = info.duration.map(|seconds| {
                div()
                    .absolute()
                    .bottom_2()
                    .right_2()
                    .px_2()
                    .py_0p5()
                    .rounded(px(6.))
                    .bg(black().opacity(0.78))
                    .text_color(white())
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format_duration(seconds))
            });
            base.child(thumbnail.children(badge))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .child(info.title.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(info.channel.clone()),
                )
        } else if self.phase == Phase::Loading {
            base.child(picture.child(Skeleton::new().size_full()))
                .child(Skeleton::new().flex_shrink_0().w_3_4().h_5())
                .child(Skeleton::new().flex_shrink_0().w_1_3().h_4())
        } else {
            base.items_center().justify_center().child(play()).child(
                div()
                    .text_color(theme.muted_foreground)
                    .child("Your video will appear here"),
            )
        }
    }

    fn options(&self, controls: Controls, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let audio_only = self.settings.audio_only;
        let suffix = if audio_only { ".m4a" } else { ".mp4" };
        let name = Input::new(&self.name)
            .disabled(!controls.name)
            .suffix(div().text_color(theme.muted_foreground).child(suffix));

        let folder_text: SharedString = self.settings.folder.as_ref().map_or_else(
            || "Choose a folder".into(),
            |folder| folder.display().to_string().into(),
        );
        let folder = Button::new("folder")
            .outline()
            .w_full()
            .disabled(!controls.folder)
            .tooltip(folder_text.clone())
            .accessibility_label(format!("Save to {folder_text}"))
            .child(
                div()
                    .w(px(OPTIONS_WIDTH - 70.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(IconName::Folder).small())
                    .child(div().flex_1().min_w_0().truncate().child(folder_text)),
            )
            .on_click(cx.listener(|this, _, window, cx| this.choose_folder(window, cx)));

        // Buttons rather than tabs, so that each choice can be reached with the Tab key.
        let quality = div()
            .flex()
            .gap_1()
            .p_1()
            .rounded(theme.radius)
            .bg(theme.muted)
            .children(QUALITIES.map(|(value, id, label)| {
                let selected = self.settings.quality == value;
                Button::new(id)
                    .ghost()
                    .small()
                    .flex_1()
                    .label(label)
                    .toggled(selected)
                    .disabled(!controls.quality)
                    .when(selected, |button| {
                        button
                            .bg(theme.group_box)
                            .border_1()
                            .border_color(theme.border)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_quality(value, cx)))
            }));

        let has_tracks = self.info.as_ref().is_some_and(|i| !i.subtitles.is_empty());
        let no_tracks = self.info.is_some() && !has_tracks;
        let subtitles_on = self.settings.subtitles && !no_tracks;

        card(cx)
            .id("options")
            .w(px(OPTIONS_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .overflow_y_scroll()
            .child(field("File name", name, cx))
            .child(field("Save to", folder, cx))
            .child(field("Quality", quality, cx))
            .child(switch_row(
                "Audio only",
                Switch::new("audio")
                    .checked(audio_only)
                    .disabled(!controls.audio)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.set_audio_only(*on, cx);
                    })),
            ))
            .child(switch_row(
                if no_tracks {
                    "No subtitles for this video"
                } else {
                    "Save subtitles"
                },
                Switch::new("subtitles")
                    .checked(subtitles_on)
                    .disabled(!controls.subtitles)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.set_subtitles(*on, cx);
                    })),
            ))
            .when(subtitles_on && has_tracks, |card| {
                card.child(
                    div().flex_shrink_0().child(
                        Select::new(&self.tracks)
                            .accessibility_label("Subtitle language")
                            .disabled(!controls.subtitles),
                    ),
                )
            })
    }

    /// The text at the left of the action bar.
    fn message(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let row = div().flex().items_center().gap_2().min_w_0();
        match &self.status {
            Status::Error(error) => {
                let text: SharedString = error.to_string().into();
                let full = text.clone();
                row.text_color(theme.danger)
                    .child(Icon::new(IconName::CircleX).flex_shrink_0())
                    .child(
                        div()
                            .id("error")
                            .flex_1()
                            .min_w_0()
                            .line_clamp(3)
                            .line_height(px(17.))
                            .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                            .child(text),
                    )
            }
            Status::Saved(file) => row
                .child(Icon::new(IconName::CircleCheck).text_color(theme.primary))
                .child(div().min_w_0().truncate().child(format!("Saved {file}"))),
            Status::None => row.child(match self.phase {
                Phase::Loading => "Looking up the video",
                Phase::Ready => "Ready to download",
                Phase::Empty | Phase::ToolsMissing | Phase::Downloading | Phase::Cancelling => {
                    "Paste a link to begin"
                }
            }),
        }
    }

    fn action_bar(&self, controls: Controls, cx: &mut Context<Self>) -> Div {
        let running = self.busy();
        let content = if running {
            let progress = self.progress.as_ref();
            let fraction = progress.and_then(|p| p.fraction);
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(progress.map_or("Preparing", |p| p.label))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .children(progress.map(|p| p.detail())),
                        ),
                )
                .child(
                    ProgressBar::new("progress")
                        .h(px(6.))
                        .loading(progress.is_none())
                        .value(fraction.unwrap_or(0.) * 100.),
                )
        } else {
            self.message(cx)
        };

        let button = match self.phase {
            Phase::Downloading => Button::new("cancel")
                .outline()
                .label("Cancel")
                .disabled(!controls.cancel)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_download(cx))),
            Phase::Cancelling => Button::new("cancel")
                .outline()
                .label("Cancelling")
                .disabled(true),
            Phase::ToolsMissing | Phase::Empty | Phase::Loading | Phase::Ready => {
                Button::new("download")
                    .primary()
                    .icon(IconName::ArrowDown)
                    .label("Download")
                    .disabled(!controls.download)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.start_download(window, cx);
                    }))
            }
        };

        card(cx)
            .h(px(72.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_4()
            .px_5()
            .child(div().flex_1().min_w_0().child(content))
            .child(button.large())
    }
}

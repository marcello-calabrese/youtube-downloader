//! The History page: earlier downloads, newest first.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, WindowExt,
    button::{Button, ButtonVariants},
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, SharedString, div, px};
use youtube_downloader::error::AppError;
use youtube_downloader::store::{HistoryEntry, MediaKind, can_open, utc_date};

use super::{Downloader, SaveJob, file_name};

/// What to do with a saved file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileAction {
    Play,
    Reveal,
}

fn icon_button(id: (&'static str, usize), icon: IconName, hint: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(icon)
        .tooltip(hint)
        .accessibility_label(hint)
}

impl Downloader {
    pub(super) fn history_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("History"),
            )
            .child(
                Button::new("clear")
                    .outline()
                    .label("Clear history")
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|_, _, window, cx| {
                        let this = cx.entity();
                        window.open_alert_dialog(cx, move |alert, _, _| {
                            let this = this.clone();
                            alert
                                .title("Clear history?")
                                .description("Your downloaded files will not be deleted.")
                                .confirm()
                                .cancel_text("Keep")
                                .ok_text("Clear")
                                .on_ok(move |_, _, cx| {
                                    this.update(cx, |this, cx| {
                                        this.history.clear();
                                        this.history_changed(cx);
                                    });
                                    true
                                })
                        });
                    })),
            );
        let error = self.history_error.as_ref().map(|error| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .text_color(theme.danger)
                .child(Icon::new(IconName::CircleX))
                .child(error.to_string())
        });

        let list = if self.history.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(theme.muted_foreground)
                .child(Icon::new(IconName::Inbox).with_size(px(40.)))
                .child("Nothing downloaded yet")
                .into_any_element()
        } else {
            let rows: Vec<Div> = self
                .history
                .iter()
                .enumerate()
                .map(|(index, entry)| self.history_row(index, entry, cx))
                .collect();
            div()
                .id("history")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(header)
            .children(error)
            .child(list)
    }

    fn history_row(&self, index: usize, entry: &HistoryEntry, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let kind = match entry.kind {
            MediaKind::Video => IconName::Play,
            MediaKind::Audio => IconName::File,
        };
        let details: SharedString = format!(
            "{} - {}",
            file_name(&entry.path),
            utc_date(entry.finished_at)
        )
        .into();
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().truncate().child(entry.title.clone()))
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(details),
            );
        let play = entry.path.clone();
        let reveal = entry.path.clone();

        div()
            .h(px(64.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .bg(theme.group_box)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius_lg)
            .child(Icon::new(kind).text_color(theme.muted_foreground))
            .child(text)
            .child(
                icon_button(("play", index), IconName::Play, "Play").on_click(cx.listener(
                    move |this, _, _, cx| this.open_file(play.clone(), FileAction::Play, cx),
                )),
            )
            .child(
                icon_button(("reveal", index), IconName::FolderOpen, "Show in folder").on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.open_file(reveal.clone(), FileAction::Reveal, cx);
                    }),
                ),
            )
            .child(
                icon_button(("remove", index), IconName::Close, "Remove from list").on_click(
                    cx.listener(move |this, _, _, cx| {
                        if index < this.history.len() {
                            this.history.remove(index);
                            this.history_changed(cx);
                        }
                    }),
                ),
            )
    }

    fn history_changed(&mut self, cx: &mut Context<Self>) {
        self.history_error = None;
        self.save(SaveJob::History(self.history.clone()));
        cx.notify();
    }

    /// Plays or shows a saved file, after checking it off the UI thread.
    fn open_file(&mut self, path: PathBuf, action: FileAction, cx: &mut Context<Self>) {
        let check = path.clone();
        let exists = cx.background_spawn(async move { can_open(&check) });
        cx.spawn(async move |this, cx| {
            let exists = exists.await;
            // An error here only means the window was closed meanwhile.
            let _ = this.update(cx, |this, cx| {
                this.history_error = None;
                if !exists {
                    this.history_error = Some(AppError::FileGone);
                } else {
                    match action {
                        FileAction::Play => cx.open_with_system(&path),
                        FileAction::Reveal => cx.reveal_path(&path),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

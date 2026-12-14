//! App-owned text receipts and the same explicit actions in Transfers history.
use super::*;
use freya::clipboard::Clipboard;
use peersus_core::model::TransferText;

#[derive(PartialEq)]
pub(crate) struct Overlay {
    pub link: Link,
    pub receipt: Progress,
    pub palette: Palette,
    pub form: view::Form,
    pub safe: view::SafeArea,
}

impl Component for Overlay {
    fn render(&self) -> impl IntoElement {
        let Some(received) = self.receipt.received_text() else {
            return rect().into_element();
        };
        let compact = self.form == view::Form::Compact;
        let palette = self.palette;
        let link = self.link.clone();
        let transfer = self.receipt.id.clone();
        let close = EventHandler::new(move |()| {
            link.send(Command::DismissReceivedText {
                transfer: transfer.clone(),
            });
        });
        back::use_back(true, close.clone());
        let inset = if compact { 10. } else { 18. };
        rect()
            .layer(Layer::OverlayLevel(8))
            .position(Position::new_global().top(0.).left(0.))
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .padding((
                self.safe.top + inset,
                self.safe.right + inset,
                self.safe.bottom + inset,
                self.safe.left + inset,
            ))
            .main_align(if compact {
                Alignment::end()
            } else {
                Alignment::center()
            })
            .cross_align(Alignment::center())
            .background((0, 0, 0, 160))
            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
            .on_touch_start(|e: Event<TouchEventData>| e.stop_propagation())
            .on_touch_move(|e: Event<TouchEventData>| e.stop_propagation())
            .on_touch_end(|e: Event<TouchEventData>| e.stop_propagation())
            .on_wheel(|e: Event<WheelEventData>| e.stop_propagation())
            .child(
                rect()
                    .width(Size::fill())
                    .max_width(Size::px(if compact { 520. } else { 680. }))
                    .height(Size::percent(if compact { 80. } else { 88. }))
                    .max_height(Size::px(560.))
                    .content(Content::flex())
                    .padding(if compact { 16. } else { 24. })
                    .spacing(14.)
                    .corner_radius(16.)
                    .background(palette.raised)
                    .border(
                        Border::new()
                            .fill(palette.receive)
                            .width(2.)
                            .alignment(BorderAlignment::Inner),
                    )
                    .child(
                        label()
                            .text(view::text_sender_in(
                                i18n::language(),
                                self.receipt.from.as_deref(),
                            ))
                            .color(palette.text)
                            .font_size(22.)
                            .font_weight(FontWeight::BOLD)
                            .max_lines(2),
                    )
                    .child(
                        rect()
                            .width(Size::fill())
                            .height(Size::flex(1.))
                            .padding(12.)
                            .corner_radius(10.)
                            .background(palette.surface)
                            .child(
                                ScrollView::new().child(
                                    label()
                                        .width(Size::fill())
                                        .text(received.text.as_str().to_owned())
                                        .color(palette.text)
                                        .font_size(16.),
                                ),
                            ),
                    )
                    .child(Actions {
                        link: self.link.clone(),
                        text: received.text.clone(),
                        palette,
                        stacked: compact,
                        close: Some(close),
                    }),
            )
            .into_element()
    }
}

#[derive(PartialEq)]
pub(crate) struct HistoryText {
    pub link: Link,
    pub receipt: Progress,
    pub palette: Palette,
}

impl Component for HistoryText {
    fn render(&self) -> impl IntoElement {
        let Some(received) = self.receipt.received_text() else {
            return rect();
        };
        let palette = self.palette;
        rect()
            .width(Size::fill())
            .padding(12.)
            .spacing(6.)
            .background(palette.surface)
            .corner_radius(10.)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(1.)
                    .alignment(BorderAlignment::Inner),
            )
            .child(
                label()
                    .text(view::text_sender_in(
                        i18n::language(),
                        self.receipt.from.as_deref(),
                    ))
                    .color(palette.text)
                    .font_size(15.)
                    .font_weight(FontWeight::BOLD)
                    .max_lines(1),
            )
            .child(
                label()
                    .text(view::text_preview(&received.text))
                    .color(palette.muted)
                    .font_size(14.)
                    .max_lines(2),
            )
            .child(Actions {
                link: self.link.clone(),
                text: received.text.clone(),
                palette,
                stacked: false,
                close: None,
            })
    }
}

#[derive(PartialEq)]
struct Actions {
    link: Link,
    text: TransferText,
    palette: Palette,
    stacked: bool,
    close: Option<EventHandler<()>>,
}

impl Component for Actions {
    fn render(&self) -> impl IntoElement {
        let (primary, secondary) = view::text_actions(self.text.as_str());
        let mut said: State<Option<(&'static str, bool)>> = use_state(|| None);
        let opener = try_consume_context::<link::UrlOpener>();
        let mut buttons = rect()
            .width(Size::fill())
            .spacing(8.)
            .maybe(!self.stacked, |el| {
                el.horizontal().content(Content::wrap_spacing(8.))
            });
        for (action, primary) in
            std::iter::once((primary, true)).chain(secondary.map(|action| (action, false)))
        {
            let text = self.text.clone();
            let opener = opener.clone();
            let read_only = self.link.read_only();
            let title = match action {
                view::TextAction::Open(_) => i18n::tr("Open"),
                view::TextAction::Copy => i18n::tr("Copy"),
            };
            let button = Button::new()
                .on_press(move |_| {
                    if read_only {
                        said.set(Some((link::READ_ONLY, false)));
                        return;
                    }
                    match &action {
                        view::TextAction::Open(url) => {
                            let opened = match &opener {
                                Some(opener) => opener.open(url.as_str()),
                                None => {
                                    Platform::get().open_url(url.as_str().to_owned());
                                    true
                                }
                            };
                            said.set((!opened).then_some(("Could not open the link.", false)));
                        }
                        view::TextAction::Copy => {
                            let write = Clipboard::set_text(text.as_str().to_owned());
                            spawn(async move {
                                let result = if write.await.is_ok() {
                                    ("Text copied.", true)
                                } else {
                                    ("Could not write to the clipboard", false)
                                };
                                said.set(Some(result));
                            });
                        }
                    }
                })
                .child(title);
            let mut button = if primary { button.filled() } else { button };
            if self.stacked {
                button = button.width(Size::fill());
            }
            buttons = buttons.child(button);
        }
        if let Some(close) = self.close.clone() {
            let button = Button::new()
                .on_press(move |_| close.call(()))
                .child(i18n::tr("Close"));
            buttons = buttons.child(if self.stacked {
                button.width(Size::fill())
            } else {
                button
            });
        }
        rect()
            .width(Size::fill())
            .spacing(6.)
            .child(buttons)
            .maybe_child((*said.read()).map(|(message, success)| {
                label()
                    .text(i18n::tr(message))
                    .font_size(13.)
                    .color(if success {
                        self.palette.good
                    } else {
                        self.palette.bad
                    })
            }))
    }
}

//! A listed package, its waiting copy and its installed copy occupy one place. A column choice lives as long
//! as the order the person picked, not as long as a particular reading of installation state.
use super::*;
use peersus_api::contributions::{Placement, Scope};
use peersus_core::model::{PluginStatus, StoreListing};

pub(super) fn valid(info: &PluginInfo) -> bool {
    info.manifest.validate().is_ok()
        && info
            .package
            .as_ref()
            .is_none_or(|package| package.validate())
}

pub(super) const INVALID: &str = "This plugin cannot be used: it is damaged, or its program cannot be run. It can only be removed.";

#[derive(Clone, Copy)]
struct Row {
    listing: Option<usize>,
    installed: Option<usize>,
    staged: Option<usize>,
    right: bool,
    valid: bool,
}

impl Row {
    fn entry(self, view: &View) -> Option<view::ExtensionRow<'_>> {
        let listing = self.listing.and_then(|i| view.store.listings.get(i));
        let installed = self.installed.and_then(|i| view.plugins.get(i));
        let id = installed
            .map(|p| &p.id)
            .or_else(|| listing.map(|l| &l.plugin))?;
        Some(view::ExtensionRow {
            id,
            listing,
            installed,
        })
    }
}

/// Words which only change with the owner or the language. A scrolling card is measured and painted more than once.
struct Card {
    row: Row,
    credit: String,
    started: Option<String>,
    offer: Option<view::StoreAction>,
}

fn credit(language: i18n::Language, header: view::RowHeader<'_>) -> String {
    let view::RowHeader {
        author,
        version,
        bytes,
        ..
    } = header;
    let credit = match (author.is_empty(), version.is_empty()) {
        (false, false) => i18n::format(
            language,
            "by {author} · version {version}",
            &[("author", author), ("version", version)],
        ),
        (true, _) => version.to_owned(),
        (false, true) => author.to_owned(),
    };
    match bytes {
        Some(n) if credit.is_empty() => view::size_in_words(n),
        Some(n) => i18n::format(
            language,
            "{first} · {second}",
            &[("first", &credit), ("second", &view::size_in_words(n))],
        ),
        None => credit,
    }
}

pub(super) struct Cards {
    pub(super) query: Editor,
    pub(super) strip: StripViewport,
    order_marker: xen_kit::motion::Marker,
    pub(super) dirty: bool,
    order: view::StoreOrder,
    columns: HashMap<PluginId, bool>,
    before: Option<Vec<PluginId>>,
    unlisted: Option<Vec<PluginId>>,
    rows: Vec<Card>,
    apart: Vec<(usize, bool)>,
    valid: Vec<bool>,
}

impl Default for Cards {
    fn default() -> Self {
        Self {
            query: Editor::new(InputKind::Search, ""),
            strip: StripViewport::default(),
            order_marker: Default::default(),
            dirty: true,
            order: Default::default(),
            columns: HashMap::new(),
            before: None,
            unlisted: None,
            rows: Vec::new(),
            apart: Vec::new(),
            valid: Vec::new(),
        }
    }
}

impl Cards {
    pub(super) fn includes(&self, view: &View, id: &PluginId) -> bool {
        self.rows.iter().any(|card| {
            let row = card.row;
            row.valid
                && row.staged.is_none()
                && row
                    .installed
                    .and_then(|i| view.plugins.get(i))
                    .is_some_and(|p| &p.id == id)
        })
    }

    pub(super) fn id<'a>(&self, view: &'a View, index: usize) -> Option<&'a PluginId> {
        self.rows.get(index)?.row.entry(view).map(|row| row.id)
    }

    pub(super) fn sort(&mut self, view: &View, order: view::StoreOrder) {
        if self.before.is_none() || self.order != order {
            self.before = Some(view.plugins.iter().map(|p| p.id.clone()).collect());
            self.order = order;
            self.columns.clear();
            self.dirty = true;
        }
    }

    pub(super) fn leave(&mut self) {
        if self.before.take().is_some() {
            self.unlisted = None;
            self.order = view::StoreOrder::default();
            self.strip = StripViewport::default();
            self.query.set("");
            self.columns.clear();
            self.rows.clear();
            self.apart.clear();
            self.dirty = true;
        }
    }

    pub(super) fn refresh(&mut self) {
        self.dirty = true;
        self.valid.clear();
    }

    pub(super) fn accepted(&self, index: usize) -> bool {
        self.valid.get(index).copied() == Some(true)
    }

    /// Packages outside the catalogue go to the top when they arrive, but never when first opening the page.
    pub(super) fn arrival(&mut self, view: &View) -> Option<PluginId> {
        let mut ids = Vec::new();
        for p in view.staged.iter().chain(&view.plugins) {
            if !view.store.listings.iter().any(|entry| entry.plugin == p.id) && !ids.contains(&p.id)
            {
                ids.push(p.id.clone());
            }
        }
        let new = self
            .unlisted
            .as_ref()
            .and_then(|seen| ids.iter().find(|id| !seen.contains(id)))
            .cloned();
        self.unlisted = Some(ids);
        new
    }

    fn prepare(&mut self, view: &View, language: i18n::Language) {
        self.sort(view, self.order);
        if self.unlisted.is_none() {
            self.arrival(view);
        }
        let entries = view::extension_rows(
            &view.plugins,
            &view.store,
            self.query.text(),
            self.order,
            self.before.as_deref().unwrap_or_default(),
        );
        self.rows.clear();
        self.apart.clear();
        let staged_index = |id: &PluginId| view.staged.iter().position(|p| &p.id == id);
        for waiting in view::staged_apart(&view.staged, &entries) {
            if let Some(i) = staged_index(&waiting.id) {
                self.apart.push((i, valid(waiting)));
            }
        }
        let (mut left, mut right) = (0., 0.);
        for entry in entries {
            let staged = staged_index(entry.id);
            let installed = view.plugins.iter().position(|p| &p.id == entry.id);
            let listing = view
                .store
                .listings
                .iter()
                .position(|l| &l.plugin == entry.id);
            let height = if staged.is_some() {
                380.
            } else {
                entry
                    .installed
                    .map_or(220., |p| estimate(p, view.devices.len()))
            };
            let side = *self.columns.entry(entry.id.clone()).or_insert(left > right);
            if side {
                right += height;
            } else {
                left += height;
            }
            let ready = staged
                .and_then(|i| view.staged.get(i))
                .map_or_else(|| installed.is_none_or(|i| self.accepted(i)), valid);
            let row = Row {
                listing,
                installed,
                staged,
                right: side,
                valid: ready,
            };
            let credit = if ready && staged.is_none() {
                credit(language, entry.header())
            } else {
                String::new()
            };
            let started = entry
                .installed
                .filter(|info| info.status == PluginStatus::Running)
                .and_then(|info| info.started_in_ms)
                .map(|ms| i18n::format(language, "Started in {ms} ms", &[("ms", &ms.to_string())]));
            let offer = entry
                .installed
                .zip(entry.listing)
                .map(|(info, listing)| view::StoreRow::of_installed(listing, info).action);
            self.rows.push(Card {
                row,
                credit,
                started,
                offer,
            });
        }
        self.dirty = false;
    }
}

fn estimate(info: &PluginInfo, devices: usize) -> f32 {
    let c = &info.manifest.contributions;
    let settings = c
        .settings
        .iter()
        .filter(|s| s.scope == Scope::Global)
        .count();
    let actions = c.actions.iter().filter(|a| !a.needs_device).count();
    let devices = if c.settings.len() > settings || c.actions.len() > actions {
        devices
    } else {
        0
    };
    let pages = c
        .pages
        .iter()
        .any(|page| page.placement == Placement::Settings);
    300. + 110. * settings as f32
        + 60. * actions as f32
        + 80. * devices as f32
        + if pages { pages::HEIGHT } else { 0. }
}

impl Frame<'_> {
    pub(in crate::native) fn manage(&mut self, view: &View, rect: Rect, state: &mut State) {
        state.shown = true;
        self.manager_tab(view, rect, state, SettingsTab::Extensions);
    }

    pub(in crate::native) fn manage_permissions(
        &mut self,
        view: &View,
        rect: Rect,
        state: &mut State,
    ) {
        self.manager_tab(view, rect, state, SettingsTab::Permissions);
    }

    /// The continuous Settings sheet measures its children before choosing its scroll extent.
    pub(crate) fn manage_height(
        &mut self,
        view: &View,
        width: f32,
        state: &mut State,
        tab: SettingsTab,
    ) -> f32 {
        if state.serial.is_none() {
            state.refreshed(view, state.owner.link.clone().as_ref());
        }
        // Do not validate and serialize every extension document on owner updates while another page is open.
        if state.cards.valid.len() != view.plugins.len() {
            state.cards.valid.clear();
            state.cards.valid.extend(view.plugins.iter().map(valid));
        }
        if state.language.replace(self.language) != Some(self.language) {
            state.cards.dirty = true;
        }
        state.answers();
        if tab == SettingsTab::Extensions {
            state.listed = true;
            state.store_link(view);
            if state.cards.dirty {
                state.pages.changed();
                state.cards.prepare(view, self.language);
                state
                    .controls
                    .retain(view, &state.cards, &mut state.owner, &mut state.active);
            }
            state.pages.prepare(view, &state.cards, &state.owner);
        }
        let mut flow = draw::measured(width);
        self.manager_contents(view, &mut flow, state, tab);
        flow.y
    }

    fn manager_tab(&mut self, view: &View, rect: Rect, state: &mut State, tab: SettingsTab) {
        let height = self.manage_height(view, rect.w, state, tab);
        let permissions = tab == SettingsTab::Permissions;
        let act = if permissions {
            Act::PermissionsScroll
        } else {
            Act::Scroll
        };
        let mut scroll = std::mem::take(if permissions {
            &mut state.permissions
        } else {
            &mut state.scroll
        });
        if scroll.fit(rect.h, height, WHEEL_STEP)
            && state
                .anchor
                .selected
                .as_ref()
                .is_some_and(|t| t.tab() == tab)
            && let Some((_, top)) = state.take_anchor()
        {
            scroll.scroll_to(top);
        }
        self.manager_scroll(rect, height, &mut scroll, act, |frame, flow| {
            frame.manager_contents(view, flow, state, tab)
        });
        if permissions {
            state.permissions = scroll;
        } else {
            state.scroll = scroll;
        }
    }

    fn manager_contents(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
        tab: SettingsTab,
    ) {
        if tab == SettingsTab::Permissions {
            self.permission_cards(flow, view, state);
        } else {
            self.store_tools(flow, view, state);
            for i in 0..state.cards.apart.len() {
                let Some(&(index, valid)) = state.cards.apart.get(i) else {
                    continue;
                };
                if let Some(info) = view.staged.get(index) {
                    self.waiting(flow, view, index, info, valid, &mut state.anchor);
                    flow.gap(14.);
                }
            }
            let wide =
                self.form == view::Form::Wide || (self.form == view::Form::Side && flow.w >= 740.);
            let width = if wide { (flow.w - 14.) / 2. } else { flow.w };
            let mut left = Flow {
                x: flow.x,
                w: width,
                y: flow.y,
                draw: flow.draw,
            };
            let mut right = Flow {
                x: flow.x + width + 14.,
                w: width,
                y: flow.y,
                draw: flow.draw,
            };
            for index in 0..state.cards.rows.len() {
                let Some(row) = state.cards.rows.get(index).map(|card| card.row) else {
                    continue;
                };
                let column = if wide && row.right {
                    &mut right
                } else {
                    &mut left
                };
                if let Some((i, info)) = row.staged.and_then(|i| Some((i, view.staged.get(i)?))) {
                    self.waiting(column, view, i, info, row.valid, &mut state.anchor);
                } else if let Some(entry) = row.entry(view) {
                    let top = column.y;
                    self.manager_card(column, false, |frame, inside| {
                        frame.listed(inside, view, state, (index, row), &entry)
                    });
                    state.anchor.mark(
                        self,
                        column,
                        top,
                        |t| matches!(t,Target::Plugin(id) if id==entry.id),
                    );
                }
                if index + 1 < state.cards.rows.len() {
                    column.gap(14.);
                }
            }
            flow.y = left.y.max(right.y);
            if state.cards.rows.is_empty()
                && state.cards.query.text().trim().is_empty()
                && view.store.listings.is_empty()
            {
                self.words(
                    flow,
                    self.tr("No plugins installed."),
                    16.,
                    self.palette.muted,
                    false,
                );
            }
        }
    }

    fn store_tools(&mut self, flow: &mut Flow, view: &View, state: &mut State) {
        let p = self.palette;
        let search = self.tr("Search extensions");
        let file = format!("+ {}", self.tr("Install from file"));
        let refresh = self.tr("Refresh");
        let tools = [
            (
                file.as_str(),
                Act::ChooseFile,
                state.choosing.is_none(),
                true,
            ),
            (
                refresh,
                Act::Refresh,
                view::store_can_act(&view.store),
                false,
            ),
        ];
        let buttons = self.button_width(&file) + self.button_width(refresh) + 8.;
        let wide = self.form == view::Form::Wide;
        if flow.w > buttons + if wide { 8. } else { 210. } {
            let mut field = Flow {
                x: flow.x,
                y: flow.y,
                w: flow.w - buttons - if wide { 8. } else { 14. },
                draw: flow.draw,
            };
            self.manager_field(
                &mut field,
                Field::Search,
                &mut state.cards.query,
                search,
                state.active,
                true,
            );
            let mut actions = Flow {
                x: flow.x + flow.w - buttons,
                y: flow.y + 3.,
                w: buttons + 0.5,
                draw: flow.draw,
            };
            self.manager_row(&mut actions, &tools);
            flow.y = field.y.max(actions.y);
        } else {
            self.manager_field(
                flow,
                Field::Search,
                &mut state.cards.query,
                search,
                state.active,
                true,
            );
            flow.gap(10.);
            self.manager_row(flow, &tools);
        }
        if state.cards.rows.len() > 1 {
            flow.gap(if wide { 8. } else { 12. });
            let orders = view::StoreOrder::ALL;
            let labels = orders.map(|order| self.tr(order.words()));
            let widths = labels.map(|name| self.button_width(name));
            // The translated names keep their natural widths. A narrow tab pans the choices, never their letters.
            let span = widths.iter().sum::<f32>() + 8. * (widths.len() - 1) as f32;
            let area = flow.take(if wide { 47. } else { 36. });
            if wide && flow.draw {
                self.measured_choices(
                    area,
                    orders.map(|o| (self.tr(o.words()), target(Act::Order(o)))),
                    orders
                        .iter()
                        .position(|o| *o == state.cards.order)
                        .unwrap_or_default(),
                    &mut state.cards.order_marker,
                    view.settings.reduced_motion,
                    (Role::Button, p.send),
                );
            }
            if !wide && span > area.w {
                flow.gap(crate::native::scrollbar::LANE);
            }
            if !wide && flow.draw {
                let surface = self.manager_surface();
                Strip::new(
                    target(Act::Orders),
                    &mut state.cards.strip,
                    &widths,
                    8.,
                    WHEEL_STEP,
                )
                .named(self.tr("Order"))
                .selected(orders.iter().position(|order| *order == state.cards.order))
                .item(|scene, item| {
                    surface.frame(scene).manager_button(
                        item.bounds,
                        labels[item.index],
                        Act::Order(orders[item.index]),
                        true,
                        item.selected,
                    );
                })
                .paint(self.scene, area);
                self.strip_bar(area, &mut state.cards.strip, target(Act::Orders));
            }
        }
        if state.notice {
            flow.gap(12.);
            self.manager_card(
                flow,
                !self.form.settings_places_come_from_the_top(),
                |frame, inside| {
                    frame.words(
                        inside,
                        frame.tr("Before you choose a file"),
                        17.,
                        p.text,
                        true,
                    );
                    for paragraph in agreement::WARNING {
                        inside.gap(10.);
                        frame.manager_note(inside, paragraph);
                    }
                    inside.gap(12.);
                    frame.manager_row(
                        inside,
                        &[
                            (
                                frame.tr("I understand and accept the risk"),
                                Act::ChooseAnyway,
                                true,
                                true,
                            ),
                            (frame.tr("Cancel"), Act::DismissNotice, true, false),
                        ],
                    );
                },
            );
        }
        #[cfg(feature = "private-store")]
        state.private.draw(self, flow, state.active);
        if let Some(words) = view::store_notice(&view.store) {
            flow.gap(12.);
            self.manager_note(flow, words);
        }
        if state.cards.rows.is_empty() && !state.cards.query.text().trim().is_empty() {
            flow.gap(12.);
            self.manager_note(flow, "No extension matches your search.");
        }
        let drop_top = flow.y;
        flow.gap(12.);
        self.manager_note(
            flow,
            "Choose a plugin archive, or drop a folder or an archive here.",
        );
        flow.gap(4.);
        self.manager_note(flow,"Manual installation does not imply official approval. Review the extension and its source; you are responsible for code installed outside the Store.");
        if let Some(words) = state.refused {
            flow.gap(6.);
            self.words(flow, self.tr(words), 13., p.bad, false);
        }
        flow.gap(16.);
        if flow.draw {
            state.drop_area =
                self.scene
                    .visible(Rect::new(flow.x, drop_top, flow.w, flow.y - drop_top));
        }
    }

    fn waiting(
        &mut self,
        flow: &mut Flow,
        view: &View,
        index: usize,
        info: &PluginInfo,
        valid: bool,
        anchor: &mut Anchor,
    ) {
        let top = flow.y;
        let p = self.palette;
        let how = view::Staging::of(info, &view.plugins);
        let index = Item::plugin(index, info);
        self.manager_card(flow, true, |frame, inside| {
            frame.words(inside, info.id.as_str(), 18., p.text, true);
            inside.gap(6.);
            frame.words(inside, frame.tr("WAITING FOR YOU"), 12., p.send, true);
            inside.gap(12.);
            let cancel = (frame.tr("Not now"), Act::GiveUp(index), true, false);
            if !valid || info.manifest.agreements.is_none() {
                let refusal = frame.tr(peersus_app::plugin_manager::NO_AGREEMENT);
                frame.words(inside, refusal, 14., p.bad, false);
                inside.gap(10.);
                frame.manager_row(inside, &[cancel]);
                return;
            }
            let install = (frame.tr(how.button()), Act::Install(index), true, true);
            frame.manager_row(inside, &[install, cancel]);
            inside.gap(10.);
            let note = if how == view::Staging::Replaces {
                "A plugin with this name is installed. This replaces it and starts with nothing allowed."
            } else {
                "It starts with nothing allowed. You decide what it may do after it is installed."
            };
            frame.manager_note(inside, note);
            frame.package(inside, info);
        });
        anchor.mark(
            self,
            flow,
            top,
            |t| matches!(t,Target::Plugin(id) if id == &info.id),
        );
    }

    fn package(&mut self, flow: &mut Flow, info: &PluginInfo) {
        let p = self.palette;
        if let Some(package) = &info.package {
            if !package.author.is_empty() {
                let text = i18n::format(
                    self.language,
                    "by {author} · version {version}",
                    &[("author", &package.author), ("version", &package.version)],
                );
                flow.gap(8.);
                self.words(flow, &text, 12., p.send, false);
            }
            if !package.link.is_empty() {
                flow.gap(6.);
                self.words(flow, &package.link, 12., p.muted, false);
            }
        }
        for (name, description) in &info.manifest.capabilities {
            flow.gap(10.);
            self.words(flow, name, 12., p.send, true);
            flow.gap(4.);
            self.words(flow, description, 13., p.muted, false);
        }
    }

    fn listed(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        (index, row): (usize, Row),
        entry: &view::ExtensionRow<'_>,
    ) {
        let p = self.palette;
        let expanded = state.expanded.as_ref() == Some(entry.id);
        let details = (
            self.tr(if expanded { "Hide details" } else { "Details" }),
            Act::Details(Item::new(index, entry.id)),
            true,
            false,
        );
        let badge = self.tr("Store");
        let width = if entry.listing.is_some() {
            self.width(badge, 12., true) + 14.
        } else {
            0.
        };
        let mut heading = Flow {
            x: flow.x,
            y: flow.y,
            w: (flow.w - width).max(0.),
            draw: flow.draw,
        };
        self.words(&mut heading, entry.id.as_str(), 18., p.text, true);
        if flow.draw && width > 0. {
            self.line(
                Rect::new(flow.x + flow.w - width, flow.y, width, 22.),
                badge,
                12.,
                p.good,
                true,
                Align::End,
            );
        }
        flow.y = heading.y;
        let Some(card) = state.cards.rows.get(index) else {
            return;
        };
        if row.valid {
            self.row_header(flow, &card.credit, entry.header().description);
        } else {
            flow.gap(8.);
            self.words(flow, self.tr(INVALID), 13., p.bad, false);
        }
        let acting = view::store_can_act(&view.store);
        let (Some(info), Some(i)) = (entry.installed, row.installed) else {
            let Some((listing, number)) = entry.listing.zip(row.listing) else {
                return;
            };
            flow.gap(14.);
            self.manager_note(flow, "Not installed");
            flow.gap(10.);
            self.manager_row(
                flow,
                &[
                    details,
                    (
                        self.tr("Install"),
                        Act::Store(Item::listing(number, listing)),
                        acting,
                        true,
                    ),
                ],
            );
            if expanded {
                flow.gap(12.);
                self.words(flow, &listing.description, 13., p.muted, false);
                flow.gap(6.);
                self.words(flow, &listing.link, 12., p.muted, false);
            }
            return;
        };
        let (word, tone) = view::plugin_word(info);
        let actions = view::PluginActions::for_plugin(info);
        let installed = Item::plugin(i, info);
        let confirm = matches!(&state.asking,view::RemoveAsk::Asking(id) if id == &info.id);
        flow.gap(10.);
        if row.valid
            && matches!(
                actions.main,
                view::PluginMain::Enable | view::PluginMain::Disable
            )
        {
            self.manager_switch(
                flow,
                self.tr(word),
                info.standing == Standing::Ready,
                Act::Enable(installed),
                p.of_tone(tone),
            );
        } else {
            self.words(flow, self.tr(word), 12., p.of_tone(tone), true);
        }
        if let Some(words) = &card.started {
            self.words(flow, words, 12., p.muted, false);
        }
        flow.gap(10.);
        let remove = (
            self.tr(if confirm {
                "Remove for good?"
            } else {
                "Remove"
            }),
            Act::Remove(installed, confirm),
            true,
            false,
        );
        let keep = (self.tr("Keep"), Act::Keep, true, false);
        let buttons = [details, remove, keep];
        // Details never opens an invalid declaration. Removal (including its consequences) always remains available.
        self.manager_row(
            flow,
            &buttons[usize::from(!row.valid)..2 + usize::from(confirm)],
        );
        if confirm {
            flow.gap(8.);
            let warning = self.tr("This also forgets everything it was allowed to do, on every device. Press again to remove it.");
            self.words(flow, warning, 13., p.bad, false);
        }
        if !row.valid {
            return;
        }
        if expanded {
            if let Some(note) = card.offer.as_ref().and_then(view::StoreAction::note) {
                flow.gap(10.);
                self.manager_note(flow, note);
            }
            if let Some(note) = view::plugin_note(info) {
                flow.gap(10.);
                self.manager_note(flow, note);
            }
            self.package(flow, info);
            if info.manifest.agreements.is_some() {
                flow.gap(10.);
                self.manager_row(
                    flow,
                    &[(
                        self.tr("Read the licence and notice"),
                        Act::Review(installed),
                        true,
                        false,
                    )],
                );
            }
        }
        if matches!(actions.main, view::PluginMain::Approve { .. }) {
            flow.gap(10.);
            self.manager_row(
                flow,
                &[(self.tr("Approve"), Act::Approve(installed), true, false)],
            );
        }
        if let Some((listing, number)) = entry.listing.zip(row.listing) {
            self.manager_update(
                flow,
                (i, info),
                (number, listing, card.offer.as_ref()),
                view.settings.auto_update.contains(&info.id),
                acting,
            );
        }
        if actions.can_restart {
            flow.gap(10.);
            self.manager_row(
                flow,
                &[(self.tr("Restart"), Act::Restart(installed), true, false)],
            );
        }
        self.extension_controls(flow, view, state, i, info);
    }

    fn row_header(&mut self, flow: &mut Flow, credit: &str, description: &str) {
        let wide = self.form == view::Form::Wide;
        if !credit.is_empty() {
            if wide {
                flow.gap(12.);
                let row = flow.take(22.);
                if flow.draw {
                    let text = self
                        .faces
                        .mono
                        .clamp(credit, 11. * self.scene.text_scale, row.w, 1);
                    self.mono(row, &text, 11., self.palette.muted, Align::Start);
                }
            } else {
                flow.gap(6.);
                self.words(flow, credit, 12., self.palette.muted, false);
            }
        }
        if !description.is_empty() {
            flow.gap(if wide { 12. } else { 8. });
            let top = flow.y;
            let text =
                self.faces
                    .regular
                    .clamp(description, 13. * self.scene.text_scale, flow.w, 3);
            self.words(flow, &text, 13., self.palette.muted, false);
            if wide {
                flow.y = flow.y.max(top + 54.);
            }
        }
    }

    fn manager_update(
        &mut self,
        flow: &mut Flow,
        (index, info): (usize, &PluginInfo),
        (number, listing, offer): (usize, &StoreListing, Option<&view::StoreAction>),
        automatic: bool,
        acting: bool,
    ) {
        let p = self.palette;
        flow.gap(12.);
        self.manager_switch(
            flow,
            self.tr("Automatic updates"),
            automatic,
            Act::Automatic(Item::plugin(index, info)),
            p.text,
        );
        self.words(
            flow,
            self.tr(view::update_note(listing, info)),
            12.,
            p.muted,
            false,
        );
        if let Some(note) = view::kept_older_note(listing) {
            flow.gap(6.);
            self.words(flow, self.tr(note), 12., p.bad, false);
        }
        if matches!(offer, Some(view::StoreAction::Update)) {
            flow.gap(10.);
            let label = if matches!(info.standing, Standing::Broken | Standing::Changed) {
                "Reinstall"
            } else {
                "Update"
            };
            self.manager_row(
                flow,
                &[(
                    self.tr(label),
                    Act::Store(Item::listing(number, listing)),
                    acting,
                    true,
                )],
            );
        }
    }
}

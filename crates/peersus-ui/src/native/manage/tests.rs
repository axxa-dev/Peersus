//! Screen tests through the native host, with owner snapshots controlled by the test.
use super::*;
use crate::{
    Page,
    native::{
        App,
        tests::{named, shot, shot_at},
    },
    view::tests::{peer, snapshot_with},
};
use peersus_api::{
    agreement::{Agreements, Block, Kind, Link as Address, Page as Document, Tone},
    manifest::{Execution, Manifest},
};
use peersus_core::model::{PluginStatus, Snapshot, StoreListing};
use xen::{Headless, Pointer, TouchPhase};

const DESKTOP: (u32, u32) = (1200, 780);
const PHONE: (u32, u32) = (420, 900);

fn document() -> Agreements {
    let licence = Document {
        kind: Kind::Licence,
        title: "Redistribution licence".into(),
        explains: "You may use, copy and share this extension.".into(),
        changes: "Keep this licence with copies you share.".into(),
        spdx: Some("MIT".into()),
        links: vec![Address {
            label: "Full text".into(),
            url: "https://example.org/licence".into(),
        }],
        body: vec![
            Block::Heading {
                text: "Materials".into(),
            },
            Block::Paragraph {
                text: "Includes the documentation and examples.".into(),
                muted: true,
            },
            Block::Divider,
            Block::Link {
                label: "Upstream".into(),
                url: "https://example.org/source".into(),
            },
        ],
    };
    let notice = Document {
        kind: Kind::Notice,
        title: "About these tools".into(),
        explains: "Brings your devices together.".into(),
        changes: "You can control each paired device separately.".into(),
        spdx: None,
        links: vec![],
        body: vec![
            Block::List {
                items: vec![
                    "Choose a device".into(),
                    "Decide which permissions to allow".into(),
                ],
                ordered: true,
            },
            Block::Callout {
                tone: Tone::Warning,
                text: "Permissions are off until you allow them.".into(),
            },
            Block::Table {
                header: vec!["Component".into(), "Licence".into()],
                rows: vec![vec!["Tools".into(), "MIT".into()]],
            },
        ],
    };
    Agreements {
        pages: vec![licence, notice],
    }
}

fn plugin(id: &str) -> PluginInfo {
    let mut manifest = Manifest::new(Execution::Process);
    manifest.agreements = Some(document());
    manifest.validate().unwrap();
    PluginInfo {
        id: PluginId::new(id).unwrap(),
        manifest,
        status: PluginStatus::Running,
        started_in_ms: Some(182),
        standing: Standing::Ready,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: true,
    }
}

fn listing(id: &str) -> StoreListing {
    StoreListing {
        plugin: PluginId::new(id).unwrap(),
        version: "1.2.0".into(),
        author: "Synthetic authors".into(),
        link: "https://example.org/extension".into(),
        description: "A small collection of tools for paired devices.".into(),
        bytes: 71_253,
        installed_version: None,
        newer_build: false,
        kept_older: false,
    }
}

fn catalog(ids: &[&str]) -> Snapshot {
    let mut view = snapshot_with(Vec::new(), Vec::new());
    view.store.status = StoreStatus::Ready;
    view.store.listings = ids.iter().map(|name| listing(name)).collect();
    view.settings.reduced_motion = true;
    view
}

fn host(snapshot: &Snapshot, tab: SettingsTab, (w, h): (u32, u32)) -> Headless<App> {
    let mut host = Headless::new(App::showing(View::of(snapshot)), w, h);
    host.app_mut().page = Page::Settings;
    host.app_mut().settings.open(tab);
    host.frame();
    host
}

fn update(host: &mut Headless<App>, snapshot: &Snapshot) {
    let view = View::of(snapshot);
    host.app_mut().manage.refreshed(&view, None);
    host.app_mut().view = Some(view);
    host.frame();
}

fn click(host: &mut Headless<App>, button: &str) {
    assert!(
        host.click_on(Role::Button, button),
        "{button}: {:?}",
        named(host, Role::Button)
    );
    host.frame();
}

fn shows(host: &Headless<App>, expected: &str) -> bool {
    let scene = host.scene();
    scene.primitives.iter().any(|primitive|matches!(primitive,xen::Primitive::Text{range,..} if scene.text.get(range.clone())==Some(expected)))
}

/// A wrapped label is one text primitive with line breaks inserted at the card's measured width.
fn paragraph(host: &Headless<App>, expected: &str) -> bool {
    let scene = host.scene();
    scene.primitives.iter().any(|primitive| match primitive {
        xen::Primitive::Text { range, .. } => scene
            .text
            .get(range.clone())
            .is_some_and(|text| text.lines().collect::<Vec<_>>().join(" ") == expected),
        _ => false,
    })
}

fn written(host: &Headless<App>, words: &str) -> usize {
    let scene = host.scene();
    let same = |p: &&xen::Primitive| matches!(p, xen::Primitive::Text { range, .. } if scene.text.get(range.clone()) == Some(words));
    scene.primitives.iter().filter(same).count()
}

fn shot_size(host: &mut Headless<App>, size: (u32, u32), name: &str) {
    if size == DESKTOP {
        shot(host, &format!("manage-{name}"));
    } else {
        shot_at(host, &format!("manage-{name}-phone"), size);
    }
}

fn both_sizes(host: &mut Headless<App>, name: &str) {
    shot_size(host, DESKTOP, name);
    host.resize(PHONE.0, PHONE.1);
    host.frame();
    shot_size(host, PHONE, name);
    host.resize(DESKTOP.0, DESKTOP.1);
    host.frame();
}

fn sent(host: &Headless<App>) -> &[Command] {
    &host.app().manage.owner.sent
}

#[test]
fn a_store_link_selects_its_card_without_cutting_the_credit_or_order_at_either_width() {
    for size in [DESKTOP, PHONE] {
        let snapshot = catalog(&["zulu", "alpine", "cloud"]);
        let mut host = host(&snapshot, SettingsTab::Extensions, size);
        let credit = format!(
            "by Synthetic authors · version 1.2.0 · {}",
            view::size_in_words(71_253)
        );
        assert!(shows(&host, &credit));
        if size == PHONE {
            let search = host
                .find(Role::TextField, "Search extensions")
                .unwrap()
                .bounds;
            assert_eq!(search.x, view::Form::Compact.page_side_margin());
            let install = host.find(Role::Button, "Install").unwrap().bounds;
            assert!(host.scene().primitives.iter().any(|primitive| matches!(primitive,
                xen::Primitive::Quad { rect, radii, .. } if radii.0 == [12.; 4]
                    && rect.x == search.x && rect.w == search.w && rect.contains(install.x, install.y))));
        }
        for order in view::StoreOrder::ALL {
            let button = host.find(Role::Button, order.words()).unwrap();
            assert!(button.bounds.w > 50. && button.bounds.x + button.bounds.w <= size.0 as f32);
        }
        shot_size(&mut host, size, "store");
        assert!(sent(&host).is_empty());
        let platform = link::Platform {
            opened_with: Some(format!("{}zulu", peersus_core::model::STORE_LINK)),
            ..Default::default()
        };
        host.app_mut().manage.platform(&platform);
        assert!(host.app_mut().manage.take_store_jump());
        assert!(!host.app_mut().manage.take_store_jump());
        host.frame();
        host.frame();
        assert!(matches!(sent(&host),[Command::StoreInstall{plugin}] if plugin.as_str()=="zulu"));
        assert!(host.find(Role::Button, "Install").is_some());
    }
}

#[test]
fn recovery_releases_the_install_agreement_and_incoming_text_without_answering() {
    use peersus_core::model::{
        PeerId, ReceivedText, Transfer, TransferItem, TransferState, TransferText,
    };
    use xen::{Render, WindowCommand};
    let mut snapshot = catalog(&[]);
    snapshot.staged.push(plugin("pending"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Install");
    assert!(host.app().manage.modal());
    snapshot.transfers.push(Transfer {
        id: "receipt".into(),
        name: String::new(),
        folders: Vec::new(),
        peer: PeerId("printer".into()),
        peer_name: None,
        bytes: 4,
        completed_bytes: 4,
        incoming: true,
        state: TransferState::Complete,
        started_at: 1,
        code: None,
        expires_at: None,
        saved_as: None,
        placed_at: None,
        item: TransferItem::Text {
            received: Some(ReceivedText {
                text: TransferText::try_from("note".to_owned()).unwrap(),
                dismissed: false,
            }),
        },
    });
    host.app_mut().receive.refreshed(&View::of(&snapshot), None);
    assert!(host.app().receive.modal());
    host.app().signal_owner_end();
    host.frame();
    assert!(!host.app().manage.modal() && !host.app().receive.modal());
    assert!(host.find(Role::Button, "Restart").is_some());
    click(&mut host, "Minimise window");
    assert_eq!(
        host.app_mut().take_window_command(),
        Some(WindowCommand::Minimize)
    );
    assert!(sent(&host).is_empty());
}

#[test]
fn store_install_asks_only_once_and_only_the_last_page_can_accept() {
    for size in [DESKTOP, PHONE] {
        let mut snapshot = catalog(&["aurora"]);
        let mut host = host(&snapshot, SettingsTab::Extensions, size);
        click(&mut host, "Install");
        assert!(matches!(sent(&host),[Command::StoreInstall{plugin}] if plugin.as_str()=="aurora"));
        snapshot.staged.push(plugin("aurora"));
        update(&mut host, &snapshot);
        let panel = host.find(Role::Dialog, "Install").unwrap().bounds;
        assert_eq!(
            (panel.w, panel.h),
            crate::agreement_flow::panel_size((size.0 as f32, size.1 as f32))
        );
        assert!(shows(&host, "Redistribution licence"));
        assert!(!host.click_on(Role::Button, "Accept TOS"));
        assert!(!host.click_on(Role::Button, "Not now"));
        assert!(!host.click_on(Role::Button, "Install"));
        host.click(4., 4.);
        host.frame();
        assert!(host.app().manage.modal());
        shot_size(&mut host, size, "licence");
        click(&mut host, "Next");
        assert!(shows(&host, "About these tools"));
        let x = |name| host.find(Role::Button, name).unwrap().bounds.x;
        assert!(x("Cancel") < x("Back") && x("Back") < x("Accept TOS"));
        let accept = host.find(Role::Button, "Accept TOS").unwrap().bounds;
        assert!(
            accept.x + accept.w <= panel.x + panel.w && accept.y + accept.h <= panel.y + panel.h
        );
        assert!(accept.x + accept.w > panel.x + panel.w - 24. && x("Cancel") < panel.x + 24.);
        shot_size(&mut host, size, "notice");
        click(&mut host, "Back");
        assert!(host.find(Role::Button, "Accept TOS").is_none());
        click(&mut host, "Next");
        click(&mut host, "Accept TOS");
        assert!(!host.app().manage.modal());
        assert!(
            matches!(sent(&host),[Command::StoreInstall{..},Command::ConfirmInstall {plugin,agreement:Some(digest),risk_acknowledged:false}] if plugin.as_str()=="aurora" && digest==&peersus_core::agreements::digest(&document()))
        );
    }
}

#[test]
fn outside_the_store_the_warning_requires_a_real_uninterrupted_hold_after_scrolling() {
    for size in [DESKTOP, PHONE] {
        let mut snapshot = catalog(&[]);
        let mut outside = plugin("local-package");
        outside.from_store = false;
        snapshot.staged.push(outside);
        snapshot.settings.outside_store_risk_accepted = true;
        let mut host = host(&snapshot, SettingsTab::Extensions, size);
        click(&mut host, "Install");
        assert!(!host.click_on(Role::Button, "Hold to confirm"));
        assert!(!host.click_on(Role::Button, "Read to the end to go on"));
        assert!(!host.files_hover(Some((size.0 as f32 / 2., size.1 as f32 / 2.))));
        shot_size(&mut host, size, "warning");
        host.wheel(size.0 as f32 / 2., size.1 as f32 / 2., Scroll::End);
        host.frame();
        let hold = host.find(Role::Button, "Hold to confirm").unwrap().bounds;
        let (x, y) = (hold.x + hold.w / 2., hold.y + hold.h / 2.);
        click(&mut host, "Hold to confirm");
        host.touch(1, TouchPhase::Start, x, y);
        host.frame();
        host.advance(Duration::from_millis(
            crate::agreement_flow::RISK_HOLD_MS - 1,
        ));
        host.frame();
        assert!(host.find(Role::Button, "Next").is_none());
        host.touch(1, TouchPhase::End, x, y);
        host.frame();
        host.touch(1, TouchPhase::Start, x, y);
        host.frame();
        host.touch(1, TouchPhase::Move, x - 40., y);
        host.touch(1, TouchPhase::Move, x, y);
        host.advance(Duration::from_secs(3));
        host.frame();
        host.touch(1, TouchPhase::End, x, y);
        host.frame();
        assert!(host.find(Role::Button, "Hold to confirm").is_some());
        host.touch(1, TouchPhase::Start, x, y);
        host.frame();
        host.touch(1, TouchPhase::Cancel, x, y);
        host.advance(Duration::from_secs(3));
        host.frame();
        assert!(host.find(Role::Button, "Hold to confirm").is_some());
        host.touch(1, TouchPhase::Start, x, y);
        host.frame();
        host.advance(Duration::from_millis(1200));
        host.frame();
        shot_size(&mut host, size, "holding");
        host.advance(Duration::from_millis(
            crate::agreement_flow::RISK_HOLD_MS - 1200,
        ));
        host.frame();
        host.touch(1, TouchPhase::End, x, y);
        host.frame();
        assert!(shows(&host, "Redistribution licence"));
        assert!(sent(&host).is_empty());
        click(&mut host, "Next");
        click(&mut host, "Accept TOS");
        assert!(matches!(
            sent(&host),
            [
                Command::ConfirmInstall { risk_acknowledged:true, agreement: Some(digest), .. },
                Command::PatchSettings { patch },
            ] if patch.outside_store_risk_accepted == Some(true) && digest==&peersus_core::agreements::digest(&document())
        ));
    }
}

fn wheel(host: &mut Headless<App>, by: Scroll) {
    let rect = host
        .scene()
        .described()
        .iter()
        .find(|region| matches!(region.target, Some(Action::Manage(_))))
        .map(|region| region.bounds)
        .unwrap_or_default();
    host.wheel(rect.x + 2., rect.y + 2., by);
    host.frame();
}

fn release_after_update(host: &mut Headless<App>, role: Role, name: &str, next: &Snapshot) {
    let hit = host.find(role, name).unwrap();
    let r = hit.bounds;
    let (x, y) = (r.x + r.w / 2., r.y + r.h / 2.);
    host.press(Pointer::Mouse, x, y);
    update(host, next);
    host.release(Pointer::Mouse, x, y);
    host.frame();
}

#[test]
fn a_held_permission_cannot_grant_a_replacement_device_or_capability() {
    use peersus_api::permission::Permission;
    let mut snapshot = catalog(&[]);
    let mut info = plugin("notebook");
    let read = Permission::new(peersus_api::HOST, "read").unwrap();
    let write = Permission::new(peersus_api::HOST, "write").unwrap();
    info.grantable.per_device.push(read.clone());
    snapshot.plugins.push(info.clone());
    snapshot.peers = vec![peer("North", true)];
    let mut host = host(&snapshot, SettingsTab::Permissions, DESKTOP);
    host.app_mut()
        .manage
        .jump(Target::PluginPermissions(info.id));
    host.frame();
    snapshot.peers = vec![peer("South", true)];
    release_after_update(&mut host, Role::Switch, &read.to_string(), &snapshot);
    snapshot.plugins[0].grantable.per_device[0] = write.clone();
    release_after_update(&mut host, Role::Switch, &read.to_string(), &snapshot);
    assert!(sent(&host).is_empty());
    snapshot.plugins[0].started_in_ms = Some(52);
    release_after_update(&mut host, Role::Switch, &write.to_string(), &snapshot);
    assert!(
        matches!(sent(&host), [Command::Allow { peer: Some(id), permission, .. }]
        if id == &snapshot.peers[0].id && permission == &write)
    );
}

#[test]
fn a_held_command_cannot_disable_another_extension_or_approve_another_build() {
    let mut snapshot = catalog(&[]);
    snapshot.plugins.push(plugin("first"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    snapshot.plugins[0] = plugin("other");
    release_after_update(&mut host, Role::Switch, "RUNNING", &snapshot);
    assert!(sent(&host).is_empty());
    snapshot.plugins[0].standing = Standing::Changed;
    snapshot.plugins[0].program = Some("first-build".into());
    update(&mut host, &snapshot);
    snapshot.plugins[0].program = Some("other-build".into());
    release_after_update(&mut host, Role::Button, "Approve", &snapshot);
    assert!(sent(&host).is_empty());
    click(&mut host, "Approve");
    assert!(
        matches!(sent(&host), [Command::ApprovePlugin { program, .. }] if program == "other-build")
    );
}

#[test]
fn a_held_setting_cannot_change_a_replacement_declaration() {
    use peersus_api::contributions::Kind;
    let mut snapshot = catalog(&[]);
    let mut info = plugin("options");
    info.manifest.contributions.settings.push(setting(
        "old",
        "Options",
        Kind::Toggle { default: false },
    ));
    snapshot.plugins.push(info);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    snapshot.plugins[0].manifest.contributions.settings[0].id = "new".into();
    release_after_update(&mut host, Role::Switch, "Options", &snapshot);
    assert!(sent(&host).is_empty());
    assert!(host.click_on(Role::Switch, "Options"));
    assert!(matches!(sent(&host), [Command::SetPluginSetting { setting, .. }] if setting == "new"));
}

#[test]
fn a_grant_is_one_owner_permission_for_one_scope_and_a_search_opens_the_exact_scope() {
    use peersus_api::permission::Permission;
    use peersus_core::plugins::Grants;
    let mut snapshot = catalog(&[]);
    let mut info = plugin("notebook");
    info.manifest
        .capabilities
        .insert("read".into(), "Read notes from the chosen device.".into());
    info.manifest
        .capabilities
        .insert("hidden".into(), "Not offered".into());
    let outright = Permission::new(peersus_api::HOST, "read").unwrap();
    let per = Permission::new(info.id.as_str(), "read").unwrap();
    info.grantable.outright.push(outright.clone());
    info.grantable.per_device.push(per.clone());
    let mut north = peer("North", true);
    north
        .grants
        .insert(info.id.clone(), Grants::new([per.clone()]).unwrap());
    let mut other = peer("South", false);
    other.grants.insert(info.id.clone(), Grants::default());
    let chosen = other.id.clone();
    snapshot.peers = vec![north, other];
    snapshot.plugins.push(info.clone());
    for size in [DESKTOP, PHONE] {
        let mut host = host(&snapshot, SettingsTab::Permissions, size);
        assert!(shows(&host, "1 of 3 allowed"));
        assert!(host.find(Role::Switch, &per.to_string()).is_none());
        host.app_mut().manage.jump(Target::Permission {
            plugin: info.id.clone(),
            permission: per.clone(),
            peer: Some(chosen.clone()),
        });
        host.frame();
        // The narrow Settings sheet lands directly on the selected device. Its other scopes are now above the viewport.
        assert_eq!(
            host.find(Role::Switch, &per.to_string()).unwrap().value,
            xen::Value::On(false)
        );
        host.app_mut()
            .manage
            .jump(Target::PluginPermissions(info.id.clone()));
        host.frame();
        shot_size(&mut host, size, "permissions");
        assert!(host.find(Role::Switch, "notebook → hidden").is_none());
        let switches = host
            .scene()
            .described()
            .iter()
            .filter(|r| {
                r.role == Role::Switch && matches!(r.target, Some(Action::Manage(Act::Allow(_))))
            })
            .map(|r| r.value)
            .collect::<Vec<_>>();
        assert_eq!(
            switches,
            [
                xen::Value::On(false),
                xen::Value::On(true),
                xen::Value::On(false)
            ]
        );
        assert!(host.click_on(Role::Switch, &per.to_string()));
        assert!(host.click_on(Role::Switch, &outright.to_string()));
        assert!(
            matches!(sent(&host),[Command::Allow { peer:Some(id), permission:a,on:true,.. },Command::Allow {peer:None,permission:b,on:true,..}] if id==&chosen && a==&per && b==&outright)
        );
        let mut changed = snapshot.clone();
        changed.peers[1]
            .grants
            .insert(info.id.clone(), Grants::new([per.clone()]).unwrap());
        update(&mut host, &changed);
        assert!(host.click_on(Role::Switch, &per.to_string()));
        assert!(
            matches!(sent(&host).last(),Some(Command::Allow {peer:Some(id),permission,on:false,..}) if id==&chosen && permission==&per)
        );
        click(&mut host, info.id.as_str());
        assert!(host.find(Role::Switch, &per.to_string()).is_none());
    }
}

#[test]
fn store_rows_keep_their_column_and_place_from_listing_through_staging_and_installation() {
    let mut snapshot = catalog(&["north", "west", "central"]);
    snapshot.plugins.extend([plugin("north"), plugin("west")]);
    let mut host = host(&snapshot, SettingsTab::Extensions, (2200, 1800));
    let places = |host: &Headless<App>| {
        let scene = host.scene();
        ["central", "north", "west"].map(|name| {
            scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    xen::Primitive::Text { range, x, y, .. }
                        if scene.text.get(range.clone()) == Some(name) =>
                    {
                        Some((*x, *y))
                    }
                    _ => None,
                })
                .unwrap()
        })
    };
    let before = places(&host);
    assert!(before[0].0 < before[1].0 && before[2].1 > before[0].1);
    assert!(shows(&host, "Started in 182 ms"));
    snapshot.staged.push(plugin("central"));
    update(&mut host, &snapshot);
    assert!(shows(&host, "WAITING FOR YOU"));
    let waiting = places(&host);
    assert_eq!(before[0], waiting[0]);
    assert_eq!(before[1], waiting[1]);
    assert_eq!(before[2].0, waiting[2].0);
    snapshot.plugins.push(snapshot.staged.remove(0));
    update(&mut host, &snapshot);
    let installed = places(&host);
    assert_eq!(before[0], installed[0]);
    assert_eq!(before[1], installed[1]);
    assert_eq!(before[2].0, installed[2].0);
    assert!(!shows(&host, "WAITING FOR YOU"));
    assert!(host.find(Role::Button, "Install").is_none());
    click(&mut host, "A to Z");
    assert!(host.click_on(Role::TextField, "Search extensions"));
    host.frame();
    host.type_text("WeSt");
    host.frame();
    // The permissions of what is installed stand further down the same page.
    assert_eq!(
        ["west", "north", "central"].map(|name| written(&host, name)),
        [2, 1, 1]
    );
    host.type_text("!");
    host.frame();
    assert!(shows(&host, "No extension matches your search."));
}

#[test]
fn malformed_or_changed_agreements_cannot_be_displayed_or_confirmed() {
    let mut snapshot = catalog(&[]);
    let mut package = plugin("unsafe-input");
    package.manifest.agreements = None;
    snapshot.staged.push(package);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(host.find(Role::Button, "Install").is_none());
    assert!(shows(&host, peersus_app::plugin_manager::NO_AGREEMENT));
    let mut malformed = document();
    malformed.pages.pop();
    snapshot.staged[0].manifest.agreements = Some(malformed);
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Install").is_none());
    let mut malformed = document();
    malformed.pages[0].links[0].url = "file:///not-a-link".into();
    snapshot.staged[0].manifest.agreements = Some(malformed);
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Install").is_none());
    snapshot.staged[0].manifest.agreements = Some(document());
    update(&mut host, &snapshot);
    click(&mut host, "Install");
    click(&mut host, "Next");
    snapshot.staged[0]
        .manifest
        .agreements
        .as_mut()
        .unwrap()
        .pages[0]
        .changes
        .push_str(" Changed.");
    update(&mut host, &snapshot);
    assert!(!host.click_on(Role::Button, "Accept TOS"));
    assert!(sent(&host).is_empty());
    click(&mut host, "Install");
    assert!(shows(&host, "Redistribution licence"));
    click(&mut host, "Next");
    snapshot.staged[0]
        .manifest
        .capabilities
        .insert("read".into(), "Adds a permission to this package".into());
    update(&mut host, &snapshot);
    assert!(!host.click_on(Role::Button, "Accept TOS"));
    assert!(sent(&host).is_empty());
    click(&mut host, "Install");
    snapshot.staged.clear();
    update(&mut host, &snapshot);
    snapshot.staged.push(plugin("unsafe-input"));
    update(&mut host, &snapshot);
    assert!(!host.app().manage.modal());
    click(&mut host, "Not now");
    assert!(
        matches!(sent(&host),[Command::CancelInstall {plugin}] if plugin.as_str()=="unsafe-input")
    );
}

#[test]
fn reviewing_and_back_cannot_install_and_cancelling_a_replacement_keeps_the_old_package() {
    let mut snapshot = catalog(&[]);
    snapshot.plugins.push(plugin("alpha"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Details");
    click(&mut host, "Read the licence and notice");
    click(&mut host, "Next");
    assert!(!host.click_on(Role::Button, "Accept TOS"));
    click(&mut host, "Close");
    assert!(sent(&host).is_empty());
    snapshot.staged.push(plugin("alpha"));
    update(&mut host, &snapshot);
    click(&mut host, "Replace");
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
    host.frame();
    assert!(!host.app().manage.modal());
    assert!(matches!(sent(&host),[Command::CancelInstall{plugin}] if plugin.as_str()=="alpha"));
}

#[test]
fn outside_the_store_the_pre_picker_notice_never_accepts_risk_or_installs() {
    let snapshot = catalog(&[]);
    let mut host = host(&snapshot, SettingsTab::Extensions, PHONE);
    click(&mut host, "+ Install from file");
    assert!(shows(&host, "Before you choose a file"));
    click(&mut host, "I understand and accept the risk");
    assert!(sent(&host).is_empty());
    assert!(shows(&host, "The plugin picker is unavailable"));
    let file = tempfile::NamedTempFile::new().unwrap();
    let area = host.app().manage.drop_area;
    let here = (area.x + 4., area.y + 4.);
    assert!(host.files_hover(Some(here)));
    assert!(!host.files_hover(Some((-1., -1.))));
    assert!(host.drop_files(&[file.path().to_owned()], here.0, here.1));
    host.frame();
    assert!(shows(&host, view::Install::EMPTY));
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().to_owned(), dir.path().to_owned()];
    assert!(host.drop_files(&paths, here.0, here.1));
    host.frame();
    assert!(matches!(sent(&host), [Command::StageInstall { .. }]));
}

fn enter(host: &mut Headless<App>, name: &str, text: &str) {
    assert!(
        host.click_on(Role::TextField, name),
        "{name}: {:?}",
        named(host, Role::TextField)
    );
    host.frame();
    host.key(Keystroke::new(KeyValue::Character("a")).modifiers(xen::Modifiers::CONTROL));
    host.type_text(text);
    host.frame();
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
    host.frame();
}

#[test]
fn enabling_approval_process_health_and_two_press_removal_follow_the_snapshot() {
    let mut snapshot = catalog(&[]);
    snapshot.plugins.push(plugin("sample"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(host.click_on(Role::Switch, "RUNNING"));
    click(&mut host, "Restart");
    assert!(
        matches!(sent(&host),[Command::DisablePlugin{plugin},Command::RestartPlugin{plugin:again}] if plugin==again && plugin.as_str()=="sample")
    );
    snapshot.plugins[0].standing = Standing::Disabled;
    snapshot.plugins[0].status = PluginStatus::Stopped;
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Restart").is_none());
    assert!(host.click_on(Role::Switch, "OFF"));
    assert!(matches!(
        sent(&host).last(),
        Some(Command::EnablePlugin { .. })
    ));
    snapshot.plugins[0].standing = Standing::Changed;
    snapshot.plugins[0].program = Some("owner-measured-build".into());
    update(&mut host, &snapshot);
    assert!(host.find(Role::Switch, "CHANGED").is_none());
    click(&mut host, "Approve");
    assert!(
        matches!(sent(&host).last(),Some(Command::ApprovePlugin {program,..}) if program=="owner-measured-build")
    );
    snapshot.plugins[0].program = None;
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Approve").is_none());
    click(&mut host, "Remove");
    both_sizes(&mut host, "remove");
    click(&mut host, "Keep");
    assert!(
        !sent(&host)
            .iter()
            .any(|cmd| matches!(cmd, Command::RemovePackage { .. }))
    );
    click(&mut host, "Remove");
    click(&mut host, "Remove for good?");
    assert!(
        matches!(sent(&host).last(),Some(Command::RemovePackage{plugin}) if plugin.as_str()=="sample")
    );
}

#[test]
fn update_reinstall_and_automatic_updates_never_downgrade_or_accept_for_the_person() {
    let mut snapshot = catalog(&["sample"]);
    snapshot.plugins.push(plugin("sample"));
    snapshot.store.listings[0].installed_version = Some("1.0.0".into());
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    both_sizes(&mut host, "update");
    assert!(host.click_on(Role::Switch, "Automatic updates"));
    click(&mut host, "Update");
    assert!(
        matches!(sent(&host),[Command::PatchSettings{patch},Command::StoreInstall{plugin}] if patch.auto_update.as_ref().is_some_and(|change|change.on && change.plugin==*plugin))
    );
    snapshot.staged.push(plugin("sample"));
    update(&mut host, &snapshot);
    assert!(host.app().manage.modal());
    click(&mut host, "Cancel");
    assert!(matches!(
        sent(&host).last(),
        Some(Command::CancelInstall { .. })
    ));
    snapshot.staged.clear();
    snapshot.store.listings[0].installed_version = Some("4.0.0".into());
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Update").is_none());
    snapshot.plugins[0].standing = Standing::Broken;
    update(&mut host, &snapshot);
    click(&mut host, "Reinstall");
    assert!(matches!(
        sent(&host).last(),
        Some(Command::StoreInstall { .. })
    ));
    snapshot.store.status = StoreStatus::Loading;
    update(&mut host, &snapshot);
    assert!(!host.click_on(Role::Button, "Reinstall"));
    assert!(!host.click_on(Role::Button, "Refresh"));
    snapshot.store.status = StoreStatus::Failed;
    update(&mut host, &snapshot);
    click(&mut host, "Refresh");
    assert!(matches!(sent(&host).last(), Some(Command::StoreRefresh {})));
}

#[test]
fn a_later_store_request_waits_for_the_catalog_and_runs_once_without_replaying_old_requests() {
    use peersus_core::model::StoreAsked;
    let mut snapshot = catalog(&["first", "second"]);
    let request = |serial| {
        Some(StoreAsked {
            serial,
            plugin: PluginId::new("second").unwrap(),
        })
    };
    snapshot.store.asked = request(7);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(!host.app_mut().manage.take_store_jump());
    assert!(host.click_on(Role::TextField, "Search extensions"));
    host.frame();
    host.type_text("first");
    host.frame();
    snapshot.store.status = StoreStatus::Loading;
    snapshot.store.asked = request(8);
    let updated = View::of(&snapshot);
    host.app_mut().manage.refreshed(&updated, None);
    assert!(host.app_mut().manage.take_store_jump());
    host.app_mut().view = Some(updated);
    host.frame();
    assert!(sent(&host).is_empty());
    snapshot.store.status = StoreStatus::Ready;
    update(&mut host, &snapshot);
    update(&mut host, &snapshot);
    assert!(shows(&host, "second"));
    assert!(matches!(sent(&host),[Command::StoreInstall{plugin}] if plugin.as_str()=="second"));
    snapshot.plugins.push(plugin("second"));
    snapshot.store.asked = request(9);
    let updated = View::of(&snapshot);
    host.app_mut().manage.refreshed(&updated, None);
    assert!(host.app_mut().manage.take_store_jump());
    host.app_mut().view = Some(updated);
    host.frame();
    assert_eq!(sent(&host).len(), 1);
}

fn setting(
    id: &str,
    label: &str,
    kind: peersus_api::contributions::Kind,
) -> peersus_api::contributions::Setting {
    peersus_api::contributions::Setting {
        id: id.into(),
        label: label.into(),
        help: None,
        platforms: Vec::new(),
        kind,
        scope: Default::default(),
        public_read: None,
    }
}

#[test]
fn typed_settings_obey_the_declared_limits_and_never_change_a_different_device() {
    use peersus_api::contributions::{Kind, PublicRead, Scope};
    use peersus_core::plugins::Value;
    let mut snapshot = catalog(&[]);
    let mut info = plugin("options");
    let mut toggle = setting(
        "allow",
        "Fetch illustrations",
        Kind::Toggle { default: false },
    );
    toggle.public_read = Some(PublicRead {
        origin: "https://example.org".into(),
        root: "/assets".into(),
    });
    let mut per = setting("selected", "Enabled here", Kind::Toggle { default: false });
    per.scope = Scope::Device;
    info.manifest.contributions.settings = vec![
        toggle,
        setting(
            "count",
            "Copies",
            Kind::Number {
                min: 1,
                max: 4,
                default: 2,
            },
        ),
        setting(
            "title",
            "Title",
            Kind::Text {
                max_len: 4,
                default: String::new(),
            },
        ),
        setting(
            "format",
            "Format",
            Kind::Choice {
                choices: vec!["Plain".into(), "Rich".into()],
                default: "Plain".into(),
            },
        ),
        per,
    ];
    info.manifest.validate().unwrap();
    snapshot.plugins.push(info.clone());
    snapshot.peers = vec![peer("A", true), peer("B", false)];
    for size in [DESKTOP, PHONE] {
        let mut host = host(&snapshot, SettingsTab::Extensions, size);
        assert!(host.click_on(Role::Switch, "Fetch illustrations"));
        assert!(
            matches!(sent(&host),[Command::SetPublicReadSetting{resource,enabled:true,..}] if resource.root=="/assets")
        );
        host.app_mut().manage.jump(Target::Setting {
            plugin: info.id.clone(),
            id: "count".into(),
            peer: None,
        });
        host.frame();
        enter(&mut host, "Copies", "99");
        assert!(shows(&host, "Enter a value within the declared limits."));
        assert_eq!(sent(&host).len(), 1);
        shot_size(&mut host, size, "settings-invalid");
        enter(&mut host, "Copies", "3");
        assert!(
            matches!(sent(&host).last(),Some(Command::SetPluginSetting {setting,value:Value::Number(3),peer:None,..}) if setting=="count")
        );
        enter(&mut host, "Title", "abcde");
        assert_eq!(sent(&host).len(), 2);
        enter(&mut host, "Title", "café");
        assert!(
            matches!(sent(&host).last(),Some(Command::SetPluginSetting{setting,value:Value::Text(v),peer:None,..}) if setting=="title" && v=="café")
        );
        click(&mut host, "Rich");
        assert!(
            matches!(sent(&host).last(),Some(Command::SetPluginSetting {setting,value:Value::Text(v),peer:None,..}) if setting=="format" && v=="Rich")
        );
        if size == PHONE {
            host.app_mut().manage.jump(Target::Setting {
                plugin: info.id.clone(),
                id: "selected".into(),
                peer: Some(snapshot.peers[1].id.clone()),
            });
            host.frame();
        } else {
            wheel(&mut host, Scroll::End);
        }
        assert!(host.click_on(Role::Switch, "Enabled here"));
        assert!(
            matches!(sent(&host).last(),Some(Command::SetPluginSetting{setting,value:Value::Toggle(true),peer:Some(id),..}) if setting=="selected" && id==&snapshot.peers[1].id)
        );
        shot_size(&mut host, size, "device-controls");
    }
}

pub(in crate::native) fn action_plugin(
    input: peersus_api::contributions::ActionInput,
    per_device: bool,
    destructive: bool,
) -> PluginInfo {
    use peersus_api::{
        contributions::{Action, Source},
        manifest::{Export, Member},
    };
    let mut plugin = plugin("actions");
    let required = per_device.then(|| "may.run".to_owned());
    if let Some(cap) = &required {
        plugin
            .manifest
            .capabilities
            .insert(cap.clone(), "Send to one device".into());
    }
    plugin.manifest.exports.push(Export {
        service: "example".into(),
        description: "Operations".into(),
        version: 1,
        consumers: Default::default(),
        events: Default::default(),
        methods: [(
            "run".into(),
            Member {
                capability: required.clone(),
                description: "Run the selected operation".into(),
            },
        )]
        .into(),
    });
    plugin.manifest.contributions.actions.push(Action {
        id: "start".into(),
        label: "Run operation".into(),
        short_label: per_device.then(|| "Run".into()),
        input,
        accepts: None,
        target: Source {
            service: "example".into(),
            method: "run".into(),
        },
        capability: required,
        needs_device: per_device,
        destructive,
        timeout_ms: 2000,
        chord: None,
        help: None,
    });
    plugin.manifest.validate().unwrap();
    plugin
}

#[test]
fn actions_require_the_online_peer_and_its_grant_confirm_destruction_and_still_cancel_when_disabled()
 {
    use peersus_core::{
        model::{ActionState, ActionStatus},
        plugins::Grants,
    };
    let mut snapshot = catalog(&[]);
    let info = action_plugin(peersus_api::contributions::ActionInput::None, true, true);
    snapshot.plugins.push(info.clone());
    snapshot.peers.push(peer("North", true));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(!host.click_on(Role::Button, "Run"));
    snapshot.peers[0].grants.insert(
        info.id.clone(),
        Grants::new([
            peersus_api::permission::Permission::new(info.id.as_str(), "may.run").unwrap(),
        ])
        .unwrap(),
    );
    snapshot.peers[0].online = false;
    update(&mut host, &snapshot);
    assert!(!host.click_on(Role::Button, "Run"));
    snapshot.peers[0].online = true;
    update(&mut host, &snapshot);
    click(&mut host, "Run");
    assert!(sent(&host).is_empty());
    click(&mut host, "Confirm Run");
    assert!(
        matches!(sent(&host),[Command::InvokeAction{action,peer:Some(id),..}] if action=="start" && id==&snapshot.peers[0].id)
    );
    snapshot.actions.push(ActionStatus {
        plugin: info.id,
        action: "start".into(),
        peer: Some(snapshot.peers[0].id.clone()),
        state: ActionState::Running,
        progress: None,
    });
    snapshot.peers[0].online = false;
    update(&mut host, &snapshot);
    click(&mut host, "Run");
    assert!(
        matches!(sent(&host).last(),Some(Command::CancelAction{action,peer:Some(id),..}) if action=="start" && id==&snapshot.peers[0].id)
    );
}

#[test]
fn a_secret_is_never_an_accessibility_name_and_invalid_text_never_invokes_an_action() {
    let mut snapshot = catalog(&[]);
    snapshot.plugins.push(action_plugin(
        peersus_api::contributions::ActionInput::SecretText,
        false,
        false,
    ));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(host.click_on(Role::TextField, "Run operation"));
    host.frame();
    host.type_text("not a credential");
    host.frame();
    assert!(
        !host
            .scene()
            .described()
            .iter()
            .any(|region| host.scene().name(region).contains("credential"))
    );
    assert!(
        host.app_mut()
            .manage
            .editor()
            .is_some_and(|(_, field)| field.kind == InputKind::Password)
    );
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
    host.frame();
    assert!(shows(&host, "not a credential"));
    host.focus(false);
    host.frame();
    assert!(!host.scene().text.contains("not a credential"));
    // The inactive password mask must not reveal the length of the rejected draft.
    assert!(shows(&host, "••••••"));
    both_sizes(&mut host, "invalid-secret");
    assert!(paragraph(
        &host,
        "The API key must contain 1–8192 printable ASCII bytes without spaces"
    ));
    host.focus(true);
    assert!(host.click_on(Role::TextField, "Run operation"));
    host.frame();
    assert!(shows(&host, "not a credential"));
    assert!(sent(&host).is_empty());
}

#[test]
fn a_lost_focus_and_scrolling_back_both_disarm_the_warning() {
    let mut snapshot = catalog(&[]);
    let mut info = plugin("outside");
    info.from_store = false;
    snapshot.staged.push(info);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Install");
    host.wheel(600., 390., Scroll::End);
    host.frame();
    let button = host.find(Role::Button, "Hold to confirm").unwrap().bounds;
    host.press(Pointer::Mouse, button.x + 10., button.y + 12.);
    host.frame();
    host.focus(false);
    host.advance(Duration::from_secs(3));
    host.frame();
    host.release(Pointer::Mouse, button.x + 10., button.y + 12.);
    host.frame();
    host.focus(true);
    assert!(host.find(Role::Button, "Hold to confirm").is_some());
    host.wheel(600., 390., Scroll::Home);
    host.frame();
    assert!(!host.click_on(Role::Button, "Hold to confirm"));
    click(&mut host, "Cancel");
    assert!(matches!(sent(&host), [Command::CancelInstall { .. }]));
}

#[test]
fn only_validated_visible_links_open_and_long_agreements_cannot_move_the_buttons() {
    use std::sync::{Arc, Mutex};
    let mut snapshot = catalog(&[]);
    let mut staged = plugin("documents");
    let page = &mut staged.manifest.agreements.as_mut().unwrap().pages[0];
    page.body.extend((0..40).map(|_| Block::Paragraph {
        text: "An unusually long paragraph to read before continuing. ".repeat(10),
        muted: false,
    }));
    snapshot.staged.push(staged);
    let mut host = host(&snapshot, SettingsTab::Extensions, PHONE);
    let opened = Arc::new(Mutex::new(Vec::new()));
    let sink = opened.clone();
    host.app_mut().manage.platform(&link::Platform {
        open_url: Some(link::UrlOpener(Arc::new(move |url| {
            sink.lock().unwrap().push(url.to_owned());
            true
        }))),
        ..Default::default()
    });
    click(&mut host, "Install");
    let cancel = host.find(Role::Button, "Cancel").unwrap().bounds;
    let next = host.find(Role::Button, "Next").unwrap().bounds;
    let heading = |host: &Headless<App>| {
        let scene = host.scene();
        scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Text { range, y, size, .. }
                    if scene.text.get(range.clone()) == Some("Redistribution licence") =>
                {
                    Some((*y, *size))
                }
                _ => None,
            })
            .unwrap()
    };
    let title = heading(&host);
    assert_eq!(title.1, 20.);
    assert!(host.click_on(Role::Link, "https://example.org/licence"));
    assert!(host.click_on(Role::Link, "https://example.org/source"));
    assert_eq!(
        *opened.lock().unwrap(),
        ["https://example.org/licence", "https://example.org/source"]
    );
    let track = host.find(Role::Slider, "Position").unwrap().bounds;
    host.click(track.x + 10., track.y + track.h - 10.);
    host.frame();
    assert!(crate::native::tests::thumb(&host, track).is_some());
    assert!(
        matches!(host.find(Role::Slider, "Position").unwrap().value, xen::Value::Number {value, ..} if (value - track.h).abs() < 0.1)
    );
    host.wheel(210., 450., Scroll::End);
    host.frame();
    assert!(!host.click_on(Role::Link, "https://example.org/source"));
    assert_eq!(heading(&host), title);
    assert!(!host.click_on(Role::Button, "Search settings"));
    assert_eq!(host.find(Role::Button, "Cancel").unwrap().bounds, cancel);
    assert_eq!(host.find(Role::Button, "Next").unwrap().bounds, next);
    assert!(!host.click_on(Role::Button, "Accept TOS"));
}

#[test]
fn clipping_a_card_keeps_its_draft_but_losing_access_discards_it() {
    use crate::native::contributed::tests::{self as guest, node};
    use peersus_api::contributions::{ActionInput, Placement};
    use serde_json::json;
    use xen::Render;
    let field = json!({"k":"field", "id":"draft", "placeholder":"Draft", "value":"Seed"});
    let mut snapshot = guest::snapshot(node(field.clone()));
    let mut info = action_plugin(ActionInput::None, false, false);
    info.id = guest::plugin();
    let mut page = snapshot.plugins[0].manifest.contributions.pages.remove(0);
    page.placement = Placement::Settings;
    page.source = Some(info.manifest.contributions.actions.remove(0).target);
    info.manifest.contributions.pages.push(page);
    info.manifest.validate().unwrap();
    snapshot.plugins[0] = info;
    snapshot
        .plugins
        .extend((0..14).map(|i| plugin(&format!("other{i}"))));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    // One point over the Extensions list scrolls it both ways.
    let list = host
        .scene()
        .described()
        .iter()
        .find(|region| matches!(region.target, Some(Action::Manage(_))))
        .map(|region| (region.bounds.x + 2., region.bounds.y + 2.))
        .unwrap();
    assert!(host.click_on(Role::TextField, "Draft"));
    host.type_text("!");
    host.frame();
    assert_eq!(host.app_mut().editor().unwrap().1.text(), "Seed!");
    host.wheel(list.0, list.1, Scroll::End);
    host.frame();
    assert!(host.find(Role::TextField, "Draft").is_none());
    assert!(host.app_mut().editor().is_none());
    host.frame();
    // The clipped measurement is not reused across a new owner tree.
    snapshot.page_views[0].view = node(json!({"k":"column", "children":[field,
        {"k":"button", "id":"new", "label":"Fresh item"}]}));
    update(&mut host, &snapshot);
    host.app_mut().settings.open(SettingsTab::Extensions);
    host.frame();
    assert!(host.find(Role::TextField, "Draft").is_some());
    assert!(host.find(Role::Button, "Fresh item").is_some());
    assert!(host.click_on(Role::TextField, "Draft"));
    assert_eq!(host.app_mut().editor().unwrap().1.text(), "Seed!");
    snapshot.plugins[0].agreed = false;
    update(&mut host, &snapshot);
    assert!(host.find(Role::TextField, "Draft").is_none());
    snapshot.plugins[0].agreed = true;
    update(&mut host, &snapshot);
    assert!(host.click_on(Role::TextField, "Draft"));
    assert_eq!(host.app_mut().editor().unwrap().1.text(), "Seed");
}

#[test]
fn embedded_pages_route_same_named_targets_separately_and_leave_when_not_agreed() {
    use peersus_api::{
        contributions::{ActionInput, Page as Declared, Placement, Surface},
        elements::{Event as GuestEvent, Node},
    };
    use peersus_core::model::PageView;
    let mut snapshot = catalog(&[]);
    let mut info = action_plugin(ActionInput::None, false, false);
    let source = info.manifest.contributions.actions.remove(0).target;
    for (id, name) in [("left", "Choose one"), ("right", "Choose two")] {
        info.manifest.contributions.pages.push(Declared {
            id: id.into(),
            label: name.into(),
            placement: Placement::Settings,
            source: Some(source.clone()),
            icon: None,
            surface: Some(Surface::Elements),
            needs_device: false,
            capability: None,
            platforms: Vec::new(),
        });
        let node = Node::Button {
            id: "choose".into(),
            label: name.into(),
            overflow: Default::default(),
        };
        node.validate().unwrap();
        snapshot.page_views.push(PageView {
            plugin: info.id.clone(),
            page: id.into(),
            view: node,
        });
    }
    info.manifest.validate().unwrap();
    snapshot.plugins.push(info);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Choose two");
    let seen = |host: &Headless<App>, page| {
        host.app().manage.pages.said(page).is_some_and(|events| {
            events
                .iter()
                .any(|e| matches!(e,GuestEvent::Press{id} if id=="choose"))
        })
    };
    assert!(seen(&host, "right") && !seen(&host, "left"));
    click(&mut host, "Choose one");
    assert!(seen(&host, "left"));
    both_sizes(&mut host, "embedded");
    snapshot.page_views[1].view = Node::Choice {
        id: "style".into(),
        chosen: "low".into(),
        above: false,
        lead: None,
        options: [("low", "Normal contrast"), ("high", "High contrast")]
            .into_iter()
            .map(|(id, label)| peersus_api::elements::ChoiceOption {
                id: id.into(),
                label: label.into(),
            })
            .collect(),
    };
    update(&mut host, &snapshot);
    click(&mut host, "Normal contrast");
    assert!(!host.click_on(Role::Button, "Choose one"));
    host.resize(PHONE.0, PHONE.1);
    host.frame();
    let choice = host.find(Role::Button, "High contrast").unwrap();
    let nav = host
        .scene()
        .described()
        .iter()
        .find(|d| d.target == Some(Action::Open(Page::Send)))
        .unwrap()
        .bounds;
    let r = choice.bounds;
    assert!(r.y >= view::HEADER_TAB && r.y + r.h <= nav.y);
    assert_eq!(
        host.scene().target(r.x + r.w / 2., r.y + r.h / 2.),
        choice.target
    );
    host.resize(DESKTOP.0, DESKTOP.1);
    host.frame();
    both_sizes(&mut host, "embedded-choice");
    click(&mut host, "High contrast");
    assert!(
        host.app()
            .manage
            .pages
            .said("right")
            .unwrap()
            .iter()
            .any(|e| matches!(e,GuestEvent::Select{id,option} if id=="style" && option=="high"))
    );
    use peersus_api::elements::{Length, Observe, Style};
    snapshot.page_views[1].view = Node::Box {
        id: Some("zoom".into()),
        style: Style {
            width: Length::Px(120),
            height: Length::Px(56),
            ..Default::default()
        },
        observe: vec![Observe::Pinch, Observe::Wheel],
        children: Vec::new(),
    };
    update(&mut host, &snapshot);
    let region = host.find(Role::Group, "zoom").unwrap();
    let panel = region.bounds;
    assert!(matches!(
        region.target,
        Some(Action::Manage(Act::Guest(..)))
    ));
    let (x, y) = (panel.x + 10., panel.y + 12.);
    assert!(!host.wheel_by(0., 0., (1., 0.), true));
    assert!(host.wheel_by(x, y, (1., 2.), true));
    assert!(
        host.app()
            .manage
            .pages
            .said("right")
            .unwrap()
            .iter()
            .any(|e| matches!(e,GuestEvent::Wheel{id,dx:1000,dy:2000,..} if id=="zoom"))
    );
    assert!(!host.touch(1, TouchPhase::Start, 0., 0.));
    host.touch(1, TouchPhase::Cancel, 0., 0.);
    assert!(host.touch(1, TouchPhase::Start, x, y));
    assert!(host.touch(2, TouchPhase::Start, x + 30., y));
    assert!(host.touch(2, TouchPhase::Move, x + 60., y));
    assert!(host.touch(2, TouchPhase::End, x + 60., y));
    assert!(host.touch(1, TouchPhase::End, x, y));
    assert!(
        host.app()
            .manage
            .pages
            .said("right")
            .unwrap()
            .iter()
            .any(|e| matches!(e,GuestEvent::Pinch{id,scale:20_000,begin:false,..} if id=="zoom"))
    );
    // The Settings search control floats over the embedded touch surface.
    // Its contact must reach the pill rather than the guest behind it.
    if let Node::Box { style, .. } = &mut snapshot.page_views[1].view {
        style.width = Length::Percent(10_000);
        style.height = Length::Px(300);
    }
    let mut phone = Headless::new(App::showing(View::of(&snapshot)), PHONE.0, PHONE.1);
    phone.frame();
    click(&mut phone, "Settings");
    assert!(phone.click_on(Role::Tab, "Extensions"));
    phone.frame();
    let zoom = phone.find(Role::Group, "zoom").unwrap().bounds;
    let pill = phone.find(Role::Button, "Search settings").unwrap().bounds;
    let (x, y) = (pill.x + pill.w / 2., pill.y + pill.h / 2.);
    assert!(zoom.contains(x, y), "guest {zoom:?}, search {pill:?}");
    assert!(!phone.touch(2, TouchPhase::Start, x, y));
    phone.touch(2, TouchPhase::End, x, y);
    phone.frame();
    assert_eq!(
        phone.find(Role::Button, "Search settings").unwrap().value,
        xen::Value::Selected(true)
    );
    // Both the card's captive document and its inner scroller use this page's
    // instance, not the window's current primary extension page.
    snapshot.page_views[1].view = crate::native::contributed::tests::node(serde_json::json!({
        "k":"column", "children":[
            {"k":"box", "id":"local", "style":{"width":{"unit":"px","value":200},
                "height":{"unit":"px","value":120}, "scroll":true},
                "children":[{"k":"box", "id":"inner", "style":{"height":{"unit":"px","value":380}}}]},
            {"k":"box", "style":{"height":{"unit":"px","value":620}}}
        ]
    }));
    update(&mut host, &snapshot);
    let guest = |host: &Headless<App>| {
        host.scene()
            .described()
            .iter()
            .find(|d| {
                matches!(
                    d.target,
                    Some(Action::Scrollbar(crate::native::scrollbar::Bar::Guest(
                        Some(_),
                        _,
                        _
                    )))
                )
            })
            .copied()
            .unwrap()
    };
    let track = guest(&host).bounds;
    host.click(track.x + 10., track.y + track.h - 10.);
    host.frame();
    assert!(matches!(
        guest(&host).value,
        xen::Value::Number { value: 120., .. }
    ));
    let card = target(Act::Pages(Item::plugin(0, &snapshot.plugins[0])));
    let (lane, value, _) = crate::native::tests::bar(&host, card);
    assert_eq!(value, 0.);
    host.wheel(lane.x + 10., lane.y + 10., Scroll::End);
    host.frame();
    let (_, value, limit) = crate::native::tests::bar(&host, card);
    assert_eq!(value, limit);
    snapshot.plugins[0].agreed = false;
    update(&mut host, &snapshot);
    assert!(host.find(Role::Button, "Choose one").is_none());
    assert!(host.app().manage.pages.said("right").is_none());
}

#[test]
fn hidden_cards_refuse_unanswered_prompts_and_bad_declarations_do_not_mount_fields() {
    use peersus_core::model::{ActionState, ActionStatus, ExtensionPrompt};
    let mut snapshot = catalog(&[]);
    let info = action_plugin(peersus_api::contributions::ActionInput::None, false, false);
    snapshot.actions.push(ActionStatus {
        plugin: info.id.clone(),
        action: "start".into(),
        peer: None,
        state: ActionState::Running,
        progress: None,
    });
    snapshot.extension_prompts.push(ExtensionPrompt {
        id: 73,
        plugin: info.id.clone(),
        origin: "https://example.org".into(),
    });
    snapshot.plugins.push(info);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(host.find(Role::TextField, "Run operation").is_some());
    assert!(host.click_on(Role::TextField, "Search extensions"));
    host.frame();
    host.type_text("no-match");
    host.frame();
    assert!(matches!(
        sent(&host),
        [Command::AnswerExtensionPrompt {
            id: 73,
            accepted: false,
            secret: None,
            remove: false
        }]
    ));
    snapshot.plugins[0]
        .manifest
        .contributions
        .settings
        .push(setting(
            "bad",
            "Untrusted setting",
            peersus_api::contributions::Kind::Text {
                default: "".into(),
                max_len: 0,
            },
        ));
    update(&mut host, &snapshot);
    host.app_mut()
        .manage
        .jump(Target::Plugin(snapshot.plugins[0].id.clone()));
    host.frame();
    assert!(host.find(Role::TextField, "Untrusted setting").is_none());
    assert!(host.find(Role::TextField, "Run operation").is_none());
    assert!(host.find(Role::Button, "Remove").is_some());
}

#[cfg(not(target_os = "android"))]
#[test]
fn leaving_a_secret_field_answers_the_current_owner_prompt_once() {
    use peersus_app::runtime::{Client, Reply};
    use peersus_core::model::{ActionState, ActionStatus, ExtensionPrompt};
    use std::sync::Arc;
    let mut snapshot = catalog(&[]);
    let info = action_plugin(peersus_api::contributions::ActionInput::None, false, false);
    snapshot.actions.push(ActionStatus {
        plugin: info.id.clone(),
        action: "start".into(),
        peer: None,
        state: ActionState::Running,
        progress: None,
    });
    snapshot.extension_prompts.push(ExtensionPrompt {
        id: 9,
        plugin: info.id.clone(),
        origin: "https://example.org".into(),
    });
    snapshot.plugins.push(info);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    let (_publish, records) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, mut commands) = Client::local(records);
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let session = link::Session::over(client, executor);
    let link = session.link.as_ref().unwrap();
    host.app_mut().manage.owner.link = Some(link.clone());
    assert!(host.click_on(Role::TextField, "Run operation"));
    host.frame();
    host.type_text("sample-draft");
    host.frame();
    assert!(host.click_on(Role::TextField, "Search extensions"));
    host.frame();
    let answered=link.executor().block_on(async {
        tokio::time::timeout(Duration::from_secs(2),commands.answer_next(|cmd| {
            assert!(matches!(cmd,Command::AnswerExtensionPrompt{id:9,accepted:true,secret:Some(secret),remove:false} if secret.expose()=="sample-draft"));
            Some(Ok(Reply::Applied))
        })).await.unwrap()
    });
    assert!(answered);
    assert!(!host.click_on(Role::Button, "Submit"));
    assert!(!host.click_on(Role::TextField, "Run operation"));
}

#[cfg(feature = "private-store")]
#[test]
fn the_private_catalog_validates_before_applying_and_cancel_discards_input() {
    let mut host = host(&catalog(&[]), SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Private development catalog");
    let label = "GitHub token with repository Contents: read";
    assert!(host.click_on(Role::TextField, label));
    host.frame();
    host.type_text(&"x".repeat(513));
    host.frame();
    click(&mut host, "Save and apply");
    assert!(paragraph(
        &host,
        "The GitHub token must be a single line of at most 512 bytes"
    ));
    click(&mut host, "Cancel");
    click(&mut host, "Private development catalog");
    assert!(host.click_on(Role::TextField, label));
    assert!(
        host.app_mut()
            .manage
            .editor()
            .is_some_and(|(_, e)| e.kind == InputKind::Password && e.text().is_empty())
    );
}

#[test]
fn a_wide_device_row_pans_and_an_exact_search_exposes_the_wanted_control() {
    use peersus_api::contributions::{Kind, Scope};
    let mut snapshot = catalog(&[]);
    let mut info = plugin("options");
    for (id, label) in [("one", "First"), ("two", "Second"), ("three", "Third")] {
        let mut option = setting(id, label, Kind::Toggle { default: false });
        option.scope = Scope::Device;
        info.manifest.contributions.settings.push(option);
    }
    snapshot.peers.push(peer("North", true));
    snapshot.plugins.push(info.clone());
    let mut host = host(&snapshot, SettingsTab::Extensions, PHONE);
    let first = host.find(Role::Switch, "First").unwrap().bounds;
    assert!(host.find(Role::Switch, "Third").is_none());
    assert!(host.wheel_by(first.x + 4., first.y + 4., (540., 0.), true));
    host.frame();
    let pan = target(Act::DeviceRow(
        Item::plugin(0, &info),
        Item::new(0, &snapshot.peers[0].id.0),
    ));
    let (lane, offset, _) = crate::native::tests::bar(&host, pan);
    assert!(offset > 0. && lane.y >= first.y + first.h);
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    assert!(host.click_on(Role::Switch, "Third"));
    assert!(
        matches!(sent(&host),[Command::SetPluginSetting{setting,peer:Some(id),..}] if setting=="three" && id==&snapshot.peers[0].id)
    );
    host.app_mut().manage.jump(Target::Setting {
        plugin: info.id,
        id: "one".into(),
        peer: Some(snapshot.peers[0].id.clone()),
    });
    host.frame();
    assert!(host.click_on(Role::Switch, "First"));
    assert!(
        matches!(sent(&host).last(),Some(Command::SetPluginSetting{setting,..}) if setting=="one")
    );
}

#[test]
fn a_store_order_phrase_never_shrinks_when_its_strip_is_narrow() {
    let mut host = host(
        &catalog(&["zulu", "alpha"]),
        SettingsTab::Extensions,
        (320, 840),
    );
    let start = host
        .find(Role::Button, "Not installed first")
        .unwrap()
        .bounds;
    assert!(start.w > 120.);
    let (x, y) = (start.x + start.w - 4., start.y + start.h / 2.);
    let pointer = Pointer::Touch(7);
    host.press(pointer, x, y);
    host.move_to(pointer, x - 114., y);
    host.frame();
    let during_drag = host.find(Role::Button, "A to Z").unwrap().bounds;
    host.release(pointer, x - 114., y);
    host.frame();
    let last = host.find(Role::Button, "A to Z").unwrap().bounds;
    assert_eq!(last, during_drag, "release must not move the strip twice");
    assert!(last.w > 60.);
    let (lane, offset, _) = crate::native::tests::bar(&host, target(Act::Orders));
    assert!(offset > 0. && lane.y >= last.y + last.h);
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    click(&mut host, "A to Z");
    assert!(
        host.app()
            .manage
            .cards
            .id(host.app().view.as_ref().unwrap(), 0)
            .is_some_and(|id| id.as_str() == "alpha")
    );
    assert!(sent(&host).is_empty());
}

#[cfg(not(target_os = "android"))]
#[test]
fn a_file_drop_is_offered_only_to_the_particular_embedded_page_hit() {
    use peersus_api::{
        contributions::{ActionInput, Page as Declared, Placement, Surface},
        elements::{Node, Observe, Style},
    };
    use peersus_app::runtime::{Client, Reply};
    use peersus_core::model::PageView;
    use std::sync::Arc;
    let mut snapshot = catalog(&[]);
    let mut info = action_plugin(ActionInput::None, false, false);
    let source = info.manifest.contributions.actions.remove(0).target;
    info.manifest.contributions.pages.push(Declared {
        id: "files".into(),
        label: "Files".into(),
        placement: Placement::Settings,
        source: Some(source),
        icon: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: Vec::new(),
    });
    let node = Node::Box {
        id: Some("choose".into()),
        style: Style::default(),
        observe: vec![Observe::File],
        children: vec![Node::Button {
            id: "more".into(),
            label: "Embedded files".into(),
            overflow: Default::default(),
        }],
    };
    node.validate().unwrap();
    snapshot.page_views.push(PageView {
        plugin: info.id.clone(),
        page: "files".into(),
        view: node,
    });
    snapshot.plugins.push(info.clone());
    let (_source, records) = tokio::sync::watch::channel(Arc::new(snapshot.clone()));
    let (client, mut commands) = Client::local(records);
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let session = link::Session::over(client, executor);
    let link = session.link.as_ref().unwrap();
    let mut app = App::showing(View::of(&snapshot));
    app.local = Some(link.clone());
    app.page = Page::Settings;
    app.settings.open(SettingsTab::Extensions);
    let mut host = Headless::new(app, DESKTOP.0, DESKTOP.1);
    host.frame();
    let rect = host.find(Role::Button, "Embedded files").unwrap().bounds;
    let point = (rect.x + 4., rect.y + 4.);
    let file = tempfile::NamedTempFile::new().unwrap();
    let paths = vec![file.path().to_owned()];
    assert!(!host.app().manage.drop_wanted((rect.x, rect.y - 8.)));
    assert!(host.files_hover(Some(point)));
    assert!(!host.drop_files(&paths, -1., -1.));
    assert!(host.drop_files(&paths, point.0, point.1));
    link.executor().block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let mut delivered = false;
                assert!(
                    commands
                        .answer_next(|cmd| {
                            match cmd {
                                Command::PageFile {
                                    plugin,
                                    page,
                                    id,
                                    paths: received,
                                } => {
                                    assert!(
                                        plugin == info.id
                                            && page == "files"
                                            && id == "choose"
                                            && received == paths
                                    );
                                    delivered = true;
                                }
                                Command::WindowOpened {} | Command::PageEvent { .. } => (),
                                other => panic!(
                                    "a page drop must not stage a package or a Send draft: {other:?}"
                                ),
                            }
                            Some(Ok(Reply::Applied))
                        })
                        .await
                );
                if delivered {
                    break;
                }
            }
        })
        .await
        .unwrap();
    });
}

#[test]
fn an_empty_manager_has_no_guest_controls_and_only_offers_real_permissions() {
    let mut snapshot = catalog(&[]);
    snapshot.store.status = StoreStatus::NotConfigured;
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(shows(&host, "No plugins installed."));
    assert!(!host.click_on(Role::Button, "Refresh"));
    assert!(!host.click_on(Role::Button, "Install"));
    host.app_mut().settings.open(SettingsTab::Permissions);
    host.frame();
    assert!(shows(&host, "No plugins installed, so nothing to allow."));
    let mut info = plugin("permissions");
    info.grantable
        .per_device
        .push(peersus_api::permission::Permission::new("permissions", "read").unwrap());
    snapshot.plugins.push(info);
    snapshot.plugins.push(plugin("helper"));
    update(&mut host, &snapshot);
    click(&mut host, "permissions");
    assert!(shows(
        &host,
        "Pair a device to allow this plugin anything for it."
    ));
    click(&mut host, "helper");
    assert!(shows(&host, "It cannot be granted anything."));
    assert!(host.find(Role::Switch, "permissions → read").is_none());
    assert!(sent(&host).is_empty());
}

#[test]
fn the_footer_keeps_its_order_when_the_window_needs_two_button_rows() {
    let mut snapshot = catalog(&[]);
    snapshot.staged.push(plugin("compact"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Install");
    host.resize(248, 600);
    host.frame();
    click(&mut host, "Next");
    let panel = host.find(Role::Dialog, "Install").unwrap().bounds;
    let control = |name| host.find(Role::Button, name).unwrap().bounds;
    let (cancel, back, accept) = (control("Cancel"), control("Back"), control("Accept TOS"));
    assert!(cancel.x <= back.x && cancel.y + cancel.h <= accept.y && back.x + back.w <= accept.x);
    assert!(accept.x + accept.w <= panel.x + panel.w && accept.y + accept.h <= panel.y + panel.h);
    assert!(accept.y + accept.h >= panel.y + panel.h - 12.);
    click(&mut host, "Cancel");
    assert!(matches!(sent(&host), [Command::CancelInstall { .. }]));
}

#[test]
fn only_the_focused_secret_is_readable_without_changing_its_keyboard_role_or_logging() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Events(Arc<AtomicUsize>);
    impl tracing::Subscriber for Events {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            self.0.fetch_add(1, Ordering::Relaxed);
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }
    let mut snapshot = catalog(&[]);
    snapshot.plugins.push(action_plugin(
        peersus_api::contributions::ActionInput::SecretText,
        false,
        false,
    ));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(host.click_on(Role::TextField, "Run operation"));
    host.frame();
    let tracer = Arc::new(AtomicUsize::new(0));
    let sample = "synthetic-input";
    tracing::subscriber::with_default(Events(tracer.clone()), || {
        host.type_text(sample);
        host.frame();
        assert!(
            host.app_mut()
                .manage
                .editor()
                .is_some_and(
                    |(_, editor)| editor.kind == InputKind::Password && editor.text() == sample
                )
        );
        assert!(host.scene().text.contains(sample));
        assert!(xen::clipboard::write("clipboard sentinel"));
        for key in ["a", "c", "x"] {
            host.key(Keystroke::new(KeyValue::Character(key)).modifiers(xen::Modifiers::CONTROL));
        }
        host.frame();
        assert_eq!(
            xen::clipboard::read().as_deref(),
            Some("clipboard sentinel")
        );
        assert!(host.scene().text.contains(sample));
        assert!(
            host.scene()
                .described()
                .iter()
                .all(|region| !host.scene().name(region).contains(sample))
        );
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        host.frame();
        assert!(!host.scene().text.contains(sample));
        assert!(shows(&host, "••••••"));
        assert!(
            host.scene()
                .described()
                .iter()
                .all(|region| !host.scene().name(region).contains(sample))
        );
    });
    assert_eq!(tracer.load(Ordering::Relaxed), 0);
}

#[test]
fn cancelling_after_the_hold_and_even_the_last_page_records_no_acceptance() {
    use xen::Render;
    let mut snapshot = catalog(&[]);
    let mut staged = plugin("local-documents");
    staged.from_store = false;
    let mut terms = document().pages.remove(1);
    terms.kind = Kind::Terms;
    terms.title = "Third document".into();
    staged
        .manifest
        .agreements
        .as_mut()
        .unwrap()
        .pages
        .push(terms);
    snapshot.staged.push(staged);
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    both_sizes(&mut host, "staged");
    click(&mut host, "Install");
    let accept = target(Act::Agreement(Turn::Accept));
    let next = |index| target(Act::Agreement(Turn::Next(index)));
    assert!(!host.app_mut().event(accept, Event::Press));
    assert!(!host.app_mut().event(next(0), Event::Press));
    assert!(
        !host
            .app_mut()
            .event(target(Act::Agreement(Turn::Hold)), Event::Press)
    );
    host.wheel(600., 390., Scroll::End);
    host.frame();
    let hold = host.find(Role::Button, "Hold to confirm").unwrap().bounds;
    let (x, y) = (hold.x + 12., hold.y + 12.);
    host.press(Pointer::Mouse, x, y);
    host.advance(Duration::from_millis(crate::agreement_flow::RISK_HOLD_MS));
    host.release(Pointer::Mouse, x, y);
    host.frame();
    assert!(shows(&host, "Redistribution licence"));
    assert!(!host.app_mut().event(accept, Event::Press));
    click(&mut host, "Next");
    assert!(shows(&host, "About these tools"));
    assert!(!host.app_mut().event(next(0), Event::Press));
    assert!(!host.app_mut().event(accept, Event::Press));
    assert!(!host.click_on(Role::Button, "Accept TOS"));
    click(&mut host, "Next");
    assert!(shows(&host, "Third document"));
    assert!(host.find(Role::Button, "Accept TOS").is_some());
    assert!(sent(&host).is_empty());
    click(&mut host, "Cancel");
    assert!(!host.app_mut().event(accept, Event::Press));
    assert!(
        matches!(sent(&host),[Command::CancelInstall{plugin}] if plugin.as_str()=="local-documents")
    );
    snapshot.staged.clear();
    update(&mut host, &snapshot);
    assert!(shows(&host, "No plugins installed."));
    assert!(!host.app().manage.modal());
}

#[test]
fn the_agreement_grows_about_its_center_with_its_controls_and_pixels() {
    let mut snapshot = catalog(&[]);
    snapshot.settings.reduced_motion = false;
    snapshot.staged.push(plugin("motion"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Install");
    assert!(host.find(Role::Dialog, "Install").is_none());
    let span = Duration::from_millis(view::Popup::DURATION_MS);
    host.advance(span / 4);
    host.frame();
    let motion = view::Popup::at(0.25);
    let panel = host.find(Role::Dialog, "Install").unwrap().bounds;
    let next = host.find(Role::Button, "Next").unwrap();
    let action = next.target;
    let button = next.bounds;
    let y = button.y + button.h / 2.;
    assert_eq!(host.scene().target(button.x + button.w - 2., y), action);
    assert_ne!(host.scene().target(button.x + button.w + 2., y), action);
    let middle = panel.y + panel.h / 2.;
    assert!((middle - DESKTOP.1 as f32 / 2. - motion.lift).abs() < 0.01);
    let read = |host: &mut Headless<App>, dx| {
        crate::native::tests::rgb(host, DESKTOP, panel.x + dx, middle)
    };
    let outside = read(&mut host, -4.);
    assert_ne!(outside, read(&mut host, 4.));
    shot(&mut host, "agreement-arriving");
    host.advance(span * 3 / 4);
    host.frame();
    let full = host.find(Role::Dialog, "Install").unwrap().bounds;
    assert!((panel.w - full.w * motion.scale).abs() < 0.01);
    assert!((panel.h - full.h * motion.scale).abs() < 0.01);
    assert!((panel.x + panel.w / 2. - full.x - full.w / 2.).abs() < 0.01);
    let final_button = host.find(Role::Button, "Next").unwrap().bounds;
    assert!((button.w - final_button.w * motion.scale).abs() < 0.01);
    assert_eq!(read(&mut host, -4.), read(&mut host, 4.));
    assert_ne!(read(&mut host, -4.), outside);
    click(&mut host, "Next");
    assert!(shows(&host, "About these tools"));
}

#[test]
fn a_closing_overlay_consumes_repeated_input_without_answering_twice() {
    use xen::Render;
    let mut snapshot = catalog(&[]);
    snapshot.settings.reduced_motion = false;
    snapshot.staged.push(plugin("motion"));
    let mut host = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    click(&mut host, "Install");
    assert!(host.app().manage.modal());
    assert!(!host.click_on(Role::Button, "Next"));
    assert!(!host.click_on(Role::Button, "Install"));
    let span = Duration::from_millis(view::Popup::DURATION_MS);
    host.advance(span);
    host.frame();
    click(&mut host, "Next");
    click(&mut host, "Accept TOS");
    assert!(host.app().manage.modal());
    assert!(
        !host
            .app_mut()
            .event(target(Act::Agreement(Turn::Accept)), Event::Press)
    );
    assert!(!host.click_on(Role::Button, "Cancel"));
    host.advance(span);
    host.frame();
    assert!(!host.app().manage.modal());
    assert!(matches!(
        sent(&host),
        [Command::ConfirmInstall {
            risk_acknowledged: false,
            ..
        }]
    ));
}

#[test]
fn a_window_store_request_reaches_settings_without_changing_the_phone_page() {
    let snapshot = catalog(&["highlight"]);
    for (width, height) in [DESKTOP, PHONE] {
        let mut app = App::showing(View::of(&snapshot));
        app.page = Page::Send;
        app.manage.platform(&link::Platform {
            opened_with: Some(format!("{}highlight", peersus_core::model::STORE_LINK)),
            ..Default::default()
        });
        let mut window = Headless::new(app, width, height);
        window.frame();
        window.advance(Duration::from_millis(300));
        window.frame();
        assert_eq!(window.app().settings.tab, SettingsTab::Extensions);
        assert!(shows(&window, "highlight"));
        assert!(window.find(Role::Button, "Install").is_some());
        assert!(
            matches!(sent(&window),[Command::StoreInstall{plugin}] if plugin.as_str()=="highlight")
        );
        if width == PHONE.0 {
            assert_eq!(window.app().page, Page::Send);
            window.key(Keystroke::new(KeyValue::Named(NamedKey::BrowserBack)));
            window.frame();
            window.advance(Duration::from_millis(300));
            window.frame();
            assert!(window.find(Role::Button, "Install").is_none());
            assert_eq!(window.app().page, Page::Send);
        } else {
            assert_eq!(window.app().page, Page::Settings);
        }
    }
}

#[test]
fn settings_search_reveals_the_contributed_setting_even_below_long_catalogues() {
    let mut snapshot = catalog(&["first", "second", "third", "fourth", "fifth", "sixth"]);
    let mut info = plugin("options");
    info.manifest.contributions.settings.push(setting(
        "toggle",
        "Rendezvous selector",
        peersus_api::contributions::Kind::Toggle { default: false },
    ));
    snapshot.plugins.push(info);
    for size in [DESKTOP, PHONE] {
        let mut window = host(&snapshot, SettingsTab::Extensions, size);
        assert!(window.find(Role::Switch, "Rendezvous selector").is_none());
        click(&mut window, "Search settings");
        window.type_text("Rendezvous selector");
        window.frame();
        click(&mut window, "Rendezvous selector · Extensions");
        window.frame();
        assert!(window.click_on(Role::Switch, "Rendezvous selector"));
        assert!(
            matches!(sent(&window),[Command::SetPluginSetting {plugin,setting,value:peersus_core::plugins::Value::Toggle(true),peer:None}] if plugin.as_str()=="options" && setting=="toggle")
        );
    }
}

#[test]
fn platform_picker_does_not_run_on_cancel_or_acknowledge_a_future_manual_package() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut snapshot = catalog(&[]);
    let mut window = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    let calls = Arc::new(AtomicUsize::new(0));
    let picker = calls.clone();
    window.app_mut().manage.platform(&link::Platform {
        plugin_picker: Some(link::PluginPicker(Arc::new(move || {
            picker.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }))),
        ..Default::default()
    });
    click(&mut window, "+ Install from file");
    both_sizes(&mut window, "before-picker");
    click(&mut window, "Cancel");
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    click(&mut window, "+ Install from file");
    click(&mut window, "I understand and accept the risk");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(sent(&window).is_empty());
    let mut package = plugin("archive");
    package.from_store = false;
    snapshot.staged.push(package);
    update(&mut window, &snapshot);
    click(&mut window, "Install");
    assert!(shows(&window, "OUTSIDE THE STORE"));
    assert!(window.find(Role::Button, "Accept TOS").is_none());
    assert!(sent(&window).is_empty());
}

#[cfg(not(target_os = "android"))]
#[test]
fn closing_an_unanswered_prompt_refuses_only_the_current_request_without_sending_the_draft() {
    use peersus_app::runtime::{Client, Reply};
    use peersus_core::model::{ActionState, ActionStatus, ExtensionPrompt};
    use std::sync::Arc;
    let mut snapshot = catalog(&[]);
    let info = action_plugin(peersus_api::contributions::ActionInput::None, false, false);
    snapshot.actions.push(ActionStatus {
        plugin: info.id.clone(),
        action: "start".into(),
        peer: None,
        state: ActionState::Running,
        progress: None,
    });
    snapshot.extension_prompts.push(ExtensionPrompt {
        id: 90,
        plugin: info.id.clone(),
        origin: "https://example.org".into(),
    });
    snapshot.plugins.push(info);
    let mut window = host(&snapshot, SettingsTab::Extensions, DESKTOP);
    assert!(window.click_on(Role::TextField, "Run operation"));
    window.frame();
    window.type_text("temporary-draft");
    window.frame();
    snapshot.extension_prompts[0].id = 91;
    update(&mut window, &snapshot);
    assert!(
        window
            .app_mut()
            .manage
            .editor()
            .is_some_and(|(_, e)| e.text().is_empty())
    );
    let (_source, records) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, mut commands) = Client::local(records);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let session = link::Session::over(client, runtime);
    let link = session.link.as_ref().unwrap();
    window.app_mut().manage.owner.link = Some(link.clone());
    drop(window);
    let answered = link.executor().block_on(async {
        tokio::time::timeout(
            Duration::from_secs(2),
            commands.answer_next(|cmd| {
                assert!(matches!(
                    cmd,
                    Command::AnswerExtensionPrompt {
                        id: 91,
                        accepted: false,
                        secret: None,
                        remove: false
                    }
                ));
                Some(Ok(Reply::Applied))
            }),
        )
        .await
        .unwrap()
    });
    assert!(answered);
}

#[test]
fn a_guest_with_identical_words_cannot_cover_or_trigger_the_real_accept_control() {
    use peersus_api::{
        contributions::{ActionInput, Page as Declared, Placement, Surface},
        elements::Node,
    };
    use peersus_core::model::PageView;
    use xen::Render;
    let mut snapshot = catalog(&[]);
    let mut info = action_plugin(ActionInput::None, false, false);
    let source = info.manifest.contributions.actions.remove(0).target;
    info.manifest.contributions.pages.push(Declared {
        id: "page".into(),
        label: "Page".into(),
        placement: Placement::Settings,
        source: Some(source),
        icon: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: Vec::new(),
    });
    snapshot.page_views.push(PageView {
        plugin: info.id.clone(),
        page: "page".into(),
        view: Node::Button {
            id: "pretend".into(),
            label: "Accept TOS".into(),
            overflow: Default::default(),
        },
    });
    snapshot.plugins.push(info);
    let mut package = plugin("other");
    let page = &mut package.manifest.agreements.as_mut().unwrap().pages[0];
    page.title = "Accept TOS".into();
    page.links[0].label = "Accept TOS".into();
    snapshot.staged.push(package);
    let mut window = host(&snapshot, SettingsTab::Extensions, (1200, 1100));
    let guest = window
        .find(Role::Button, "Accept TOS")
        .unwrap()
        .target
        .unwrap();
    assert!(matches!(guest, Action::Manage(Act::Guest(..))));
    click(&mut window, "Install");
    assert!(shows(&window, "Accept TOS"));
    assert!(!window.click_on(Role::Button, "Accept TOS"));
    assert!(!window.app_mut().event(guest, Event::Press));
    assert!(!window.click_on(Role::Button, "Remove"));
    assert!(!window.click_on(Role::Button, "Restart"));
    assert!(!window.click_on(Role::Tab, "SEND"));
    click(&mut window, "Next");
    let real = window.find(Role::Button, "Accept TOS").unwrap();
    assert_eq!(real.target, Some(target(Act::Agreement(Turn::Accept))));
    assert!(!window.app_mut().event(guest, Event::Press));
    assert!(sent(&window).is_empty());
    click(&mut window, "Cancel");
    assert!(matches!(sent(&window),[Command::CancelInstall{plugin}] if plugin.as_str()=="other"));
}

#[test]
fn unsolicited_store_updates_wait_for_review_and_same_version_builds_explain_what_is_kept() {
    let mut snapshot = catalog(&["indexed"]);
    let info = plugin("indexed");
    snapshot.plugins.push(info.clone());
    let listing = &mut snapshot.store.listings[0];
    listing.installed_version = Some(listing.version.clone());
    listing.newer_build = true;
    listing.kept_older = true;
    let older = view::kept_older_note(listing).unwrap();
    let mut window = host(&snapshot, SettingsTab::Extensions, (1200, 1080));
    assert!(window.find(Role::Button, "Update").is_some());
    assert!(paragraph(&window, older));
    snapshot.staged.push(info);
    update(&mut window, &snapshot);
    assert!(!window.app().manage.modal());
    assert!(window.find(Role::Button, "Replace").is_some());
    assert!(!window.click_on(Role::Button, "Update"));
    assert!(!window.click_on(Role::Button, "Remove"));
    assert!(sent(&window).is_empty());
    click(&mut window, "Replace");
    assert!(!window.click_on(Role::Button, "Accept TOS"));
    click(&mut window, "Next");
    click(&mut window, "Accept TOS");
    assert!(
        matches!(sent(&window),[Command::ConfirmInstall{plugin,agreement:Some(digest),risk_acknowledged:false}] if plugin.as_str()=="indexed" && digest==&peersus_core::agreements::digest(&document()))
    );
}

#[test]
fn an_actions_terminal_failure_or_unshown_result_never_claims_success() {
    use peersus_core::model::{ActionFailure, ActionState, ActionStatus};
    let mut snapshot = catalog(&[]);
    let info = action_plugin(peersus_api::contributions::ActionInput::None, false, false);
    snapshot.plugins.push(info.clone());
    let mut window = host(&snapshot, SettingsTab::Extensions, (1200, 980));
    click(&mut window, "Run operation");
    assert!(
        matches!(sent(&window),[Command::InvokeAction{plugin,action,peer:None}] if plugin==&info.id && action=="start")
    );
    for result in [
        ActionState::DoneUnshown,
        ActionState::Blocked,
        ActionState::Cancelled,
        ActionState::Failed {
            reason: ActionFailure::CredentialRejected,
        },
        ActionState::Failed {
            reason: ActionFailure::TimedOut,
        },
        ActionState::Failed {
            reason: ActionFailure::RateLimited,
        },
    ] {
        snapshot.actions = vec![ActionStatus {
            plugin: info.id.clone(),
            action: "start".into(),
            peer: None,
            state: result,
            progress: None,
        }];
        update(&mut window, &snapshot);
        assert!(paragraph(&window, view::action_words(Some(result))));
        assert!(!shows(&window, "Completed"));
    }
    snapshot.actions[0].state = ActionState::Done;
    update(&mut window, &snapshot);
    assert!(shows(&window, "Completed"));
}

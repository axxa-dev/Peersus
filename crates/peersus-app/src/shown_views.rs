//! The views of other applications that extensions name for their pages ([`peersus_api::views`]).
//!
//! The owner keeps what was named and nothing else: it never meets the application that lends a view. The window borrows the
//! view, has the person pair the two and paints it; what a snapshot no longer names, it gives back. One extension never replaces,
//! places or forgets another's views. What an extension named goes with it when it stops, restarts, is turned off or is removed,
//! and is in no snapshot while it is not allowed to show it.
use peersus_api::views::{Forget, MAX_SHOWN, Show};
use peersus_core::{model::ShownView, plugins::PluginId};
use serde_json::Value;
use std::collections::BTreeMap;

/// The views of every extension, by whose they are and the extension's own id of each.
#[derive(Default)]
pub(crate) struct ShownViews(BTreeMap<(PluginId, String), Show>);

impl ShownViews {
    /// Name one view for `caller`, or replace the one under that id. Says whether anything changed. A refusal changes nothing.
    pub(crate) fn show(&mut self, caller: &PluginId, args: &Value) -> Result<bool, &'static str> {
        const REFUSED: &str = "That view was not understood";
        const FULL: &str = "This extension shows as many views as it may";
        let show = Show::parse(args).map_err(|_| REFUSED)?;
        let key = (caller.clone(), show.id.clone());
        match self.0.get(&key) {
            Some(old) if *old == show => return Ok(false),
            None if self.0.keys().filter(|(plugin, _)| plugin == caller).count() >= MAX_SHOWN => {
                return Err(FULL);
            }
            _ => {}
        }
        self.0.insert(key, show);
        Ok(true)
    }

    /// Let go of the views `args` names that `caller` named; the others are ignored. Says whether anything changed.
    pub(crate) fn forget(&mut self, caller: &PluginId, args: &Value) -> Result<bool, &'static str> {
        const REFUSED: &str = "Those views were not understood";
        let forget = Forget::parse(args).map_err(|_| REFUSED)?;
        let before = self.0.len();
        self.0
            .retain(|(plugin, id), _| plugin != caller || !forget.ids.contains(id));
        Ok(self.0.len() != before)
    }

    /// Everything of `caller` goes: it stopped, restarted, was turned off or was removed.
    pub(crate) fn forget_plugin(&mut self, caller: &PluginId) {
        self.0.retain(|(plugin, _), _| plugin != caller);
    }

    /// What the extensions that are `allowed` to show views name now, for the snapshot.
    pub(crate) fn snapshot(&self, allowed: impl Fn(&PluginId) -> bool) -> Vec<ShownView> {
        self.0
            .iter()
            .filter(|((plugin, _), _)| allowed(plugin))
            .map(|((plugin, _), show)| ShownView {
                plugin: plugin.clone(),
                show: show.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plugin(name: &str) -> PluginId {
        PluginId::new(name).unwrap()
    }

    fn named(id: &str, view: &str) -> Value {
        json!({"id": id, "application": "dev.example.board", "view": view})
    }

    fn ids(views: &ShownViews, of: &PluginId) -> Vec<String> {
        views
            .snapshot(|plugin| plugin == of)
            .into_iter()
            .map(|shown| shown.show.id)
            .collect()
    }

    #[test]
    fn a_view_is_named_replaced_and_let_go_of_by_the_extension_whose_it_is_alone() {
        let (one, other) = (plugin("one"), plugin("other"));
        let mut views = ShownViews::default();
        assert_eq!(views.show(&one, &named("a", "board")), Ok(true));
        assert_eq!(views.show(&one, &named("a", "board")), Ok(false));
        assert_eq!(views.show(&one, &named("a", "list")), Ok(true));
        assert_eq!(views.show(&other, &named("a", "board")), Ok(true));
        assert_eq!(views.snapshot(|_| true).len(), 2);
        assert_eq!(views.snapshot(|p| *p == one)[0].show.view, "list");

        assert_eq!(views.forget(&other, &json!({"ids": ["b"]})), Ok(false));
        assert_eq!(views.forget(&other, &json!({"ids": ["a", "b"]})), Ok(true));
        assert_eq!(
            (ids(&views, &one), ids(&views, &other)),
            (vec!["a".into()], vec![])
        );
        views.forget_plugin(&one);
        assert!(views.snapshot(|_| true).is_empty());
    }

    #[test]
    fn what_is_not_understood_or_one_too_many_is_refused_and_changes_nothing() {
        let one = plugin("one");
        let mut views = ShownViews::default();
        for n in 0..MAX_SHOWN {
            assert_eq!(views.show(&one, &named(&n.to_string(), "board")), Ok(true));
        }
        assert!(views.show(&one, &named("more", "board")).is_err());
        assert!(
            views
                .show(&one, &json!({"id": "0", "view": "board"}))
                .is_err()
        );
        assert_eq!(ids(&views, &one).len(), MAX_SHOWN);
        // One that is there can still be another.
        assert_eq!(views.show(&one, &named("0", "list")), Ok(true));
        assert_eq!(views.show(&plugin("other"), &named("a", "board")), Ok(true));
    }
}

//! The language actions and descriptions indexed by Settings search.
use crate::{
    i18n,
    view::{self, LanguageChoice},
};
use peersus_core::{config::Language, model::LanguageState};

/// The page's buttons, by the words on them; Settings search finds them by the same words.
pub const CHECK_AGAIN: &str = "Check again";
pub const IMPORT: &str = "Import a language file…";
pub const SAVE_TEMPLATE: &str = "Save the template…";
pub const SHARE: &str = "Share a translation (opens browser)";

const AI_TRANSLATED: &str = "AI translated";

/// The buttons this platform shows: a phone imports through the system's picker and has no template to save.
pub fn action_labels() -> &'static [&'static str] {
    if cfg!(target_os = "android") {
        &[CHECK_AGAIN, IMPORT, SHARE]
    } else {
        &[CHECK_AGAIN, IMPORT, SAVE_TEMPLATE, SHARE]
    }
}

/// The name a language gives itself, else its tag.
fn name_of(choices: &[LanguageChoice], language: Language) -> String {
    view::choice_of(choices, language)
        .map_or_else(|| language.tag().to_owned(), |choice| choice.name.clone())
}

/// What following the device's language means here: the device's language by its name, or English when it names none.
pub fn follow_words(
    language: Language,
    state: &LanguageState,
    choices: &[LanguageChoice],
) -> String {
    match state.device {
        Some(device) => i18n::format(
            language,
            "This device is set to {language}.",
            &[("language", &name_of(choices, device))],
        ),
        None => i18n::translate(
            language,
            "This device names no language, so English is used.",
        )
        .to_owned(),
    }
}

/// The fuller description Settings search indexes, including words no longer printed on the card.
fn about_words(language: Language, choice: &LanguageChoice) -> String {
    let mut about = i18n::format(
        language,
        "{percent}% translated",
        &[("percent", &choice.percent.to_string())],
    );
    let mut then = |more: &str| {
        about = i18n::format(
            language,
            "{first} · {second}",
            &[("first", &about), ("second", more)],
        );
    };
    if choice.language.is_english() {
        return about;
    }
    then(i18n::translate(
        language,
        if choice.imported {
            "Imported"
        } else if choice.downloaded {
            "Downloaded"
        } else {
            "Not downloaded"
        },
    ));
    if choice.machine {
        then(i18n::translate(language, AI_TRANSLATED));
    }
    if let Some(size) = choice.size_words() {
        then(&size);
    }
    about
}

/// What Languages gives Settings search: device language, coverage and file status, and the page's actions.
pub fn search(index: &mut crate::settings_index::Index, view: &view::View) {
    let language = index.language();
    let choices = view::language_choices(&view.languages, i18n::messages());
    index.add(
        "Use the device's language",
        follow_words(language, &view.languages, &choices),
    );
    for choice in &choices {
        index.add(&choice.name, about_words(language, choice));
    }
    let actions = action_labels()
        .iter()
        .map(|label| index.tr(label))
        .collect::<Vec<_>>()
        .join(" · ");
    index.add("TRANSLATE", actions);
}

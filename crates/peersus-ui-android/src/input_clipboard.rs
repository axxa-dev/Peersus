//! Xen's explicit copy and paste operations use only the foreground activity, never the
//! extension clipboard or its background access. Both paths share the same UTF-8 byte limit.
use crate::{extension_clipboard::MAX_BYTES, java::Arg};
use xen::clipboard::Provider;

/// The platform's side, behind a trait so that the policy above is tried without a phone.
trait Platform: Send + Sync {
    fn read(&self) -> Option<String>;
    fn write(&self, text: &str) -> bool;
}

struct Activity;
impl Platform for Activity {
    fn read(&self) -> Option<String> {
        crate::bridge::call_activity_string("inputClipboardRead")
            .ok()
            .flatten()
    }
    fn write(&self, text: &str) -> bool {
        crate::bridge::call_activity(
            "inputClipboardWrite",
            "(Ljava/lang/String;)V",
            &[Arg::Text(text)],
        )
        .is_ok()
    }
}

struct Foreground<P>(P);

impl<P: Platform> Provider for Foreground<P> {
    fn read(&self) -> Option<String> {
        self.0.read().filter(|text| text.len() <= MAX_BYTES)
    }

    fn write(&self, text: &str) -> bool {
        text.len() <= MAX_BYTES && self.0.write(text)
    }
}

pub(super) fn provider() -> impl Provider {
    Foreground(Activity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Phone {
        clip: Mutex<Option<String>>,
        fail: bool,
    }
    impl Platform for Phone {
        fn read(&self) -> Option<String> {
            if self.fail {
                return None;
            }
            self.clip.lock().unwrap().clone()
        }
        fn write(&self, text: &str) -> bool {
            if self.fail {
                return false;
            }
            *self.clip.lock().unwrap() = Some(text.to_owned());
            true
        }
    }

    #[test]
    fn a_copy_comes_back_whole_as_a_paste_including_text_beyond_ascii() {
        let clipboard = Foreground(Phone::default());
        assert!(clipboard.write("é🙂 λ🌍"));
        assert_eq!(clipboard.read().as_deref(), Some("é🙂 λ🌍"));
    }

    #[test]
    fn an_empty_or_non_text_clipboard_pastes_nothing() {
        let clipboard = Foreground(Phone::default());
        assert_eq!(clipboard.read(), None);
    }

    #[test]
    fn a_paste_larger_than_the_bound_is_refused_not_cut() {
        let clipboard = Foreground(Phone {
            clip: Mutex::new(Some("é".repeat(MAX_BYTES / 2 + 1))),
            ..Phone::default()
        });
        assert_eq!(clipboard.read(), None);
    }

    #[test]
    fn a_copy_larger_than_the_bound_never_reaches_the_platform() {
        let clipboard = Foreground(Phone {
            clip: Mutex::new(Some("kept".to_owned())),
            ..Phone::default()
        });
        assert!(!clipboard.write(&"a".repeat(MAX_BYTES + 1)));
        assert_eq!(clipboard.read().as_deref(), Some("kept"));
    }

    #[test]
    fn a_text_exactly_at_the_bound_is_allowed_both_ways() {
        let clipboard = Foreground(Phone::default());
        let text = "é".repeat(MAX_BYTES / 2);
        assert!(clipboard.write(&text));
        assert_eq!(clipboard.read(), Some(text));
    }

    #[test]
    fn an_unavailable_platform_neither_reads_nor_claims_to_have_copied() {
        let clipboard = Foreground(Phone {
            fail: true,
            ..Phone::default()
        });
        assert_eq!(clipboard.read(), None);
        assert!(!clipboard.write("x"));
    }
}

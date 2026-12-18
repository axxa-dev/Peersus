package dev.peersus.app;

/**
 * The person's agreement to remote control through Android's accessibility service. Before anything leads to that service
 * being turned on or used, the application itself says what the service does and the person agrees: Android's own warning
 * and the service's description are not that agreement. Nothing here touches Android; the caller keeps the answer and shows
 * the words.
 */
final class InputConsent {
    /** Where the answer is kept. */
    interface Store {
        boolean agreed();
        void agree();
    }
    /** Shows what is agreed to. Runs what it is given when the person agrees, and nothing when they refuse or leave. */
    interface Disclosure { void show(Runnable agreed); }

    private InputConsent() { }

    /**
     * Run {@code then} with the person's agreement: at once when it was given before, otherwise only after they agree now.
     * A refusal keeps nothing, so the next attempt asks again.
     */
    static void require(Store store, Disclosure disclosure, Runnable then) {
        if (store.agreed()) {
            then.run();
            return;
        }
        disclosure.show(() -> {
            store.agree();
            then.run();
        });
    }
}

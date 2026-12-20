package dev.peersus.app;

import java.util.ArrayList;
import java.util.List;

/** The agreement to remote control: nothing runs before it, a refusal asks again, and one agreement is enough. */
public final class InputConsentTest {
    private static final class Kept implements InputConsent.Store {
        boolean agreed;
        public boolean agreed() { return agreed; }
        public void agree() { agreed = true; }
    }

    public static void main(String[] args) {
        Kept kept = new Kept();
        List<Runnable> shown = new ArrayList<>();
        List<String> ran = new ArrayList<>();

        // Not agreed: the words are shown and nothing runs while they are only shown.
        InputConsent.require(kept, shown::add, () -> ran.add("first"));
        require(shown.size() == 1 && ran.isEmpty() && !kept.agreed, "shown before anything runs", ran);

        // Refused (the words are closed without agreeing): nothing is kept, and the next attempt shows them again.
        shown.clear();
        InputConsent.require(kept, shown::add, () -> ran.add("second"));
        require(shown.size() == 1 && ran.isEmpty() && !kept.agreed, "a refusal asks again", ran);

        // Agreed: the answer is kept and what was asked for runs, once.
        shown.get(0).run();
        require(kept.agreed && ran.equals(List.of("second")), "agreeing runs what was asked for", ran);

        // Agreed before: it runs at once and the words are not shown again.
        shown.clear();
        InputConsent.require(kept, shown::add, () -> ran.add("third"));
        require(shown.isEmpty() && ran.equals(List.of("second", "third")), "one agreement is enough", ran);
        System.out.println("Remote control agreement: 4 behavior scenarios passed");
    }

    private static void require(boolean ok, String what, List<String> ran) {
        if (!ok) throw new AssertionError(what + ": " + ran);
    }
}

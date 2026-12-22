package tech.krate.player;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.drawable.Drawable;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.util.ArrayList;

/**
 * The Account tab, as the iPhone Player has it: signing in (optional, and
 * last), the person's profile and apps, and the phone's settings -- the
 * look, every app's permissions and storage, the age filter and blocked
 * makers, and About. Deleting the account shows exactly what goes first.
 */
final class AccountPages {
    private AccountPages() {}

    static final String[][] AGES = {
        {"4+", "For everyone"}, {"9+", "9 and older"}, {"13+", "13 and older"},
        {"16+", "16 and older"}, {"18+", "Every app, whatever its rating"},
    };

    static String ageWords(String age) {
        for (String[] a : AGES) {
            if (a[0].equals(age)) {
                return "18+".equals(age) ? "18 and older" : a[1];
            }
        }
        return "For everyone";
    }

    /** The age setting, where the player reads it too (run_config refused_here). */
    static void setAge(Context c, String age) {
        Net.prefs.edit().putString("age", age).apply();
        File f = new File(c.getFilesDir(), "age-limit");
        try (FileOutputStream out = new FileOutputStream(f)) {
            out.write(age.replace("+", "").getBytes("UTF-8"));
        } catch (Exception e) {
            // Kept in the home's settings either way.
        }
        StorePages.store = null;
    }

    // ---- the tab ----------------------------------------------------------

    static final class Front extends Page {
        JSONArray mine;
        boolean asked;

        Front() {
            title = "Account";
        }

        @Override
        boolean usesAccount() {
            return true;
        }

        /** Storage's size on this page follows the library, as Storage's own page does. */
        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        void shown() {
            if (Account.signedIn() && !asked) {
                asked = true;
                Account.refresh(this::refill);
                Net.json("GET", "/my/apps", null, true, (code, o) -> {
                    if (code == 200) {
                        mine = o.optJSONArray("apps");
                        refill();
                    }
                });
            }
        }

        @Override
        void fill() {
            largeTitle("Account");
            if (Account.signedIn()) {
                signedIn();
            } else {
                asked = false;
                mine = null;
                LinearLayout card = Ui.card(c);
                card.setPadding(Ui.dp(20), Ui.dp(22), Ui.dp(20), Ui.dp(20));
                card.setGravity(Gravity.CENTER_HORIZONTAL);
                StackMark mark = new StackMark(c, 52);
                card.addView(mark, new LinearLayout.LayoutParams(Ui.dp(52), Ui.dp(52)));
                TextView t = Ui.title3(c, "Sign in to Krate");
                t.setGravity(Gravity.CENTER);
                t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
                card.addView(t);
                TextView w = Ui.sub(c, "See the apps you publish and hear when one is listed. Opening apps never needs an account.");
                w.setGravity(Gravity.CENTER);
                card.addView(w);
                TextView go = Ui.darkPill(c, "Sign in", v -> signIn(home, null));
                card.addView(go, Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
                card.setTag("tour:signin");
                body.addView(card, Ui.margins(Ui.fill(), 0, Ui.dp(4), 0, 0));
                groupFoot("You don't need an account to open apps.");
            }
            settings();
        }

        private void signedIn() {
            final JSONObject me = Account.me();
            String name = me.optString("name", "");
            String login = me.optString("login", "");
            LinearLayout card = Ui.card(c);
            LinearLayout r = Ui.row(c);
            r.setPadding(Ui.dp(16), Ui.dp(16), Ui.dp(14), Ui.dp(16));
            r.addView(Page.avatar(c, name.isEmpty() ? login : name, me.optString("avatar_url"), 56));
            LinearLayout words = Ui.column(c);
            words.setPadding(Ui.dp(14), 0, Ui.dp(8), 0);
            words.addView(Ui.oneLine(Ui.headline(c, name.isEmpty() ? login : name)));
            String email = me.optString("email", "");
            TextView s = Ui.oneLine(Ui.sub(c, !email.isEmpty() ? email : login.isEmpty() ? "Signed in" : "@" + login));
            s.setPadding(0, Ui.dp(3), 0, 0);
            words.addView(s);
            r.addView(words, Ui.weight());
            ImageView ch = new ImageView(c);
            ch.setImageDrawable(new Ui.Glyph(Ui.CHEVRON, 18, Ui.ink3()));
            r.addView(ch, new LinearLayout.LayoutParams(Ui.dp(18), Ui.dp(18)));
            r.setBackground(Ui.rowPress());
            r.setOnClickListener(v -> home.push(new Profile()));
            card.addView(r, Ui.fill());
            card.setTag("tour:signin");
            body.addView(card, Ui.margins(Ui.fill(), 0, Ui.dp(4), 0, 0));

            if (mine != null && mine.length() > 0) {
                groupHeading("Your apps \u00b7 " + mine.length());
                LinearLayout g = group();
                for (int i = 0; i < Math.min(mine.length(), 20); i++) {
                    final JSONObject a = mine.optJSONObject(i);
                    if (a == null) {
                        continue;
                    }
                    if (g.getChildCount() > 0) {
                        View line = Ui.hairline(c);
                        ((LinearLayout.LayoutParams) line.getLayoutParams()).leftMargin = Ui.dp(68);
                        g.addView(line);
                    }
                    LinearLayout row = Ui.row(c);
                    row.setPadding(Ui.dp(14), Ui.dp(10), Ui.dp(14), Ui.dp(10));
                    row.addView(Page.icon(c, a.optBoolean("icon_own") ? a.optString("hash") : "", 40));
                    LinearLayout col = Ui.column(c);
                    col.setPadding(Ui.dp(14), 0, 0, 0);
                    col.addView(Ui.oneLine(Ui.body(c, a.optString("name", "App"))));
                    String line = a.optBoolean("unlisted") ? "Only people with the link" : "Listed in Discover";
                    col.addView(Ui.oneLine(Ui.foot(c, line)));
                    row.addView(col, Ui.weight());
                    row.setBackground(Ui.rowPress());
                    row.setOnClickListener(v -> yourApp(a));
                    g.addView(row, Ui.fill());
                }
            }

            groupHeading("Sync");
            LinearLayout sync = group();
            row(sync, Ui.SYNC, Ui.accent(), "Sync across your devices",
                    "Apps that keep data can keep it the same on your phone and computer",
                    SyncPage.word(home.state.optString("sync", "")), true,
                    v -> Home.send("home:syncpage"));
        }

        private void yourApp(final JSONObject a) {
            final String url = Net.hub() + "/a/" + a.optString("hash");
            LinearLayout col = Ui.column(c);
            col.setPadding(Ui.dp(12), 0, Ui.dp(12), Ui.dp(4));
            TextView t = Ui.headline(c, a.optString("name"));
            t.setPadding(Ui.dp(10), Ui.dp(4), 0, Ui.dp(10));
            col.addView(t);
            final Home.Layer[] layer = new Home.Layer[1];
            String[][] rows = {{Ui.PLAY, "Open"}, {Ui.SHARE, "Share link"}, {Ui.COPY, "Copy link"}};
            for (int i = 0; i < rows.length; i++) {
                final int which = i;
                LinearLayout r = Ui.row(c);
                r.setMinimumHeight(Ui.dp(52));
                r.setPadding(Ui.dp(10), 0, Ui.dp(10), 0);
                ImageView g = new ImageView(c);
                g.setImageDrawable(new Ui.Glyph(rows[i][0], 22, Ui.ink()));
                r.addView(g, new LinearLayout.LayoutParams(Ui.dp(22), Ui.dp(22)));
                TextView w = Ui.body(c, rows[i][1]);
                w.setPadding(Ui.dp(16), 0, 0, 0);
                r.addView(w, Ui.weight());
                r.setBackground(Ui.pressable(Ui.round(0, 14), 14));
                r.setOnClickListener(v -> {
                    home.leave(layer[0]);
                    if (which == 0) {
                        JSONObject card = new JSONObject();
                        try {
                            card.put("hash", a.optString("hash"));
                            card.put("name", a.optString("name"));
                        } catch (Exception e) {
                            return;
                        }
                        home.openCard(card);
                    } else if (which == 1) {
                        StorePages.shareLink(c, a.optString("name"), url);
                    } else {
                        ClipboardManager cm = (ClipboardManager) c.getSystemService(Context.CLIPBOARD_SERVICE);
                        cm.setPrimaryClip(ClipData.newPlainText(a.optString("name"), url));
                        home.toast("Link copied");
                    }
                });
                col.addView(r, Ui.fill());
            }
            layer[0] = home.sheet(col);
        }

        private void settings() {
            groupHeading("Settings");
            LinearLayout g = group();
            row(g, Ui.MOON, Ui.violet(), "General", "Appearance", null, true, v -> home.push(new General()));
            row(g, Ui.SHIELD, Ui.accent(), "Apps and permissions", null, null, true, v -> home.push(new Apps()));
            row(g, Ui.DRIVE, Ui.orange(), "Storage", null, Page.size(home.state.optLong("storage")), true,
                    v -> home.push(new Storage()));
            row(g, Ui.CHILD, Ui.green(), "Content and safety", "Age rating, blocked makers", null, true,
                    v -> home.push(new Safety()));
            groupHeading("Help");
            LinearLayout h = group();
            row(h, Ui.TOUR, Ui.accent(), "Show the tour again", null, null, false, v -> Tour.start(home));
            row(h, Ui.QUESTION, Ui.accent(), "Help and support", null, null, true,
                    v -> StorePages.open(c, "https://krate.tech/help/"));
            row(h, Ui.MAIL, Ui.accent(), "Report a problem", null, null, true,
                    v -> mailSupport(c, home.state.optString("version", "")));
            groupHeading("About");
            LinearLayout a = group();
            row(a, Ui.INFO, Ui.ink2(), "About Krate", null, home.state.optString("version", ""), true,
                    v -> home.push(new About()));
            row(a, Ui.SHIELD, Ui.ink2(), "Privacy Policy", null, null, true,
                    v -> StorePages.open(c, "https://krate.tech/privacy/"));
            row(a, Ui.DOC, Ui.ink2(), "Terms of Use", null, null, true,
                    v -> StorePages.open(c, "https://krate.tech/terms/"));
            if (Account.signedIn()) {
                body.addView(Ui.space(c, 22));
                LinearLayout out = group();
                row(out, null, Ui.danger(), "Sign out", null, null, false, v -> home.alert("Sign out of Krate?",
                        "You'll stay signed in on your other devices. Apps still open without an account.",
                        "Cancel", "Sign out", true, () -> Account.signOut(() -> home.toast("Signed out"))));
                row(out, null, Ui.danger(), "Delete account", null, null, true, v -> home.push(new Delete()));
                groupFoot("Deletes your Krate account and what's in it. You'll see exactly what goes before anything is deleted.");
            }
        }
    }

    // ---- signing in ---------------------------------------------------------

    private static JSONObject ways;

    /** The sheet: GitHub and Google side by side, Apple, then email. */
    static void signIn(final Home home, final Runnable after) {
        final Context c = home.activity;
        final LinearLayout col = Ui.column(c);
        col.setPadding(Ui.dp(22), Ui.dp(10), Ui.dp(22), Ui.dp(10));
        final Home.Layer[] layer = new Home.Layer[1];
        buildFirst(home, col, layer);
        layer[0] = home.sheet(col);
        final Home.Layer l = layer[0];
        l.onAccount = () -> {
            if (Account.signedIn()) {
                JSONObject me = Account.me();
                String who = me.optString("name", "");
                if (who.isEmpty()) {
                    who = me.optString("email", me.optString("login", ""));
                }
                StorePages.done(home, col, "You're signed in", who, l);
                if (after != null) {
                    after.run();
                }
            } else if (Account.problem != null) {
                String why = Account.problem;
                Account.problem = null;
                if (!why.isEmpty()) {
                    home.toast(why);
                }
            }
        };
        if (ways == null) {
            Account.ways((code, o) -> {
                if (code == 200) {
                    ways = o;
                    if (col.getTag() == null && home.hasLayers()) {
                        col.removeAllViews();
                        buildFirst(home, col, layer);
                    }
                }
            });
        }
    }

    private static boolean offers(String way) {
        return ways == null || ways.optBoolean(way, false);
    }

    private static void buildFirst(final Home home, final LinearLayout col, final Home.Layer[] layer) {
        final Context c = home.activity;
        col.setGravity(Gravity.CENTER_HORIZONTAL);
        StackMark mark = new StackMark(c, 56);
        col.addView(mark, new LinearLayout.LayoutParams(Ui.dp(56), Ui.dp(56)));
        mark.stackIn();
        TextView t = Ui.title2(c, "Sign in or create an account");
        t.setGravity(Gravity.CENTER);
        t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
        col.addView(t);
        TextView w = Ui.sub(c, "See the apps you publish, with every version, on any device, and hear when one is listed.");
        w.setGravity(Gravity.CENTER);
        col.addView(w);
        Ui.rise(t, 8, 500, 120);
        Ui.rise(w, 8, 500, 180);

        LinearLayout buttons = Ui.column(c);
        buttons.setPadding(0, Ui.dp(22), 0, 0);
        LinearLayout pair = Ui.row(c);
        if (offers("github")) {
            TextView gh = Ui.darkPill(c, "GitHub", v -> start(home, "github"));
            mark(gh, Page.res(c, "github_mark"), Ui.btnInk());
            pair.addView(gh, Ui.weight());
        }
        if (offers("google")) {
            TextView go = Ui.outlinePill(c, "Google", v -> start(home, "google"));
            mark(go, Page.res(c, "google_mark"), 0);
            LinearLayout.LayoutParams gp = Ui.weight();
            if (pair.getChildCount() > 0) {
                gp.leftMargin = Ui.dp(12);
            }
            pair.addView(go, gp);
        }
        if (pair.getChildCount() > 0) {
            buttons.addView(pair, Ui.fill());
        }
        if (offers("apple")) {
            TextView ap = Ui.outlinePill(c, "Apple", v -> start(home, "apple"));
            mark(ap, Page.res(c, "apple_mark"), Ui.ink());
            buttons.addView(ap, Ui.margins(Ui.fill(), 0, pair.getChildCount() > 0 ? Ui.dp(12) : 0, 0, 0));
        }
        if (offers("email")) {
            LinearLayout or = Ui.row(c);
            or.setPadding(0, Ui.dp(18), 0, Ui.dp(18));
            View l1 = Ui.hairline(c);
            or.addView(l1, new LinearLayout.LayoutParams(0, Math.max(1, Ui.dp(0.6f)), 1f));
            TextView ow = Ui.foot(c, "or");
            ow.setPadding(Ui.dp(12), 0, Ui.dp(12), 0);
            or.addView(ow);
            View l2 = Ui.hairline(c);
            or.addView(l2, new LinearLayout.LayoutParams(0, Math.max(1, Ui.dp(0.6f)), 1f));
            buttons.addView(or, Ui.fill());
            final EditText email = field(c, "Email address");
            email.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS);
            email.setImeOptions(EditorInfo.IME_ACTION_GO);
            email.setAutofillHints(View.AUTOFILL_HINT_EMAIL_ADDRESS);
            buttons.addView(email, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(50)));
            final TextView problem = Ui.text(c, "", 13.5f, 400, Ui.danger());
            problem.setVisibility(View.GONE);
            problem.setPadding(Ui.dp(4), Ui.dp(8), 0, 0);
            buttons.addView(problem, Ui.fill());
            final TextView cont = Ui.outlinePill(c, "Continue", null);
            cont.setOnClickListener(v -> sendCode(home, col, layer, email, problem, cont));
            email.setOnEditorActionListener((v, id, e) -> {
                sendCode(home, col, layer, email, problem, cont);
                return true;
            });
            buttons.addView(cont, Ui.margins(Ui.fill(), 0, Ui.dp(12), 0, 0));
        }
        col.addView(buttons, Ui.fill());
        Ui.rise(buttons, 10, 500, 240);
        TextView fine = Ui.legal(c);
        fine.setPadding(Ui.dp(8), Ui.dp(18), Ui.dp(8), 0);
        col.addView(fine, Ui.fill());
    }

    private static void mark(TextView b, Drawable d, int tint) {
        if (d == null) {
            return;
        }
        if (tint != 0) {
            d.setTint(tint);
        }
        d.setBounds(0, 0, Ui.dp(18), Ui.dp(18));
        b.setCompoundDrawablesRelative(d, null, null, null);
        b.setCompoundDrawablePadding(Ui.dp(10));
        // Mark and word sit together in the middle of the pill.
        b.setGravity(Gravity.CENTER);
        b.setPadding(Ui.dp(18), 0, Ui.dp(18), 0);
        b.setContentDescription("Continue with " + b.getText());
    }

    /**
     * GitHub, Google or Apple, in the browser -- once the hub answers.
     * Offline, the browser would open on a page that cannot load (or on its
     * own first-run screens), so Krate says so here instead.
     */
    private static void start(final Home home, final String way) {
        Net.get("/health", (code, o) -> {
            if (code == 0) {
                home.toast("Krate can't reach the internet. Check Wi-Fi or mobile data.");
                return;
            }
            String why = Account.start(home.activity, way);
            if (why != null) {
                home.toast(why);
            }
        });
    }

    static EditText field(Context c, String hint) {
        EditText f = new EditText(c);
        f.setHint(hint);
        f.setHintTextColor(Ui.ink3());
        f.setTextColor(Ui.ink());
        f.setTextSize(16);
        f.setSingleLine(true);
        f.setPadding(Ui.dp(14), 0, Ui.dp(14), 0);
        f.setBackground(Ui.outlined(Ui.surface2(), Ui.RADIUS, Ui.lineStrong()));
        return f;
    }

    private static void sendCode(final Home home, final LinearLayout col, final Home.Layer[] layer,
            final EditText email, final TextView problem, final TextView cont) {
        final String address = email.getText().toString().trim();
        if (!address.matches("^[^@\\s]+@[^@\\s]+\\.[^@\\s]+$")) {
            problem.setText("Type your email address, like name@example.com.");
            problem.setVisibility(View.VISIBLE);
            Ui.shake(email);
            return;
        }
        problem.setVisibility(View.GONE);
        cont.setEnabled(false);
        cont.setText("Sending\u2026");
        Account.email(address, why -> {
            cont.setEnabled(true);
            cont.setText("Continue");
            if (why != null) {
                problem.setText(why);
                problem.setVisibility(View.VISIBLE);
                Ui.shake(email);
                return;
            }
            col.setTag("code");
            codeStep(home, col, layer, address);
        });
    }

    /** The emailed code: six digits, checked as soon as the sixth is in. */
    private static void codeStep(final Home home, final LinearLayout col, final Home.Layer[] layer, final String address) {
        final Context c = home.activity;
        col.removeAllViews();
        col.setGravity(Gravity.CENTER_HORIZONTAL);
        FrameLayout disc = new FrameLayout(c);
        disc.setBackground(Ui.round(Ui.accentSoft(), 28));
        ImageView g = new ImageView(c);
        g.setImageDrawable(new Ui.Glyph(Ui.MAIL, 26, Ui.accent()).stroke(2f));
        disc.addView(g, new FrameLayout.LayoutParams(Ui.dp(26), Ui.dp(26), Gravity.CENTER));
        col.addView(disc, new LinearLayout.LayoutParams(Ui.dp(56), Ui.dp(56)));
        Ui.pop(disc, 0.6f, 500, 0);
        TextView t = Ui.title2(c, "Check your email");
        t.setGravity(Gravity.CENTER);
        t.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
        col.addView(t);
        TextView w = Ui.sub(c, "Enter the 6-digit code we sent to " + address + ".");
        w.setGravity(Gravity.CENTER);
        col.addView(w);
        final EditText code = field(c, "000000");
        code.setInputType(InputType.TYPE_CLASS_NUMBER);
        code.setFilters(new InputFilter[] {new InputFilter.LengthFilter(6)});
        code.setTextSize(28);
        code.setGravity(Gravity.CENTER);
        code.setLetterSpacing(0.4f);
        code.setTypeface(android.graphics.Typeface.MONOSPACE);
        code.setAutofillHints("smsOTPCode");
        code.setContentDescription("6-digit code");
        col.addView(code, Ui.margins(new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(64)), 0, Ui.dp(22), 0, 0));
        final TextView problem = Ui.text(c, "", 13.5f, 400, Ui.danger());
        problem.setVisibility(View.GONE);
        problem.setGravity(Gravity.CENTER);
        problem.setPadding(0, Ui.dp(8), 0, 0);
        col.addView(problem, Ui.fill());
        final TextView cont = Ui.darkPill(c, "Continue", null);
        Ui.enable(cont, false);
        col.addView(cont, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
        final TextView resend = Ui.link(c, "", null);
        resend.setGravity(Gravity.CENTER);
        col.addView(resend, Ui.margins(Ui.wrap(), 0, Ui.dp(8), 0, 0));
        final Runnable check = () -> {
            String digits = code.getText().toString();
            if (digits.length() != 6) {
                return;
            }
            Ui.enable(cont, false);
            cont.setText("Checking\u2026");
            Account.code(address, digits, why -> {
                cont.setText("Continue");
                if (why != null) {
                    Ui.enable(cont, true);
                    problem.setText(why);
                    problem.setVisibility(View.VISIBLE);
                    Ui.shake(code);
                    code.selectAll();
                }
                // Signed in: the sheet's onAccount shows the done mark.
            });
        };
        cont.setOnClickListener(v -> check.run());
        code.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence s, int a, int b, int d) {}

            @Override
            public void onTextChanged(CharSequence s, int a, int b, int d) {}

            @Override
            public void afterTextChanged(Editable s) {
                problem.setVisibility(View.GONE);
                Ui.enable(cont, s.length() == 6);
                if (s.length() == 6) {
                    check.run();
                }
            }
        });
        countdown(home, resend, address, 30);
        code.requestFocus();
        code.postDelayed(() -> {
            InputMethodManager im = (InputMethodManager) c.getSystemService(Context.INPUT_METHOD_SERVICE);
            im.showSoftInput(code, InputMethodManager.SHOW_IMPLICIT);
        }, 200);
    }

    private static void countdown(final Home home, final TextView resend, final String address, final int left) {
        if (!resend.isAttachedToWindow() && left < 30) {
            return;
        }
        if (left <= 0) {
            resend.setText("Send a new code");
            resend.setTextColor(Ui.accent());
            resend.setEnabled(true);
            resend.setOnClickListener(v -> {
                resend.setEnabled(false);
                Account.email(address, why -> {
                    home.toast(why == null ? "A new code is on its way" : why);
                    countdown(home, resend, address, 30);
                });
            });
            return;
        }
        resend.setEnabled(false);
        resend.setTextColor(Ui.ink3());
        resend.setText(String.format(java.util.Locale.US, "Send a new code in 0:%02d", left));
        Home.main().postDelayed(() -> countdown(home, resend, address, left - 1), 1000);
    }

    // ---- profile ------------------------------------------------------------

    static final class Profile extends Page {
        JSONArray signIns;

        Profile() {
            title = "Profile";
        }

        @Override
        boolean usesAccount() {
            return true;
        }

        @Override
        void fill() {
            if (!Account.signedIn()) {
                Home.main().post(() -> {
                    if (home.top() == this) {
                        home.pop();
                    }
                });
                return;
            }
            JSONObject me = Account.me();
            String name = me.optString("name", "");
            String login = me.optString("login", "");
            LinearLayout head = Ui.column(c);
            head.setGravity(Gravity.CENTER_HORIZONTAL);
            head.addView(Page.avatar(c, name.isEmpty() ? login : name, me.optString("avatar_url"), 88));
            TextView n = Ui.title2(c, name.isEmpty() ? login : name);
            n.setPadding(0, Ui.dp(12), 0, 0);
            head.addView(n);
            body.addView(head, Ui.fill());
            groupHeading("Your details");
            LinearLayout g = group();
            row(g, null, 0, "Name", null, name.isEmpty() ? "Not set" : name, false, null);
            row(g, null, 0, "Username", null, login.isEmpty() ? "Not set" : "@" + login, false, null);
            String email = me.optString("email", "");
            if (!email.isEmpty()) {
                row(g, null, 0, "Email", null, email, false, null);
            }
            long since = me.optLong("since", 0);
            if (since > 0) {
                row(g, null, 0, "Signed in on this phone", null, Page.ago(since), false, null);
            }
            groupHeading("Ways to sign in");
            LinearLayout w = group();
            if (signIns == null) {
                note(w, "Loading\u2026");
                Net.json("GET", "/me/sign-ins", null, true, (code, o) -> {
                    signIns = o.optJSONArray("ways");
                    if (signIns == null) {
                        signIns = new JSONArray();
                    }
                    refill();
                });
            } else {
                for (int i = 0; i < signIns.length(); i++) {
                    JSONObject way = signIns.optJSONObject(i);
                    if (way != null) {
                        wayRow(w, way);
                    }
                }
            }
            row(w, Ui.OUT, Ui.accent(), "Add or remove a way", "On krate.tech, in your account", null, false,
                    v -> StorePages.open(c, "https://krate.tech/account/"));
        }

        /** GitHub, Google, Apple or an email: its mark, its name, the account. */
        private void wayRow(LinearLayout w, JSONObject way) {
            String kind = way.optString("kind");
            String words = "github".equals(kind) ? "GitHub" : "google".equals(kind) ? "Google"
                    : "apple".equals(kind) ? "Apple" : "email".equals(kind) ? "Email" : kind;
            String label = way.optString("label");
            LinearLayout r = row(w, "email".equals(kind) ? Ui.MAIL : Ui.KEY, Ui.accent(), words,
                    label.equals(words) ? null : label, null, false, null);
            String mark = "github".equals(kind) ? "github_mark" : "google".equals(kind) ? "google_mark"
                    : "apple".equals(kind) ? "apple_mark" : null;
            android.graphics.drawable.Drawable d = mark == null ? null : res(c, mark);
            if (d != null && r.getChildAt(0) instanceof android.widget.FrameLayout) {
                android.widget.FrameLayout tile = (android.widget.FrameLayout) r.getChildAt(0);
                tile.setBackground(Ui.outlined(Ui.surface(), 9, Ui.line()));
                android.widget.ImageView icon = (android.widget.ImageView) tile.getChildAt(0);
                d = d.mutate();
                if (!"google".equals(kind)) {
                    d.setTint(Ui.ink());
                }
                icon.setImageDrawable(d);
            }
        }
    }

    // ---- delete the account ----------------------------------------------------

    static final class Delete extends Page {
        JSONObject preview;
        String failed;
        String phrase = "delete my account";
        boolean removeApps = true;
        boolean deleting;
        EditText field;

        Delete() {
            title = "Delete account";
        }

        @Override
        boolean usesAccount() {
            return true;
        }

        void load() {
            preview = null;
            failed = null;
            Net.json("GET", "/me/delete", null, true, (code, o) -> {
                if (code == 401) {
                    Account.forget();
                    return;
                }
                if (code == 200) {
                    preview = o;
                    phrase = o.optString("confirm_phrase", phrase);
                } else {
                    failed = code == 0 ? "Krate can't reach the internet. Check Wi-Fi or mobile data, then try again."
                            : "This page didn't load. Try again in a moment.";
                }
                refill();
            });
        }

        @Override
        void fill() {
            if (!Account.signedIn()) {
                Home.main().post(() -> {
                    if (home.top() == this) {
                        home.pop();
                    }
                });
                return;
            }
            LinearLayout head = Ui.column(c);
            head.setGravity(Gravity.CENTER_HORIZONTAL);
            FrameLayout disc = new FrameLayout(c);
            disc.setBackground(Ui.round(Ui.withAlpha(Ui.danger(), 0.14f), 32));
            ImageView g = new ImageView(c);
            g.setImageDrawable(new Ui.Glyph(Ui.TRASH, 28, Ui.danger()).stroke(2f));
            disc.addView(g, new FrameLayout.LayoutParams(Ui.dp(28), Ui.dp(28), Gravity.CENTER));
            head.addView(disc, new LinearLayout.LayoutParams(Ui.dp(64), Ui.dp(64)));
            TextView t = Ui.title2(c, "Delete your Krate account");
            t.setGravity(Gravity.CENTER);
            t.setPadding(0, Ui.dp(16), 0, Ui.dp(4));
            head.addView(t);
            TextView w = Ui.sub(c, "This deletes your account for good. It can't be undone.");
            w.setGravity(Gravity.CENTER);
            head.addView(w);
            body.addView(head, Ui.fill());
            if (preview == null && failed == null) {
                LinearLayout l = group();
                note(l, "Loading what's in your account\u2026");
                load();
                return;
            }
            if (failed != null) {
                LinearLayout l = group();
                note(l, failed);
                row(l, Ui.REFRESH, Ui.accent(), "Try again", null, null, false, v -> {
                    failed = null;
                    refill();
                });
                return;
            }
            boolean fresh = preview.optBoolean("fresh", false);
            if (!fresh) {
                groupHeading("Sign in again first");
                LinearLayout again = group();
                row(again, Ui.PERSON, Ui.accent(), "Sign in again", null, null, false,
                        v -> signIn(home, () -> refill()));
                groupFoot("For your safety, Krate asks you to sign in again before deleting. It only takes a moment.");
            }
            groupHeading("What's deleted");
            LinearLayout gone = group();
            JSONArray deletes = preview.optJSONArray("deletes");
            for (int i = 0; deletes != null && i < deletes.length(); i++) {
                row(gone, Ui.CLOSE, Ui.danger(), deletes.optString(i), null, null, false, null);
            }
            JSONArray stays = preview.optJSONArray("stays");
            if (stays != null && stays.length() > 0) {
                groupHeading("What stays");
                LinearLayout kept = group();
                for (int i = 0; i < stays.length(); i++) {
                    row(kept, Ui.CHECK, Ui.ink2(), stays.optString(i), null, null, false, null);
                }
            }
            JSONArray apps = preview.optJSONArray("apps");
            if (apps != null && apps.length() > 0) {
                groupHeading("Your " + (apps.length() == 1 ? "app" : apps.length() + " apps"));
                LinearLayout choice = group();
                choice(choice, removeApps, "Remove them", null, v -> {
                    removeApps = true;
                    refill();
                });
                choice(choice, !removeApps, "Keep them at their links", null, v -> {
                    removeApps = false;
                    refill();
                });
                groupFoot(removeApps ? "Their links stop working, and they're taken off Krate."
                        : preview.optString("keep_apps_means", "They stay at their links, with your name on them."));
            }
            JSONObject blocked = preview.optJSONObject("blocked");
            if (blocked != null) {
                LinearLayout b = group();
                TextView bt = note(b, blocked.optString("message", "An organisation you own needs another owner first."));
                bt.setTextColor(Ui.danger());
            }
            JSONObject sub = preview.optJSONObject("subscription");
            if (sub != null && !sub.optString("message").isEmpty()) {
                note(group(), sub.optString("message"));
            }
            groupHeading("To confirm, type \u201c" + phrase + "\u201d");
            String typed = field == null ? "" : field.getText().toString();
            field = field(c, phrase);
            field.setText(typed);
            field.setEnabled(fresh && !deleting);
            field.setContentDescription("Type " + phrase + " to confirm");
            body.addView(field, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(50)));
            final TextView go = Ui.darkPill(c, deleting ? "Deleting\u2026" : "Delete my account", v -> delete(null));
            final boolean ok = fresh && blocked == null && !deleting;
            final Runnable judge = () -> {
                boolean right = field.getText().toString().trim().toLowerCase().equals(phrase);
                go.setEnabled(ok && right);
                go.setTextColor(ok && right ? 0xffffffff : Ui.btnIdleInk());
                go.setBackground(Ui.pressable(Ui.round(ok && right ? Ui.danger() : Ui.btnIdle(), Ui.BUTTON / 2), Ui.BUTTON / 2));
            };
            field.addTextChangedListener(new TextWatcher() {
                @Override
                public void beforeTextChanged(CharSequence s, int a, int b, int d) {}

                @Override
                public void onTextChanged(CharSequence s, int a, int b, int d) {}

                @Override
                public void afterTextChanged(Editable s) {
                    judge.run();
                }
            });
            judge.run();
            body.addView(go, Ui.margins(Ui.fill(), 0, Ui.dp(18), 0, 0));
        }

        void delete(String resume) {
            deleting = true;
            refill();
            JSONObject body = new JSONObject();
            try {
                if (resume != null) {
                    body.put("resume", resume);
                } else {
                    body.put("confirm", phrase);
                    body.put("apps", removeApps ? "remove" : "keep");
                }
            } catch (Exception e) {
                return;
            }
            Net.json("POST", "/me/delete", body, true, (code, o) -> {
                if (code == 202 && !o.optString("resume").isEmpty()) {
                    delete(o.optString("resume"));
                    return;
                }
                deleting = false;
                if (code >= 200 && code < 300) {
                    Account.forget();
                    home.alert("Your account is deleted",
                            o.optString("github_note", "Everything listed is gone. Apps still open on this phone without an account."),
                            null, "OK", false, null);
                    return;
                }
                refill();
                if (code == 403) {
                    signIn(home, this::refill);
                } else if (code == 0) {
                    home.alert("Krate can't reach the internet", "Nothing was deleted. Check Wi-Fi or mobile data, then try again.",
                            null, "OK", false, null);
                } else if (!o.optString("resume").isEmpty()) {
                    final String key = o.optString("resume");
                    home.alert("Deleting stopped part of the way", o.optString("message", "Tap Finish deleting to finish."),
                            "Cancel", "Finish deleting", true, () -> delete(key));
                } else {
                    home.alert("Your account wasn't deleted", o.optString("message", "Try again in a moment."), null, "OK", false, null);
                }
            });
        }
    }

    // ---- settings pages ----------------------------------------------------

    static final class General extends Page {
        General() {
            title = "General";
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, "General");
            t.setPadding(0, Ui.dp(4), 0, 0);
            body.addView(t);
            groupHeading("Appearance");
            LinearLayout g = group();
            String look = Net.prefs.getString("look", "system");
            String[][] looks = {{"system", "System", "Follows the phone"}, {"light", "Light", null}, {"dark", "Dark", null}};
            for (final String[] l : looks) {
                choice(g, look.equals(l[0]), l[1], l[2], v -> {
                    Net.prefs.edit().putString("look", l[0]).apply();
                    home.restyle();
                });
            }
            if (Net.prefs.getBoolean("testing", false)) {
                groupHeading("Testing");
                LinearLayout h = group();
                final EditText hub = field(c, Net.HUB);
                hub.setText(Net.prefs.getString("hub", ""));
                hub.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
                hub.setBackground(null);
                h.addView(hub, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Ui.dp(52)));
                row(h, Ui.CHECK, Ui.accent(), "Use this hub", "Discover, sign-in and pictures come from it", null, false, v -> {
                    Net.prefs.edit().putString("hub", hub.getText().toString().trim().replaceAll("/+$", "")).apply();
                    StorePages.reload(home);
                    home.toast("Hub set to " + Net.hub());
                });
            }
        }
    }

    static final class Apps extends Page {
        Apps() {
            title = "Apps and permissions";
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, "Apps and permissions");
            t.setPadding(0, Ui.dp(4), 0, 0);
            body.addView(t);
            TextView w = Ui.sub(c, "Krate asks every time an app opens, and it gets only what you allow then. Nothing is allowed for good.");
            w.setLineSpacing(0, 1.35f);
            w.setPadding(0, Ui.dp(8), 0, 0);
            body.addView(w);
            ArrayList<JSONObject> apps = HomePages.library(home);
            if (apps.isEmpty()) {
                body.addView(StorePages.emptyState(c, Ui.SHIELD, "No apps yet",
                        "Apps you open show up here, with what each may use.", null), Ui.fill());
                return;
            }
            groupHeading("Apps");
            LinearLayout g = group();
            for (final JSONObject a : apps) {
                JSONArray uses = a.optJSONArray("uses");
                int n = uses == null ? 0 : uses.length();
                if (g.getChildCount() > 0) {
                    View line = Ui.hairline(c);
                    ((LinearLayout.LayoutParams) line.getLayoutParams()).leftMargin = Ui.dp(64);
                    g.addView(line);
                }
                LinearLayout r = Ui.row(c);
                r.setPadding(Ui.dp(14), Ui.dp(10), Ui.dp(12), Ui.dp(10));
                r.addView(Page.icon(c, a.optString("sha"), 36));
                LinearLayout col = Ui.column(c);
                col.setPadding(Ui.dp(14), 0, 0, 0);
                col.addView(Ui.oneLine(Ui.body(c, a.optString("name"))));
                col.addView(Ui.oneLine(Ui.foot(c, n == 0 ? "Uses nothing beyond its screen" : "May ask for " + Page.plural(n, "thing", "things"))));
                r.addView(col, Ui.weight());
                ImageView ch = new ImageView(c);
                ch.setImageDrawable(new Ui.Glyph(Ui.CHEVRON, 18, Ui.ink3()));
                r.addView(ch, new LinearLayout.LayoutParams(Ui.dp(18), Ui.dp(18)));
                r.setBackground(Ui.rowPress());
                r.setOnClickListener(v -> home.push(new HomePages.LocalApp(a.optString("id"), a.optString("name"))));
                g.addView(r, Ui.fill());
            }
        }
    }

    static final class Storage extends Page {
        Storage() {
            title = "Storage";
        }

        @Override
        boolean usesLibrary() {
            return true;
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, "Storage");
            t.setPadding(0, Ui.dp(4), 0, 0);
            body.addView(t);
            LinearLayout total = Ui.card(c);
            total.setPadding(Ui.dp(16), Ui.dp(16), Ui.dp(16), Ui.dp(16));
            total.addView(Ui.foot(c, "Used by apps"));
            TextView n = Ui.text(c, Page.size(home.state.optLong("storage")), 28, 700, Ui.ink());
            n.setPadding(0, Ui.dp(4), 0, 0);
            total.addView(n);
            body.addView(total, Ui.margins(Ui.fill(), 0, Ui.dp(14), 0, 0));
            ArrayList<JSONObject> apps = HomePages.library(home);
            if (apps.isEmpty()) {
                return;
            }
            groupHeading("Apps");
            LinearLayout g = group();
            for (final JSONObject a : apps) {
                row(g, null, 0, a.optString("name"), "App " + Page.size(a.optLong("size")) + ", keeps " + Page.size(a.optLong("data")),
                        Page.size(a.optLong("size") + a.optLong("data")), true,
                        v -> home.push(new HomePages.LocalApp(a.optString("id"), a.optString("name"))));
            }
            groupFoot("Clearing an app's data deletes what it keeps here. The app stays in your Library.");
        }
    }

    static final class Safety extends Page {
        Safety() {
            title = "Content and safety";
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, "Content and safety");
            t.setPadding(0, Ui.dp(4), 0, 0);
            body.addView(t);
            groupHeading("Open apps rated up to");
            LinearLayout g = group();
            String now = Net.age();
            for (final String[] a : AGES) {
                choice(g, now.equals(a[0]), a[0], a[1], v -> {
                    setAge(c, a[0]);
                    refill();
                    StorePages.reload(home);
                });
            }
            groupFoot("Discover shows apps up to this rating, and apps rated higher don't open on this phone.");
            groupHeading("Blocked makers");
            LinearLayout b = group();
            final JSONArray blocked = StorePages.blocked();
            if (blocked.length() == 0) {
                note(b, "You haven't blocked anyone. Block a maker from any of their apps' pages.");
            }
            for (int i = 0; i < blocked.length(); i++) {
                final int at = i;
                final JSONObject m = blocked.optJSONObject(i);
                if (m == null) {
                    continue;
                }
                row(b, Ui.BLOCK, Ui.danger(), m.optString("name"), "Tap to unblock", null, false,
                        v -> home.alert("Unblock " + m.optString("name") + "?",
                                "Their apps show in Discover again and their links open on this phone.",
                                "Cancel", "Unblock", false, () -> {
                                    blocked.remove(at);
                                    Net.prefs.edit().putString("blocked", blocked.toString()).apply();
                                    refill();
                                    StorePages.store = null;
                                }));
            }
            groupHeading("Reports you've sent");
            LinearLayout r = group();
            JSONArray sent;
            try {
                sent = new JSONArray(Net.prefs.getString("reports", "[]"));
            } catch (Exception e) {
                sent = new JSONArray();
            }
            if (sent.length() == 0) {
                note(r, "Reports you send from an app's page show up here.");
            }
            for (int i = sent.length() - 1; i >= 0; i--) {
                JSONObject o = sent.optJSONObject(i);
                if (o != null) {
                    row(r, Ui.FLAG, Ui.ink2(), o.optString("name"), Page.ago(o.optLong("at")), null, false, null);
                }
            }
        }
    }

    static final class About extends Page {
        int taps;

        About() {
            title = "About Krate";
        }

        @Override
        void fill() {
            LinearLayout head = Ui.column(c);
            head.setGravity(Gravity.CENTER_HORIZONTAL);
            head.setPadding(0, Ui.dp(8), 0, 0);
            StackMark mark = new StackMark(c, 72);
            head.addView(mark, new LinearLayout.LayoutParams(Ui.dp(72), Ui.dp(72)));
            mark.stackIn();
            TextView n = Ui.title2(c, "Krate");
            n.setPadding(0, Ui.dp(14), 0, Ui.dp(6));
            head.addView(n);
            TextView w = Ui.sub(c, "Every app here is one small file someone made with Krate. It opens on any phone or computer, and asks before it uses anything.");
            w.setGravity(Gravity.CENTER);
            w.setLineSpacing(0, 1.35f);
            head.addView(w);
            body.addView(head, Ui.fill());
            body.addView(Ui.space(c, 14));
            LinearLayout g = group();
            row(g, null, 0, "Version", null, home.state.optString("version", ""), false, v -> {
                if (++taps >= 7 && !Net.prefs.getBoolean("testing", false)) {
                    Net.prefs.edit().putBoolean("testing", true).apply();
                    home.toast("Testing options are in General");
                }
            });
            row(g, null, 0, "Privacy Policy", null, null, true, v -> StorePages.open(c, "https://krate.tech/privacy/"));
            row(g, null, 0, "Terms of Use", null, null, true, v -> StorePages.open(c, "https://krate.tech/terms/"));
            row(g, null, 0, "Open source licences", null, null, true, v -> home.push(new Licences()));
            row(g, null, 0, "Help and support", null, null, true, v -> StorePages.open(c, "https://krate.tech/help/"));
            row(g, null, 0, "Report a problem", null, null, true, v -> mailSupport(c, home.state.optString("version", "")));
            row(g, null, 0, "krate.tech", null, null, true, v -> StorePages.open(c, "https://krate.tech/"));
        }
    }

    static final class Licences extends Page {
        Licences() {
            title = "Open source licences";
        }

        @Override
        void fill() {
            TextView t = Ui.title2(c, "Open source licences");
            t.setPadding(0, Ui.dp(4), 0, Ui.dp(12));
            body.addView(t);
            String[] parts = {
                "Krate is open source. You may use it under the MIT License or the Apache License 2.0, whichever you choose. The source is at github.com/incyashraj/krate.",
                "Krate's app runtime is written in Rust and uses open source crates published under the MIT and Apache 2.0 licences. Each one, with its licence, is listed in the source.",
                "SQLite, which keeps apps' data, is in the public domain.",
            };
            for (String p : parts) {
                TextView w = Ui.sub(c, p);
                w.setLineSpacing(0, 1.4f);
                w.setPadding(0, 0, 0, Ui.dp(14));
                w.setTextIsSelectable(true);
                body.addView(w);
            }
            body.addView(Ui.outlinePill(c, "See the source", v -> StorePages.open(c, "https://github.com/incyashraj/krate")),
                    Ui.wrap());
        }
    }

    /**
     * Report a problem: an email to a person, with the phone's model, its
     * Android version and Krate's filled in, as the iPhone's form adds them.
     * krate.tech/contact is GitHub's public issues, made for people who code;
     * with no mail app, the help page says how else to reach us.
     */
    static void mailSupport(Context c, String version) {
        String body = "What happened:\n\n\n--\n" + android.os.Build.MANUFACTURER + " " + android.os.Build.MODEL
                + ", Android " + android.os.Build.VERSION.RELEASE + ", Krate " + version + "\n";
        android.content.Intent mail = new android.content.Intent(android.content.Intent.ACTION_SENDTO,
                android.net.Uri.parse("mailto:yashraj@krate.tech?subject=" + android.net.Uri.encode("Android: a problem with Krate")
                        + "&body=" + android.net.Uri.encode(body)));
        mail.addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            c.startActivity(mail);
        } catch (android.content.ActivityNotFoundException e) {
            StorePages.open(c, "https://krate.tech/help/#contact");
        }
    }
}

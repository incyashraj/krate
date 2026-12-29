# One app file for Mac, Windows, Linux and the browser

**Published:** 2026-12-30

Can you ship one app file that runs on Mac, Windows and Linux and also opens in
a browser? Yes. There are three good ways to do it today, and which one you want
depends on what you're making.

| You're making | Use | What the person opens |
|---|---|---|
| A small page or tool | One HTML file | The file, in a browser |
| A command line program or a small server | [Cosmopolitan](https://justine.lol/cosmopolitan/) | One program that runs on Linux, Mac, Windows and BSD |
| An app with a window, graphics, sound and its own data | [Krate](https://krate.tech) | One `.krate` file, or a link |

We make Krate, so the rest of this is about the third row: what's inside a file
like that, and what it took to make the same one behave everywhere.

## Look inside one

[Query](https://hub.krate.tech/run/vb86eea49e9a) is a SQL client: a list of
tables, a place to write a statement, a results grid, and its own database. Click
it and it opens in your browser. The whole app is 24,893 bytes. That is smaller
than the picture of it here.

[![Query, a SQL client with its tables on the left, a statement at the top and the results below](https://krate.tech/showcase/query.webp)](https://hub.krate.tech/run/vb86eea49e9a)

Here's that same app as a file:

```bash
curl -Lo query.krate https://hub.krate.tech/a/vb86eea49e9a
unzip -l query.krate
```

You'll see three files. `code.wasm` is the app, compiled to WebAssembly.
`manifest.toml` is its name and the list of things it asks for. `signature.json`
says who published it, so nobody can change the app and pass it off as ours.

There's no Mac part, Windows part or browser part in there. The app says "open a
window" or "run this query", and whatever is running it does that the local way.
On a computer that's the Krate player, which you install once. In a browser it's
the page behind the link, so there's nothing to install.

If you have Krate, this opens the same file in a window:

```bash
krate run query.krate
```

## Getting it to run was the easy part

WebAssembly already runs the same on every computer. A window doesn't. These are
the problems that took the time, and all of them are fixed.

**Everything looked blurry on Windows.** The same app was sharp on a Mac. Many
Windows laptops show things at 150%, and our Windows player never told the app's
canvas about it. So it drew a small picture and stretched it. Now the player asks
the screen first and draws at its real size.

**The bottom of the window was off the screen.** A chess app asked for a window
840 high. At 150% that's 1,260 pixels, on a screen that has 1,080. A Mac shrinks a
window like that by itself. Windows gives you exactly what you asked for. So the
player now fits the window to the screen and tells the app the size it really got.

**The pause button did nothing on a phone.** Same mistake, new place. A game asked
for 1280 by 720 and a phone's browser gave it 812 by 274. Nobody told the game, so
it drew the button in one spot and listened for taps in another.

**You couldn't scroll with a finger.** We treated a finger like a mouse button held
down. That's right for a game and wrong for a long list. Now a finger scrolls a
list and still drags in a game.

**Apps with a database didn't open from a link.** On a computer the player brings
SQLite. A browser tab has no such thing, so we built SQLite for the tab, with the
same calls. The app can't tell which one it's talking to.

After a few of these we saw the pattern. The app was never the problem. Usually one
player had left the app guessing about something the others had told it.

## The same file means the same bytes

This one surprised us. We packed twelve test apps on three machines, and all
twelve files came out different from the ones we'd saved. The apps were fine. The
compression library had picked a different method depending on what else was built
next to it.

So we wrote our own small packer that always makes the same choices. It even
stamps every file with 1 January 1980, because a real date would change the bytes.
You can see that date in the `unzip` list above.

It matters because you can check a file. If your copy and mine have the same
SHA-256, they're the same app, whichever computer packed it.

## How we know it still works

Before each release, the same ten `.krate` files run on a Mac, a Windows PC and
Ubuntu. For 0.6.3, all ten passed on all three:
[Mac](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-macos.tsv),
[Windows](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-windows.tsv),
[Ubuntu](https://github.com/incyashraj/krate/blob/f5643c9dc541bb7dd514b6d4b1797d318d90f312/evidence/e3/run-51021979836-replay-ubuntu.tsv).

## Open a few

These are links, so they open right where you're reading this:

- [Long Light](https://hub.krate.tech/run/v5bb680ba590), a 3D hang gliding game with its own sky, clouds and sun. 779 KB.
- [Trace](https://hub.krate.tech/run/vfa289b2c48e), a log and trace viewer. 24.8 KB.
- [Diff](https://hub.krate.tech/run/v77afe137d54), a side by side code review. 601 KB.

Then make your own. Describe it in [Krate Studio](https://krate.tech/studio/), or
write it in Rust with the [quickstart](../quickstart.md). C and C++ programs run
too. [What Krate can do](../limits.md) covers those, and lists what works on a
computer and what works from a link.

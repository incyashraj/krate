# Founder OS

A task board for one person running a company, as a Krate app. It shows what is
in progress, what is ready and what is waiting on something else.

- **Board** has a column for each state. Click a card to see its outcome and what
  it depends on.
- **Flow** shows what a task needs first and what it unlocks.
- Finishing a task moves on whatever was waiting for it.
- It keeps you to one build task and one company task at a time.
- New tasks can stand alone or depend on the one you have selected.

Your changes are saved in the app's own storage (`store.kv`). It asks for that
and a window.

The starting tasks are compiled in from a `tasks.json` outside this repository.
To build the app with your own, change the path at the top of `build.rs`, then
run `cargo component build --release --target wasm32-wasip1`.

# The kit for add-ons

An add-on is a small extra for the bar: a second clock, a timer, the weather of a friend's town. Anyone can make one. It runs in a sandbox and can do only what the user allowed.

This folder is under [MIT](../LICENSES/MIT.txt) or [Apache-2.0](../LICENSES/Apache-2.0.txt), whichever you prefer. So an add-on can have any licence.

## Make one

You need Rust for WebAssembly: `pacman -S rust-wasm`, or `rustup target add wasm32-unknown-unknown`.

1. Copy [examples/world-clock](examples/world-clock) and give the folder another name.
2. Write what it is and what it wants in `addon.kdl`:

   ```kdl
   addon "my-addon" {
       title "My add-on"
       about "What it is good for, in one sentence."
       version "1.0"
       author "You"
       license "MIT"
       wants "network" "api.example.org"
   }
   ```

3. Write `src/lib.rs`. It gets events and answers with what it shows:

   ```rust
   use iterum_kit::{Addon, Event, View, addon};

   #[derive(Default)]
   struct Counter(u32);

   impl Addon for Counter {
       fn event(&mut self, e: Event) -> View {
           if let Event::Click(_) = e {
               self.0 += 1;
           }
           View::text(format!("{} clicks", self.0))
       }
   }

   addon!(Counter);
   ```

4. Build it and switch it on:

   ```sh
   bash kit/build.sh built
   iterumctl addons add built/my-addon
   iterumctl addons on my-addon
   ```

## What it can ask for

| `wants` | What it is for | Functions |
|---|---|---|
| nothing | The time, and 64 KB of its own to keep | `time`, `keep`, `kept` |
| `"network" "api.example.org"` | One server, over `https` | `fetch` |
| `"files" "~/Music"` | Reading what is in a folder | `read`, `list` |
| `"change" "~/Notes"` | Also writing and deleting there | `write`, `delete` |
| `"run" "playerctl"` | Starting one program. Whoever allows it trusts that program with everything | `run` |
| `"clipboard"` | What was copied | `copy`, `paste` |
| `"notifications"` | A message, every ten seconds at most | `tell` |

The user sees these in plain words before the add-on starts, and can take each one back later. So expect every function to fail, and show something useful then.

## Limits

An add-on may calculate about a fifth of a second for one event and have 32 MB of memory. More than that ends it, and the user is told. It is asked again after `View::next` seconds: the longer, the better for the battery.

## Other languages

Anything that makes WebAssembly works. The program exports `memory`, `iterum_alloc(length) -> place` and `iterum_event(place, length) -> place and length`, and may import `iterum.ask(place, length) -> place and length`. All texts are JSON, and the last two return the place in the upper half of a 64-bit number and the length in the lower half. [core/runtime/src/sandbox.rs](../core/runtime/src/sandbox.rs) and [host.rs](../core/runtime/src/host.rs) are the other side.

## How to test it

`cargo test` runs the tests of the kit and of the examples. `cargo test -p iterum-runtime` in the main folder tries to break out of the sandbox: other folders, links, other servers, endless loops, all the memory. `tests/desktop/test_shell.py addons` uses the examples on a real desktop.

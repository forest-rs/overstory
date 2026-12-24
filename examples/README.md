# Overstory Examples

Small, runnable, getting-started examples. Each one is the smallest complete
program that shows a single slice of Overstory, meant to be read top-to-bottom
and copied from.

Start with `hello`, then try `binding`. For more complete applications,
explore the [control gallery](../overstory_demo/) or [Sightline](../apps/sightline/).

## Running

```sh
cargo run --bin hello
cargo run --bin binding
```

| Source | Shows |
| --- | --- |
| [`hello`](hello/src/main.rs) | Build a counter with `Panel`, `Button` and `Text`. The button updates a `LocalState` and the label displays its value. |
| [`binding`](binding/src/main.rs) | Connect a slider to state with `bind_value_two_way`. A progress bar and two labels read that same state. |

## Conventions

- One example per directory: `examples/<name>/`.
- Examples are never published (`publish = false`), so package and binary names
  are **bare** (`hello`, not `overstory_hello`) — `cargo run --bin <name>` just
  works, and the name reads as the concept, not the crate.
- Prefer `overstory::prelude::*` and the `overstory_app` facade over reaching
  into host or internal crates. An example that needs a deep import is a hint
  the public surface has a gap worth closing.
- Keep each example short enough to read in one sitting. If it grows a second
  concern, that's a second example.

# Contributing

## Build and test

Rust 1.95 or later builds the workspace. The snapshot tests render through
Vulkan; without a GPU, they need a software driver such as lavapipe
(`mesa-vulkan-drivers` on Debian and Ubuntu).

```sh
cargo run -p egui_flowgraph --example control_loop
cargo test --workspace --all-features
```

The CI workflow also runs these checks:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps --all-features
cargo build --workspace
```

Times are measured locally, because shared CI machines vary too much:

```sh
cargo bench -p egui_flowgraph_geom
cargo bench -p egui_flowgraph
```

## Snapshots

`crates/egui_flowgraph/tests/example.rs` compares images of the example with the
files in `tests/snapshots`, on Linux only. A failed test writes `*.new.png` and
`*.diff.png` beside them. After an intended change of the appearance:

```sh
UPDATE_SNAPSHOTS=1 cargo test -p egui_flowgraph --test example
```

Look at every changed image before committing it. `README.md` shows
`control_loop_dark.png` and `control_loop_light.png`.

## Conventions

- `egui_flowgraph_geom` does not depend on egui. Everything that works without a
  window belongs there.
- The application owns the diagram. The widget reads it and reports events.
- Every public item has documentation, and `README.md` and the crate
  documentation contain only code that compiles as a test.
- Commit messages follow
  [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), and
  `CHANGELOG.md` lists changes that users notice.

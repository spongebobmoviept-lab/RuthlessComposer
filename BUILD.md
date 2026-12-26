# Build it yourself

You need [Rust](https://rustup.rs) (a current stable version), a C and C++ compiler, and CMake.

| System | What else |
|---|---|
| Windows | Visual Studio Build Tools with "Desktop development with C++", and [NASM](https://www.nasm.us) |
| Mac | `xcode-select --install`, and `brew install cmake` |
| Linux (Ubuntu, Debian) | `sudo apt install build-essential cmake pkg-config clang libclang-dev libssl-dev libdbus-1-dev libudev-dev libasound2-dev` |

```
git clone https://github.com/spongebobmoviept-lab/RuthlessComposer
cd RuthlessComposer/app
cargo run --release -p composer
```

The first build takes a while, because it builds every library too.

## Tests

Three parts, each with its own tests. They need no controller and no internet.

```
cargo test --workspace            # in the main folder: what the program knows about a system
cd net && cargo test --workspace  # the network part
cd app && cargo test --workspace  # the window
```

## Packages

`app/package/README.md` says how the downloads are made. A copy that you build and start directly has no launcher, so it cannot update itself.

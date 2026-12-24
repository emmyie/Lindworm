# Installing

## What you need

- **Linux or Windows** with 64 bits, and a graphics card with Vulkan, DirectX 12 or OpenGL. Macs are not supported.
- **Rust 1.101 or newer**, from [rustup.rs](https://rustup.rs). On Windows, its installer also offers the build tools from Microsoft. Accept them, because Rust cannot build programs without them.

A new version of Lindworm needs the Rust that is the newest at that time, because old versions can have security problems. Run `rustup update` before you install one.

## Install the editor

1. Download it for [Linux](https://github.com/emmyie/Lindworm/releases/latest/download/lindworm-editor-linux.tar.gz) or [Windows](https://github.com/emmyie/Lindworm/releases/latest/download/lindworm-editor-windows.zip).
2. Unpack the whole folder to a place where it can stay.
3. Start `lindworm-editor` in it.

Keep the folder together. Your games are built with the source of the engine, which is in `engine`.

Windows may warn you that it does not know the program, because it has no paid signature. You can check that [GitHub built it from this repository](../RELEASING.md#check-a-download).

The first build of a project takes a minute or so, and needs the internet. After that, builds take a moment.

## Update

Unpack the new version, and open your projects with it. Each project then uses the new engine. While the version starts with 0, an update can also ask you to change your code. The notes of the [release](https://github.com/emmyie/Lindworm/releases) tell you.

## Build it yourself

```sh
git clone --branch stable https://github.com/emmyie/Lindworm.git
cd Lindworm
cargo run --release -p lindworm-editor
```

The first start takes a few minutes. Leave out `--branch stable` to get the newest state, which can change at any time.

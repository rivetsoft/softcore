# Contributing to Softcore

Thanks for helping. The full guide for every Rivet repository is
[Contributing](https://rivetsoft.github.io/docs/contributing/) on the website, with a section on
Softcore, and [the Rivet ethos](https://rivetsoft.github.io/docs/contributing/ethos/) says what
Rivet is built on. The essentials:

## Build and check

You need Rust 1.88 or newer and the compositor libraries with their headers: libseat, libinput,
libudev, libgbm, libdrm, libxkbcommon, EGL, libwayland, PipeWire, libdisplay-info, and clang for
the PipeWire bindings.

```sh
cargo build --release
./target/release/softcore              # from a desktop it opens in a window
./target/release/softcore --headless   # a display in memory, for checks and screenshots
cargo test --workspace
```

CI builds and tests with `--locked`, so commit `Cargo.lock` with any dependency change.
Softcore takes `rivet-look`, `rivet-kit` and `rivet-xdg` from
[rivetsoft/apps](https://github.com/rivetsoft/apps), pinned to a commit in `Cargo.toml`; to
build against your own checkout, copy `.cargo/config.toml.example` to `.cargo/config.toml`.
[docs/manual.md](docs/manual.md) explains every setting.

## Changelog and commits

Add a bullet under `## Unreleased` in `CHANGELOG.md` for anything a person would notice,
written for that person, in American spelling. Commit subjects are one plain line saying what
changed. Commit only the files of your change. Releases are made with `utilities/softcore-dev`
([docs/releasing.md](docs/releasing.md)); don't bump the version or tag by hand.

## Clean room

Softcore is written from scratch. It works the way niri does, but no niri code is in it: don't
paste code from niri or any other project. Read their docs and write our own. Softcore stays
MIT or Apache-2.0.

## Bugs

Open an issue in [rivetsoft/softcore](https://github.com/rivetsoft/softcore/issues) with the
version (`softcore --version`), your GPU and distribution, how you started it (TTY, login
screen or a window), and the steps that make it happen.

## License

By contributing, you agree that your work is licensed under [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at the user's option.

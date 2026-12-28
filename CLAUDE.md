# Visionaire

A code editor for the Mac. CotEditor is the measure of what it can do; speed is what it is for.

## Parts

- `core/visionaire-text` — the text itself: rope, edits, undo, colours (`lex.rs`), folds, breaking into rows (`measure.rs`, `view.rs`), finding, encodings. `frame.rs` says what is on the screen, as bytes.
- `core/visionaire-app` — the Crux app: the model, commands (`menu.txt` lists them, `run.rs` does them), settings, session, palette. No files, no threads: it asks for them as effects.
- `core/visionaire-runtime` — does the effects: disk, scripts, watching, work in threads.
- `core/visionaire-ffi` — what Swift sees (UniFFI).
- `core/languages` — all syntaxes, one line of JSON each, made by `build.py`.
- `macos` — the shell in AppKit. `EditorPane` places a layer for each row on the screen, `EditorSpace` takes keys and the pointer, `Window` holds the panels. Settings are SwiftUI.
- `macos/Sources/Islands` — a copy of `../islands`; it is changed there, not here.

A command goes from a menu, a key or the palette through `App.send(id, arg)` to `run.rs`. What comes back is a list of `Act`; `App.run` does them and draws once.

## Work

```sh
macos/build-core.sh && macos/b.sh     # core, then shell; --release and -c release for speed
macos/test.sh [part …]                # the program tries itself; parts are in Scenario.swift
macos/test.sh perf                    # numbers; needs the release build
core/t.sh visionaire-text             # tests of one crate
macos/bundle.sh [--release]           # target/Visionaire.app
macos/package.sh                      # macos/build/dist/Visionaire-<version>.dmg
```

- `test.sh` uses folders, a pasteboard and settings of its own, never takes the focus, and answers no dialog: a question nobody waited for is a failure. AppleScript is tried when the bundle is there; build it again first.
- Pictures are in `$VISIONAIRE_TMP/shots`. Look at them after a change of the look.
- `VISIONAIRE_LANGUAGE=ru macos/test.sh`, then `grep "NO WORD"` in `out.txt` of the parts: words without a translation.
- Exceptions of Objective-C stop the program in tests. Without that AppKit goes on with a broken state, and it falls somewhere else.

## Releases

- Pushes to `main` are tested, built and signed by GitHub Actions (`.github/workflows/ci.yml`). A tag `v<version>` is also notarized and released; the version is in `core/Cargo.toml`.
- The app in the image is the one that went through `test.sh`, in English and in Russian. Its pictures and reports are in the run's `Visionaire-tests`.
- Secrets are put there by a person with `macos/set-secrets.sh`.

## Rules

- A keystroke, a scroll, a tab: 8 ms at most in the middle of the numbers of `test.sh perf`, also in 100 MB and in one line of 9 MB. Measure before and after a change in `view.rs`, `measure.rs`, `frame.rs`, `EditorPane.swift`.
- Nothing on the main thread may take longer with a longer text. What must read all of it is work in a thread, with a revision to know that it is late.
- A line may be of megabytes. What looks at a whole line is done once for the line, not for each of its rows.
- Never ask the window server in a common path: `NSApp.orderedWindows` waits for it.
- Text on the screen is English in the code, `L("…")` in Swift and `t("…")` in Rust; Russian is in `core/visionaire-app/strings/ru.json`, plurals as `one|few|many`.
- A closure given to a system API that calls it on another thread is `@Sendable`, or the program falls.
- Inside `Motion.move` AppKit moves some views step by step: a frame read back at once is the old one. Take it from the values you set.

## Look

The interface follows Islands, the look shared by our programs: `../islands`. Before any change in how something looks or moves, read `../islands/SKILL.md` and the parts of its guide the change touches.

- Sizes, colours, type and times come from its tokens (the Swift package `Islands`, `tokens.css` or `resolved.json`); none is written by hand.
- The theme at the start is Facets.
- A screen is ready when pictures of the running program, light and dark, pass `../islands/guide/checklist.md`.
- What this program does its own way:
  - The bar over the text names the file and its folder; tabs are under it, and only when there are two.
  - Comments are stronger than `faint`: they are read, not passed over.
  - The icon's cut is `macos/Icon/cut.py`: three facets, and the bright one is a view that opens and the V of the name. A letter made by the cut itself, where the guide wants none.

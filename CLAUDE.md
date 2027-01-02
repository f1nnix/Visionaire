# Visionaire

A code editor for the Mac. Speed is what it is for.

## Parts

- `core/visionaire-text` — the text itself: rope, edits, undo, colours (`lex.rs`), folds, breaking into rows (`measure.rs`, `view.rs`), finding, encodings. `frame.rs` says what is on the screen, as bytes.
- `core/visionaire-app` — the Crux app: the model, commands (`menu.txt` lists them, `run.rs` does them), settings, session, palette. No files, no threads: it asks for them as effects.
- `core/visionaire-runtime` — does the effects: disk, scripts, watching, work in threads.
- `core/visionaire-ffi` — what Swift sees (UniFFI).
- `core/languages` — all syntaxes, one line of JSON each, made by `build.py`.
- `macos` — the shell in AppKit. `EditorPane` places a layer for each row on the screen, `EditorSpace` takes keys and the pointer, `Window` holds the panels. Settings are SwiftUI.
- `macos/Sources/Islands` — sizes, colours, type and times of the look. It is made elsewhere and never edited here; no number of the look is written by hand.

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

## Rules

- A keystroke, a scroll, a tab: 8 ms at most in the middle of the numbers of `test.sh perf`, also in 100 MB and in one line of 9 MB. Measure before and after a change in `view.rs`, `measure.rs`, `frame.rs`, `EditorPane.swift`.
- Nothing on the main thread may take longer with a longer text. What must read all of it is work in a thread, with a revision to know that it is late.
- A line may be of megabytes. What looks at a whole line is done once for the line, not for each of its rows.
- Never ask the window server in a common path: `NSApp.orderedWindows` waits for it.
- Text on the screen is English in the code, `L("…")` in Swift and `t("…")` in Rust; Russian is in `core/visionaire-app/strings/ru.json`, plurals as `one|few|many`.
- A closure given to a system API that calls it on another thread is `@Sendable`, or the program falls.
- Inside `Motion.move` AppKit moves some views step by step: a frame read back at once is the old one. Take it from the values you set.

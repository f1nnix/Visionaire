<p align="center">
  <img src="macos/Icon/fold.svg" width="128" height="128" alt="">
</p>

<h1 align="center">Visionaire</h1>

<p align="center">A light and very fast code editor for the Mac.</p>

<p align="center">
  <img src="docs/visionaire.png" alt="A Swift file with one block folded, the files of its folder on the left and its outline on the right.">
</p>

- **A letter takes 2 ms**, also in a log of 100 MB. In a file that is one line of 9 MB it takes 5.
- **Folding** by brackets, by indentation and by headings. ⌥⌘[ and ⌥⌘].
- **What you didn't save stays.** Quit whenever you like: tabs, splits, folds and unsaved text are there on the next start.
- **⌘K finds any command**, ⇧⌘O any file, ⇧⌘R any symbol.
- **Your scripts in the menu**, in any language, and AppleScript from outside.

## Install

macOS 26 on Apple silicon, Xcode and Rust.

```sh
macos/bundle.sh --release
```

```sh
cp -R target/Visionaire.app /Applications/
```

For `visionaire file:line` in Terminal, take the command from Settings → General.

## Your own

A folder opens from the menu Scripts. A script there is a menu item: `Sort.^@s.py` has the key ⌃⌘S. It says in a comment what it takes and where its output goes:

```
%%%{VisionaireInput=Selection}%%%
%%%{VisionaireOutput=ReplaceSelection}%%%
```

The comments of CotEditor's scripts are understood too.

A language is a JSON file in `~/Library/Application Support/Visionaire/Syntaxes`. Any line of [all.jsonl](core/languages/all.jsonl) is one to start from.

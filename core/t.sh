#!/bin/sh
# Tests of one crate, with only what matters printed.
cd "$(dirname "$0")" && cargo test -p "${1:-visionaire-text}" ${2:-} 2>&1 | grep -vE "^ +(Compiling|Adding|Locking|Updating|Downloading|Downloaded) |unused (workspace )?dependency|workspace = true|^ *\||^ *= |generated .* warning|^test .* ok$|^ *[0-9]+ \| [a-z_-]+ = |^$|help: consider rem|^  --> .*Cargo.toml" | cut -c1-240 | head -${3:-70}

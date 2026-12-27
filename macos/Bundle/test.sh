#!/bin/sh
# Tries the command line tool with an `open` that only says what it was given.
here=$(cd "$(dirname "$0")" && pwd)
t=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$t"' EXIT
mkdir -p "$t/V.app/Contents/SharedSupport" "$t/bin" "$t/work/dir"
cp "$here/visionaire" "$t/V.app/Contents/SharedSupport/"
printf '#!/bin/sh\nshift 2\necho "$@"\n' > "$t/bin/open"
chmod +x "$t/bin/open"
ln -s "$t/V.app/Contents/SharedSupport/visionaire" "$t/bin/visionaire"
cd "$t/work" || exit 1
PATH="$t/bin:$PATH"
: > a.txt; : > "b c.txt"; : > 'x:3'
bad=0
# Slashes and dots are signs too, so all is compared decoded.
is() {
  got=$(visionaire "$@" 2>&1 | python3 -c 'import sys,urllib.parse; print(urllib.parse.unquote(sys.stdin.read()).replace(sys.argv[1], "T").strip())' "$t/work")
  [ "$got" = "$want" ] || { echo "FAIL $*: $got instead of $want"; bad=1; }
}
u=visionaire://open?path=T
want="$u/a.txt&line=&column=&new=" is a.txt
want="$u/a.txt&line=12&column=&new=" is a.txt:12
want="$u/a.txt&line=12&column=5&new=1" is -n a.txt:12:5
want="$u/b c.txt&line=7&column=&new=" is "b c.txt:7"
want="$u/x:3&line=&column=&new=" is x:3
want="$u/dir&line=&column=&new=" is dir
want="$u&line=&column=&new=" is .
want="$u/a.txt&line=&column=&new=1
$u/b c.txt&line=&column=&new=" is -n a.txt "b c.txt"
want="$u/new.txt&line=&column=&new=" is new.txt
[ -f new.txt ] || { echo "FAIL a new file is not made"; bad=1; }
want="$u/день.txt&line=3&column=&new=" is день.txt:3
want="" is
p=$(ls | visionaire - | sed 's/.*path=//; s/&.*//' | python3 -c 'import sys,urllib.parse; print(urllib.parse.unquote(sys.stdin.read()).strip())')
grep -q '^a.txt$' "$p" || { echo "FAIL what comes in: $p"; bad=1; }
[ $bad = 0 ] && echo "command line, ok"
exit $bad

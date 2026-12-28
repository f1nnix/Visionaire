#!/bin/bash
# Puts the five secrets GitHub Actions signs and notarizes with into the
# repository. Run it yourself, in a terminal: it asks for what it needs.
#   macos/set-secrets.sh [certificate.p12] [AuthKey_XXXXXXXXXX.p8]
#
# Without arguments it takes the only .p12 and the only AuthKey_*.p8 from the
# desktop and Downloads. The notary key can also be pasted, as it is or in
# base64. Each half can be left out and added later; a certificate that is
# there already is replaced only by one named as an argument.
#
# Everything is checked before it is sent. No password or key is shown or put
# on a command line. The notary key alone is in a file of its own while Apple
# is asked about it, since notarytool takes nothing else: in a folder only you
# can read, deleted right after.
set -euo pipefail

repo=${REPO:-f1nnix/Visionaire}
openssl=/usr/bin/openssl

private=
clean() {
  [ -z "$private" ] || rm -rf "$private"
  private=
  [ ! -t 0 ] || stty echo
}
trap clean EXIT
trap 'exit 130' INT TERM

fail() { echo "✗ $*" >&2; exit 1; }

# The only file of that name on the desktop and in Downloads, or nothing.
only() {
  local found
  found=$(find "$HOME/Desktop" "$HOME/Downloads" -maxdepth 1 -name "$1" 2> /dev/null || true)
  if [ -n "$found" ] && [ "$(wc -l <<< "$found")" -eq 1 ]; then echo "$found"; fi
}

# A path as it is typed, pasted or dragged into the window.
path_in() {
  local path=${1%"${1##*[![:space:]]}"}
  path=${path#[\'\"]}; path=${path%[\'\"]}
  path=${path//\\/}
  echo "${path/#\~/$HOME}"
}

# An answer that isn't empty: a pasted value may bring its own Enter.
ask() {
  local answer=
  while [ -z "$answer" ]; do read -r -p "$1" answer || fail "Нет ответа"; done
  echo "$answer"
}

# The key in a text, which is the key itself or its base64, whole or not yet.
key_in() {
  case "$1" in
    *"BEGIN PRIVATE KEY"*) printf '%s' "$1" ;;
    *) printf '%s' "$1" | base64 --decode 2> /dev/null || true ;;
  esac
}

send() { gh secret set "$1" -R "$repo" > /dev/null; echo "  ✓ $1"; }

command -v gh > /dev/null || fail "Нет программы gh: brew install gh"
gh auth status > /dev/null 2>&1 || fail "gh не вошёл в GitHub: gh auth login"

# 1. The certificate and its password.
echo "1. Сертификат Developer ID Application (.p12)"
there=$(gh secret list -R "$repo" | cut -f 1)
p12=${1:-}
if [ -z "$p12" ] && grep -qx MACOS_CERTIFICATE <<< "$there" && grep -qx MACOS_CERTIFICATE_PASSWORD <<< "$there"; then
  echo "Уже в $repo, пропускаю."
else
  [ -n "$p12" ] || p12=$(only '*.p12')
  if [ -z "$p12" ]; then
    read -r -p "Перетащите файл .p12 сюда (Enter: пропустить): " p12 || true
    p12=$(path_in "$p12")
  fi
fi
if [ -n "$p12" ]; then
  [ -f "$p12" ] || fail "Нет файла $p12"
  echo "Файл: $p12"
  for try in 1 2 3; do
    read -rs -p "Пароль от этого файла (на экране не появится): " password; echo
    if inside=$(printf '%s\n' "$password" | $openssl pkcs12 -in "$p12" -passin stdin -nokeys -clcerts 2> /dev/null); then break; fi
    [ "$try" -lt 3 ] || fail "Файл не открылся. Ничего не отправлено."
    echo "Пароль не подходит, ещё раз."
  done
  # Only certificates that come with their key are in "inside".
  names=$(sed -n 's/^subject=.*CN *= *\([^/,]*\).*/\1/p' <<< "$inside")
  grep -q '^Developer ID Application: ' <<< "$names" ||
    fail "В файле нет Developer ID Application с ключом, а есть: ${names:-ничего}. Ничего не отправлено. Нужный экспортируется из «Связки ключей»: Мои сертификаты, Developer ID Application, Экспортировать."
  echo "Подходит: $(grep -m 1 '^Developer ID Application: ' <<< "$names")"
  base64 -i "$p12" | send MACOS_CERTIFICATE
  printf '%s' "$password" | send MACOS_CERTIFICATE_PASSWORD
  unset password inside
fi

# 2. The App Store Connect API key the notary service knows us by.
echo
echo "2. Ключ App Store Connect для нотаризации (.p8)"
p8=${2:-$(only 'AuthKey_*.p8')}
key=
if [ -z "$p8" ]; then
  echo "Вставьте значение MACOS_NOTARY_KEY (на экране не появится) или"
  echo "перетащите файл .p8 и нажмите Enter. Просто Enter: пропустить."
  # Echo stays off between the lines too: a pasted key can have several.
  [ ! -t 0 ] || stty -echo
  text=
  while read -r line && [ -n "$line" ]; do
    if [ -z "$text" ] && [ -f "$(path_in "$line")" ]; then p8=$(path_in "$line"); break; fi
    text=$text$line$'\n'
    key=$(key_in "$text")
    case "$key" in
      *"END PRIVATE KEY"*) break ;;
      *"BEGIN PRIVATE KEY"*) ;;
      *) break ;;
    esac
  done
  [ ! -t 0 ] || stty echo
  if [ -n "$text" ]; then
    case "$key" in
      *"BEGIN PRIVATE KEY"*"END PRIVATE KEY"*) echo "Ключ прочитан." ;;
      *) fail "Это не ключ .p8 и не его base64. Он не отправлен." ;;
    esac
  fi
fi
if [ -n "$p8" ]; then
  [ -f "$p8" ] || fail "Нет файла $p8"
  echo "Файл: $p8"
  key=$(cat "$p8")
fi
if [ -n "$key" ]; then
  id=$(ask "MACOS_NOTARY_KEY_ID: ")
  issuer=$(ask "MACOS_NOTARY_ISSUER_ID: ")
  echo "Спрашиваю Apple, подходит ли ключ…"
  private=$(mktemp -d)
  (umask 077 && printf '%s\n' "$key" > "$private/key.p8")
  answer=$(xcrun notarytool history --key "$private/key.p8" --key-id "$id" --issuer "$issuer" 2>&1) ||
    fail "Apple не принял эти три значения, они не отправлены: $(tail -n 3 <<< "$answer")"
  clean
  printf '%s\n' "$key" | base64 | send MACOS_NOTARY_KEY
  printf '%s' "$id" | send MACOS_NOTARY_KEY_ID
  printf '%s' "$issuer" | send MACOS_NOTARY_ISSUER_ID
fi

echo
missing=
there=$(gh secret list -R "$repo" | cut -f 1)
for name in MACOS_CERTIFICATE MACOS_CERTIFICATE_PASSWORD MACOS_NOTARY_KEY MACOS_NOTARY_KEY_ID MACOS_NOTARY_ISSUER_ID; do
  grep -qx "$name" <<< "$there" || missing="$missing $name"
done
if [ -z "$missing" ]; then
  echo "Готово: в $repo есть все пять секретов."
else
  echo "В $repo ещё нет:$missing"
fi

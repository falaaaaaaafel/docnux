#!/usr/bin/env bash
#
# Make the certificate that signs DocMac, and store it in GitHub Secrets. Run it once, on a Mac or on Linux: ./make-certificate.sh
# It is free and has no Apple account behind it, so macOS still asks before the first launch. What it does: every version
# has the same signature, so macOS can recognise an update and keep Full Disk Access.
#
# Up to the "STAGES" marker this is the general code of the wizard. The steps are below the marker.

set -euo pipefail

# ──────────────────────────────────────────────────────────────────────────
# Wizard library: delightful, consistent UX, identical across every wizard.
# ──────────────────────────────────────────────────────────────────────────

if [[ -t 1 ]] && command -v tput >/dev/null 2>&1 && [[ "$(tput colors 2>/dev/null || echo 0)" -ge 8 ]]; then
  BOLD=$(tput bold); DIM=$(tput dim); RESET=$(tput sgr0)
  BLUE=$(tput setaf 4); GREEN=$(tput setaf 2); YELLOW=$(tput setaf 3); RED=$(tput setaf 1)
else
  BOLD=""; DIM=""; RESET=""; BLUE=""; GREEN=""; YELLOW=""; RED=""
fi

# Author sets this at the top of the stages section.
TOTAL_STAGES=0

_STAGE_INDEX=0
ENV_FILE="${ENV_FILE:-.env}"
WRITTEN_ENV=()    # KEYs written to ENV_FILE this run
WRITTEN_SECRET=() # secret NAMEs set this run
SKIPPED=()        # things we couldn't do (e.g. gh missing)

# _clear wipes the terminal so only the current step is on screen. No-op when
# output isn't a terminal, so piped logs stay readable.
_clear() {
  [[ -t 1 ]] || return 0
  if command -v tput >/dev/null 2>&1; then tput clear; else printf '\033[2J\033[3J\033[H'; fi
}

# banner "Title" shows the opening frame: what this wizard does.
banner() {
  _clear
  printf '\n%s%s  %s%s\n' "$BOLD" "$BLUE" "$1" "$RESET"
  printf '%s  %s stages%s\n\n' "$DIM" "$TOTAL_STAGES" "$RESET"
  printf '%s  You drive the browser; this wizard tells you exactly what to do and\n' "$DIM"
  printf '  captures the values you copy back. Stop any time with Ctrl-C and re-run\n'
  printf '  later, since it remembers values already saved.%s\n' "$RESET"
  pause "Ready to start?"
}

# stage "Name" clears the screen, then announces a stage and shows progress.
# Clearing keeps only the current step on screen.
stage() {
  _clear
  _STAGE_INDEX=$((_STAGE_INDEX + 1))
  printf '\n%s%s▸ Stage %s/%s · %s%s\n' \
    "$BOLD" "$BLUE" "$_STAGE_INDEX" "$TOTAL_STAGES" "$1" "$RESET"
}

# say "..." prints a plain instruction line.
say()  { printf '  %s\n' "$1"; }
# step "..." is a numbered-feeling action the human takes in the browser.
step() { printf '  %s•%s %s\n' "$BLUE" "$RESET" "$1"; }
note() { printf '  %s%s%s\n' "$DIM" "$1" "$RESET"; }
warn() { printf '  %s⚠ %s%s\n' "$YELLOW" "$1" "$RESET"; }

# open_url URL opens it in the human's browser, cross-platform incl. WSL.
open_url() {
  local url="$1"
  printf '  %s↗ opening%s %s\n' "$GREEN" "$RESET" "$url"
  { if   command -v wslview     >/dev/null 2>&1; then wslview "$url"
    elif command -v explorer.exe >/dev/null 2>&1; then explorer.exe "$url"
    elif command -v xdg-open    >/dev/null 2>&1; then xdg-open "$url"
    elif command -v open        >/dev/null 2>&1; then open "$url"
    else warn "couldn't open a browser; visit it manually: $url"; fi
  } >/dev/null 2>&1 || warn "couldn't open a browser, so visit it manually: $url"
}

# pause "msg" waits for the human to confirm they've done the manual part.
pause() {
  printf '  %s%s%s ' "$DIM" "${1:-Press Enter to continue}" "$RESET"
  read -r _ || true
}

# confirm "question" is a y/N gate; returns success on yes.
confirm() {
  local reply=""
  printf '  %s? %s [y/N] ' "$YELLOW" "$1"
  read -r reply || true
  [[ "$reply" =~ ^[Yy] ]]
}

# _existing KEY: current value of KEY in ENV_FILE, if any.
_existing() {
  [[ -f "$ENV_FILE" ]] || return 1
  local line; line=$(grep -E "^${1}=" "$ENV_FILE" | tail -n1) || return 1
  printf '%s' "${line#*=}"
}

# ask KEY "Prompt" reads a value into $KEY. Offers the existing .env value as
# a default on re-runs (Enter keeps it). Visible input (non-secret).
ask() {
  local key="$1" prompt="$2" current input
  current=$(_existing "$key" || true)
  if [[ -n "$current" ]]; then
    printf '  %s%s%s %s[Enter keeps current]%s ' "$BOLD" "$prompt" "$RESET" "$DIM" "$RESET"
  else
    printf '  %s%s%s ' "$BOLD" "$prompt" "$RESET"
  fi
  read -r input || true
  [[ -z "$input" && -n "$current" ]] && input="$current"
  printf -v "$key" '%s' "$input"
}

# ask_secret KEY "Prompt" is like ask, but input is hidden.
ask_secret() {
  local key="$1" prompt="$2" current input
  current=$(_existing "$key" || true)
  if [[ -n "$current" ]]; then
    printf '  %s%s%s %s[Enter keeps current]%s ' "$BOLD" "$prompt" "$RESET" "$DIM" "$RESET"
  else
    printf '  %s%s%s ' "$BOLD" "$prompt" "$RESET"
  fi
  read -rs input || true
  printf '\n'
  [[ -z "$input" && -n "$current" ]] && input="$current"
  printf -v "$key" '%s' "$input"
}

# write_env KEY VALUE upserts KEY=VALUE into ENV_FILE (creates it; replaces
# any existing line). Idempotent.
write_env() {
  local key="$1" value="$2" tmp
  touch "$ENV_FILE"
  tmp=$(mktemp)
  grep -vE "^${key}=" "$ENV_FILE" > "$tmp" || true
  printf '%s=%s\n' "$key" "$value" >> "$tmp"
  mv "$tmp" "$ENV_FILE"
  WRITTEN_ENV+=("$key")
  printf '  %s✓ wrote%s %s → %s\n' "$GREEN" "$RESET" "$key" "$ENV_FILE"
}

# set_secret NAME VALUE sets a GitHub Actions repo secret via gh. Falls back
# to a warning (and records it) if gh is unavailable or unauthenticated.
set_secret() {
  local name="$1" value="$2"
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    if printf '%s' "$value" | gh secret set "$name" >/dev/null 2>&1; then
      WRITTEN_SECRET+=("$name")
      printf '  %s✓ set%s GitHub secret %s\n' "$GREEN" "$RESET" "$name"
      return
    fi
  fi
  SKIPPED+=("GitHub secret $name (set it manually: gh secret set $name)")
  warn "skipped GitHub secret $name: gh not ready; set it later"
}

# set_var NAME VALUE sets a GitHub Actions repo variable (non-secret).
set_var() {
  local name="$1" value="$2"
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    if gh variable set "$name" --body "$value" >/dev/null 2>&1; then
      printf '  %s✓ set%s GitHub variable %s\n' "$GREEN" "$RESET" "$name"
      return
    fi
  fi
  SKIPPED+=("GitHub variable $name")
  warn "skipped GitHub variable $name, gh not ready; set it later"
}

# finish clears, then shows a closing summary of everything configured.
finish() {
  _clear
  printf '\n%s%s  ✓ Setup complete%s\n' "$BOLD" "$GREEN" "$RESET"
  (( ${#WRITTEN_ENV[@]} ))    && note "wrote ${#WRITTEN_ENV[@]} value(s) to $ENV_FILE: ${WRITTEN_ENV[*]}"
  (( ${#WRITTEN_SECRET[@]} )) && note "set ${#WRITTEN_SECRET[@]} GitHub secret(s): ${WRITTEN_SECRET[*]}"
  if (( ${#SKIPPED[@]} )); then
    printf '\n'; warn "still to do by hand:"
    for s in "${SKIPPED[@]}"; do note "  - $s"; done
  fi
  printf '\n'
}

# ──────────────────────────────────────────────────────────────────────────
# STAGES
# ──────────────────────────────────────────────────────────────────────────

export GH_REPO="${GH_REPO:-falaaaaaaafel/docnux}"
KEEP="$HOME/DocMac certificate"

# new_certificate DIR writes DocMac.p12 (certificate and private key) and password.txt into DIR.
# The keychain of macOS cannot read what a newer openssl writes by default, so the older format is named.
new_certificate() (
  umask 077
  mkdir -p "$1"; cd "$1"
  /usr/bin/openssl rand -hex 24 | tr -d '\n' > password.txt
  cat > request.cnf <<'CNF'
[req]
prompt = no
distinguished_name = name
x509_extensions = use
[name]
CN = DocMac (self-signed)
[use]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
  /usr/bin/openssl req -x509 -newkey rsa:3072 -sha256 -days 7300 -nodes -config request.cnf -keyout key.pem -out cert.pem 2>/dev/null
  /usr/bin/openssl pkcs12 -export -name "DocMac (self-signed)" -inkey key.pem -in cert.pem -out DocMac.p12 \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 -passout file:password.txt
  rm key.pem cert.pem request.cnf
)

# For the test on GitHub: only make the files.
if [[ "${1:-}" == --files ]]; then new_certificate "$2"; exit; fi

# copy VALUE puts it on the clipboard. On Wayland it is marked as sensitive, so that a clipboard history leaves it out.
copy() {
  if command -v pbcopy >/dev/null 2>&1; then printf '%s' "$1" | pbcopy
  elif [[ -n "${WAYLAND_DISPLAY:-}" ]] && command -v wl-copy >/dev/null 2>&1; then
    printf '%s' "$1" | wl-copy --sensitive >/dev/null 2>&1 || printf '%s' "$1" | wl-copy >/dev/null 2>&1
  elif command -v xclip >/dev/null 2>&1; then printf '%s' "$1" | xclip -selection clipboard >/dev/null 2>&1
  else return 1; fi
}

# give NAME VALUE stores a secret with gh, or puts it on the clipboard for the web page.
give() {
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1 && gh secret list >/dev/null 2>&1; then set_secret "$1" "$2"; return; fi
  [[ -t 0 ]] || { echo "Nothing was stored in GitHub. Sign in with “gh auth login”, or run this in a terminal." >&2; exit 1; }
  copy "$2" || { echo "Nothing was stored in GitHub. Install wl-clipboard, xclip or gh, then run this again." >&2; exit 1; }
  open_url "https://github.com/$GH_REPO/settings/secrets/actions/new"
  step "Name:   ${BOLD}$1${RESET}"
  step "Secret: press $PASTE. The value is already on your clipboard."
  step "Press Add secret."
  pause "Press Enter when the secret is saved"
  copy ""
}

# On some desktops xdg-open waits until the window it opened is closed, and the guide would hang there.
if command -v xdg-open >/dev/null 2>&1; then xdg-open() { command xdg-open "$@" >/dev/null 2>&1 & }; fi

TOTAL_STAGES=3

PASTE="Ctrl+V"; if [[ "$(uname -s)" == Darwin ]]; then PASTE="⌘V"; fi
banner "Certificate for DocMac"

stage "Make the certificate"
if [[ -f "$KEEP/DocMac.p12" && -f "$KEEP/password.txt" ]]; then
  say "There is a certificate in “$KEEP” already. It will be used again."
else
  new_certificate "$KEEP"
  say "Made, and valid for 20 years. It is in “$KEEP”."
fi
note "Nobody can see the private key or the password here. They are not printed."
pause

stage "Store it in GitHub"
say "GitHub needs two secrets, so that it can sign the app when it builds it."
give DOCMAC_CERTIFICATE "$(base64 < "$KEEP/DocMac.p12" | tr -d '\n')"
give DOCMAC_CERTIFICATE_PASSWORD "$(cat "$KEEP/password.txt")"
pause

stage "Keep a copy"
say "GitHub never shows a secret again, so keep a copy of the two files."
step "Put DocMac.p12 and password.txt in your password manager, or on a disk that only you use."
step "Then delete the folder “$KEEP”."
warn "Never put them in the repository or in a chat. With them, others can sign as DocMac."
note "If you ever lose them, run this again. People then have to allow Full Disk Access once more."
if [[ -t 0 ]]; then { if [[ "$(uname -s)" == Darwin ]]; then open "$KEEP"; else xdg-open "$KEEP"; fi; } >/dev/null 2>&1 || true; fi
pause

finish
[[ ${#SKIPPED[@]} -eq 0 ]]

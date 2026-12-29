#!/bin/sh
# Install Dogear from its GitHub releases, for macOS or Linux:
#
#   curl -fsSL https://lineofflight.dev/dogear/install.sh | sh
#
# DOGEAR_VERSION           the release, like v0.1.0 (default: the latest)
# DOGEAR_INSTALL_DIR       where it goes (default: ${XDG_BIN_HOME:-$HOME/.local/bin})
# DOGEAR_RELEASE_BASE_URL  where the releases are, for tests
#                          (default: https://github.com/lineofflight/dogear/releases/download)
set -eu

fail() {
  echo "dogear install: $*" >&2
  exit 1
}

# Everything runs from here, so a download cut short runs nothing.
main() {
  repo=lineofflight/dogear
  base=${DOGEAR_RELEASE_BASE_URL:-https://github.com/$repo/releases/download}
  dir=${DOGEAR_INSTALL_DIR:-${XDG_BIN_HOME:-$HOME/.local/bin}}

  case $(uname -s) in
    Darwin) os=apple-darwin ;;
    Linux) os=unknown-linux-musl ;;
    *) fail "no release for $(uname -s)" ;;
  esac
  case $(uname -m) in
    arm64 | aarch64) arch=aarch64 ;;
    x86_64 | amd64) arch=x86_64 ;;
    *) fail "no release for $(uname -m)" ;;
  esac

  version=${DOGEAR_VERSION:-}
  if [ -z "$version" ]; then
    version=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" |
      sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
    [ -n "$version" ] || fail "could not find the latest release"
  fi
  case $version in
    v*) ;;
    *) version=v$version ;;
  esac

  file=dogear-$version-$arch-$os.tar.gz
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/dogear-install.XXXXXX")
  staged=
  trap 'rm -rf "$tmp"; [ -z "$staged" ] || rm -f "$staged"' EXIT
  trap 'exit 130' INT TERM

  curl -fsSL "$base/$version/$file" -o "$tmp/$file" ||
    fail "could not download $base/$version/$file"
  curl -fsSL "$base/$version/SHA256SUMS" -o "$tmp/SHA256SUMS" ||
    fail "could not download $base/$version/SHA256SUMS"

  expected=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1; exit }' "$tmp/SHA256SUMS")
  [ -n "$expected" ] || fail "no checksum for $file"
  if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$tmp/$file" | cut -d ' ' -f 1)
  elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 "$tmp/$file" | cut -d ' ' -f 1)
  else
    fail "found neither sha256sum nor shasum to check the download"
  fi
  [ "$actual" = "$expected" ] || fail "checksum mismatch for $file"

  tar -xzf "$tmp/$file" -C "$tmp" dogear
  mkdir -p "$dir"
  staged=$dir/.dogear.$$
  cp "$tmp/dogear" "$staged"
  chmod 755 "$staged"
  mv -f "$staged" "$dir/dogear"
  staged=

  echo "Installed dogear $version to $dir/dogear"
  case :$PATH: in
    *:"$dir":*) ;;
    *)
      echo "$dir is not on your PATH. Add it to your shell's profile:"
      echo "  export PATH=\"$dir:\$PATH\""
      ;;
  esac
  echo
  echo "Next, add it to your agents (Claude Code, Codex, Antigravity, Pi) and Herdr:"
  echo "  dogear setup"
  echo "Other agents take the server command: dogear mcp"
}

main "$@"

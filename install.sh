#!/bin/bash
set -euo pipefail

REPO="ricardosalcedo/agentpack"
INSTALL_DIR="/usr/local/bin"

fail() {
  echo "Error: $*" >&2
  exit 1
}

# Everything runs from main, so a partly downloaded script does nothing
main() {
  local os arch binary tag url expected actual
  os="$(uname -s | tr '[:upper:]' '[:lower:]')"
  arch="$(uname -m)"
  case "$os" in
    linux | darwin) ;;
    *) fail "Unsupported system: $os" ;;
  esac
  case "$arch" in
    x86_64) arch="amd64" ;;
    aarch64 | arm64) arch="arm64" ;;
    *) fail "Unsupported architecture: $arch" ;;
  esac

  binary="agentpack-${os}-${arch}"
  tag="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" |
    sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p')"
  [ -n "$tag" ] || fail "Couldn't find the latest release"
  url="https://github.com/${REPO}/releases/download/${tag}"

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT

  echo "Installing agentpack ${tag} (${os}/${arch})..."
  curl -fsSL "${url}/SHA256SUMS" -o "${tmp}/SHA256SUMS" ||
    fail "Couldn't download the checksums for ${tag}"
  curl -fsSL "${url}/${binary}" -o "${tmp}/agentpack" ||
    fail "Couldn't download ${binary}"

  expected="$(awk -v name="$binary" '$2 == name { print $1 }' "${tmp}/SHA256SUMS")"
  if command -v sha256sum > /dev/null; then
    actual="$(sha256sum < "${tmp}/agentpack" | cut -d' ' -f1)"
  else
    actual="$(shasum -a 256 < "${tmp}/agentpack" | cut -d' ' -f1)"
  fi
  [ -n "$expected" ] || fail "No checksum is published for ${binary}"
  [ "$expected" = "$actual" ] || fail "Checksum mismatch for ${binary}; nothing was installed"

  sudo mkdir -p "$INSTALL_DIR"
  sudo install -m 755 "${tmp}/agentpack" "${INSTALL_DIR}/agentpack"
  echo "✓ Installed to ${INSTALL_DIR}/agentpack"
  "${INSTALL_DIR}/agentpack" --version
}

main

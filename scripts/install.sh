#!/bin/sh
set -eu

REPO="${UNSLOPPY_REPO:-MustCodeAl/unsloppy}"
INSTALL_DIR="${UNSLOPPY_INSTALL_DIR:-${HOME}/.local/bin}"
VERSION="${UNSLOPPY_VERSION:-latest}"

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}/${arch}" in
    Darwin/arm64|Darwin/aarch64) echo "aarch64-apple-darwin tar.gz" ;;
    Darwin/x86_64) echo "x86_64-apple-darwin tar.gz" ;;
    Linux/x86_64) echo "x86_64-unknown-linux-gnu tar.gz" ;;
    Linux/aarch64|Linux/arm64) echo "aarch64-unknown-linux-gnu tar.gz" ;;
    *) echo "unsupported"; return 1 ;;
  esac
}

if [ "${UNSLOPPY_METHOD:-auto}" = "mise" ] || { [ "${UNSLOPPY_METHOD:-auto}" = "auto" ] && command -v mise >/dev/null 2>&1; }; then
  if [ "${VERSION}" = "latest" ]; then
    echo "Installing unsloppy via mise..."
    mise use -g "github:${REPO}"
  else
    echo "Installing unsloppy ${VERSION} via mise..."
    mise use -g "github:${REPO}@${VERSION}"
  fi
  exit 0
fi

if target_info="$(detect_target 2>/dev/null)"; then
  triple="${target_info% *}"
  ext="${target_info#* }"
  if [ "${VERSION}" = "latest" ]; then
    tag="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  else
    case "${VERSION}" in
      v*) tag="${VERSION}" ;;
      *) tag="v${VERSION}" ;;
    esac
  fi

  if [ -n "${tag}" ]; then
    archive="unsloppy-${tag}-${triple}.${ext}"
    url="https://github.com/${REPO}/releases/download/${tag}/${archive}"
    sums_url="https://github.com/${REPO}/releases/download/${tag}/SHA256SUMS"
    tmp="$(mktemp -d)"
    trap 'rm -rf "${tmp}"' EXIT INT TERM
    echo "Downloading ${url}..."
    if curl -fsSL "${url}" -o "${tmp}/${archive}"; then
      if curl -fsSL "${sums_url}" -o "${tmp}/SHA256SUMS" 2>/dev/null; then
        expected="$(awk -v f="${archive}" '$2 == f || $2 == "*"f {print $1}' "${tmp}/SHA256SUMS" | head -n 1)"
        if [ -n "${expected}" ]; then
          if command -v sha256sum >/dev/null 2>&1; then
            actual="$(sha256sum "${tmp}/${archive}" | awk '{print $1}')"
          elif command -v shasum >/dev/null 2>&1; then
            actual="$(shasum -a 256 "${tmp}/${archive}" | awk '{print $1}')"
          else
            actual=""
          fi
          if [ -n "${actual}" ] && [ "${actual}" != "${expected}" ]; then
            echo "error: SHA256 mismatch for ${archive} (expected ${expected}, got ${actual})" >&2
            exit 1
          fi
        fi
      fi
      mkdir -p "${INSTALL_DIR}"
      tar -xzf "${tmp}/${archive}" -C "${tmp}"
      install -m 755 "${tmp}/unsloppy" "${INSTALL_DIR}/unsloppy"
      echo "Installed unsloppy ${tag} to ${INSTALL_DIR}/unsloppy"
      exit 0
    fi
  fi
fi

if command -v cargo >/dev/null 2>&1; then
  echo "Falling back to cargo install using system rustc..."
  cargo install --git "https://github.com/${REPO}.git" --locked unsloppy-cli
  exit 0
fi

echo "error: could not install unsloppy (no release binary matched and cargo is not installed)." >&2
exit 1

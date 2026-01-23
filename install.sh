#!/bin/bash

# RustyPageIndex Installer
set -e

REPO="Algiras/rusty-pageindex"
INSTALL_DIR="/usr/local/bin"
BINARY_NAME="rusty-page-indexer"

OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m)

case "$OS" in
  linux)
    TARGET="rusty-pageindex-linux"
    ;;
  darwin)
    if [ "$ARCH" = "arm64" ]; then
      TARGET="rusty-pageindex-macos-arm"
    else
      TARGET="rusty-pageindex-macos-intel"
    fi
    ;;
  *)
    echo "Unsupported OS: $OS"
    exit 1
    ;;
esac

echo "🚀 Downloading $BINARY_NAME for $OS ($ARCH)..."

# Note: This uses the GitHub API to find the latest release
URL="https://github.com/$REPO/releases/latest/download/$TARGET"

if ! curl -fsSL -o "$BINARY_NAME" "$URL"; then
  echo "❌ Error: Could not download binary. The release might not be ready yet."
  echo "Check: https://github.com/$REPO/releases"
  exit 1
fi

chmod +x "$BINARY_NAME"

echo "📦 Installing to $INSTALL_DIR..."
sudo mv "$BINARY_NAME" "$INSTALL_DIR/"

echo "✅ Success! Try running: $BINARY_NAME --help"

#!/bin/bash

# RustyPageIndex Installer
# https://github.com/Algiras/rusty-pageindex

set -e

REPO="Algiras/rusty-pageindex"
BINARY_NAME="rusty-page-indexer"
INSTALL_DIR="$HOME/.local/bin"
mkdir -p "$INSTALL_DIR"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

echo -e "${BLUE}📑 RustyPageIndex Installer${NC}"

# Check for Cargo (as a potential fallback)
HAS_CARGO=false
if command -v cargo >/dev/null 2>&1; then
    HAS_CARGO=true
fi

# Detect OS and Architecture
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
    echo -e "${RED}❌ Error: Unsupported OS: $OS${NC}"
    if [ "$HAS_CARGO" = true ]; then
        echo -e "Try installing via cargo: ${GREEN}cargo install rusty-page-indexer${NC}"
    else
        echo "Please install Rust to build from source: https://rustup.rs/"
    fi
    exit 1
    ;;
esac

echo -e "🚀 Detected $OS ($ARCH). Attempting to download pre-built binary..."

# Download binary from GitHub Releases
URL="https://github.com/$REPO/releases/latest/download/$TARGET"

if curl -sSfL -o "$BINARY_NAME" "$URL"; then
    echo -e "${GREEN}✅ Download successful.${NC}"
    chmod +x "$BINARY_NAME"
    
    echo -e "📦 Installing to $INSTALL_DIR..."
    mv "$BINARY_NAME" "$INSTALL_DIR/"
    
    # Check if INSTALL_DIR is in PATH
    case ":$PATH:" in
        *":$INSTALL_DIR:"*) ;;
        *) echo -e "${RED}⚠️  Warning: $INSTALL_DIR is not in your PATH.${NC}\nAdd it to your shell config: export PATH=\"\$HOME/.local/bin:\$PATH\"" ;;
    esac
    
    echo -e "${GREEN}🎉 Success!${NC} Try running: ${BLUE}$BINARY_NAME --help${NC}"
else
    echo -e "${RED}⚠️ Could not find a pre-built binary for your platform ($TARGET).${NC}"
    
    if [ "$HAS_CARGO" = true ]; then
        echo -e "Falling back to installation via Cargo..."
        echo -e "Running: ${BLUE}cargo install rusty-page-indexer${NC}"
        cargo install rusty-page-indexer
        echo -e "${GREEN}🎉 Installed via Cargo!${NC}"
    else
        echo -e "${RED}❌ Cargo not found.${NC}"
        echo "To install from source, please install Rust first: https://rustup.rs/"
        echo "Or check the releases page for binaries: https://github.com/$REPO/releases"
        exit 1
    fi
fi

#!/bin/bash

# RustyPageIndex Installer
# https://github.com/Algiras/rusty-pageindex

set -e

REPO="Algiras/rusty-pageindex"
BINARY_NAME="rusty-page-indexer"
INSTALL_DIR="$HOME/.local/bin"
mkdir -p "$INSTALL_DIR"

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

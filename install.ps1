# RustyPageIndex Windows Installer
# https://github.com/Algiras/rusty-pageindex

$Repo = "Algiras/rusty-pageindex"
$BinaryName = "rusty-page-indexer.exe"
$ArtifactName = "rusty-pageindex-windows"

Write-Host "📑 RustyPageIndex Windows Installer" -ForegroundColor Blue

# Detect Architecture (assuming x64 for now as per matrix)
Write-Host "🚀 Detected Windows (x64). Attempting to download pre-built binary..."

$Url = "https://github.com/$Repo/releases/latest/download/$ArtifactName"

try {
    Invoke-WebRequest -Uri $Url -OutFile $BinaryName -ErrorAction Stop
    Write-Host "✅ Download successful." -ForegroundColor Green
} catch {
    Write-Host "⚠️ Could not find a pre-built binary for Windows." -ForegroundColor Yellow
    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        Write-Host "Falling back to installation via Cargo..." -ForegroundColor Blue
        cargo install rusty-page-indexer
        exit
    } else {
        Write-Host "❌ Cargo not found. Please install Rust (https://rustup.rs/) or check releases (https://github.com/$Repo/releases)" -ForegroundColor Red
        exit 1
    }
}

# Find a place to put it
$InstallDir = "$HOME\AppData\Local\Microsoft\WindowsApps"
if (!(Test-Path $InstallDir)) {
    $InstallDir = "$HOME\bin"
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
}

Move-Item -Path $BinaryName -Destination "$InstallDir\$BinaryName" -Force
Write-Host "📦 Installed to $InstallDir" -ForegroundColor Green
Write-Host "🎉 Success! Restart your terminal and try: rusty-page-indexer --help" -ForegroundColor Green

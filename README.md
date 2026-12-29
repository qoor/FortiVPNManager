# FortiVPNManager

English · [한국어](README.ko.md)

An app that keeps a FortiGate SSL VPN connected by reconnecting automatically.

## Features

- **Native UI**: A native UI on each OS, for high responsiveness and a natural UX
- **Cross-platform**: macOS and Windows
- **Minimal setup**: Automatic reconnection with only the VPN server details, the OTP details, and the Helper setup
- **Schedules**: Automatic reconnection scheduled by time ranges for each day of the week
- **Fast connection**: Fast reconnection and automatic OTP entry keep the impact on your traffic to a minimum
- **VPN backend**: OpenConnect, built into the Helper

## What it does

- **OTP authentication**: Automatic OTP authentication through Gmail
- **Automatic reconnection**: Reconnects when the VPN connection drops
- **Exception Rules**: Network addresses and ranges that bypass the VPN and use the existing network route
- **Settings**: A YAML settings file
- **Account management**: Credentials kept safely in the OS credential store (macOS Keychain / Windows Credential Manager)

Documents (Korean): [Architecture](docs/ARCHITECTURE.md) · [Refactoring design](docs/DESIGN.md)

## Google OAuth client

A Google Cloud **Desktop app OAuth client** for OTP authentication through the Gmail API, embedded in the app at build time.

1. In a Google Cloud project, enable the Gmail API and add the `https://www.googleapis.com/auth/gmail.modify` scope to the OAuth consent screen.
2. Create an OAuth client of type **Desktop app**.
3. Create a `.env` file at the repository root (kept out of the repository).

   ```
   FVM_GOOGLE_CLIENT_ID=<client ID>
   FVM_GOOGLE_CLIENT_SECRET=<client secret>
   ```

The build fails without `.env`. An app built with an empty `.env` cannot use automatic OTP authentication. The MSI in GitHub Releases has the client from the repository secret `GOOGLE_OAUTH_CLIENT_JSON` built in.

## Versions and releases

- **Version**: `year.feature.fix` (e.g. `26.0.0`). The year is the last two digits of the release's calendar year, and every platform takes the number in `VERSION` at the repository root.
- **Release**: change `VERSION`, commit, and push a `v<version>` tag; the Windows and macOS installers go up together as a GitHub Release. The macOS app is signed with the certificate in the repository secrets `MACOS_SIGNING_CERTIFICATE` and `MACOS_SIGNING_CERTIFICATE_PASSWORD`.

## macOS

### Requirements

- macOS 15 or later, Apple Silicon
- Xcode, [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`)
- Rust (install with [rustup](https://rustup.rs))
- Build tools for the OpenConnect library: autoconf, automake, libtool, pkgconf
  - Installed with Homebrew
- An **Apple Development** signing certificate created with a free Apple ID (no paid developer account required)

### One-time setup

```sh
sudo xcode-select -s /Applications/Xcode.app
sudo xcodebuild -license accept
sudo xcodebuild -runFirstLaunch
brew install xcodegen autoconf automake libtool pkgconf
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git submodule update --init third_party/openconnect
```

1. Add your Apple ID in Xcode > Settings > Accounts.
2. On the same screen, create a certificate with Manage Certificates… > `+` > **Apple Development**.
   - If it shows as not valid, add the Apple WWDR G3 intermediate certificate to the login Keychain.
3. Run `make local-config` to create `Config/Local.xcconfig`.

### Build and install

| Command | What it does |
|---|---|
| `make test` | Format and lint checks, then Rust and Swift tests |
| `make build` | Debug build (`.build/xcode`) |
| `make verify` | Signing and bundle layout check |
| `make install` | Release build, installed and launched (`/Applications`) |
| `make pkg` | Installer package (`.build/FortiVPNManager-<version>.pkg`) from a Release build |
| `make logs` | Live app and Helper logs |

- **OpenConnect library**: built automatically on the first build.
  - It downloads the sources of OpenSSL and the other libraries it needs.
  - The result is kept in `~/.cache/fvm-openconnect` and reused by later builds.
- **Install**: run the pkg from a GitHub Release. The pkg is unsigned, so macOS blocks it at first; click "Open Anyway" in System Settings > Privacy & Security, then install.
- **Helper**: registered only from an app installed in `/Applications`; approve it on first launch in System Settings > General > Login Items & Extensions

### File locations

| What | Where |
|---|---|
| Settings | `~/.config/FortiVPNManager/config.yaml` |
| Passwords, Google sign-in tokens | Login Keychain |
| App state (update progress, etc.) | `~/Library/Application Support/FortiVPNManager/app_state.json` |
| VPN log | `~/Library/Logs/FortiVPNManager/vpn_backend.log` |

## Windows

### Requirements

- Windows 11 or later, x64
- Rust (install with [rustup](https://rustup.rs))
- .NET 11 SDK
- [Git for Windows](https://gitforwindows.org)
- The **Desktop development with C++** workload of Visual Studio Build Tools
- Build tools for the OpenConnect library: [MSYS2](https://www.msys2.org)
  - Installed in `C:\msys64`, the installer's default folder

### One-time setup

In an MSYS2 shell:

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-pkgconf autoconf automake libtool make perl curl git zip unzip
```

In the repository:

```sh
git submodule update --init third_party/openconnect
```

### Build and install

| Command | What it does |
|---|---|
| `packaging\windows\build.ps1` | Installer package (`.build\windows\FortiVPNManager-<version>.msi`) from a Release build |

- **Install**: run the MSI from a GitHub Release or your own build

### File locations

| What | Where |
|---|---|
| Settings | `%APPDATA%\FortiVPNManager\config.yaml` |
| Passwords, Google sign-in tokens | Credential Manager |
| App state (update progress, etc.) | `%LOCALAPPDATA%\FortiVPNManager\app_state.json` |
| VPN log | `%LOCALAPPDATA%\FortiVPNManager\Logs\vpn_backend.log` |

## Architecture

- **Shared logic**: Rust
- **macOS**: UI, OS integration (Swift), Helper OS area (Rust)
- **Windows**: UI, OS integration (C#, WinUI 3), Helper OS area (Rust, a Windows service)
- **VPN**: the OpenConnect library inside the Helper
  - macOS: part of the Helper
  - Windows: DLLs next to the Helper

For the components and their roles, see [Architecture](docs/ARCHITECTURE.md) (Korean).

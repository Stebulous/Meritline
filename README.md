# Meritline

**Every achievement matters.**

[![Download Meritline](https://img.shields.io/badge/Download-Meritline%20v1.0.0-107C10?style=for-the-badge&logo=github)](https://github.com/iamdopamine/Meritline/releases/download/v1.0.0/Achievements.dll)
[![Releases](https://img.shields.io/badge/View-Releases-24292e?style=for-the-badge&logo=github)](https://github.com/iamdopamine/Meritline/releases)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)

A native, lightweight achievement overlay designed to restore the console achievement experience on PC.

Meritline brings real-time achievement tracking, unlock notifications, automatic localization and seamless controller integration into a minimal, standalone plugin.

No external launcher. No additional application. Just play.

<img width="1907" height="999" alt="Meritline in-game achievement overlay" src="https://github.com/user-attachments/assets/05bd6cb5-5700-4f47-8a2b-03000ca44590" />

---

## Features

### Native Achievement Tracking

- Real-time achievement detection.
- Automatic recovery of previously unlocked achievements when the game resends their progress.
- Partial achievement progress tracking.
- 54 tracked achievements and 1,000 local Gamerscore.
- Persistent local achievement storage.
- Offline functionality.

### Minimalist Interface

- Clean, full-height sidebar.
- Compact achievement list.
- Achievement artwork and descriptions.
- Individual and overall progress indicators.
- Minimal unlock notifications.
- Smooth, subtle transitions.
- Achievement notification sound.

### Controller Integration

Meritline is designed to provide a console-like experience.

Press the Xbox Guide button to open the achievements overlay directly from your controller.

The game automatically pauses while the overlay is open and resumes when it is closed on supported configurations.

### Automatic Localization

Meritline automatically respects your game's selected language, displaying achievement names and descriptions in your preferred language.

The plugin uses two independent localization systems:

- **Interface language:** Automatically follows the runtime's F10 menu language.
- **Achievement language:** Automatically follows the game's selected language, including achievement names and descriptions.

No manual plugin language configuration is required.

## Localization

Meritline includes community-translated achievement catalogs for 14 languages:

| Language | Catalog |
|---|---|
| English | Included |
| Portuguese (Brazil) | Included |
| Portuguese (Portugal) | Included |
| Spanish | Included |
| French | Included |
| German | Included |
| Italian | Included |
| Russian | Included |
| Polish | Included |
| Korean | Included |
| Simplified Chinese | Included |
| Traditional Chinese | Included |
| Japanese | Included |
| Turkish | Included |

### Changing the Achievement Language

If you want to experience or test achievements in a different language:

1. Open the game's settings.
2. Navigate to **Settings → Interface → Language**.
3. Select your preferred game language.
4. Apply the changes.
5. Reopen the achievements overlay.

Meritline automatically detects the game's saved language setting and loads the corresponding achievement catalog. If the game has not yet saved the new language setting, restart the game.

Your unlocked achievements, Gamerscore and progress remain unchanged when switching languages.

Automatic game-language detection has been validated for English and Brazilian Portuguese. Additional language mappings are subject to further testing.

## Installation

### Precompiled Release

[![Download Achievements.dll](https://img.shields.io/badge/Download-Achievements.dll-107C10?style=for-the-badge&logo=github)](https://github.com/iamdopamine/Meritline/releases/download/v1.0.0/Achievements.dll)

1. Download `Achievements.dll` from the [Releases](https://github.com/iamdopamine/Meritline/releases) section.
2. Make sure LARP is correctly installed and configured.
3. Place the DLL inside the `mods` directory.
4. Launch the game normally.

```text
Runtime/
├── bin/
├── cache/
├── data/
└── mods/
    └── Achievements.dll
```

No additional installer, compilation or external application is required when using a precompiled release.

The plugin is loaded automatically by the runtime.

## Building from Source

The Meritline source code is publicly available for transparency, security auditing and independent compilation.

### Requirements

- Windows 10 or Windows 11 (64-bit).
- [Git](https://git-scm.com/downloads).
- [Rust](https://rustup.rs/) stable toolchain.
- [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Desktop development with C++ workload and Windows SDK.

### Clone the Repository

Open PowerShell and run:

```powershell
git clone https://github.com/iamdopamine/Meritline.git
cd Meritline
```

### Configure the Rust Toolchain

```powershell
rustup update stable
rustup default stable
rustup target add x86_64-pc-windows-msvc
```

### Compile

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
```

Once compilation completes successfully, the DLL will be available at:

```text
target\x86_64-pc-windows-msvc\release\achievements.dll
```

Copy the generated DLL into your runtime's `mods` directory.

Make sure the game is closed before replacing an existing DLL.

### Running Tests

```powershell
cargo test --locked --target x86_64-pc-windows-msvc
```

### Source Code Transparency

The repository contains the Rust implementation, achievement catalogs, interface rendering, controller integration and achievement tracking logic.

Users are encouraged to inspect the implementation, review its behavior and compile their own binaries.

Independent builds may differ from the published DLL due to compiler versions and build environments.

## Controls

### Xbox Controller

| Input | Action |
|---|---|
| Xbox Guide button | Open / Close overlay |
| D-Pad Left / Up | Previous page |
| D-Pad Right / Down | Next page |
| B | Close overlay |

### Keyboard

| Input | Action |
|---|---|
| Ctrl + Shift + F8 | Open / Close overlay |
| Page Up | Previous page |
| Page Down | Next page |
| Ctrl + Shift + Alt + T | Preview unlock notification |

The notification preview does not modify achievement progress or Gamerscore.

## Xbox Game Bar

Windows may open Xbox Game Bar when the Xbox Guide button is pressed.

To prevent this conflict, disable the controller shortcut under:

**Windows Settings → Gaming → Game Bar**

Meritline does not require Xbox Game Bar to be uninstalled.

## Save Data and Runtime Updates

Meritline captures achievement events directly from the game.

Previously unlocked achievements can be recovered when loading an existing save and the game resends its achievement progress.

Achievement progress is also stored locally, outside the LARP installation directory:

```text
%LOCALAPPDATA%\victory\Achievements
```

When switching between compatible LARP builds, simply preserve your existing game saves and place the DLL inside the new runtime's `mods` folder.

There is no need to start a new game.

## Compatibility

Meritline is designed for compatible Windows x64 runtimes with native plugin-loading support.

- Xbox Series S profile.
- Xbox Series X profile (testing pending).
- AMD compatibility tested.
- LARP AMD 4.6.1 tested.
- Additional runtime versions may require compatibility validation.

The plugin includes compatibility checks intended to prevent unsupported achievement hooks from being installed.

Future runtime and game updates may require additional compatibility changes.

## Performance

Meritline is designed to minimize its impact on gameplay.

- Native Rust implementation.
- No embedded browser or WebView.
- No external overlay application.
- Embedded interface resources.
- Event-driven achievement tracking.
- Lightweight native rendering.

No significant performance impact has been observed during initial testing. Detailed performance benchmarks are pending.

Meritline does not modify graphics presets, shader caches, FSR settings or game save files.

## Privacy

Achievement progress is stored locally.

Meritline does not require an external account or cloud service and does not synchronize achievements with Xbox Live.

The source code is available for independent security review.

## Roadmap

- [x] Native achievement detection
- [x] Previous achievement recovery
- [x] Persistent progress
- [x] Minimalist sidebar
- [x] Unlock notifications
- [x] Automatic game-language detection
- [x] Independent interface localization
- [x] Xbox controller support
- [x] Xbox Guide button integration
- [x] Experimental automatic game pause
- [x] Standalone DLL release
- [x] Public source code
- [ ] Full language mapping validation
- [ ] Additional runtime compatibility testing
- [ ] Expanded automatic compatibility discovery
- [ ] Detailed performance benchmarks

## License and Credits

The underlying source code is licensed under the MIT License. See [LICENSE](LICENSE) for details.

Meritline builds upon the original achievement implementation by [SumoNoir / Sumo1433](https://github.com/Sumo1433/larp-achievements).

Achievement names and conditions were based on community-maintained GTA Wiki content licensed under CC BY-SA 3.0.

Achievement artwork belongs to its respective copyright holders and is not covered by the MIT License.

Special thanks to the runtime developers and the community for their research, testing and feedback.

## Disclaimer

Meritline is an unofficial community project.

It is not affiliated with, endorsed by, or sponsored by Microsoft, Xbox, Rockstar Games or Take-Two Interactive.

Achievements are tracked locally and do not grant official Xbox Gamerscore.

Users are responsible for ensuring that their use of this software complies with applicable licenses and terms.

## Support the Project

If you enjoy Meritline, consider leaving a star on GitHub.

Your support helps the project grow and motivates continued development.

---

**Meritline. Every achievement matters.**

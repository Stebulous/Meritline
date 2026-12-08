# Meritline

**Every achievement matters.**

A native, lightweight achievement overlay designed to restore the console achievement experience on PC.

Meritline brings real-time achievement tracking, unlock notifications, automatic localization and seamless controller integration into a minimal, standalone plugin.

No external launcher. No additional application. Just play.

<img width="1907" height="999" alt="image" src="https://github.com/user-attachments/assets/05bd6cb5-5700-4f47-8a2b-03000ca44590" />


---

## Features

### Native Achievement Tracking

- Real-time achievement detection.
- Automatic recovery of previously unlocked achievements.
- Partial achievement progress tracking.
- 54 tracked achievements and 1,000 Gamerscore.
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

No manual plugin configuration is required.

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

Meritline automatically detects the game's selected language and loads the corresponding achievement catalog. If the game has not yet saved the new language setting, restart the game.

Your unlocked achievements, Gamerscore and progress remain unchanged when switching languages.

Automatic game-language detection has been validated for English and Brazilian Portuguese. Additional language mappings are subject to further testing.

## Installation

1. Download the precompiled DLL from the Releases section, once available.
2. Make sure your runtime is correctly installed and configured.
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

No additional installer or compilation is required when using a precompiled release.

The plugin is loaded automatically by the runtime.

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

## Compatibility

Meritline is designed for compatible Windows x64 runtimes with native plugin-loading support.

- Xbox Series S profile.
- Xbox Series X profile — testing pending.
- AMD compatibility tested.
- LARP AMD 4.6.1 tested.
- Additional runtime versions may require compatibility validation.

The plugin includes compatibility checks intended to prevent unsupported achievement hooks from being installed.

## Performance

Meritline is designed to minimize its impact on gameplay.

- Native Rust implementation.
- No embedded browser or WebView.
- No external overlay application.
- Embedded interface resources.
- Event-driven achievement tracking.
- Lightweight native rendering.

Meritline does not modify graphics presets, shader caches, FSR settings or game save files.

## Privacy

Achievement progress is stored locally.

Meritline does not require an external account or cloud service and does not synchronize achievements with Xbox Live.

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
- [ ] Full language mapping validation
- [ ] Additional runtime compatibility testing
- [ ] Automatic compatibility discovery
- [ ] Final standalone public release

## Disclaimer

Meritline is an unofficial community project.

It is not affiliated with, endorsed by, or sponsored by Microsoft, Xbox, Rockstar Games or Take-Two Interactive.

Achievements are tracked locally and do not grant official Xbox Gamerscore.

Users are responsible for ensuring that their use of this software complies with applicable licenses and terms.

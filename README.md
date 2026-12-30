<p align="center"><img src="assets/logo.png" alt="New Dawn" width="640"></p>

# NewDawn-Launcher

The launcher for New Dawn on Windows and Linux, a private game server based on [LibreTRV](https://github.com/RickSteadX/LibreTRV). It installs the game, signs you in and starts it.

It is a beta version. Not affiliated with or endorsed by Gamigo or Trion Worlds.

## Get it

1. Download the launcher from the [releases](https://github.com/TRV-NewDawn/NewDawn-Launcher/releases)
2. Press Install
3. Sign in and press Play

On Linux, unpack `NewDawn-Launcher-linux-x86_64.tar.gz` and run `NewDawn-Launcher`. The game runs through [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) or Wine, so install one of them first. Linux support is new.

## Features

- **Separate install:** never touches Glyph or Steam
- **Checked files:** every download is verified, and damaged files can be repaired
- **Automatic updates:** signed, for the launcher itself (Windows only)
- **Always current:** looks for news and new game files every two minutes, or when you press Refresh
- **Several accounts:** play them side by side
- **Game files:** search what is in the game's archives and extract it
- **Live news:** players online, events and contest winners
- **Screenshots:** view, copy and delete them
- **Account page:** password, email and 2FA
- **Servers:** find one in the list by name, tag, region or players, each with its own game and accounts
- **Network account:** one account for every server that takes it
- **Themes:** dark, light and seasonal
- **10 languages**
- **Private:** your password is never saved

## Building

```powershell
cargo build --release
```

Written in Rust with [iced](https://iced.rs).

- [Running a server for it](docs/server.md): `launcher.json`, files and banned mods
- [Building and releasing](docs/building.md): server address, update key and languages

## Licence

[AGPL-3.0-or-later](LICENSE). The fonts in `assets/fonts` are under the SIL Open Font License 1.1.

## Note

You have to add your own CDN provider for the game files.

# GameDock

A game launcher for Windows, written in Rust. It puts the games you already have in one place and helps you add mods from trusted sites.

## Download

1. Get `GameDock-windows.zip` from the [latest release](https://github.com/xxgamerbubbaxx/GameDock/releases/latest).
2. Unzip it and run `GameDock.exe`. It needs 64-bit Windows 10 or 11.

Windows may warn about an unknown publisher because the app isn't signed.

## What it does

- **Finds your games** from Steam, Xbox / Game Pass, Epic Games, GOG, Ubisoft, EA, Battle.net, Rockstar, Riot, Minecraft and Roblox. You can add anything else by hand.
- **Searches mods** on Nexus Mods and Modrinth inside the launcher, with links to Steam Workshop, the official Farming Simulator ModHub and CurseForge.
- **Installs mods you downloaded** (.zip, .7z, .rar, .scs, .jar) and removes them again, putting back any file they replaced.

## How it keeps mods safe

- It only links to the sites above, and refuses files that your browser marked as coming from anywhere else.
- Every file is scanned with Windows Defender before installing.
- You see exactly which files go where before anything changes.
- Mods are switched off for online games with anti-cheat, such as Call of Duty and Valorant.

No check catches everything. Only install mods you trust.

## Good to know

- This is an early version. Finding Steam and Xbox games has been tested on a real PC. Starting games, installing mods into real games, and all the other stores need more testing, so please report problems.
- GameDock never downloads mods itself. Clicking one opens its page in your browser.
- When you open a game's page, its name may be sent to Nexus Mods to look for mods. Nothing else is shared.
- Settings, backups and the list of installed mods are in `%LOCALAPPDATA%\GameDock`. Remove your mods before deleting that folder.

## Build it

Install [Rust](https://rustup.rs), then run:

    cargo build --release

The program is `target\release\gamedock.exe`. Run the tests with `cargo test --release`. Tests that need the internet or your own games are skipped unless you add `-- --ignored`.

GameDock isn't connected to any of the stores or mod sites named here.
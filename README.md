# GameDock

A game launcher for Windows, written in Rust. It puts the games you already have in one place and helps you add mods from trusted sites.

## Download

1. Get `GameDock-Setup.exe` from the [latest release](https://github.com/xxgamerbubbaxx/GameDock/releases/latest) and run it. It needs 64-bit Windows 10 or 11.
2. Press Install. It adds a desktop shortcut and doesn't need an administrator.

To remove it, use Settings > Apps in Windows. If you'd rather not install anything, get `GameDock-windows.zip` instead, unzip it and run `GameDock.exe`.

Windows may warn about an unknown publisher because the app isn't signed.

After that, GameDock updates itself. When a new version is out, an **Update** button appears on the left side of the app. Version 0.1.0 doesn't have this button, so replace it by hand once.

## What it does

- **Finds your games** from Steam, Xbox / Game Pass, Epic Games, GOG, Ubisoft, EA, Battle.net, Rockstar, Riot, Minecraft and Roblox. You can add anything else by hand, and it gets the same treatment: GameDock works out which game it is and finds its artwork, mods, news and graphics presets. It also counts your play time while GameDock is open.
- **Searches mods** on Nexus Mods and Modrinth inside the launcher, and opens Steam Workshop, the official Farming Simulator ModHub, CurseForge, GTA5-Mods.com, Thunderstore, GameBanana, mod.io and Mod DB in the app.
- **Has friends.** Swap a friend code to see who's online and what they're playing, whichever store the game is from. No email or password needed.
- **Shows news for every game:** official updates and patch notes, plus leaks and rumors from gaming news sites, clearly marked as unconfirmed.
- **Sets graphics for best FPS or best looks** in Cyberpunk 2077, Farming Simulator, the Truck Simulator games and many Unreal Engine games, and puts your own settings back when you want.
- **Tells you the best settings for your PC.** Pick a resolution and quality, and it estimates your FPS from published tests, for Cyberpunk 2077, Farming Simulator 25, GTA V Enhanced, Call of Duty and The Crew Motorfest. Other games get tips without a number.
- **Has plugins and themes.** Switch on play time stats, a weekly goal, a break reminder and more, or [make your own](plugins/README.md).
- **Has mods that need no login**, from the Steam Workshop, the official ModHub, Mod DB, Thunderstore, GameBanana and makers' own pages.
- **Backs up your saves** before it installs a mod, and puts them back with one click.
- **Switches mods off and on**, and tells you when one from Modrinth, Nexus Mods or Thunderstore has a newer version.
- **Goes with you to other PCs.** An optional account keeps your friends, favorites and theme the same everywhere, without an email or password.
- **Works with an Xbox controller.**
- **Shows your year in games**, counted on your own PC.
- **Lists free games** that Epic and Steam are giving away, and popular free-to-play games.
- **Blocks most ads** on the sites that open inside it, except on Nexus Mods. You can switch that off in Settings.
- **Picks a game for you** when you can't decide.
- **Installs mods with one click.** Minecraft mods from Modrinth are downloaded and installed with everything they need. Other sites open inside GameDock: press the site's own download button and GameDock does the rest.
- **Installs mods you already downloaded** (.zip, .7z, .rar, .scs, .jar) and removes them again, putting back any file they replaced.

## How it keeps mods safe

- You can open any website and install mods from it. When GameDock doesn't know the site, it says so and shows you what the mod changes before anything is installed.
- Microsoft SmartScreen, part of Windows, checks the pages you open and warns about known dangerous ones.
- Every file is scanned with Windows Defender before installing.
- It asks first when a mod contains programs, couldn't be scanned, or came from an unknown place. Otherwise it installs straight away, and Remove puts everything back.
- Mods are switched off for online games with anti-cheat, such as Call of Duty and Valorant.

No check catches everything. Only install mods you trust.

## Good to know

- This is an early version. Finding Steam and Xbox games has been tested on a real PC. Starting games, installing mods into real games, the graphics presets, and all the other stores need more testing, so please report problems.
- Nexus Mods needs a free account and asks you to sign in on its own page inside GameDock. GameDock never sees your password. You can sign out again under Settings.
- The sites inside GameDock use Microsoft Edge WebView2, which comes with Windows 11.
- When you open a game's page, its name may be sent to Nexus Mods to look for mods. Nothing else is shared unless you turn on friends.
- Friends is off until you turn it on. Then the friends server keeps your chosen name, your code, your friends list and the game you're playing now. Only friends you accept see when you're online and what you play. Your name also shows to people you send a request to and to anyone who enters your code. To limit abuse, a scrambled form of your internet address is kept for about a day when you join. "Turn off friends" deletes your name, code and friends list. The server's code is in the `server` folder. It runs on Cloudflare, with its request log turned off.
- When you add a game by hand, its name is looked up in Steam's public search to find the right artwork.
- Opening a game's page also looks up that game's name on Thunderstore and GameBanana, to see whether they have mods for it.
- Opening a game's news asks Steam for that game's updates. Leaks come from the public feeds of seven news sites, which aren't told which games you have.
- It asks GitHub for a newer version each time it starts, and only installs one when you press the button. The download is checked against GitHub's fingerprint first.
- FPS estimates are based on tests by GameGPU and Tom's Hardware's graphics card ranking. Real FPS depends on much more, so treat them as a guide.
- Plugins can see your library and play time, but can't reach files, the internet or other programs.
- The Christmas theme comes on by itself in December and leaves after December 26. You can switch it off under Plugins.
- Settings, backups and the list of installed mods are in `%LOCALAPPDATA%\GameDock`. Remove your mods before deleting that folder.

## Publish an update

Raise `version` near the top of `Cargo.toml` (for example 0.2.0 to 0.2.1) and upload it to `main` along with your changes, or after them. GitHub then tests, builds and publishes the new version, and the upload's message becomes the "What's new" text in the app. If a test fails, nothing is published.

People who already have GameDock are offered the new version straight away. It becomes the main download on GitHub about a day later, by itself. To hold a version back, delete its release before then.

## Build it

Install [Rust](https://rustup.rs), then run:

    cargo build --release

The program is `target\release\gamedock.exe`. Run the tests with `cargo test --release`. Tests that need the internet or your own games are skipped unless you add `-- --ignored`.

GameDock isn't connected to any of the stores or mod sites named here.
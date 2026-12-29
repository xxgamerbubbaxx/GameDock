# OneLobby

OneLobby used to be called GameDock. Some files, folders and addresses still have the old name, so that older copies keep updating.

A game launcher for Windows, written in Rust. It puts the games you already have in one place, helps you add mods, and gets your friends together before you play.

![A lobby with two friends ready to play](docs/lobby.jpg)

| TV mode | Fan clients |
|---|---|
| ![Big covers on the whole screen](docs/tv-mode.jpg) | ![A page of fan clients for older shooters](docs/fan-clients.jpg) |

## Download

1. Get `OneLobby-Setup.exe` (`GameDock-Setup.exe` before version 0.12.0) from the [latest release](https://github.com/xxgamerbubbaxx/GameDock/releases/latest) and run it. It needs 64-bit Windows 10 or 11.
2. Press Install. It adds a desktop shortcut and doesn't need an administrator.

To remove it, use Settings > Apps in Windows. If you'd rather not install anything, get `GameDock-windows.zip` instead, unzip it and run `GameDock.exe`.

Windows may warn about an unknown publisher because the app isn't signed.

After that, OneLobby updates itself. When a new version is out, an **Update** button appears on the left side of the app. Version 0.1.0 doesn't have this button, so replace it by hand once.

## What it does

- **Finds your games** from Steam, Xbox / Game Pass, Epic Games, GOG, Ubisoft, EA, Battle.net, Rockstar, Riot, Minecraft and Roblox. You can add anything else by hand, and it gets the same treatment: OneLobby works out which game it is and finds its artwork, mods, news and graphics presets. It also counts your play time while OneLobby is open.
- **Searches mods** on Nexus Mods and Modrinth inside the launcher, and opens Steam Workshop, the official Farming Simulator ModHub, CurseForge, GTA5-Mods.com, Thunderstore, GameBanana, mod.io and Mod DB in the app.
- **Has friends.** Swap a friend code to see who's online and what they're playing, whichever store the game is from. No email or password needed.
- **Has lobbies.** Pick a game, invite friends, chat, and see when everyone is ready. Up to 8 people.
- **Pops up alerts** by the clock when a friend comes online, starts a game or invites you. You choose which.
- **Has a TV mode** with big covers for the couch, made for an Xbox controller.
- **Shows your Steam achievements** and the ones you're close to, from the files Steam keeps on your PC.
- **Can start with Windows** and keep running by the clock, if you switch that on.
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
- **Lets you make your own games.** Draw jump-and-run or explore levels, play them right there, and send them to friends as a code.
- **Has a store of its own**, with games you get in one click. Games that cost money are sold on their own site, so OneLobby never sees a payment.
- **Keeps your collections and screenshots.** Group games however you like, and see the screenshots from all your games in one place.
- **Helps you free up space.** See your biggest games and the ones you haven't played in a long time.
- **Picks a game for you** when you can't decide.
- **Installs mods with one click.** Minecraft mods from Modrinth are downloaded and installed with everything they need. Other sites open inside OneLobby: press the site's own download button and OneLobby does the rest.
- **Installs mods you already downloaded** (.zip, .7z, .rar, .scs, .jar) and removes them again, putting back any file they replaced.

## How it keeps mods safe

- You can open any website and install mods from it. When OneLobby doesn't know the site, it says so and shows you what the mod changes before anything is installed.
- Microsoft SmartScreen, part of Windows, checks the pages you open and warns about known dangerous ones.
- Every file is scanned with Windows Defender before installing.
- It asks first when a mod contains programs, couldn't be scanned, or came from an unknown place. Otherwise it installs straight away, and Remove puts everything back.
- Mods are switched off for online games with anti-cheat, such as Call of Duty and Valorant.

No check catches everything. Only install mods you trust.

## Good to know

- This is an early version. Finding Steam and Xbox games has been tested on a real PC. Starting games, installing mods into real games, the graphics presets, and all the other stores need more testing, so please report problems.
- Nexus Mods needs a free account and asks you to sign in on its own page inside OneLobby. OneLobby never sees your password. You can sign out again under Settings.
- The sites inside OneLobby use Microsoft Edge WebView2, which comes with Windows 11.
- When you open a game's page, its name may be sent to Nexus Mods to look for mods. Nothing else is shared unless you turn on friends.
- When you start using Friends, others can find you by your OneLobby name, and OneLobby tells you so first. They see your name and nothing else. Switch it off in Settings under Privacy, and you can only be added with your code.
- Friends is off until you turn it on. Then the friends server keeps your chosen name, your code, your friends list and the game you're playing now. Only friends you accept see when you're online and what you play. If a game you host gives OneLobby a join code, those friends get it while you play, so they can join you. Your name also shows to people you send a request to, to anyone who enters your code, and to people who search for it unless you switched that off. To limit abuse, a scrambled form of your internet address is kept for about a day when you join. In a lobby, everyone in it sees everyone's OneLobby name and the chat. The chat and the lobby are deleted when the last person leaves, and only the newest 100 lines are kept. "Turn off friends" deletes your name, code, friends list and anything you wrote. The server's code is in the `server` folder. It runs on Cloudflare, with its request log turned off.
- When you add a game by hand, its name is looked up in Steam's public search to find the right artwork.
- Opening a game's page also looks up that game's name on Thunderstore and GameBanana, to see whether they have mods for it.
- Opening a game's news asks Steam for that game's updates. Leaks come from the public feeds of seven news sites, which aren't told which games you have.
- It asks GitHub for a newer version each time it starts, and only installs one when you press the button. The download is checked against GitHub's fingerprint first.
- FPS estimates are based on tests by GameGPU and Tom's Hardware's graphics card ranking. Real FPS depends on much more, so treat them as a guide.
- Plugins can see your library and play time, but can't reach files, the internet or other programs.
- The Christmas theme comes on by itself in December and leaves after December 26. You can switch it off under Plugins.
- Settings, backups and the list of installed mods are in `%LOCALAPPDATA%\GameDock`. Remove your mods before deleting that folder.

## For game makers

A game that isn't in any store can put itself in OneLobby's library and let friends join each other from the Friends tab. It writes text values under `HKEY_CURRENT_USER\Software\GameDock\Games\<YourGame>` (letters, digits, `-` and `_`). It can do that whether or not OneLobby is installed.

| Value | What it is |
|---|---|
| `Name` | The game's name, as friends see it. Needed. |
| `Exe` | Full path of the program to start. Needed. |
| `Pictures` | A folder with any of `cover.jpg`, `header.jpg`, `hero.jpg` (or `.png`) and `logo.png`. The same shapes Steam uses: 600x900, 920x430, 3840x1240, and a logo with a clear background. |
| `Join` | What to add when starting the game to join a friend, with `{code}` where the code goes. For example `-join={code}`. |
| `Code` | The code of the game being hosted right now: 4 to 16 letters and digits. Empty when not hosting. |
| `Pid` | The process number of the running game that wrote `Code`. |

The game shows under Standalone with the id `own:<yourgame>`, so favorites follow it to other PCs. While someone hosts, OneLobby sends `Code` to their accepted friends along with the game's name. A friend who has the same game sees a Join button, which starts their own copy with their own `Join` words and that code. Nothing else from the host reaches the command line, and a code from a game that has closed is ignored.

## Publish an update

Raise `version` near the top of `Cargo.toml` (for example 0.2.0 to 0.2.1) and upload it to `main` along with your changes, or after them. GitHub then tests, builds and publishes the new version, and the upload's message becomes the "What's new" text in the app. If a test fails, nothing is published.

People who already have OneLobby are offered the new version straight away. It becomes the main download on GitHub about a day later, by itself. To hold a version back, delete its release before then.

## Work on it together

Upload changes to the `dev` branch. GitHub tests and builds them, and everyone with OneLobby Dev is offered the new build within a few minutes. Nobody else is. When the build is good, press **Release this build** in OneLobby Dev to send it to everyone. That needs a version number in `Cargo.toml` that isn't out yet, with its own notes in `CHANGELOG.md`.

If the button says GitHub has newer changes, bring `main` into `dev` first.

## Build it

Install [Rust](https://rustup.rs), then run:

    cargo build --release

The program is `target\release\gamedock.exe`. Run the tests with `cargo test --release`. Tests that need the internet or your own games are skipped unless you add `-- --ignored`.

OneLobby isn't connected to any of the stores or mod sites named here.
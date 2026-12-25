# GameDock for Android

The phone version of [GameDock](https://github.com/xxgamerbubbaxx/GameDock). It needs Android 8 or later. Get `GameDock.apk` from the [releases](https://github.com/xxgamerbubbaxx/GameDock/releases), where the PC version is too.

This is the `android` branch. The PC version lives on `main`. They're kept apart because the PC version's release button replaces everything on `main` with its own files.

- `assets` holds the screens (HTML, CSS and JavaScript). `src` holds the Android side in Java.
- `./build.sh` builds `out/GameDock.apk` on Ubuntu. The packages it needs are listed at the top of that file.
- Friends uses the same server as the PC version. Its code is in the `server` folder on `main`.

## Publish an update

1. Raise `versionCode` in `AndroidManifest.xml`, and set `versionName` to the release it goes on (0.8.3 is code 80300). A fix for Android alone can stay on the same release with a higher code, such as 80201.
2. Build it with `gamedock-key.jks` in the folder above this one. Android only installs updates signed with the same key, so keep it safe and never upload it.
3. Add `GameDock.apk` to that release. The app offers it when its fingerprint differs from the one installed. PCs ignore the file.

It asks GitHub for a newer version when it opens, at most every six hours, and installs one only after you press Update and Android asks you too.

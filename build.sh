#!/bin/bash
# Builds GameDock.apk. Needs Ubuntu packages: aapt apksigner zipalign dalvik-exchange android-sdk-platform-23 openjdk-8-jdk-headless
# Signs with ../gamedock-key.jks (made on the first run). Keep that file: updates need the same one.
set -e
cd "$(dirname "$0")"
LIB=/usr/lib/android-sdk/platforms/android-23/android.jar
J8=/usr/lib/jvm/java-8-openjdk-amd64/bin
KEY=${KEY:-../gamedock-key.jks}
rm -rf out; mkdir -p out/gen out/classes out/stubs
aapt package -f -m -J out/gen -M AndroidManifest.xml -S res -I $LIB
$J8/javac -nowarn -source 8 -target 8 -bootclasspath $LIB -d out/stubs $(find stubs -name '*.java')
$J8/javac -Xlint:all,-options,-deprecation -source 8 -target 8 -bootclasspath $LIB -classpath out/stubs -d out/classes $(find src out/gen -name '*.java')
dalvik-exchange --dex --min-sdk-version=26 --output=out/classes.dex out/classes
aapt package -f -M AndroidManifest.xml -S res -A assets -I $LIB -0 arsc -F out/raw.apk
(cd out && aapt add raw.apk classes.dex >/dev/null)
zipalign -f 4 out/raw.apk out/GameDock.apk
[ -f "$KEY" ] || keytool -genkeypair -keystore "$KEY" -storepass gamedock -keypass gamedock -alias gamedock -keyalg RSA -keysize 3072 -validity 12000 -dname "CN=GameDock"
apksigner sign --ks "$KEY" --ks-pass pass:gamedock --min-sdk-version 26 out/GameDock.apk
apksigner verify --min-sdk-version 26 --print-certs out/GameDock.apk | head -2
ls -l out/GameDock.apk

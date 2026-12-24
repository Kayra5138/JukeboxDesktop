#!/usr/bin/env bash
# The phone's own feed reader run over data/podcasts/feeds, its answers written to
# data/podcasts/phone.json (src/podcasts/feed.rs is held to them). Compiles the phone's
# PodcastFeed.kt as it is with the Kotlin compiler Gradle keeps, in a folder of its own.
#   scripts/podcasts/outputs.sh [../jukebox]
set -euo pipefail
cd "$(dirname "$0")/../.."
PHONE="${1:-../jukebox}"
FEED="$PHONE/modules/jukebox-audio/android/src/main/java/expo/modules/jukeboxaudio/podcasts"
CACHE="$HOME/.gradle/caches/modules-2/files-2.1"
jar() { find "$CACHE/$1/$2" -name "$2-$3.jar" | head -1; }
COMPILER="$(jar org.jetbrains.kotlin kotlin-compiler-embeddable 2.1.20):$(jar org.jetbrains.kotlin kotlin-stdlib 2.1.20):$(jar org.jetbrains.kotlin kotlin-script-runtime 2.1.20):$(jar org.jetbrains.kotlin kotlin-reflect 2.1.20):$(jar org.jetbrains.kotlin kotlin-daemon-embeddable 2.1.20):$(jar org.jetbrains.intellij.deps trove4j 1.0.20200330):$(jar org.jetbrains.kotlinx kotlinx-coroutines-core-jvm 1.8.0):$(jar org.jetbrains annotations 13.0)"
STDLIB="$(jar org.jetbrains.kotlin kotlin-stdlib 2.1.20)"
OUT="$(mktemp -d)"
trap 'rm -rf "${OUT:?}"' EXIT
java -cp "$COMPILER" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -cp "$STDLIB" -d "$OUT" \
  "$FEED/PodcastFeed.kt" "$FEED/Secure.kt" scripts/podcasts/FeedOutputs.kt 2>&1 | grep -v '^warning' || true
java -Duser.timezone=Europe/Istanbul -cp "$OUT:$STDLIB" FeedOutputsKt data/podcasts/feeds > data/podcasts/phone.json
echo "data/podcasts/phone.json"

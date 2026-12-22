#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
    android|psp) project=$1; shift ;;
    *) echo "Usage: $0 android|psp [Gradle arguments...]" >&2; exit 1 ;;
esac

# The PICO CLI may need a newer Studio runtime. Scope Gradle's JDK to this process.
if [[ -n "${RREAD_GRADLE_JAVA_HOME:-}" ]]; then
    export JAVA_HOME="$RREAD_GRADLE_JAVA_HOME"
elif [[ "$(uname -s)" == Darwin ]]; then
    major=0
    if [[ -r "${JAVA_HOME:-}/release" ]]; then
        major=$(sed -nE 's/^JAVA_VERSION="([0-9]+).*/\1/p' "$JAVA_HOME/release")
    fi
    if (( major < 17 || major > 23 )); then
        for jdk in /opt/homebrew/opt/openjdk@17 /usr/local/opt/openjdk@17; do
            if [[ -x "$jdk/libexec/openjdk.jdk/Contents/Home/bin/java" ]]; then
                export JAVA_HOME="$jdk/libexec/openjdk.jdk/Contents/Home"
                break
            fi
        done
    fi
fi
exec ./apps/psp/gradlew -p "apps/$project" "$@"

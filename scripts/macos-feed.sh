#!/usr/bin/env bash
# Input is a dedicated release directory with signed .zip archives, oldest to newest.
# Nothing is uploaded. Use a separate directory for each architecture and stable feed.
set -euo pipefail
if [[ $# -ne 2 || ! -d "$1" ]]; then
    echo "Usage: $0 ARCHIVE_DIRECTORY HTTPS_DOWNLOAD_PREFIX" >&2
    exit 2
fi
store=$(cd "$1" && pwd)
prefix=$2
cd "$(dirname "$0")/.."
python3 - "$store" "$prefix" <<'PY'
from pathlib import Path
from urllib.parse import urlsplit
import sys
folder = Path(sys.argv[1])
url = urlsplit(sys.argv[2])
if (url.scheme != 'https' or not url.hostname or url.username is not None or url.password is not None
        or url.query or url.fragment or not url.path.endswith('/')):
    sys.exit('Use an HTTPS release directory ending in /')
if not list(folder.glob('rRead-*.zip')):
    sys.exit('No rRead-*.zip archives')
PY
bin=$(./scripts/sparkle.sh)/bin
sign=(--account io.github.ayasukaran.rread)
if [[ -n "${RREAD_MAC_PRIVATE_KEY_FILE:-}" ]]; then
    # Do not pass private key bytes as arguments, print them, or store them under the release directory.
    python3 - "$RREAD_MAC_PRIVATE_KEY_FILE" "$store" <<'PY'
from pathlib import Path
import sys
key = Path(sys.argv[1]).resolve(strict=True)
if not key.is_file() or key.stat().st_mode & 0o077 or Path(sys.argv[2]) in key.parents or Path.cwd() in key.parents:
    sys.exit('Use a private key file outside the project and release directory with mode 0600')
PY
    sign=(--ed-key-file "$RREAD_MAC_PRIVATE_KEY_FILE")
fi
"$bin/generate_appcast" "${sign[@]}" --maximum-deltas 3 --download-url-prefix "$prefix" \
    -o "$store/appcast.xml" "$store"
"$bin/sign_update" "${sign[@]}" --verify "$store/appcast.xml"

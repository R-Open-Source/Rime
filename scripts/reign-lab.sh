#!/usr/bin/env bash
# Isolated RustFS bucket. Each test invocation also creates its own local PostgreSQL cluster.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
scratch=$(mktemp -d)
container=""
cleanup() {
    # A stopped container engine must not leave the temporary credentials behind.
    rm -rf "$scratch"
    if [[ -n "$container" ]]; then docker rm -f "$container" >/dev/null; fi
}
trap cleanup EXIT
export RUSTFS_ACCESS_KEY RUSTFS_SECRET_KEY
RUSTFS_ACCESS_KEY=$(openssl rand -hex 12)
RUSTFS_SECRET_KEY=$(openssl rand -hex 24)
image=rustfs/rustfs@sha256:2b7ab5b97481d4670de29826b09999ec809ad94e1825cec39642023477742620
container=$(docker run -d --rm -e RUSTFS_ACCESS_KEY -e RUSTFS_SECRET_KEY \
    -e RUSTFS_CONSOLE_ENABLE=false -e RUSTFS_VOLUMES=/data \
    --tmpfs /data:mode=1777,size=1g --tmpfs /logs:mode=1777,size=32m \
    -p 127.0.0.1::9000 "$image")
endpoint=$(docker port "$container" 9000/tcp)
[[ "$endpoint" == 127.0.0.1:* ]]
export REIGN_TEST_S3_ENDPOINT="http://$endpoint" REIGN_TEST_S3_BUCKET=rime-test
export REIGN_TEST_S3_ALLOW_HTTP=1 REIGN_TEST_S3_REGION=us-east-1
export REIGN_TEST_S3_ACCESS_KEY="$RUSTFS_ACCESS_KEY" REIGN_TEST_S3_SECRET_KEY="$RUSTFS_SECRET_KEY"
printf 'user="%s:%s"\naws-sigv4="aws:amz:us-east-1:s3"\n' "$RUSTFS_ACCESS_KEY" "$RUSTFS_SECRET_KEY" >"$scratch/access"
unset RUSTFS_ACCESS_KEY RUSTFS_SECRET_KEY
check() {
    curl -q --noproxy '*' -fsS --retry 8 --retry-all-errors --retry-delay 1 \
        --connect-timeout 3 --max-time 8 --config "$scratch/access" "$@"
}
# Wait for the health endpoint before issuing a signed bucket request.
curl -q --noproxy '*' -fsS --retry 30 --retry-all-errors --retry-delay 1 \
    --connect-timeout 3 --max-time 8 "$REIGN_TEST_S3_ENDPOINT/health/ready" -o /dev/null
check -X PUT "$REIGN_TEST_S3_ENDPOINT/$REIGN_TEST_S3_BUCKET" -o /dev/null
# Check the bucket as well as the listener, some hosts bind early.
check -I "$REIGN_TEST_S3_ENDPOINT/$REIGN_TEST_S3_BUCKET" -o /dev/null
rm "$scratch/access"
"${PYTHON:-python3}" -B "${1:-scripts/test-reign.py}"

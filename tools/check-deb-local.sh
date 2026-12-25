#!/usr/bin/env bash
# The release workflow's test, package build and install checks, run in local containers.
# Builds from the committed tree (git archive), so uncommitted changes are not tested.
# The tests run as your own user id, not as root: some need a file that cannot be read.
# Usage: tools/check-deb-local.sh [scratch-dir]. DOCKER_CPUS limits each container.
set -euo pipefail
cd "$(dirname "$0")/.."

scratch=$(realpath "${1:-$(mktemp -d)}")
src="$scratch/src"
rm -rf "$src"
mkdir -p "$src"
git archive HEAD | tar -x -C "$src"
cpus=()
[ -z "${DOCKER_CPUS:-}" ] || cpus=(--cpus "$DOCKER_CPUS")

docker run --rm "${cpus[@]}" -e "HOST_IDS=$(id -u):$(id -g)" -v "$src":/work/src -w /work/src ubuntu:24.04 bash -euo pipefail -c '
trap "chown -R $HOST_IDS /work/src" EXIT
tools/build-deb.sh deps
apt-get install -y --no-install-recommends curl lintian python3 >/dev/null
export RUSTUP_HOME=/tmp/user/rustup CARGO_HOME=/tmp/user/cargo
export PATH=$CARGO_HOME/bin:$PATH
mkdir -p /tmp/user
chown -R "$HOST_IDS" /tmp/user /work/src
as_user() { setpriv --reuid="${HOST_IDS%:*}" --regid="${HOST_IDS#*:}" --clear-groups env HOME=/tmp/user "$@"; }
as_user sh -c "curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable"
as_user cargo test --locked --release --workspace
as_user scripts/gen-third-party.py --check
tools/build-deb.sh
lintian --fail-on error,warning --display-info dist/*.deb
'

for image in ubuntu:24.04 debian:13; do
    echo "=== $image"
    tools/check-deb.sh "$src"/dist/cosmic-ext-jotmark_*.deb "$image"
done
echo "deb: $(ls "$src"/dist/*.deb)"

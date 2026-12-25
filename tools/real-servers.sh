#!/bin/bash
# Runs the sync engine's two-device scenarios against real WebDAV servers, all on 127.0.0.1 with
# made-up notes (crates/notes-sync/tests/real_server.rs).
#
#   tools/real-servers.sh rclone    rclone serve webdav, from this computer
#   tools/real-servers.sh apache    Apache mod_dav in an ubuntu:24.04 container (needs docker)
#   tools/real-servers.sh env       your own server: NOTES_SYNC_URL, NOTES_SYNC_USER and
#                                   NOTES_SYNC_PASSWORD (for Nextcloud an app password and
#                                   https://HOST/remote.php/dav/files/USER/FOLDER)
#
#                                   An https address needs
#                                   NOTES_SYNC_SKIP="cut,lost replies,random runs,full disk";
#                                   NOTES_SYNC_SMALL_URL (a folder with 1 MB of room, same
#                                   account) runs the full disk.
# NOTES_SYNC_ONLY=NAME runs one scenario. SCRATCH sets where server files go. Servers started here
# are stopped on exit.
set -euo pipefail

cd "$(dirname "$0")/.."
kind=${1:-}
scratch=${SCRATCH:-$PWD/target/real-servers}
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY all_proxy

run() {
    cargo test --release -p notes-sync --test real_server -- --ignored --nocapture
}

# Passwords of the local servers below: made up, and only ever for 127.0.0.1.
user=kit
password=made-up-app-password

pids=()
containers=()
cleanup() {
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    for c in "${containers[@]}"; do
        docker exec "$c" sh -c 'cat /var/log/apache2/*.log' >"$scratch/apache/requests.log" 2>/dev/null || true
        docker rm -f "$c" >/dev/null || true
    done
}
trap cleanup EXIT

free_port() {
    python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'
}

wait_for() {
    for _ in $(seq 1 "$2"); do
        curl -s -o /dev/null -u "$user:$password" "$1" && return
        if [ -n "${3:-}" ] && [ "$(docker inspect -f '{{.State.Running}}' "$3" 2>/dev/null)" != true ]; then
            docker logs "$3" >&2
            break
        fi
        sleep 1
    done
    echo "no server at $1" >&2
    return 1
}

case $kind in
env)
    : "${NOTES_SYNC_URL:?}" "${NOTES_SYNC_USER:?}" "${NOTES_SYNC_PASSWORD:?}"
    run
    ;;
rclone)
    dir=$scratch/rclone
    rm -rf "$dir"
    mkdir -p "$dir/served" "$dir/small"
    : >"$dir/rclone.conf"
    port=$(free_port)
    small=$(free_port)
    rclone --config "$dir/rclone.conf" serve webdav "$dir/served" --addr "127.0.0.1:$port" \
        --user "$user" --pass "$password" >"$dir/server.log" 2>&1 &
    pids+=($!)
    # The full-disk server sits on a 1 MB tmpfs in its own mount namespace.
    unshare --user --map-root-user --mount sh -c '
        mount -t tmpfs -o size=1m none "$1" &&
        exec rclone --config "$2" serve webdav "$1" --addr "$3" --user "$4" --pass "$5"' \
        sh "$dir/small" "$dir/rclone.conf" "127.0.0.1:$small" "$user" "$password" \
        >"$dir/small.log" 2>&1 &
    pids+=($!)
    wait_for "http://127.0.0.1:$port/" 30
    wait_for "http://127.0.0.1:$small/" 30
    rclone version | sed -n 1p
    NOTES_SYNC_URL=http://127.0.0.1:$port/ NOTES_SYNC_SMALL_URL=http://127.0.0.1:$small/ \
        NOTES_SYNC_USER=$user NOTES_SYNC_PASSWORD=$password NOTES_SYNC_SERVER_DIR=$dir/served run
    ;;
apache)
    dir=$scratch/apache
    rm -rf "$dir"
    mkdir -p "$dir/served"
    port=$(free_port)
    cat >"$dir/dav.conf" <<CONF
ServerName 127.0.0.1
DavLockDB /var/lock/apache2/DavLock
Alias /dav /srv/dav
Alias /small /srv/small
<DirectoryMatch "^/srv/(dav|small)">
    Dav On
    AuthType Basic
    AuthName dav
    AuthUserFile /etc/apache2/dav.passwd
    Require valid-user
    Options Indexes
</DirectoryMatch>
CONF
    name=notes-sync-apache-$$
    containers+=("$name")
    docker run -d --name "$name" -p "127.0.0.1:$port:80" \
        -v "$dir/served:/srv/dav" -v "$dir/dav.conf:/etc/dav.conf:ro" \
        --tmpfs "/srv/small:size=1m,mode=1777" \
        -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
        -e DAV_USER="$user" -e DAV_PASSWORD="$password" \
        ubuntu:24.04 bash -c '
            set -e
            apt-get update -qq
            DEBIAN_FRONTEND=noninteractive apt-get install -y -qq apache2 apache2-utils >/dev/null
            a2enmod -q dav dav_fs
            cp /etc/dav.conf /etc/apache2/conf-enabled/dav.conf
            htpasswd -bc /etc/apache2/dav.passwd "$DAV_USER" "$DAV_PASSWORD"
            # Files in the served folder belong to the user who started the test.
            getent group "$HOST_GID" >/dev/null || groupadd -g "$HOST_GID" dav
            getent passwd "$HOST_UID" >/dev/null || useradd -u "$HOST_UID" -g "$HOST_GID" dav
            export APACHE_RUN_USER=$(id -nu "$HOST_UID") APACHE_RUN_GROUP=$(getent group "$HOST_GID" | cut -d: -f1)
            sed -i "/APACHE_RUN_USER\|APACHE_RUN_GROUP/d" /etc/apache2/envvars
            apache2 -v | head -1
            exec apache2ctl -D FOREGROUND' >/dev/null
    wait_for "http://127.0.0.1:$port/dav/" 300 "$name"
    docker logs "$name" 2>/dev/null | grep 'Server version'
    NOTES_SYNC_URL=http://127.0.0.1:$port/dav/ NOTES_SYNC_SMALL_URL=http://127.0.0.1:$port/small/ \
        NOTES_SYNC_USER=$user NOTES_SYNC_PASSWORD=$password NOTES_SYNC_SERVER_DIR=$dir/served run
    ;;
*)
    sed -n '2,18s/^# \{0,1\}//p' "$0"
    exit 2
    ;;
esac

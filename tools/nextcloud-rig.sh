#!/bin/bash
# A throwaway Nextcloud (the official image, built-in SQLite) on 127.0.0.1 for testing sync.
#
#   tools/nextcloud-rig.sh start    run it, make a test account and an app password
#   tools/nextcloud-rig.sh stop     remove the container and its volume
#   tools/nextcloud-rig.sh occ ...  Nextcloud's admin command inside it
#
# The account, passwords and address are made new at each start and written, mode 0600, to
# $NEXTCLOUD_RIG/rig.env (default target/nextcloud-rig). Source that file for
# tools/real-servers.sh env. NEXTCLOUD_IMAGE picks the image. The image itself is left in place.
set -euo pipefail

cd "$(dirname "$0")/.."
dir=${NEXTCLOUD_RIG:-$PWD/target/nextcloud-rig}
image=${NEXTCLOUD_IMAGE:-nextcloud:latest}
env_file=$dir/rig.env
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY all_proxy

name() { sed -n 's/^RIG_CONTAINER=//p' "$env_file"; }
occ() { docker exec -u www-data "$(name)" php occ "$@"; }
random() { python3 -c 'import secrets; print(secrets.token_urlsafe(18))'; }

case ${1:-} in
start)
    [ ! -e "$env_file" ] || { echo "already started: $env_file" >&2; exit 1; }
    mkdir -p "$dir"
    umask 077
    port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
    container=jotmark-nextcloud-$$
    user=kit
    password=$(random)
    cat >"$dir/container.env" <<CONF
SQLITE_DATABASE=nextcloud
NEXTCLOUD_ADMIN_USER=admin
NEXTCLOUD_ADMIN_PASSWORD=$(random)
NEXTCLOUD_TRUSTED_DOMAINS=127.0.0.1 localhost
CONF
    printf 'RIG_CONTAINER=%s\n' "$container" >"$env_file"
    docker run -d --name "$container" -p "127.0.0.1:$port:80" --env-file "$dir/container.env" \
        "$image" >/dev/null
    for _ in $(seq 180); do
        curl -s "http://127.0.0.1:$port/status.php" | grep -q '"installed":true' && break
        sleep 1
    done
    curl -s "http://127.0.0.1:$port/status.php" | grep -q '"installed":true' ||
        { docker logs "$container" >&2; exit 1; }
    OC_PASS=$password docker exec -u www-data -e OC_PASS "$container" \
        php occ user:add --password-from-env "$user" >/dev/null
    token=$(NC_PASS=$password OC_PASS=$password docker exec -u www-data -e NC_PASS -e OC_PASS "$container" \
        php occ user:auth-tokens:add --password-from-env "$user" | tail -1)
    cat >>"$env_file" <<CONF
RIG_PORT=$port
RIG_PASSWORD=$password
NOTES_SYNC_USER=$user
NOTES_SYNC_PASSWORD=$token
NOTES_SYNC_URL=http://127.0.0.1:$port/remote.php/dav/files/$user/
CONF
    occ status
    echo "http://127.0.0.1:$port  account in $env_file"
    ;;
stop)
    [ -e "$env_file" ] || exit 0
    docker rm -f -v "$(name)" >/dev/null || true
    rm -f "$env_file" "$dir/container.env"
    ;;
occ)
    shift
    occ "$@"
    ;;
*)
    sed -n '2,11s/^# \{0,1\}//p' "$0"
    exit 2
    ;;
esac

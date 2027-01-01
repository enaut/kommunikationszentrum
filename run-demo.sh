#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT="kommunikation-demo"
SPACETIME_IMAGE="${SPACETIME_IMAGE:-clockworklabs/spacetime:latest}"
SPACETIME_SERVER="http://127.0.0.1:3000"
DEMO_NETWORK="${DEMO_NETWORK-solawis-kommunikation-demo}"
COMMUNICATION_NETWORK_ALIAS="${COMMUNICATION_NETWORK_ALIAS-kommunikationszentrum}"
SOLAWIS_NETWORK_ALIAS="${SOLAWIS_NETWORK_ALIAS-solawispielplatz}"

select_engine() {
    if [[ -n "${CONTAINER_ENGINE:-}" ]]; then
        if ! command -v "$CONTAINER_ENGINE" >/dev/null 2>&1; then
            printf 'Requested container engine not found: %s\n' "$CONTAINER_ENGINE" >&2
            exit 1
        fi
        printf '%s' "$CONTAINER_ENGINE"
        return
    fi

    local distro_id=""
    if [[ -r /etc/os-release ]]; then
        # shellcheck disable=SC1091
        . /etc/os-release
        distro_id="${ID:-}"
    fi

    if [[ "$distro_id" == "fedora" ]] && command -v podman >/dev/null 2>&1; then
        printf 'podman'
    elif [[ "$distro_id" == "ubuntu" ]] && command -v docker >/dev/null 2>&1; then
        printf 'docker'
    elif command -v podman >/dev/null 2>&1; then
        printf 'podman'
    elif command -v docker >/dev/null 2>&1; then
        printf 'docker'
    else
        printf 'Docker or Podman is required. Set CONTAINER_ENGINE to select it explicitly.\n' >&2
        exit 1
    fi
}

safe_name() {
    printf '%s' "$1" \
        | tr '[:upper:]' '[:lower:]' \
        | sed -E 's/[^a-z0-9_.-]+/-/g; s/^-+//; s/-+$//'
}

ENGINE="$(select_engine)"
if ! git -C "$ROOT_DIR" rev-parse --show-toplevel >/dev/null 2>&1; then
    printf 'Run this helper from a Git checkout.\n' >&2
    exit 1
fi

BRANCH="$(git -C "$ROOT_DIR" symbolic-ref --quiet --short HEAD || git -C "$ROOT_DIR" rev-parse --short=12 HEAD)"
COMMAND="${1:-up}"
if [[ $# -gt 0 ]]; then
    shift
fi
if [[ "$COMMAND" == "remove" && $# -gt 1 ]]; then
    printf 'remove accepts at most one instance name.\n' >&2
    exit 2
fi
if [[ "$COMMAND" == "remove" && $# -eq 1 ]]; then
    RAW_INSTANCE="$1"
    shift
else
    RAW_INSTANCE="${DEMO_INSTANCE:-$BRANCH}"
fi
INSTANCE="$(safe_name "$RAW_INSTANCE" | cut -c1-40)"
if [[ -z "$INSTANCE" ]]; then
    printf 'DEMO_INSTANCE must contain at least one letter or number.\n' >&2
    exit 1
fi
INSTANCE_HASH="$(printf '%s' "$RAW_INSTANCE" | sha256sum | cut -c1-6)"
INSTANCE_KEY="${INSTANCE}-${INSTANCE_HASH}"
REPO_HASH="$(printf '%s' "$ROOT_DIR" | sha256sum | cut -c1-8)"
RESOURCE_PREFIX="${PROJECT}-${REPO_HASH}-${INSTANCE_KEY}"
VOLUME_NAME="${RESOURCE_PREFIX}-data"
DB_CONTAINER="${RESOURCE_PREFIX}-spacetime"
APP_CONTAINER="${RESOURCE_PREFIX}-admin"
TOOL_IMAGE="${PROJECT}-tools:${REPO_HASH}-${INSTANCE_KEY}"
APP_IMAGE="${PROJECT}-admin:${REPO_HASH}-${INSTANCE_KEY}"

network_args=()
if [[ -n "$DEMO_NETWORK" ]]; then
    network_args+=(--network "$DEMO_NETWORK")
    if [[ -n "$COMMUNICATION_NETWORK_ALIAS" ]]; then
        network_args+=(--network-alias "$COMMUNICATION_NETWORK_ALIAS")
    fi
fi

build_tool_image() {
    printf 'Building the tool image for instance %s with %s\n' "$INSTANCE" "$ENGINE"
    if [[ "$ENGINE" == "podman" ]]; then
        "$ENGINE" build --layers --target tooling --tag "$TOOL_IMAGE" "$ROOT_DIR"
    else
        "$ENGINE" build --target tooling --tag "$TOOL_IMAGE" "$ROOT_DIR"
    fi
}

build_images() {
    build_tool_image
    printf 'Building the Admin runtime image\n'
    if [[ "$ENGINE" == "podman" ]]; then
        "$ENGINE" build --layers --target demo-app --tag "$APP_IMAGE" "$ROOT_DIR"
    else
        "$ENGINE" build --target demo-app --tag "$APP_IMAGE" "$ROOT_DIR"
    fi
}

ensure_demo_network() {
    [[ -z "$DEMO_NETWORK" ]] && return
    if ! "$ENGINE" network inspect "$DEMO_NETWORK" >/dev/null 2>&1; then
        "$ENGINE" network create "$DEMO_NETWORK" >/dev/null
    fi
}

container_exists() {
    "$ENGINE" container inspect "$1" >/dev/null 2>&1
}

remove_container() {
    local name="$1"
    if container_exists "$name"; then
        "$ENGINE" rm --force "$name" >/dev/null
    fi
}

stop_services() {
    remove_container "$APP_CONTAINER"
    remove_container "$DB_CONTAINER"
}

run_instance_tool() {
    "$ENGINE" run --rm \
        --network "container:${DB_CONTAINER}" \
        --volume "${VOLUME_NAME}:/demo-data" \
        --env APP_PROFILE=demo-container \
        --env SPACETIME_ROOT_DIR=/opt/spacetime \
        --env SPACETIME_CONFIG_PATH=/demo-data/cli.toml \
        --env SPACETIME_SERVER="$SPACETIME_SERVER" \
        --workdir /workspace \
        "$TOOL_IMAGE" "$@"
}

wait_for_database() {
    local attempt
    for attempt in $(seq 1 60); do
        if run_instance_tool spacetime --root-dir=/opt/spacetime --config-path /demo-data/cli.toml server ping "$SPACETIME_SERVER" >/dev/null 2>&1; then
            return
        fi
        sleep 1
    done
    printf 'SpacetimeDB did not become ready; recent server logs follow.\n' >&2
    "$ENGINE" logs "$DB_CONTAINER" >&2 || true
    return 1
}

wait_for_admin() {
    local attempt
    for attempt in $(seq 1 30); do
        if run_instance_tool curl --fail --silent --show-error http://127.0.0.1:8080/ >/dev/null 2>&1; then
            return
        fi
        sleep 1
    done
    printf 'The Admin UI did not become ready; recent logs follow.\n' >&2
    "$ENGINE" logs "$APP_CONTAINER" >&2 || true
    return 1
}

start_services() {
    ensure_demo_network
    stop_services
    build_images
    printf 'Pulling %s\n' "$SPACETIME_IMAGE"
    "$ENGINE" pull "$SPACETIME_IMAGE"

    printf 'Persistent data volume: %s\n' "$VOLUME_NAME"
    "$ENGINE" run --detach \
        --name "$DB_CONTAINER" \
        --label "org.solawis.demo.instance=$INSTANCE_KEY" \
        --publish 127.0.0.1:3000:3000 \
        --publish 127.0.0.1:8080:8080 \
        --volume "${VOLUME_NAME}:/stdb" \
        "${network_args[@]}" \
        "$SPACETIME_IMAGE" \
        start \
        --listen-addr 0.0.0.0:3000 \
        --data-dir /stdb/server \
        --jwt-priv-key-path /stdb/server/id_ecdsa \
        --jwt-pub-key-path /stdb/server/id_ecdsa.pub >/dev/null

    wait_for_database
    printf 'Preparing the persistent local SpacetimeDB identity.\n'
    run_instance_tool python3 scripts/login_local_spacetime.py
    printf 'Publishing the current server module without clearing existing data.\n'
    run_instance_tool python3 scripts/publish_spacetime.py \
        --server "$SPACETIME_SERVER" --yes=skip-login

    "$ENGINE" run --detach \
        --name "$APP_CONTAINER" \
        --label "org.solawis.demo.instance=$INSTANCE_KEY" \
        --network "container:${DB_CONTAINER}" \
        --env "SOLAWIS_NETWORK_ALIAS=$SOLAWIS_NETWORK_ALIAS" \
        "$APP_IMAGE" >/dev/null
    wait_for_admin

    printf '\nKommunikationszentrum demo environment is running.\n'
    printf 'Admin UI:       http://127.0.0.1:8080/\n'
    printf 'SpacetimeDB:    http://127.0.0.1:3000/\n'
    printf 'SolaWi network: %s (alias: %s)\n' "${DEMO_NETWORK:-disabled}" "$SOLAWIS_NETWORK_ALIAS"
    printf 'Database alias: %s\n' "${COMMUNICATION_NETWORK_ALIAS:-disabled}"
    printf 'Stop containers with: ./run-demo.sh down\n'
    printf 'Data remains in volume %s until reset/remove.\n' "$VOLUME_NAME"
}

remove_volume() {
    local volumes
    volumes="$("$ENGINE" volume ls --quiet --filter "name=${VOLUME_NAME}")"
    if printf '%s\n' "$volumes" | grep -Fxq "$VOLUME_NAME"; then
        "$ENGINE" volume rm "$VOLUME_NAME"
        printf 'Removed database and CLI state volume: %s\n' "$VOLUME_NAME"
    else
        printf 'No data volume exists for this instance: %s\n' "$VOLUME_NAME"
    fi
}

usage() {
    cat <<EOF
Usage: ./run-demo.sh [command]

Commands:
  up                  Build, pull SpacetimeDB latest, publish, and start both services
  down                Stop this instance; keep its persistent data volume
  reset               Delete this instance's volume and start it again
  remove [instance]   Stop and remove this instance's data volume
  volumes             List this checkout's data volumes
  build               Build the tooling and Admin images without starting services
  test                Run cargo test -p spacetime-module in a disposable container
  create-sync-token   Register and show a one-time sync-user token for SolaWi
  logs [db|admin]     Show logs for the selected service (default: db)
  help                Show this help

Environment:
  CONTAINER_ENGINE             Override engine selection (docker or podman)
  DEMO_INSTANCE                Use a separate persistent instance name
  DEMO_NETWORK                 Shared network (default: solawis-kommunikation-demo; empty disables it)
  COMMUNICATION_NETWORK_ALIAS  DNS alias for this service (default: kommunikationszentrum)
  SOLAWIS_NETWORK_ALIAS        Django container DNS name for the OIDC proxy (default: solawispielplatz)
  SPACETIME_IMAGE              Server image to pull (default: clockworklabs/spacetime:latest)
EOF
}

case "$COMMAND" in
    up|run)
        start_services
        ;;
    down)
        stop_services
        printf 'Stopped this instance; data remains in %s.\n' "$VOLUME_NAME"
        ;;
    reset)
        stop_services
        remove_volume
        start_services
        ;;
    remove)
        stop_services
        remove_volume
        ;;
    volumes)
        "$ENGINE" volume ls --filter "name=${PROJECT}-${REPO_HASH}-"
        ;;
    build)
        build_images
        ;;
    test)
        build_tool_image
        "$ENGINE" run --rm --env APP_PROFILE=demo-container \
            "$TOOL_IMAGE" cargo test -p spacetime-module
        ;;
    create-sync-token|token)
        if ! container_exists "$DB_CONTAINER"; then
            printf 'Start this instance with ./run-demo.sh up before creating a token.\n' >&2
            exit 1
        fi
        build_tool_image
        run_instance_tool sh scripts/create_sync_token.sh
        ;;
    logs)
        service="${1:-db}"
        case "$service" in
            db) "$ENGINE" logs --follow "$DB_CONTAINER" ;;
            admin) "$ENGINE" logs --follow "$APP_CONTAINER" ;;
            *) printf 'logs expects db or admin.\n' >&2; exit 2 ;;
        esac
        ;;
    help|-h|--help)
        usage
        ;;
    *)
        printf 'Unknown command: %s\n\n' "$COMMAND" >&2
        usage >&2
        exit 2
        ;;
esac

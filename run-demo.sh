#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT="kommunikation-demo"
SPACETIME_VERSION="2.19.0"
STALWART_IMAGE="${STALWART_IMAGE:-stalwartlabs/stalwart:v1}"
BULWARK_IMAGE="${BULWARK_IMAGE:-ghcr.io/bulwarkmail/webmail:1}"
SPACETIME_SERVER="http://127.0.0.1:3000"
MODULE_NAME="kommunikation"
DEMO_NETWORK="${DEMO_NETWORK-solawis-kommunikation-demo}"
COMMUNICATION_NETWORK_ALIAS="${COMMUNICATION_NETWORK_ALIAS-kommunikationszentrum}"
SOLAWIS_NETWORK_ALIAS="${SOLAWIS_NETWORK_ALIAS-solawispielplatz}"
STALWART_NETWORK_ALIAS="${STALWART_NETWORK_ALIAS-stalwart}"
BULWARK_NETWORK_ALIAS="${BULWARK_NETWORK_ALIAS-bulwark}"
STALWART_PORT="${STALWART_PORT:-8093}"
STALWART_HTTPS_PORT="${STALWART_HTTPS_PORT:-8443}"
BULWARK_PORT="${BULWARK_PORT:-8180}"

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
SOLAWIS_DIR="${SOLAWIS_DIR:-}"
COMMAND_ARGS=()
case "$COMMAND" in
    up|run|down|reset|remove)
        while [[ $# -gt 0 ]]; do
            case "$1" in
                --solawis-dir)
                    if [[ $# -lt 2 || -z "$2" ]]; then
                        printf '%s\n' '--solawis-dir requires a directory path.' >&2
                        exit 2
                    fi
                    SOLAWIS_DIR="$2"
                    shift 2
                    ;;
                --solawis-dir=*)
                    SOLAWIS_DIR="${1#*=}"
                    if [[ -z "$SOLAWIS_DIR" ]]; then
                        printf '%s\n' '--solawis-dir requires a directory path.' >&2
                        exit 2
                    fi
                    shift
                    ;;
                *)
                    COMMAND_ARGS+=("$1")
                    shift
                    ;;
            esac
        done
        ;;
    *)
        COMMAND_ARGS=("$@")
        ;;
esac
if [[ "$COMMAND" == "remove" && ${#COMMAND_ARGS[@]} -gt 1 ]]; then
    printf 'remove accepts at most one instance name.\n' >&2
    exit 2
fi
if [[ "$COMMAND" == "remove" && ${#COMMAND_ARGS[@]} -eq 1 ]]; then
    RAW_INSTANCE="${COMMAND_ARGS[0]}"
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
STATE_HOME="${XDG_STATE_HOME:-}"
if [[ -z "$STATE_HOME" ]]; then
    if [[ -z "${HOME:-}" ]]; then
        printf 'Set HOME or XDG_STATE_HOME to store the local sync token securely.\n' >&2
        exit 1
    fi
    STATE_HOME="$HOME/.local/state"
fi
if [[ "$STATE_HOME" != /* ]]; then
    printf 'XDG_STATE_HOME must be an absolute path when set.\n' >&2
    exit 1
fi
SYNC_TOKEN_DIR="${STATE_HOME}/kommunikation-demo/${REPO_HASH}/${INSTANCE_KEY}"
SYNC_TOKEN_FILE="${SYNC_TOKEN_DIR}/solawis-sync-token"
VOLUME_NAME="${RESOURCE_PREFIX}-data"
DB_CONTAINER="${RESOURCE_PREFIX}-spacetime"
APP_CONTAINER="${RESOURCE_PREFIX}-admin"
STALWART_CONTAINER="${RESOURCE_PREFIX}-stalwart"
LEGACY_CADDY_CONTAINER="${RESOURCE_PREFIX}-stalwart-https"
BULWARK_CONTAINER="${RESOURCE_PREFIX}-bulwark"
STALWART_CONFIG_VOLUME="${RESOURCE_PREFIX}-stalwart-config"
STALWART_DATA_VOLUME="${RESOURCE_PREFIX}-stalwart-data"
LEGACY_CADDY_DATA_VOLUME="${RESOURCE_PREFIX}-stalwart-https-data"
BULWARK_VOLUME="${RESOURCE_PREFIX}-bulwark-data"
MAIL_NETWORK="${DEMO_NETWORK:-${RESOURCE_PREFIX}-mail}"
STALWART_INTERNAL_URL="http://${STALWART_NETWORK_ALIAS}:8080"
STALWART_PUBLIC_URL="https://localhost:${STALWART_HTTPS_PORT}"
BULWARK_ORIGIN="http://127.0.0.1:${BULWARK_PORT}"
TOOL_IMAGE="${PROJECT}-tools:${REPO_HASH}-${INSTANCE_KEY}"
APP_IMAGE="${PROJECT}-admin:${REPO_HASH}-${INSTANCE_KEY}"
SPACETIME_IMAGE="${PROJECT}-spacetime:v${SPACETIME_VERSION}-${REPO_HASH}-${INSTANCE_KEY}"
STALWART_MODULE_JMAP_URL="$STALWART_INTERNAL_URL"

network_args=(--network "$MAIL_NETWORK")
if [[ -n "$COMMUNICATION_NETWORK_ALIAS" ]]; then
    network_args+=(--network-alias "$COMMUNICATION_NETWORK_ALIAS")
fi

build_tool_image() {
    printf 'Building the tool image for instance %s with %s\n' "$INSTANCE" "$ENGINE"
    if [[ "$ENGINE" == "podman" ]]; then
        "$ENGINE" build --layers --target tooling --tag "$TOOL_IMAGE" "$ROOT_DIR"
    else
        "$ENGINE" build --target tooling --tag "$TOOL_IMAGE" "$ROOT_DIR"
    fi
}

build_spacetime_image() {
    printf 'Building the demo-only SpacetimeDB %s runtime image\n' "$SPACETIME_VERSION"
    if [[ "$ENGINE" == "podman" ]]; then
        "$ENGINE" build --layers --target demo-spacetime --tag "$SPACETIME_IMAGE" "$ROOT_DIR"
    else
        "$ENGINE" build --target demo-spacetime --tag "$SPACETIME_IMAGE" "$ROOT_DIR"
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
    build_spacetime_image
}

ensure_demo_network() {
    if ! "$ENGINE" network inspect "$MAIL_NETWORK" >/dev/null 2>&1; then
        "$ENGINE" network create "$MAIL_NETWORK" >/dev/null
    fi
}

ensure_volume() {
    local volume="$1"
    if ! "$ENGINE" volume inspect "$volume" >/dev/null 2>&1; then
        "$ENGINE" volume create "$volume" >/dev/null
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
    remove_container "$BULWARK_CONTAINER"
    remove_container "$LEGACY_CADDY_CONTAINER"
    remove_container "$STALWART_CONTAINER"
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
        --env COMMUNICATION_NETWORK_ALIAS="$COMMUNICATION_NETWORK_ALIAS" \
        --env STALWART_INTERNAL_URL="$STALWART_INTERNAL_URL" \
        --env STALWART_MODULE_JMAP_URL="$STALWART_MODULE_JMAP_URL" \
        --env STALWART_PUBLIC_URL="$STALWART_PUBLIC_URL" \
        --env MODULE_NAME="$MODULE_NAME" \
        --env BULWARK_ORIGIN="$BULWARK_ORIGIN" \
        --workdir /workspace \
        "$TOOL_IMAGE" "$@"
}

ensure_sync_token() {
    local token temporary_file
    umask 077
    mkdir -p "$SYNC_TOKEN_DIR"
    chmod 700 "$SYNC_TOKEN_DIR"

    if [[ -f "$SYNC_TOKEN_FILE" && ! -L "$SYNC_TOKEN_FILE" ]]; then
        chmod 600 "$SYNC_TOKEN_FILE"
        token="$(cat "$SYNC_TOKEN_FILE")"
        if [[ "$token" =~ ^[[:xdigit:]]{64}$ ]]; then
            printf '%s' "$token"
            return
        fi
    fi

    temporary_file="$(mktemp "${SYNC_TOKEN_FILE}.XXXXXX")"
    if ! run_instance_tool python3 scripts/create_sync_token.py --raw >"$temporary_file"; then
        rm -f -- "$temporary_file"
        return 1
    fi
    token="$(cat "$temporary_file")"
    if [[ ! "$token" =~ ^[[:xdigit:]]{64}$ ]]; then
        rm -f -- "$temporary_file"
        printf 'SpacetimeDB returned an invalid sync token; it was not saved.\n' >&2
        return 1
    fi
    chmod 600 "$temporary_file"
    mv -f -- "$temporary_file" "$SYNC_TOKEN_FILE"
    printf '%s' "$token"
}

remove_sync_token() {
    rm -f -- "$SYNC_TOKEN_FILE"
    rmdir "$SYNC_TOKEN_DIR" 2>/dev/null || true
}

require_solawis_path_for_token_state() {
    if [[ -e "$SYNC_TOKEN_FILE" && -z "$SOLAWIS_DIR" ]]; then
        printf 'This instance has SolaWi sync state; pass --solawis-dir PATH to reset or remove both sides safely.\n' >&2
        return 2
    fi
    return 0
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

wait_for_stalwart() {
    if run_instance_tool python3 scripts/demo_mail_setup.py wait; then
        return
    fi
    printf 'Stalwart did not become ready; recent logs follow.\n' >&2
    "$ENGINE" logs "$STALWART_CONTAINER" >&2 || true
    return 1
}

wait_for_stalwart_https() {
    local attempt stalwart_ip
    stalwart_ip="$("$ENGINE" inspect \
        --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{println}}{{end}}' \
        "$STALWART_CONTAINER" | sed -n '1p')"
    if [[ -z "$stalwart_ip" ]]; then
        printf 'Could not determine the Stalwart container IPv4 address.\n' >&2
        return 1
    fi

    for attempt in $(seq 1 30); do
        if run_instance_tool curl --insecure --fail --silent --show-error \
            --resolve "localhost:443:${stalwart_ip}" \
            https://localhost/healthz/ready >/dev/null 2>&1; then
            return
        fi
        sleep 1
    done
    printf 'Stalwart HTTPS listener did not become ready; recent logs follow.\n' >&2
    "$ENGINE" logs "$STALWART_CONTAINER" >&2 || true
    return 1
}


configure_spacetime_private_egress() {
    local stalwart_ip
    stalwart_ip="$("$ENGINE" inspect \
        --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{println}}{{end}}' \
        "$STALWART_CONTAINER" | sed -n '1p')"
    if [[ -z "$stalwart_ip" ]]; then
        printf 'Could not determine the Stalwart container IPv4 address.\n' >&2
        return 1
    fi

    printf 'Allowing %s to reach only Stalwart at %s:8080 in the demo runtime.\n' \
        "$MODULE_NAME" "$stalwart_ip"
    run_instance_tool python3 scripts/configure_spacetime_egress.py "$stalwart_ip"
    "$ENGINE" restart "$DB_CONTAINER" >/dev/null
    wait_for_database
    STALWART_MODULE_JMAP_URL="http://${stalwart_ip}:8080"
}

wait_for_bulwark() {
    local attempt
    for attempt in $(seq 1 60); do
        if run_instance_tool curl --fail --silent --show-error \
            "http://${BULWARK_NETWORK_ALIAS}:3000/api/health" >/dev/null 2>&1; then
            return
        fi
        sleep 1
    done
    printf 'Bulwark did not become ready; recent logs follow.\n' >&2
    "$ENGINE" logs "$BULWARK_CONTAINER" >&2 || true
    return 1
}

prepare_stalwart_volumes() {
    local config_volume_options=""
    local data_volume_options=""
    if [[ "$ENGINE" == "podman" ]]; then
        config_volume_options=":z"
        data_volume_options=":Z"
    fi

    # :U targets the container user namespace, not Stalwart's configured UID.
    # Set the mount roots to the service account explicitly before Stalwart starts.
    "$ENGINE" run --rm --user 0:0 \
        --volume "${STALWART_CONFIG_VOLUME}:/etc/stalwart${config_volume_options}" \
        --volume "${STALWART_DATA_VOLUME}:/var/lib/stalwart${data_volume_options}" \
        --entrypoint sh "$STALWART_IMAGE" \
        -c 'chown stalwart:stalwart /etc/stalwart /var/lib/stalwart'
}

run_stalwart() {
    local recovery_password="${1:-}"
    local recovery_args=()
    local config_volume_options=""
    local data_volume_options=""
    if [[ "$ENGINE" == "podman" ]]; then
        config_volume_options=":z"
        data_volume_options=":Z"
    fi
    if [[ -n "$recovery_password" ]]; then
        recovery_args+=(--env "STALWART_RECOVERY_ADMIN=admin:${recovery_password}")
    fi

    "$ENGINE" run --detach --init \
        --name "$STALWART_CONTAINER" \
        --label "org.solawis.demo.instance=$INSTANCE_KEY" \
        --network "$MAIL_NETWORK" \
        --network-alias "$STALWART_NETWORK_ALIAS" \
        --publish "127.0.0.1:${STALWART_PORT}:8080" \
        --publish "127.0.0.1:${STALWART_HTTPS_PORT}:443" \
        --volume "${STALWART_CONFIG_VOLUME}:/etc/stalwart${config_volume_options}" \
        --volume "${STALWART_DATA_VOLUME}:/var/lib/stalwart${data_volume_options}" \
        --env "STALWART_PUBLIC_URL=${STALWART_PUBLIC_URL}" \
        "${recovery_args[@]}" \
        "$STALWART_IMAGE" >/dev/null
}

start_bulwark() {
    "$ENGINE" run --detach --init \
        --name "$BULWARK_CONTAINER" \
        --label "org.solawis.demo.instance=$INSTANCE_KEY" \
        --network "$MAIL_NETWORK" \
        --network-alias "$BULWARK_NETWORK_ALIAS" \
        --publish "127.0.0.1:${BULWARK_PORT}:3000" \
        --volume "${BULWARK_VOLUME}:/app/data" \
        --env HOSTNAME=0.0.0.0 \
        --env PORT=3000 \
        --env "JMAP_SERVER_URL=${STALWART_PUBLIC_URL}" \
        --env "JMAP_INTERNAL_SERVER_URL=${STALWART_INTERNAL_URL}" \
        --env NO_THIRD_PARTY_TRAFFIC=true \
        --env BULWARK_TELEMETRY=off \
        --env BULWARK_LICENSE_SYNC=off \
        "$BULWARK_IMAGE" >/dev/null
}

start_services() {
    local bootstrap_needed recovery_password=""
    ensure_demo_network
    build_images
    printf 'Pulling %s and %s; the patched SpacetimeDB runtime was built locally.\n' \
        "$STALWART_IMAGE" "$BULWARK_IMAGE"
    "$ENGINE" pull "$STALWART_IMAGE"
    "$ENGINE" pull "$BULWARK_IMAGE"
    printf 'Persistent data volume: %s\n' "$VOLUME_NAME"
    ensure_volume "$VOLUME_NAME"
    ensure_volume "$STALWART_CONFIG_VOLUME"
    ensure_volume "$STALWART_DATA_VOLUME"
    ensure_volume "$BULWARK_VOLUME"
    stop_services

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

    bootstrap_needed="$(run_instance_tool python3 scripts/demo_mail_setup.py needs-bootstrap)"
    if [[ "$bootstrap_needed" == true ]]; then
        recovery_password="$(run_instance_tool python3 scripts/demo_mail_setup.py recovery-password)"
    fi
    prepare_stalwart_volumes
    run_stalwart "$recovery_password"
    wait_for_stalwart
    if [[ "$bootstrap_needed" == true ]]; then
        printf 'Initializing Stalwart automatically for demo.test.\n'
        run_instance_tool python3 scripts/demo_mail_setup.py bootstrap
        remove_container "$STALWART_CONTAINER"
        run_stalwart
        wait_for_stalwart
    fi
    run_instance_tool python3 scripts/demo_mail_setup.py configure
    configure_spacetime_private_egress
    run_instance_tool python3 scripts/demo_mail_setup.py configure-spacetime

    wait_for_stalwart_https

    "$ENGINE" run --detach \
        --name "$APP_CONTAINER" \
        --label "org.solawis.demo.instance=$INSTANCE_KEY" \
        --network "container:${DB_CONTAINER}" \
        --env "SOLAWIS_NETWORK_ALIAS=$SOLAWIS_NETWORK_ALIAS" \
        "$APP_IMAGE" >/dev/null
    wait_for_admin

    start_bulwark
    wait_for_bulwark

    printf '\nKommunikationszentrum demo environment is running.\n'
    printf 'Admin UI:              http://127.0.0.1:8080/\n'
    printf 'SpacetimeDB:           http://127.0.0.1:3000/\n'
    printf 'Stalwart WebUI:        %s/admin\n' "$STALWART_PUBLIC_URL"
    printf 'Stalwart HTTP API:     http://127.0.0.1:%s/\n' "$STALWART_PORT"
    printf 'Bulwark:               %s/\n' "$BULWARK_ORIGIN"
    printf 'Stalwart TLS:          self-signed certificate for localhost; accept the browser warning\n'
    printf 'SolaWi network: %s (alias: %s)\n' "${DEMO_NETWORK:-disabled}" "$SOLAWIS_NETWORK_ALIAS"
    printf 'Mail network:   %s\n' "$MAIL_NETWORK"
    if [[ -z "$SOLAWIS_DIR" ]]; then
        printf 'Stop containers with: ./run-demo.sh down\n'
    fi
    printf 'Data remains in %s and the mail volumes until reset/remove.\n' "$VOLUME_NAME"
}

validate_solawis_dir() {
    if [[ -z "$SOLAWIS_DIR" ]]; then
        printf 'The coordinated demo requires --solawis-dir /path/to/solawispielplatz.\n' >&2
        return 2
    fi
    if [[ ! -x "$SOLAWIS_DIR/run-demo.sh" ]]; then
        printf 'SolaWi demo helper not found or not executable: %s/run-demo.sh\n' "$SOLAWIS_DIR" >&2
        return 1
    fi
    SOLAWIS_DIR="$(cd "$SOLAWIS_DIR" && pwd)"
    if [[ -z "$DEMO_NETWORK" ]]; then
        printf 'Coordinated startup requires a shared DEMO_NETWORK.\n' >&2
        return 2
    fi
}

run_solawis_demo() {
    local command="$1"
    local token="${2:-}"
    local route_base="http://${COMMUNICATION_NETWORK_ALIAS}:3000/v1/database/${MODULE_NAME}/route"
    local arguments=("$command")
    if [[ "$command" == up || "$command" == reset ]]; then
        arguments+=(--detach)
    fi
    (
        cd "$SOLAWIS_DIR"
        export CONTAINER_ENGINE="$ENGINE"
        export DEMO_INSTANCE="$RAW_INSTANCE"
        export DEMO_NETWORK
        export DEMO_NETWORK_ALIAS="$SOLAWIS_NETWORK_ALIAS"
        if [[ "$command" == up || "$command" == reset ]]; then
            export SPACETIME_SYNC_ENABLED=true
            export SPACETIME_WEBHOOK_TOKEN="$token"
            export SPACETIME_SYNC_URL="${route_base}/user-sync"
            export SPACETIME_TOPIC_SYNC_URL="${route_base}/topic-sync"
            export SPACETIME_TOPIC_STATUS_URL="${route_base}/topic-status"
        fi
        ./run-demo.sh "${arguments[@]}"
    )
}

start_coordinated_demo() {
    local token
    validate_solawis_dir
    run_solawis_demo down
    start_services
    token="$(ensure_sync_token)"
    printf 'Starting SolaWi from checkout: %s\n' "$SOLAWIS_DIR"
    run_solawis_demo up "$token"
    printf 'Synchronizing existing active SolaWi users with Kommunikationszentrum...\n'
    run_solawis_demo sync-users
    printf '\nThe complete local demo is running; active SolaWi users are synchronized.\n'
    printf 'SolaWi: http://127.0.0.1:%s/\n' "${DEMO_PORT:-8000}"
    printf 'Stop both stacks with: ./run-demo.sh down --solawis-dir %s\n' "$SOLAWIS_DIR"
}

stop_coordinated_demo() {
    validate_solawis_dir
    run_solawis_demo down
    stop_services
    printf 'Stopped both demo stacks; their data and sync token are retained.\n'
}

reset_coordinated_demo() {
    local token
    validate_solawis_dir
    run_solawis_demo down
    stop_services
    remove_volume
    remove_sync_token
    start_services
    token="$(ensure_sync_token)"
    printf 'Starting SolaWi from checkout: %s\n' "$SOLAWIS_DIR"
    run_solawis_demo reset "$token"
    printf 'Synchronizing existing active SolaWi users with Kommunikationszentrum...\n'
    run_solawis_demo sync-users
    printf '\nReset and restarted both demo stacks with a new sync token.\n'
}

remove_coordinated_demo() {
    validate_solawis_dir
    run_solawis_demo down
    run_solawis_demo remove
    stop_services
    remove_volume
    remove_sync_token
    remove_private_network
    printf 'Removed both demo stacks and the local sync token.\n'
}

remove_volume() {
    local volume
    local volumes=(
        "$VOLUME_NAME"
        "$STALWART_CONFIG_VOLUME"
        "$STALWART_DATA_VOLUME"
        "$LEGACY_CADDY_DATA_VOLUME"
        "$BULWARK_VOLUME"
    )
    for volume in "${volumes[@]}"; do
        if "$ENGINE" volume inspect "$volume" >/dev/null 2>&1; then
            "$ENGINE" volume rm "$volume"
            printf 'Removed demo data volume: %s\n' "$volume"
        else
            printf 'No data volume exists for this instance: %s\n' "$volume"
        fi
    done
}

remove_private_network() {
    [[ -n "$DEMO_NETWORK" ]] && return
    if "$ENGINE" network inspect "$MAIL_NETWORK" >/dev/null 2>&1; then
        "$ENGINE" network rm "$MAIL_NETWORK" >/dev/null
        printf 'Removed private mail network: %s\n' "$MAIL_NETWORK"
    fi
}

usage() {
    cat <<EOF
Usage: ./run-demo.sh [command] [--solawis-dir PATH]

Commands:
  up                  Build and start the local demo; pass --solawis-dir to start both stacks
  down                Stop this instance; pass --solawis-dir to stop both stacks
  reset               Reset this instance; pass --solawis-dir to reset both stacks
  remove [instance]   Remove this instance; pass --solawis-dir to remove both stacks
  volumes             List this checkout's data volumes
  build               Build the tooling, Admin, and patched SpacetimeDB images
  test                Run cargo test -p spacetime-module in a disposable container
  create-sync-token   Register or reuse the local sync token and display it
  logs [db|admin|stalwart|bulwark]
                      Show logs for the selected service (default: db)
  help                Show this help

Options:
  --solawis-dir PATH   SolaWi checkout to include in coordinated up/down/reset/remove

Environment:
  SOLAWIS_DIR                  SolaWi checkout path (same as --solawis-dir)
  CONTAINER_ENGINE             Override engine selection (docker or podman)
  DEMO_INSTANCE                Use a separate persistent instance name
  DEMO_NETWORK                 Shared SolaWi/KZ network (default: solawis-kommunikation-demo)
  COMMUNICATION_NETWORK_ALIAS  DNS alias for this service (default: kommunikationszentrum)
  SOLAWIS_NETWORK_ALIAS        Django container DNS name for the OIDC proxy (default: solawispielplatz)
  STALWART_IMAGE               Mail server image (default: stalwartlabs/stalwart:v1)
  BULWARK_IMAGE                Webmail image (default: ghcr.io/bulwarkmail/webmail:1)
  STALWART_PORT                Loopback plain-HTTP API port (default: 8093)
  STALWART_HTTPS_PORT          Loopback Stalwart HTTPS port (default: 8443)
  BULWARK_PORT                 Loopback webmail port (default: 8180)
  STALWART_NETWORK_ALIAS       Container DNS name (default: stalwart)
  BULWARK_NETWORK_ALIAS        Container DNS name (default: bulwark)

The local SpacetimeDB image is built from v2.19.0 with pinned PR #6796 private-egress changes.
EOF
}

case "$COMMAND" in
    up|run)
        if [[ ${#COMMAND_ARGS[@]} -gt 0 ]]; then
            printf 'up accepts only --solawis-dir PATH.\n' >&2
            exit 2
        fi
        if [[ -n "$SOLAWIS_DIR" ]]; then
            start_coordinated_demo
        else
            start_services
        fi
        ;;
    down)
        if [[ ${#COMMAND_ARGS[@]} -gt 0 ]]; then
            printf 'down accepts only --solawis-dir PATH.\n' >&2
            exit 2
        fi
        if [[ -n "$SOLAWIS_DIR" ]]; then
            stop_coordinated_demo
        else
            stop_services
            printf 'Stopped this instance; demo data volumes are retained.\n'
        fi
        ;;
    reset)
        if [[ ${#COMMAND_ARGS[@]} -gt 0 ]]; then
            printf 'reset accepts only --solawis-dir PATH.\n' >&2
            exit 2
        fi
        if [[ -n "$SOLAWIS_DIR" ]]; then
            reset_coordinated_demo
        else
            require_solawis_path_for_token_state
            stop_services
            remove_volume
            remove_sync_token
            start_services
        fi
        ;;
    remove)
        if [[ -n "$SOLAWIS_DIR" ]]; then
            remove_coordinated_demo
        else
            require_solawis_path_for_token_state
            stop_services
            remove_volume
            remove_sync_token
            remove_private_network
        fi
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
        printf 'SolaWi sync token (also saved with mode 0600 under %s):\n' "$SYNC_TOKEN_FILE"
        ensure_sync_token
        printf '\n'
        ;;
    logs)
        service="${1:-db}"
        case "$service" in
            db) "$ENGINE" logs --follow "$DB_CONTAINER" ;;
            admin) "$ENGINE" logs --follow "$APP_CONTAINER" ;;
            stalwart) "$ENGINE" logs --follow "$STALWART_CONTAINER" ;;
            bulwark) "$ENGINE" logs --follow "$BULWARK_CONTAINER" ;;
            *) printf 'logs expects db, admin, stalwart, or bulwark.\n' >&2; exit 2 ;;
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

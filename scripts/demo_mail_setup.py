#!/usr/bin/env python3
"""Provision the per-instance Stalwart service used by the container demo."""

from __future__ import annotations

import base64
import json
import os
import secrets
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

DATA_DIR = Path("/demo-data")
STATE_PATH = DATA_DIR / "stalwart-demo.json"
RECOVERY_PASSWORD_PATH = DATA_DIR / "stalwart-recovery-password"
STALWART_URL = os.environ.get("STALWART_INTERNAL_URL", "http://stalwart:8080").rstrip("/")
STALWART_MODULE_JMAP_URL = os.environ.get(
    "STALWART_MODULE_JMAP_URL", STALWART_URL
).rstrip("/")
STALWART_PUBLIC_URL = os.environ.get(
    "STALWART_PUBLIC_URL", "http://127.0.0.1:8093"
).rstrip("/")
BULWARK_ORIGIN = os.environ.get("BULWARK_ORIGIN", "http://127.0.0.1:8180").rstrip("/")
SPACETIME_SERVER = os.environ.get("SPACETIME_SERVER", "http://127.0.0.1:3000")
COMMUNICATION_NETWORK_ALIAS = os.environ.get(
    "COMMUNICATION_NETWORK_ALIAS", "kommunikationszentrum"
)
MODULE_NAME = os.environ.get("MODULE_NAME", "kommunikation")

JMAP_CORE = "urn:ietf:params:jmap:core"
JMAP_MAIL = "urn:ietf:params:jmap:mail"
JMAP_SUBMISSION = "urn:ietf:params:jmap:submission"
JMAP_STALWART = "urn:stalwart:jmap"
DEMO_DOMAIN = "demo.test"
ADMIN_EMAIL = f"admin@{DEMO_DOMAIN}"
DEMO_PASSWORDS = (
    ("admin", "demo-only", "Demo Administration"),
    ("mitglied", "demo-only", "Mina Muster"),
    ("mitglied2", "demo-only2", "Mara Beispiel"),
    ("mitglied3", "demo-only3", "Nils Beispiel"),
    ("mitglied4", "demo-only4", "Lena Beispiel"),
    ("mitglied5", "demo-only5", "Timo Beispiel"),
    ("mitglied6", "demo-only6", "Sana Beispiel"),
)


def write_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    temporary.chmod(0o600)
    temporary.replace(path)


def read_state() -> dict[str, Any]:
    try:
        return json.loads(STATE_PATH.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {}


def save_state(state: dict[str, Any]) -> None:
    write_json(STATE_PATH, state)


def is_bootstrapped() -> bool:
    return bool(read_state().get("admin_password"))


def read_secret(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8").strip()
    except FileNotFoundError as error:
        raise RuntimeError(f"Required local demo credential is missing: {path}") from error


def password_file() -> None:
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    if not RECOVERY_PASSWORD_PATH.exists():
        temporary = RECOVERY_PASSWORD_PATH.with_suffix(".tmp")
        temporary.write_text(secrets.token_urlsafe(36) + "\n", encoding="utf-8")
        temporary.chmod(0o600)
        temporary.replace(RECOVERY_PASSWORD_PATH)
    print(read_secret(RECOVERY_PASSWORD_PATH))


def basic_auth(username: str, password: str) -> str:
    encoded = base64.b64encode(f"{username}:{password}".encode("utf-8")).decode("ascii")
    return f"Basic {encoded}"


def http_json(
    path: str,
    *,
    method: str = "GET",
    body: dict[str, Any] | None = None,
    authorization: str | None = None,
    base_url: str = STALWART_URL,
) -> dict[str, Any]:
    headers = {"Accept": "application/json"}
    encoded_body = None
    if body is not None:
        headers["Content-Type"] = "application/json"
        encoded_body = json.dumps(body).encode("utf-8")
    if authorization:
        headers["Authorization"] = authorization

    request = urllib.request.Request(
        f"{base_url}{path}", data=encoded_body, headers=headers, method=method
    )
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            payload = response.read()
    except urllib.error.HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")
        raise RuntimeError(
            f"Stalwart returned HTTP {error.code} for {method} {path}: {detail}"
        ) from error
    except urllib.error.URLError as error:
        raise RuntimeError(f"Could not reach Stalwart at {base_url}: {error}") from error

    try:
        return json.loads(payload)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"Stalwart returned invalid JSON for {method} {path}") from error


def jmap(
    name: str,
    arguments: dict[str, Any],
    *,
    authorization: str,
    capabilities: tuple[str, ...] = (JMAP_CORE, JMAP_STALWART),
) -> dict[str, Any]:
    response = http_json(
        "/jmap/",
        method="POST",
        body={
            "using": list(capabilities),
            "methodCalls": [[name, arguments, "demo"]],
        },
        authorization=authorization,
    )
    calls = response.get("methodResponses", [])
    if len(calls) != 1 or len(calls[0]) < 2:
        raise RuntimeError(f"Unexpected JMAP response for {name}")
    response_name, result = calls[0][0], calls[0][1]
    if response_name == "error":
        raise RuntimeError(f"Stalwart rejected {name}: {result}")
    for field in ("notCreated", "notUpdated", "notDestroyed"):
        failures = result.get(field, {})
        if failures:
            raise RuntimeError(f"Stalwart rejected {name}: {failures}")
    return result


def wait_for_stalwart(timeout: int = 120) -> None:
    deadline = time.monotonic() + timeout
    health_url = f"{STALWART_URL}/healthz/ready"
    while time.monotonic() < deadline:
        try:
            with urllib.request.urlopen(health_url, timeout=5):
                return
        except (urllib.error.URLError, TimeoutError):
            time.sleep(2)
    raise RuntimeError(f"Stalwart did not become ready within {timeout} seconds")


def bootstrap() -> None:
    if is_bootstrapped():
        return
    recovery_password = read_secret(RECOVERY_PASSWORD_PATH)
    result = jmap(
        "x:Bootstrap/set",
        {
            "update": {
                "singleton": {
                    "defaultHostname": "stalwart.demo.test",
                    "defaultDomain": DEMO_DOMAIN,
                    "requestTlsCertificate": False,
                    "generateDkimKeys": False,
                }
            }
        },
        authorization=basic_auth("admin", recovery_password),
    )
    created = result.get("updated", {}).get("singleton")
    if not created or not created.get("username") or not created.get("secret"):
        raise RuntimeError("Stalwart bootstrap did not return its permanent administrator credentials")
    save_state(
        {
            "admin_email": created["username"],
            "admin_password": created["secret"],
        }
    )
    RECOVERY_PASSWORD_PATH.unlink(missing_ok=True)
    print("Initialized Stalwart for the local demo domain.")


def query_ids(
    object_name: str,
    filter_value: dict[str, Any],
    *,
    authorization: str,
) -> list[str]:
    result = jmap(
        f"x:{object_name}/query",
        {"filter": filter_value, "limit": 10},
        authorization=authorization,
    )
    return result.get("ids", [])


def create_api_key(state: dict[str, Any], authorization: str) -> str:
    if state.get("api_token"):
        return state["api_token"]
    result = jmap(
        "x:ApiKey/set",
        {
            "create": {
                "kommunikationszentrum": {
                    "description": "Kommunikationszentrum local demo",
                    "permissions": {"@type": "Inherit"},
                    "allowedIps": {},
                }
            }
        },
        authorization=authorization,
    )
    created = result.get("created", {}).get("kommunikationszentrum")
    token = created.get("secret") if created else None
    if not token:
        raise RuntimeError("Stalwart did not return the generated demo API key")
    state["api_token"] = token
    save_state(state)
    return token


def ensure_admin_demo_password(
    state: dict[str, Any],
    admin_authorization: str,
) -> None:
    if state.get("admin_password") == "demo-only":
        return
    current_password = state["admin_password"]
    jmap(
        "x:AccountPassword/set",
        {
            "update": {
                "singleton": {
                    "currentSecret": current_password,
                    "secret": "demo-only",
                }
            }
        },
        authorization=admin_authorization,
    )
    state["admin_password"] = "demo-only"
    save_state(state)


def ensure_demo_accounts(api_authorization: str) -> None:
    domain_ids = query_ids("Domain", {"name": DEMO_DOMAIN}, authorization=api_authorization)
    if len(domain_ids) != 1:
        raise RuntimeError(f"Expected one Stalwart domain named {DEMO_DOMAIN}, found {len(domain_ids)}")
    domain_id = domain_ids[0]

    for local_part, password, display_name in DEMO_PASSWORDS:
        email = f"{local_part}@{DEMO_DOMAIN}"
        account_ids = query_ids(
            "Account", {"name": local_part}, authorization=api_authorization
        )
        if account_ids:
            accounts = jmap(
                "x:Account/get",
                {"ids": account_ids, "properties": ["name", "domainId"]},
                authorization=api_authorization,
            ).get("list", [])
            account_ids = [
                account["id"]
                for account in accounts
                if account.get("name") == local_part
                and account.get("domainId") == domain_id
            ]
        if len(account_ids) > 1:
            raise RuntimeError(f"Multiple Stalwart accounts match {email}")
        if not account_ids:
            if email == ADMIN_EMAIL:
                raise RuntimeError("Stalwart's bootstrap administrator account is missing")
            jmap(
                "x:Account/set",
                {
                    "create": {
                        "demo": {
                            "@type": "User",
                            "name": local_part,
                            "domainId": domain_id,
                            "description": display_name,
                            "credentials": {
                                "0": {"@type": "Password", "secret": password}
                            },
                            "roles": {"@type": "User"},
                        }
                    }
                },
                authorization=api_authorization,
            )

        ensure_identity(email, display_name, password)


def ensure_identity(email: str, display_name: str, password: str) -> None:
    session = http_json(
        "/jmap/session",
        authorization=basic_auth(email, password),
    )
    account_id = session.get("primaryAccounts", {}).get(JMAP_MAIL)
    if not account_id:
        account_id = next(
            (
                value["accountId"]
                for value in session.get("accounts", {}).values()
                if value.get("isPersonal") and value.get("accountId")
            ),
            None,
        )
    if not account_id:
        raise RuntimeError(f"Stalwart did not provide a personal JMAP account for {email}")

    authorization = basic_auth(email, password)
    result = jmap(
        "Identity/get",
        {"accountId": account_id, "ids": None, "properties": ["email", "name"]},
        authorization=authorization,
        capabilities=(JMAP_CORE, JMAP_MAIL, JMAP_SUBMISSION),
    )
    if any(identity.get("email") == email for identity in result.get("list", [])):
        return
    jmap(
        "Identity/set",
        {
            "accountId": account_id,
            "create": {"demo": {"name": display_name, "email": email}},
        },
        authorization=authorization,
        capabilities=(JMAP_CORE, JMAP_MAIL, JMAP_SUBMISSION),
    )


def ensure_https_listener(api_authorization: str) -> None:
    listener_ids = query_ids(
        "NetworkListener", {"name": "https"}, authorization=api_authorization
    )
    if len(listener_ids) > 1:
        raise RuntimeError("Multiple Stalwart HTTPS listeners are configured")

    listener = {
        "bind": {"0.0.0.0:443": True},
        "protocol": "http",
        "useTls": True,
        "implicitTls": True,
        "overrideProxyTrustedNetworks": {},
        "tlsDisableCipherSuites": {},
        "tlsDisableGroups": {},
        "tlsDisableProtocols": {},
    }
    if listener_ids:
        jmap(
            "x:NetworkListener/set",
            {"update": {listener_ids[0]: listener}},
            authorization=api_authorization,
        )
    else:
        jmap(
            "x:NetworkListener/set",
            {"create": {"demo_https": {"name": "https", **listener}}},
            authorization=api_authorization,
        )


def configure_server(api_authorization: str) -> None:
    ensure_https_listener(api_authorization)

    jmap(
        "x:Authentication/set",
        {"update": {"singleton": {"minPasswordStrength": "zero"}}},
        authorization=api_authorization,
    )
    jmap(
        "x:Action/set",
        {"create": {"demo": {"@type": "ReloadSettings"}}},
        authorization=api_authorization,
    )
    jmap(
        "x:MtaOutboundStrategy/set",
        {"update": {"singleton": {"route": {"else": "'local'"}}}},
        authorization=api_authorization,
    )
    jmap(
        "x:Http/set",
        {
            "update": {
                "singleton": {
                    "usePermissiveCors": False,
                    "responseHeaders": {
                        "Access-Control-Allow-Origin": BULWARK_ORIGIN,
                        "Access-Control-Allow-Methods": "GET, POST, PUT, DELETE, OPTIONS, PATCH",
                        "Access-Control-Allow-Headers": (
                            "Content-Type, Authorization, X-JMAP-Request-Id, X-Requested-With"
                        ),
                        "Access-Control-Allow-Credentials": "true",
                    },
                }
            }
        },
        authorization=api_authorization,
    )


def configure() -> None:
    state = read_state()
    if not state.get("admin_email") or not state.get("admin_password"):
        raise RuntimeError("Stalwart setup state is missing; use ./run-demo.sh reset to start a fresh instance")

    admin_email = state["admin_email"]
    admin_authorization = basic_auth(admin_email, state["admin_password"])
    api_token = create_api_key(state, admin_authorization)
    api_authorization = f"Bearer {api_token}"

    configure_server(api_authorization)
    ensure_admin_demo_password(state, admin_authorization)
    ensure_demo_accounts(api_authorization)
    print("Provisioned the seven SolaWi demo mailboxes and local-only mail settings.")


def spacetime_call(*arguments: str) -> None:
    cli_root = os.environ.get("SPACETIME_ROOT_DIR", "/opt/spacetime")
    cli_config = os.environ.get("SPACETIME_CONFIG_PATH", "/demo-data/cli.toml")
    completed = subprocess.run(
        [
            "spacetime",
            f"--root-dir={cli_root}",
            "--config-path",
            cli_config,
            "call",
            "--server",
            SPACETIME_SERVER,
            "--yes",
            MODULE_NAME,
            *arguments,
        ],
        capture_output=True,
        text=True,
    )
    sys.stdout.write(completed.stdout)
    sys.stderr.write(completed.stderr)
    if completed.returncode != 0:
        raise RuntimeError(f"SpacetimeDB CLI call failed with exit code {completed.returncode}")

    try:
        result = json.loads(completed.stdout)
    except json.JSONDecodeError:
        return
    if isinstance(result, list) and len(result) > 1 and result[0] == 1:
        raise RuntimeError(f"SpacetimeDB call failed: {result[1]}")


def ensure_mta_hook(state: dict[str, Any], api_authorization: str) -> None:
    if not state.get("mta_hook_token"):
        token = secrets.token_urlsafe(32)
        token_hash = subprocess.run(
            ["b3sum", "--no-names"],
            input=token,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
        spacetime_call(
            "create_webhook_token",
            token_hash,
            "Stalwart local demo MTA hook",
            '["mta-hook"]',
        )
        state["mta_hook_token"] = token
        save_state(state)

    hook_url = (
        f"http://{COMMUNICATION_NETWORK_ALIAS}:3000/v1/database/"
        f"{MODULE_NAME}/route/mta-hook"
    )
    hook_settings = {
        "enable": {"else": "true"},
        "url": hook_url,
        "stages": {"connect": True, "data": True},
        "httpAuth": {
            "@type": "Bearer",
            "bearerToken": {
                "@type": "Value",
                "secret": state["mta_hook_token"],
            },
        },
        "tempFailOnError": True,
    }
    if state.get("mta_hook_id"):
        jmap(
            "x:MtaHook/set",
            {"update": {state["mta_hook_id"]: hook_settings}},
            authorization=api_authorization,
        )
    else:
        result = jmap(
            "x:MtaHook/set",
            {"create": {"kommunikationszentrum": hook_settings}},
            authorization=api_authorization,
        )
        created = result.get("created", {}).get("kommunikationszentrum")
        hook_id = created.get("id") if created else None
        if not hook_id:
            raise RuntimeError("Stalwart did not return the created MTA hook id")
        state["mta_hook_id"] = hook_id
        save_state(state)


def configure_spacetime() -> None:
    state = read_state()
    api_token = state.get("api_token")
    if not api_token:
        raise RuntimeError("The Stalwart API key is missing; complete mail server setup first")
    spacetime_call("set_stalwart_config", f"{STALWART_MODULE_JMAP_URL}/jmap", api_token)
    spacetime_call("sync_stalwart_domains")
    ensure_mta_hook(state, f"Bearer {api_token}")
    print("Connected SpacetimeDB to Stalwart, synchronized demo.test, and enabled its MTA hook.")


def main() -> int:
    if len(sys.argv) != 2:
        print(
            "Usage: demo_mail_setup.py recovery-password|needs-bootstrap|wait|bootstrap|configure|configure-spacetime",
            file=sys.stderr,
        )
        return 2
    command = sys.argv[1]
    try:
        if command == "recovery-password":
            password_file()
        elif command == "needs-bootstrap":
            print("false" if is_bootstrapped() else "true")
        elif command == "wait":
            wait_for_stalwart()
        elif command == "bootstrap":
            bootstrap()
        elif command == "configure":
            configure()
        elif command == "configure-spacetime":
            configure_spacetime()
        else:
            print(f"Unknown command: {command}", file=sys.stderr)
            return 2
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"Demo mail setup failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

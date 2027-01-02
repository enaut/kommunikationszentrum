# Development Environment
**Target System**: Fedora 44 with the following tools available among others:
- Package manager: `dnf`
- Init system: `systemd`  
- Display server: `Wayland` with GNOME desktop
- Container runtime: `podman`
- Rust toolchain: `cargo`
- Dioxus CLI: `dx`
- Documentation: `mdbook`
- Database: `spacetime` CLI

# Documentation Guidelines
**Location**: All project documentation must be written in the mdbook located at `docs/`

**Language**: All documentation and code comments must be in English

**Quality Standards**:
- Write comprehensive documentation that enables developers to understand both the code structure and usage patterns

**Documentation Practices**:
- Always ask whether to update documentation after making significant changes:
  - update the mdbook documentation
  - update these copilot instructions when making architectural changes

**Content Restrictions**:
- Do NOT invent design principles or project goals unless explicitly requested
- Do NOT add "planned", "future", or "roadmap" sections
- Do NOT include "recommended practices" or "best practices" sections
- Avoid overly verbose text and marketing buzzwords
- Write informative, concise documentation

**Technical Requirements**:
- Use `mdbook-graphviz` for diagrams (render dot graphs where appropriate)
- Structure content using nested chapters instead of second-level headlines (## doesn't work properly)

**Project Context**: 
This is a Community Supported Agriculture (SoLaWi) email management system that processes and routes emails based on user subscriptions to mailing list categories.

# Project Structure
This is a Rust workspace with multiple components organized as follows:

```
kommunikationszentrum/
├── admin/                    # Dioxus web frontend (port 8080)
│   ├── assets/              # Bootstrap CSS and static web assets
│   └── src/                 # Rust source for the web interface
├── Cargo.toml               # Root workspace configuration
├── docs/                    # Project documentation (mdbook)
│   ├── book.toml           # Mdbook configuration
│   └── src/                # Markdown documentation sources
├── server/                  # SpacetimeDB module (port 3000)
│   └── src/                # Database schema and reducer logic
├── dioxusllms.txt          # Dioxus framework documentation reference  
└── spacetimellms.txt       # SpacetimeDB documentation reference
```

**Key Files**:
- `Cargo.toml`: Defines the Rust workspace and component dependencies
- `docs/dioxusllms.txt`: Reference documentation for the Dioxus web framework
- `docs/whichspacetimellms.txt`: Reference documentation for SpacetimeDB database system

# Running the System Components

## solawispielplatz (Django Backend)
**Purpose**: User management and OAuth provider for the SoLaWi project  
**Port**: 8000 (default)  
**Python Environment**: `/home/dietrich/.envs/Solawis/current/bin/python`

**Commands**:
```bash
# Start Django development server
/home/dietrich/.envs/Solawis/current/bin/python /home/dietrich/Projekte/Source/solawispielplatz/src/manage.py runserver

# Synchronize users to SpacetimeDB
/home/dietrich/.envs/Solawis/current/bin/python /home/dietrich/Projekte/Source/solawispielplatz/src/manage.py sync_users_to_spacetimedb
```

## server (SpacetimeDB Module)
**Purpose**: Database and business logic layer and MTA hook processing
**Port**: 3000 (default)

**Commands**:
```bash
# Start SpacetimeDB server
spacetime start

# Build and publish schema/reducers to 'kommunikation' database
spacetime publish --project-path server kommunikation

# Reset database when schema changes (use with caution)
spacetime publish --project-path server kommunikation -c
```

## admin (Dioxus Web Frontend)
**Purpose**: Web interface for subscription management and administration  
**Port**: 8080 (default)

**Commands**:
```bash
# Start development server with WebAssembly support
dx serve --package admin --platform web
```

Allways use `dx` or the vscode task "Start Admin Web UI", Do not use `cargo` commands for building or launching dioxus admin.

# Architecture Overview

The Kommunikationszentrum is a distributed email management system for the SoLaWi project. Outbound delivery runs in the SpacetimeDB module; there is no separate sender worker.

### Local container demo

`./run-demo.sh up --solawis-dir /path/to/solawispielplatz` starts both demo stacks in detached containers and enables SolaWi user synchronization; the explicit checkout path is required because the repositories may be in separate worktrees. Without `--solawis-dir`, `up` starts only the Kommunikationszentrum stack. The coordinator persists the `sync-user` webhook token in a host-local state file with mode `0600`, passes it to SolaWi without displaying it, and reuses it on restarts. Coordinated `down` preserves the token, `reset` rotates it while resetting both stacks, and `remove` deletes it. Stalwart serves its WebUI through a loopback-only HTTPS endpoint at `https://localhost:8443` with its generated self-signed `localhost` certificate; the browser trust warning must be accepted for this local demo. The plain-HTTP Stalwart port is for local API access, not WebUI sign-in. This demo uses the reserved `demo.test` domain, loopback-only host ports, and a local-only Stalwart outbound route. The helper provisions demo mailboxes, an HTTPS listener, and the MTA hook automatically. It builds an isolated SpacetimeDB `v2.19.0` runtime with the pinned private-egress allowlist change from upstream PR #6796, scoped to the `kommunikation` database and Stalwart's exact container IP on port `8080`. This custom runtime is only for the local demo; do not use it on a shared or production server. These are test services only; the production architecture below continues to treat Stalwart as an externally operated dependency. Bulwark is only part of the local demo.

## Component Overview

```
┌─────────────────┐    ┌─────────────────┐
│   Admin Web UI  │    │   SpacetimeDB   │
│   (Dioxus)      │◄──►│   (Database)    │
│   Port 8080     │    │   Port 3000     │
└─────────────────┘    └─────────────────┘
         │                       ▲
         │                       │
         ▼                       ▼
┌─────────────────┐    ┌─────────────────┐
│ OAuth Provider  │    │ Stalwart MTA    │
│ solawispielplatz│    │   (External)    │
│ Django Port 8000│    └─────────────────┘
└─────────────────┘
```

## Data Flow

1. **Email Processing**: Stalwart MTA → SpacetimeDB
2. **User Management**: Django → SpacetimeDB
3. **Admin Interface**: Admin UI ↔ SpacetimeDB (OAuth via Django)

## Components Description

### 1. **SpacetimeDB Server** (`/server`)
- **Purpose**: Core database and business logic layer
- **Technology**: SpacetimeDB WASM modules
- **Responsibilities**:
  - Email category management (`message_categories`)
  - Subscription management (`subscriptions`)
  - MTA hook processing and logging
  - Scheduled JMAP delivery with durable retry state
  - User data storage
  - IP blocking lists (`blocked_ips`)

### 2. **Webhook Proxy** (`/webhook-proxy`)
- deleted (was deprecated in favor of direct MTA → SpacetimeDB integration)

### 3. **Admin Web Interface** (`/admin`)
- **Purpose**: User-facing web application for subscription management
- **Technology**: Rust + Dioxus (WebAssembly frontend)
- **Features**:
  - OAuth authentication via Django
  - Personal subscription management
  - Admin: User and category management
  - Real-time updates via SpacetimeDB subscriptions

### 4. **External Dependencies**
- **solawispielplatz Django**: User management and OAuth provider
- **Stalwart MTA**: Email server that sends hooks to spacetimedb
- **OAuth Flow**: Django → Admin UI authentication

## Email Processing Flow

```
Incoming Email → Stalwart MTA → MTA Hook
                                              ↓
SpacetimeDB ← Process & Log ← Validate Categories & Subscriptions
     ↓
Decision: ACCEPT / REJECT / QUARANTINE
```

## Key Tables in SpacetimeDB

- **`person`**: User accounts
- **`message_categories`**: Email categories (mailing lists)
- **`subscriptions`**: User subscriptions to categories
- **`blocked_ips`**: IP blacklist for spam protection

## Development Workflow

1. **Schema Changes**: Modify `/server` → `spacetime publish`
2. **UI Changes**: Modify `/admin` → `dx serve`
3. **User Sync**: Run `manage.py sync_users_to_spacetimedb` in Django

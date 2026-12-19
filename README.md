# Vinyl Keeper

[![CI](https://github.com/quentingenet/vinylkeeper/actions/workflows/ci.yml/badge.svg)](https://github.com/quentingenet/vinylkeeper/actions/workflows/ci.yml)
![React](https://img.shields.io/badge/react-%2320232a.svg?style=for-the-badge&logo=react&logoColor=%2361DAFB)
![TypeScript](https://img.shields.io/badge/typescript-%23007ACC.svg?style=for-the-badge&logo=typescript&logoColor=white)
![Rust](https://img.shields.io/badge/rust-%23000000.svg?style=for-the-badge&logo=rust&logoColor=white)
![Axum](https://img.shields.io/badge/Axum-6E4A7E?style=for-the-badge)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL-316192?style=for-the-badge&logo=postgresql&logoColor=white)
![Docker](https://img.shields.io/badge/docker-%230db7ed.svg?style=for-the-badge&logo=docker&logoColor=white)
![Capacitor](https://img.shields.io/badge/Capacitor-119EFF?style=for-the-badge&logo=Capacitor&logoColor=white)
![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg?style=for-the-badge)

**VinylKeeper** is a free and open source app to manage your vinyl collection, share it with a community of collectors, and decide what to put on the turntable tonight.

It is **live in production** at **[vinylkeeper.org](https://vinylkeeper.org/)** on the web, and the **Android app is available on [Google Play](https://play.google.com/store/apps/details?id=org.vinylkeeper.app)**. An iPhone app is in progress.

<p align="center">
  <a href="https://vinylkeeper.org/">
    <img src="vinylkeeper_preview.webp" alt="VinylKeeper preview">
  </a>
</p>

## Features

**🎧 Spinning now**
Pick a mood, an era, a genre or a collection, and get records from your own shelves. "Surprise me" draws one at random and opens it in Deezer, Spotify or YouTube Music.

**📀 Collections**
Organize your records into collections and keep a wishlist. Own the same record more than once? Each copy keeps its own record condition, cover condition and acquisition date, and the cover shows a ×2, ×3 badge. Different pressings of the same album share a single cover, with one section per pressing. Export everything to CSV or ODS, one row per copy.

**👥 Community**
Make a collection public, browse and like other collectors' collections, and report abuse to the admins.

**➕ Add a record, from anywhere**
A floating "Add a record" button opens a quick search of the Discogs catalogue on any page. Every result shows its pressing (year, country, label, catalogue number, format) so you add the exact one on your shelf, to any collection or to your wishlist. Adding a record you already own asks whether it is another copy or another pressing. Genres, styles, years and moods are filled in automatically in the background.

**🔎 The right pressing**
Records added before pressings were shown can be confirmed in one click, or switched to the pressing you actually own, keeping their copies and conditions.

**🌍 Vinyl Atlas**
A community map of record shops, flea markets and vinyl spots. New spots go through moderation.

**📊 Dashboard**
Your collection at a glance, an estimate of its value, and what the community added recently.

**📱 Web and mobile**
Responsive web app, an Android app [on Google Play](https://play.google.com/store/apps/details?id=org.vinylkeeper.app) and an iPhone app in progress, built with Capacitor, with a barcode scanner to find a record.

<p align="center">
  <img src="vinylkeeper_front/public/vk_preview/preview_vk_1.webp" alt="Dashboard" width="49%">
  <img src="vinylkeeper_front/public/vk_preview/preview_vk_3.webp" alt="Collections" width="49%">
</p>

## Technical highlights

### Data enrichment and moods, with no LLM at runtime

Genres, styles and years come from Discogs, in the background. Spinning now, the moods and the dashboard never call Discogs at request time; the search and the artist and album pages query Discogs live.

Moods (calm, groovy, laid back, dark...) come from **400+ versioned rules** mapping Discogs styles and genres to moods, stored in the `tag_mood_rules` table. The list is versioned in [`tag_mood_rules.py`](vinylkeeper_back_legacy_old_api/app/data/tag_mood_rules.py) and reviewed like code, and the scoring is a pure function in [`moods.rs`](vinylkeeper_api/crates/domain/src/moods.rs).

**Why no LLM at runtime?** The structured data was already there. Rules are deterministic, explainable and free, and the "Spinning now" queries are indexed SQL running in **under 4 ms** for the largest collection (measured with `EXPLAIN ANALYZE` on production data). No per-user AI cost, no latency, no user data sent to a third party. An LLM remains an optional offline enrichment step, and user or LLM moods would always take precedence over rules (`user` > `llm` > `rule`).

Other details:
- **Copies and pressings**: a Discogs master groups every pressing of a work. Collection grids, counters, Spinning now and the dashboard all count works, so a record never shows twice, while each physical copy lives in its own table with its own condition.
- **Reissues are dated correctly**: a 2019 pressing of *Kind of Blue* is filed under the 1950s, thanks to the master release year.
- **Resilient to Discogs rate limits**: requests are throttled with backoff, and a nightly job catches up anything that failed.

### Security
- JWT (RS256) in **HttpOnly cookies**, with refresh tokens and **CSRF double-submit** protection
- Refresh tokens are tied to a session: they rotate and can be revoked
- Argon2 password hashing
- Image proxy with a domain allowlist and size limits (SSRF protection)

### Architecture

```mermaid
flowchart LR
    Web["React + TypeScript<br/>(web)"] --> API
    App["Android and iOS apps<br/>(Capacitor)"] --> API
    API["Rust API (Axum)<br/>routes, services, repositories"] --> DB[("PostgreSQL")]
    API -- "search, enrichment" --> Discogs["Discogs API"]
    Cron["Nightly jobs"] -- "enrich-albums, refresh-rates" --> API
```

- **Backend**: Rust with [Axum](https://github.com/tokio-rs/axum) and [SQLx](https://github.com/launchbadge/sqlx), in a workspace of four crates whose dependencies point inwards:
  - [`domain`](vinylkeeper_api/crates/domain): pure business rules (moods, Spinning now, collections), no I/O;
  - [`application`](vinylkeeper_api/crates/application): the services, written against traits so they are tested with fakes;
  - [`infrastructure`](vinylkeeper_api/crates/infrastructure): the only layer touching the outside world, with SQLx repositories, the Discogs client, mail and JWT;
  - [`api`](vinylkeeper_api/crates/api): Axum routes and extractors, session and CSRF checks, logs, and the jobs run from the same binary.
- **Migrations**: plain SQL files in [`migrations/`](vinylkeeper_api/migrations), applied by `vinylkeeper-api migrate`.
- **Frontend**: React 19, TypeScript in strict mode, TanStack Query, MUI, custom hooks for data logic.
- **Quality**: unit tests of the services with fakes, plus real-database tests of the repositories and routes on the backend; Vitest and Testing Library on the frontend. `cargo fmt`, `clippy -D warnings` and ESLint keep the style. GitHub Actions runs all of them on every push, the real-database tests included, on a freshly migrated PostgreSQL.
- **Deployment**: continuous deployment of the API to a Linux VPS with Docker Compose, migrations applied before the new container starts; the web app is deployed by Netlify.

### From FastAPI to Rust

The API was first written in Python with FastAPI, SQLAlchemy and Alembic. It was rewritten in Rust and went live on **8 December 2026** with no change for users: same routes, same JSON, same cookies and tokens, same database. The web and mobile apps did not change a line.

- **Rewritten route by route**, in slices, keeping the layered design (endpoints, services, repositories).
- **Checked against the old API**: 1,777 recorded request and response pairs replayed against both backends, then 4,631 real read requests mirrored on a copy of the production data, all with identical answers.
- **Same database**: the first SQLx migration is the schema Alembic had reached, so production switched over without moving any data, and existing sessions stayed valid.
- **The nightly jobs** (Discogs enrichment, exchange rates) are now subcommands of the API binary.
- **What Rust brings here**: types and SQL checked at compile time, one small self-contained binary, and a low memory footprint on a shared VPS.

The Python API is kept for reference in [`vinylkeeper_back_legacy_old_api`](vinylkeeper_back_legacy_old_api). It is no longer maintained or deployed.

### Continuous integration and deployment

```mermaid
flowchart LR
    Push["git push"] --> CI
    subgraph CI["GitHub Actions"]
        Back["Rust API<br/>fmt, clippy, tests"]
        Front["Web app<br/>ESLint, tsc, Vitest"]
    end
    Back -- "green, on main,<br/>API changed" --> Deploy["SSH, forced command"]
    Deploy --> VPS["VPS<br/>pull, rebuild,<br/>migrations, health check"]
    Push --> Netlify["Netlify<br/>web app"]
```

- **Every push and pull request** runs the backend and frontend suites in parallel, the real-database tests included, on an empty PostgreSQL migrated first ([workflow](.github/workflows/ci.yml)). A failing API suite blocks the API deployment: production keeps the last version that passed.
- **The API deploys itself** when `main` changes under `vinylkeeper_api/`: a `git pull`, a Docker rebuild, the sqlx migrations, and a health check that fails the run if the API does not answer.
- **Least privilege**: GitHub holds an SSH key restricted by a forced command on the server. Whatever it asks, it can only run the deployment script: no shell, no tunnel. The server is pinned by its host key, and the script lives outside the repository, so no commit can change what the deployment key is allowed to run.
- **One deployment at a time**, and a push that only touches the web app leaves the API running.
- **The iPhone app can be built on a macOS runner** ([workflow](.github/workflows/ios-build.yml)), started by hand while the iPhone app is paused: a build without signing and a launch in the simulator.

## Getting started

### Prerequisites
- [Rust](https://www.rust-lang.org/tools/install), installed with rustup (the version is pinned in [`rust-toolchain.toml`](vinylkeeper_api/rust-toolchain.toml))
- [Node.js](https://nodejs.org/) and npm
- [PostgreSQL](https://www.postgresql.org/) 17, for example with [Docker](https://docs.docker.com/)
- A free [Discogs API token](https://www.discogs.com/settings/developers)

### Backend

```bash
git clone https://github.com/quentingenet/vinylkeeper.git
cd vinylkeeper/vinylkeeper_api
```

1. Create `.env.development` from [`.env.template.contributors`](vinylkeeper_api/.env.template.contributors) (database, SMTP, Discogs token...). The API reads its settings from the environment only and opens no file.
2. Generate the RSA key pair used to sign JWTs:
   ```bash
   mkdir -p keys
   openssl genrsa -out keys/private_key.pem 2048
   openssl rsa -in keys/private_key.pem -pubout -out keys/public_key.pem
   ```
3. Load the settings, create the database schema and start the API:
   ```bash
   set -a && . ./.env.development && set +a
   export JWT_KEYS_DIR=keys
   cargo run -p vinylkeeper-api -- migrate
   cargo run -p vinylkeeper-api
   ```

The API runs at **http://localhost:8000**, and `/health` answers once it is up.

Optional, to fill in Discogs metadata and moods for existing records:
```bash
cargo run -p vinylkeeper-api -- enrich-albums --dry-run   # what would be done
cargo run -p vinylkeeper-api -- enrich-albums             # fetch Discogs metadata, then assign moods
cargo run -p vinylkeeper-api -- refresh-rates             # today's EUR/USD rate (ECB), for the collection value
cargo run -p vinylkeeper-api -- --help                    # every subcommand and option
```

### Frontend

```bash
cd vinylkeeper/vinylkeeper_front
npm install
npm run dev
```

Open **http://localhost:5173**. The API URL is set in [`.env.development`](vinylkeeper_front/.env.development).

### Android app

The Capacitor project is in [`vinylkeeper_front/android`](vinylkeeper_front/android). You need Java 21, the Android SDK and a phone with USB debugging on.

```bash
cd vinylkeeper/vinylkeeper_front
npm run development:mobile
```

The API URL comes from `.env.mobile`. Icons and splash screens are generated from [`resources/`](vinylkeeper_front/resources) with `npm run assets:android`. Release builds are signed with a private key that is never part of the repository.

### iPhone app (in progress)

The Xcode project is in [`vinylkeeper_front/ios`](vinylkeeper_front/ios). It needs a Mac with Xcode (`npm run mobile:ios:prod`).

### Tests

```bash
cd vinylkeeper_api && cargo test
cd vinylkeeper_front && npm run test
```

The unit tests need no database and no settings.

The real-database tests run against an empty PostgreSQL migrated first, as in the CI. Each test makes its own records under its own names and cleans up after itself. [`tools/test_db.sh`](vinylkeeper_api/tools/test_db.sh) starts a throwaway PostgreSQL 17 with Podman and migrates it:

```bash
cd vinylkeeper_api
tools/test_db.sh
TEST_DATABASE_URL=postgresql://test:test@127.0.0.1:55432/vinylkeeper_test cargo test
```

Without `TEST_DATABASE_URL`, the real-database tests are skipped and the other tests still run.

## Contributing

Contributions are welcome:

1. Fork the repository.
2. Create a feature branch from `main` (`git checkout -b feat/amazing-feature`).
3. Run the tests and linters (`cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `npm run test`, `npm run lint`).
4. Open a Pull Request.

## Credits

Data provided by [Discogs](https://www.discogs.com).

This application uses Discogs’ API but is not affiliated with, sponsored or endorsed by Discogs. ‘Discogs’ is a trademark of Zink Media, LLC.

## License

VinylKeeper is released under the [GNU GPL v3](LICENSE). You are free to use, study, share and modify it, as long as modified versions stay free under the same license.

## Author

**Quentin Genet**, full stack developer (React, TypeScript, Rust, FastAPI, PostgreSQL).

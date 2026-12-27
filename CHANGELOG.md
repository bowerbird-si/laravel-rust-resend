# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.4.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5).

### Migration from 0.3
Update your dependencies in `Cargo.toml`.
Before:

```toml
[dependencies]
laravel-rust = { version = "0.5", default-features = false }
laravel-rust-resend = "0.3"
```

After:

```toml
[dependencies]
laravel-rust = { version = "0.7", default-features = false }
laravel-rust-resend = "0.4"
```

If you use only `laravel-rust-resend-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-23

Requires `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The README's status line, which said the package was not released.
- The install commands and requirement lines in the README and the guides name the current versions.

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = { version = "0.4", default-features = false }
laravel-rust-resend = "0.2"
```

After:

```toml
[dependencies]
laravel-rust = { version = "0.5", default-features = false }
laravel-rust-resend = "0.3"
```

If you use only `laravel-rust-resend-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).

### Migration from 0.1

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-resend = "0.1"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-resend = "0.2"
```

If you use only `laravel-rust-resend-core`, update it to `"0.2"`. The core crate remains independent of Laravel.

## [0.1.0] - 2026-12-15

Requires `laravel-rust` 0.3 (Rust 1.99+, edition 2024).

### Added

- **`laravel-rust-resend-core`:** Framework-free async Resend API client covering all 18 services from `resend/resend-php` v1.20.0 (emails, batch, scheduled sends, attachments, receiving, domains, API keys, audiences, contacts, broadcasts, templates, webhooks, segments, topics, events, automations, logs, suppressions, inboxes, and usage), plus constant-time Svix HMAC-SHA256 webhook signature verification.
- **`laravel-rust-resend`:** Laravel for Rust 0.3 adapter with `ResendServiceProvider`, `Resend` facade, typed `ResendConfig`, `ResendTransport` (`resend` mail driver supporting `IdempotencyKey`, `ScheduledAt`, hosted templates, topics, inline images, and calendar attachments), `VerifyWebhookSignature` middleware, and signed webhook routing dispatching all 37 typed event structs.
- **Security hardening:** Secret redaction in `Debug`/`Display`/errors (`SensitiveResponse` on credential-bearing endpoints), redirect blocking, email header injection checks, attachment encoding/size/URL bounds, bounded upstream API responses and batches, fail-closed webhook defaults, HTTP 415 form rejection, and a crate-private middleware gate.
- **Conformance and fuzzing:** Deterministic PHP 8.5 oracle (`conformance/php/`) generating 234 fixtures across `resend/resend-laravel` v1.7.0 and `resend/resend-php` v1.20.0 (`full` parity: 38 covered, 6 documented divergences), plus three `libFuzzer` targets and a threat model.

# CommonSafe

CommonSafe is an experimental cross-platform password vault project built around a Rust core and native client shells. Development focuses on clear security boundaries, interoperability with the KDBX format, and verifiable behavior.

**Status: pre-release development.** This is not yet qualified as a primary vault, has not completed an independent security audit, and should not be used to hold real credentials. Experimental workflows operate on explicitly fictional test fixtures. See the [implementation plan](PLAN.md) for remaining validation and the [code quality policy](docs/code-quality.md) for current checks.

## Development

- Rust core: pinned toolchain in `rust-toolchain.toml`.
- Apple client: see the [Apple build and test guide](apple/README.md) and [client integration](docs/client-integration.md).
- Windows client: see [Windows README](windows/README.md).
- Verification: the [code quality policy](docs/code-quality.md) and GitHub Actions workflows define the current automated checks.
- Compatibility: see [KDBX compatibility](docs/kdbx-compatibility.md).
- Distribution: see the [release readiness checklist](docs/release-readiness.md).

## Security

See [SECURITY.md](SECURITY.md) for responsible reporting. Do not share passwords, real vault files, personal data, or keys in issue reports.

## License

This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

The [MPL 2.0 license](LICENSE) applies to CommonSafe's original source code, build scripts, tests and documentation in this repository, except where a different license is identified. Third-party source and material retain their applicable notices and licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). No rights to the CommonSafe name or logos are granted by the source license.

See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution terms and release-source expectations.

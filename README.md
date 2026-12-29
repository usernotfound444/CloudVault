# CloudVault

CloudVault is a local-first Windows desktop application for backing up files to cloud storage, verifying their contents, and restoring snapshots. Built with Tauri 2, Rust, React, TypeScript, Tailwind CSS, and SQLite by B D Chandan Behera for Chandan Labs.

![CloudVault overview](docs/screenshots/overview.png)

## Download

Download the Windows x64 NSIS installer and `SHA256SUMS.txt` from the [v1.0.0 release](https://github.com/usernotfound444/CloudVault/releases/tag/v1.0.0). The installer is unsigned. Windows may display a SmartScreen warning.

Verify the downloaded file in PowerShell.

```powershell
Get-FileHash .\CloudVault_1.0.0_x64-setup.exe -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Compare the complete hash with the matching line in the checksum file. Install on Windows 11 x64 with Microsoft Edge WebView2 Runtime available.

## What is included

- Connect multiple accounts using Google Drive, OneDrive, Dropbox, S3-compatible storage, or WebDAV adapters.
- Create manual or scheduled jobs from files and folders. Completed snapshots reuse verified content and preserve historical manifests.
- Read cloud objects back and compare their SHA-256 hashes before committing a snapshot.
- Restore selected files to another folder or, for locally created snapshots, their original locations. Choose keep both, skip, or explicitly approve replacement.
- Review cleanup candidates individually. Cleanup rechecks the manifest, remote content, local content and protected paths, then uses the Windows Recycle Bin.
- Optionally encrypt file contents and manifests with XChaCha20-Poly1305. Export a password-protected recovery key before relying on encrypted backups.
- Browse provider metadata, inspect local storage, monitor active jobs, and export snapshot reports as CSV or JSON.

The desktop uses Windows Credential Manager for account credentials and encryption keys. Local database records are authenticated and encrypted with a key held in Credential Manager. CloudVault sends no telemetry.

## Getting started

1. Install CloudVault and open **Cloud Accounts**.
2. Register a provider application or enter your storage endpoint and credentials. See [provider setup](docs/PROVIDER_SETUP.md).
3. Create a job in **Backup Manager** and review its sources and destination.
4. Run the job. A snapshot appears in **Backup History** after verification succeeds.
5. Use **Recovery Center** to restore files. Export recovery keys in **Security & Settings** for encrypted jobs.

CloudVault never propagates local deletions to cloud storage. Cleanup requires a separate review and approval. Cloud storage fees and provider quotas remain the account owner's responsibility.

## Screenshots

![Cloud accounts](docs/screenshots/cloud-accounts.png)

![Backup safety guide](docs/screenshots/safety-guide.png)

These screenshots show the running Windows application with a clean local profile.

## Build and test

Install Node.js 22 or newer, Rust stable with the MSVC target, Visual Studio C++ Build Tools, and WebView2 Runtime. Tauri's Windows bundler obtains the NSIS components when needed.

```powershell
npm ci
npm run lint
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
./scripts/build-release.ps1
```

For development use `npm run tauri -- dev`. The [Windows workflow](.github/workflows/windows.yml) runs tests and builds an installer on GitHub Actions. See [testing](docs/TESTING.md) for results and benchmark instructions and [release verification](docs/RELEASE_VERIFICATION.md) for the installer hash.

## Recovery and security

Read the [backup format](docs/BACKUP_FORMAT.md) and [threat model](docs/SECURITY.md). The standalone [recovery tool](tools/recover.py) can inspect and restore a downloaded snapshot after the original database is lost. Encrypted snapshots also require the exported recovery key and password.

See the [user guide](docs/USER_GUIDE.md), [recovery guide](docs/RECOVERY_GUIDE.md), [architecture](docs/ARCHITECTURE.md), and [privacy policy](docs/PRIVACY.md) for more detail.

## Limitations

- Live provider integration has not been validated with real accounts for this release. OAuth app registration and consent are required. Provider policies and permissions can affect access.
- Transfers run sequentially per job. Google Drive, OneDrive, Dropbox and S3 use upload sessions or multipart uploads. WebDAV uses a single streaming PUT and restarts after interruption. Downloads restart when interrupted.
- Windows schedules run in the signed-in user's session. AC-only scheduling is supported. Network-cost rules, bandwidth limits, configurable retention and automated cloud pruning are not implemented.
- Each job has one destination. Configure separate jobs for redundant copies. The application keeps historical cloud objects until the account owner removes them.
- The desktop provides manual restore and cleanup review. CloudVault has no guarantee against compromised cloud credentials, malicious local software, or provider-side data loss.
- The installer is unsigned. No license has been selected for this project.

# CloudVault 1.0.0

Windows 11 x64 preview of CloudVault, a local-first cloud backup and recovery utility.

## Included

- Google Drive, OneDrive, Dropbox, S3-compatible and WebDAV adapters.
- Manual and Windows-scheduled backup jobs, verified snapshots and content reuse.
- Selective recovery, optional authenticated encryption and portable recovery keys.
- Reviewed local cleanup through the Windows Recycle Bin.
- A standalone recovery utility and application screenshots in the source repository.

## Installation

Download `CloudVault_1.0.0_x64-setup.exe` and `SHA256SUMS.txt`. Compare the installer hash using `Get-FileHash -Algorithm SHA256` before running it. The installer is unsigned and Windows may show a SmartScreen warning. WebView2 Runtime is required.

## Validation and limitations

This release is marked as a prerelease because live cloud-account validation is still outstanding. The adapters require your own provider credentials and OAuth registrations. WebDAV uploads restart after interruption. Jobs run sequentially and use one destination each. Automatic cloud pruning, bandwidth limits and network-cost scheduling are unavailable. Review the [test record](docs/TESTING.md) and [provider setup](docs/PROVIDER_SETUP.md) before relying on the application for important data.

Keep an independent backup and export a recovery key for each encrypted job. Existing cloud objects are retained until removed by the account owner.

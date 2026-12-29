# Recovery guide

## Recover on another computer

Install CloudVault, configure the same provider account and OAuth application, then open Recovery Center and discover backups. For encrypted snapshots, import the matching recovery key using its password before discovery or restore. Select a fresh destination and verify representative files after restoration.

## Recover without the desktop application

Download the desired manifest and the provider's `Backups` folder with original object filenames. Follow the [standalone recovery instructions](BACKUP_FORMAT.md#standalone-recovery). The Python tool verifies each file before placing it in a fresh destination.

## Disaster preparation

Keep independent copies of recovery keys and passwords, record the provider account and application registration, and periodically test restoration. Losing both the local key and its exported copy can make encrypted data unrecoverable. Unencrypted manifests do not authenticate themselves on a new computer.

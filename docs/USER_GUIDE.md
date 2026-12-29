# User guide

## Create a backup

Install the Windows x64 package and verify its checksum. Open Cloud Accounts and follow [provider setup](PROVIDER_SETUP.md). In Backup Manager, select source files or folders and a destination. Enable encryption if desired, then save and run the job. A snapshot appears in Backup History after verification.

For encrypted jobs, export and verify the recovery key in Security & Settings. Store the key and password separately in a secure location. Test a restore before depending on the backup.

## Schedule and restore

Set an interval in the job settings to register a Windows task. Scheduled jobs require a signed-in Windows session. AC-only jobs wait for an eligible scheduled run when the computer is on battery.

Open Recovery Center, choose a snapshot and select the files to restore. Choose a destination and a conflict policy. Restoring to original locations is available for snapshots created on this computer. Use Discover Backups after reconnecting an account on a new installation.

## Clean up local files

Open Smart Cleanup and review candidates individually. The app rechecks the local file and remote copy before sending approved files to the Recycle Bin. Protected paths are excluded. Keep an independent backup and confirm that the Recycle Bin is suitable for the volume before cleaning up.

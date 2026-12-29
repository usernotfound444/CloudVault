# Architecture

The React interface invokes Tauri commands in the Rust process. Tokio runs network operations and background work. Blocking filesystem scans and hashing are moved off the asynchronous command path.

The provider layer implements Google Drive, OneDrive, Dropbox, S3-compatible storage and WebDAV. Each adapter supplies folder operations, listing, upload and download. The backup engine writes uniquely named objects, reads them back for verification, and commits a manifest after all required objects succeed. Unchanged content may reuse a verified object.

SQLite stores encrypted record bodies and checkpoints. Windows Credential Manager holds the local database key, provider credentials and encryption keys. The scheduler registers Windows tasks for the signed-in user. The tray exposes common controls.

Restore validates relative paths, downloads objects to temporary files and verifies plaintext hashes before writing destinations. Cleanup separately checks local and remote content and sends approved candidates to the Recycle Bin. See [security](SECURITY.md) and [backup format](BACKUP_FORMAT.md).

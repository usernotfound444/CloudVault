# Backup format and recovery

CloudVault creates a visible `CloudVault/Backups` collection for immutable objects and a `CloudVault/Manifests` collection for snapshot manifests. Each object has a random UUID followed by `.cvobj`. Each manifest is named with its snapshot UUID and `.cvmanifest`. Provider item identifiers are recorded alongside object names.

## Manifest version 1

An unencrypted manifest is UTF-8 JSON. It includes `format`, `id`, `jobId`, `jobName`, `accountId`, `created`, `keyId`, `entries`, `skipped`, and `verified`. Each entry includes a safe relative `path`, byte `size`, modification time in milliseconds, plaintext `sha256`, `objectId`, and `objectName`. Root labels include a numeric index to distinguish selected sources.

The application commits the manifest after all required objects have been read back and verified. It reads the manifest back and checks its SHA-256 before recording the snapshot locally. Failed attempts can leave unreferenced remote objects. No automatic remote deletion occurs.

Encrypted manifests contain a JSON envelope with `version`, `keyId`, `nonce`, and `data` fields. Binary fields use standard Base64. The manifest is encrypted and authenticated with XChaCha20-Poly1305 and associated data `CloudVault manifest v1:<keyId>`.

## Encrypted objects

An encrypted object begins with the eight bytes `CVENC001` and a random 16-byte nonce prefix. Each chunk is preceded by a four-byte big-endian ciphertext length. Plaintext chunks are at most 1 MiB. The 24-byte nonce consists of the prefix and an eight-byte big-endian chunk index. Associated data is the index followed by one byte that is 1 for the final empty chunk and 0 otherwise. The final authenticated empty chunk detects truncation.

Recovery key files are JSON containing `version`, `id`, `salt`, `nonce`, and `data`. The random 32-byte job key is encrypted with XChaCha20-Poly1305 under an Argon2id password-derived key. Version 1 uses 19 MiB memory, two iterations, parallelism one, and a 16-byte salt. Associated data is `CloudVault recovery v1:<id>`.

## Standalone recovery

1. Download the desired manifest and the contents of the provider's `Backups` folder, preserving object filenames.
2. For encryption, obtain the matching exported `.cvkey` file and its password. Install the optional dependencies with `python -m pip install -r tools/requirements-recovery.txt`.
3. Inspect the manifest first.

```powershell
python tools/recover.py --manifest snapshot.cvmanifest --objects .\Backups
python tools/recover.py --manifest snapshot.cvmanifest --objects .\Backups --key-file recovery.cvkey --restore --destination .\Restored
```

Omit `--key-file` for unencrypted snapshots. The tool verifies each file before publishing it to the destination and refuses to overwrite existing files. Use a fresh destination. For cloud-provider folders that rename downloads, preserve the original object names.

CloudVault can also discover manifests from a connected account in Recovery Center. Import the recovery key first for encrypted snapshots.

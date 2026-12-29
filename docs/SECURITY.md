# Security and safety

CloudVault stores credentials and random encryption keys in Windows Credential Manager. SQLite record bodies and checkpoint bodies are authenticated and encrypted with a local key. Job IDs, record types, hashed checkpoint paths, content hashes, timestamps and audit action identifiers can remain visible in the database. Local database backups require the corresponding Windows credential.

## Threat model

| Threat | Measures and remaining risk |
| --- | --- |
| Credential theft | Tokens are kept in Credential Manager and OAuth uses PKCE and a state check. Malware running as the same user may still access credentials. |
| Compromised cloud account | Snapshot objects are versioned by unique names and local deletion never deletes cloud data. An attacker with cloud access can still modify or delete objects. Keep independent backups. |
| Corrupt or changed data | Uploaded and restored files are checked with SHA-256. Encrypted files and manifests use authenticated encryption. Unencrypted manifests lack cryptographic authentication on a new computer. |
| Interrupted transfers | Upload sessions and verified file checkpoints are persisted. A snapshot is committed only after all required objects and the manifest have been verified. Orphaned uploads may remain. |
| Malicious filenames | Restore rejects traversal, reserved Windows names, links and junctions. Paths are validated again before writing. A hostile process with write access can still race filesystem checks. |
| Accidental cleanup | Cleanup is opt-in, revalidates content, excludes protected paths and uses the Windows Recycle Bin. It requires an exported and verified recovery key for encrypted snapshots. |
| Local ransomware | Historical snapshots and separate destinations may help recovery. CloudVault cannot guarantee protection against malware or an attacker with cloud credentials. |

Recovery keys and their passwords must be kept separately in a secure location. Losing both the local key and recovery material can make encrypted backups inaccessible. Ordinary unencrypted backups are visible to the storage provider.

Report security concerns privately to the repository owner through an available GitHub private reporting channel. Avoid posting credentials or personal filenames in public issues.

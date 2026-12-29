# Threat model

CloudVault trusts the signed-in Windows user and the local operating system. Cloud providers, downloaded manifests and remote objects can fail or be modified. Restore paths are validated and file contents are verified before publication to the destination.

The application protects encrypted contents and manifests with authenticated encryption. Windows Credential Manager protects local secrets at rest. A process running as the same user, a compromised operating system, or an attacker controlling both the cloud account and recovery material can defeat these protections.

Unencrypted manifests discovered on a new computer have no independent authentication. Verify their origin before restoring. Cloud deletion, provider outages and lost recovery keys can cause permanent data loss. Maintain independent copies and periodically test recovery.

See [security and safety](SECURITY.md) for controls and remaining risks.

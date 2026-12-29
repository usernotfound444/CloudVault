# Release verification

## CloudVault 1.0.0

The Windows x64 NSIS installer was built from the release source with local user paths remapped. Its SHA-256 is:

```text
08f1c139281df3adfae4893ed5beb746ce4c27aac347612749bfc56ee2b270b8  CloudVault_1.0.0_x64-setup.exe
```

The installer is 3,670,278 bytes and is unsigned. The installed application launched on Windows 11 x64, and the uninstaller removed the executable. The release executable was checked for the local user profile path.

See [test results](TESTING.md) for automated checks and local benchmark details. Live cloud-account validation remains outstanding, so this release is a prerelease. Verify downloaded files against the accompanying `SHA256SUMS.txt`.

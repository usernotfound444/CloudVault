# Test record

## Windows validation

Local testing used Windows 11 Home x64 build 26300 on an Intel Core i5-13420H. The debug desktop application launched and its Overview, Cloud Accounts and safety guide screens were inspected. Screenshots in `docs/screenshots` were captured from the running app with a clean profile.

The Rust library suite passed 13 tests, with two explicitly ignored tests used separately for benchmarking and recovery fixtures. A local WebDAV test server exercised interrupted upload retry, encrypted backup, content reuse, discovery on a fresh database, restore conflict handling and rejection of tampered content. This server is a test fixture. No live cloud account was validated.

The two frontend tests, ESLint, TypeScript and the Vite production build passed. Cargo formatting and Clippy completed. Clippy reported warnings, including test-only unused functions and minor style suggestions. The Windows release build produced an x64 NSIS installer. A temporary current-user installation launched the CloudVault window successfully, and the uninstaller removed the executable. The installer signature check reported NotSigned.

The standalone Python recovery tool restored a Rust-generated encrypted fixture and matched its original bytes. Wrong passwords and unsafe paths were rejected.

## Local benchmark

One run of the unoptimized Rust test profile processed a synthetic 64 MiB file. SHA-256 took 1,497 ms, encryption took 13,720 ms, and decryption to a sink took 12,924 ms. These are local debug-profile measurements, with no network transfer. They do not estimate release-build or cloud throughput.

Reproduce the measurement with `cargo test --manifest-path src-tauri/Cargo.toml --lib benchmark_local_io -- --ignored --nocapture`.

## Remaining validation

Test real provider consent, quotas, uploads, interruption and restore with disposable accounts before relying on CloudVault for important data. Validate scheduled tasks and Recycle Bin behavior on the intended machine and volume. GitHub Actions runs the Windows test and packaging workflow on pushes and pull requests.

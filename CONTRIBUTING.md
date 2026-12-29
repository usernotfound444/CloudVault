# Contributing

Use Node.js 22 or newer, Rust stable and the Windows MSVC build tools. Follow the build instructions in [README](README.md). Run `npm test`, `npm run build`, `cargo fmt --manifest-path src-tauri/Cargo.toml --check`, and `cargo test --manifest-path src-tauri/Cargo.toml --lib --locked` before submitting changes.

Use synthetic files and local test servers for automated tests. Never commit credentials, recovery keys, personal filenames or real user data. Changes to backup, restore or cleanup behavior should include integrity and failure-path tests. Describe any provider validation performed and any remaining limitations in the change request.

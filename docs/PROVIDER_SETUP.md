# Provider setup

CloudVault asks for your own provider configuration. Never put credentials, tokens, recovery passwords, or exported keys in the repository.

## Google Drive

1. In Google Cloud Console, enable the Google Drive API and configure the OAuth consent screen.
2. Create an OAuth client of type **Desktop app**. Enter the client ID and its desktop client secret when requested in CloudVault.
3. Select **Authorize in browser** and grant access. CloudVault uses a loopback callback on a random port, PKCE, offline access, and the `drive.file` scope.
4. In testing mode, add the intended account as a test user. Publishing an OAuth app for other users may require Google's review. Review the current consent and token policies before distribution.

The app creates a visible `CloudVault` folder with `Backups` and `Manifests` subfolders. Drive's file-specific scope limits visibility to app-authorized files. Use the same OAuth app and account when recovering on another computer.

Reference: [Google desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app) and [Drive uploads](https://developers.google.com/workspace/drive/api/guides/manage-uploads).

## OneDrive

Register a public desktop application in Microsoft Entra, enable the intended account types, and configure a mobile and desktop redirect URI using `http://localhost/callback`. The application uses a random loopback port and requests delegated `Files.ReadWrite`, `User.Read`, and `offline_access`. Enter the application client ID and authorize in the browser. Tenant policy may require administrator consent.

Reference: [Microsoft redirect URIs](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url) and [Graph upload sessions](https://learn.microsoft.com/en-us/graph/api/driveitem-createuploadsession).

## Dropbox

Create a Dropbox scoped app with the required file metadata, content read/write, and account information permissions. Choose App Folder access when it meets your needs. Register the exact redirect URI `http://localhost:53682/callback` and enter the app key as the client ID. Port 53682 must be available. The app uses PKCE and requests offline access.

Reference: [Dropbox OAuth](https://docs.dropboxapi.com/dropbox-api/docs/oauth).

## S3-compatible storage

Enter an HTTPS endpoint, bucket, region, access key ID and secret access key. The adapter uses path-style requests and AWS Signature Version 4. Grant access to list the bucket and read/write objects within the CloudVault prefix. Temporary session credentials and virtual-hosted-only endpoints are unsupported. Provider billing may apply to requests, egress, and abandoned multipart uploads.

Reference: [S3 multipart uploads](https://docs.aws.amazon.com/AmazonS3/latest/userguide/mpuoverview.html).

## WebDAV

Enter an HTTPS endpoint and credentials for a writable collection. The server must support PROPFIND, MKCOL, PUT and GET. Quota is shown when the server returns the WebDAV quota properties. Uploads restart from the beginning after an interruption.

## Disconnecting

Remove jobs using an account before disconnecting it. Existing cloud files remain. Google authorization is revoked during disconnect. For other providers, remove the app's access in the provider's account settings if desired.

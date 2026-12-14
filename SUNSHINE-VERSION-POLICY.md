# Sunshine version policy

Moonlight Universal uses exact Sunshine release tags and SHA-256 package hashes in `sunshine-lock.json`.

The desktop app's private downloader, the host connector's private-download version check, and the desktop package workflow all read this same lock. The app verifies the downloaded package checksum before unpacking or installing it. The CI workflow also verifies bundled packages before creating installers.

A newer upstream Sunshine commit or release does not change an existing Moonlight Universal build or its private downloader. Sunshine upgrades happen only when the platform entries in `sunshine-lock.json` are deliberately changed to a tested release and matching official asset checksum. Never use a `latest` release URL or fetch an unpinned commit at runtime.

Some platforms may remain on an older pinned release when a newer Sunshine release does not publish a matching installer for that platform.

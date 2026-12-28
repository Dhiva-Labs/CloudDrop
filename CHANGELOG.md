# Changelog

## 1.0.0 — 2026-12-29

The first stable release. It went through a review of everything that touches your files, in
the cloud and on your computer, and fixes what that found. Settings, sign-ins and the list of
uploaded files carry over from 0.3.1; there is nothing to do after the update. (0.3.2 was never
released; its changes are here.)

- **Changes made in the cloud are kept.** When a file was edited in the cloud and then on your
  computer, the cloud's version is kept before yours replaces it: pinned on Google Drive, as
  "name (replaced DATE)" elsewhere. Another file that has the name an upload needs is moved
  aside, never replaced. On clouds that report no checksum (Nextcloud, WebDAV, SFTP,
  MEGA), an edit that leaves a file over 8 MB at exactly the same size can't be noticed.
- **A name used again right after a rename** no longer mixes up the old and the new item.
- **An unplugged drive isn't an emptied folder.** When the folder CloudDrop uploads is missing,
  it says so and waits; before, everything in it was listed as cloud-only.
- **Downloading back never replaces a file** you saved under that name meanwhile, and a download
  that was cut short is refused.
- **Links are not followed**: what a symbolic link in your folder points to is neither uploaded
  nor freed.
- **Folders deleted or trashed in the cloud** are made again when you add files to them.
- **Slow connections**: a part of a file may take 10 minutes to send instead of 2, so uploads
  finish on lines slower than about 0.5 Mbit/s.
- **Files with a date in the future** (from a camera, or a clock that was wrong) are uploaded.
- **Automatic space saving** goes on past files that are kept or can't be checked.
- **Windows**: opening a freed file that was changed in the cloud no longer gives an incomplete
  copy; a file another program has open is tried again by itself; large selections can be
  downloaded or freed at once.
- **Clearer messages**: why uploading can't start, settings that can't be read, and clouds a
  build can't sign in to, which are greyed out in the setup assistant.
- **Stricter checks** in the sign-in, the setup and the handling of files, and access to
  CloudDrop's own data for your user only.
- **Snap**: signing in to Google Drive, OneDrive and Dropbox is built in again; the last 0.3.1
  snap (revision 4) came without it. Sign-ins from before continue by themselves.
- **Updated libraries**, with fixes for known security problems in SQLite (the local list of
  files), the SSH code behind SFTP, the code that reads JSON and web addresses, and the
  D-Bus code behind the top-bar icon and notifications. The snap and the Debian package are
  built with Rust 1.101.
- **Fedora, RHEL, openSUSE and Arch packages** for x86-64 and arm64, repackaged from the
  Debian package CI builds: `.rpm`, `.pkg.tar.zst` and an AUR `clouddrop-bin` recipe. Each
  is installed on its distribution in CI, where the command line answers and the desktop
  app starts. Releases also carry the Debian packages themselves.

## 0.3.1 — 2026-10-21

OneDrive and Dropbox, ready to use.

- **OneDrive and Dropbox sign in out of the box** in the packaged builds (snap, PPA, Microsoft
  Store): they carry CloudDrop's own app registrations, so nobody has to bring a client id.
- **OneDrive uploads work on a real OneDrive.** OneDrive refused the upload request 0.3.0 sent
  (a size hint its documentation lists), so every upload failed with "Invalid request (400)".
  Found in the first test with a real account; Dropbox passed the same test unchanged.

## 0.3.0 — 2026-10-21

More clouds, several folders at once, a new look with a dark style, and ARM64.

- **More clouds (preview)**: besides Google Drive, CloudDrop can upload to OneDrive, Dropbox,
  a WebDAV server, Nextcloud, S3-compatible storage (AWS, Backblaze B2, Wasabi, R2, MinIO…),
  an SFTP server and MEGA. Choose one in the setup assistant. The same promises hold for every
  one: upload-only, nothing deleted in the cloud, and space freed only after the cloud copy is
  proved identical, by the provider's own hash or by downloading it. They are tested against
  fake servers (SFTP against a real OpenSSH) but not yet with real accounts, and OneDrive and
  Dropbox need app registrations before release builds can sign in
  ([docs/PROVIDERS.md](docs/PROVIDERS.md)).
- **Proton Drive (experimental)**, through Proton's own command-line app (`proton-drive`),
  which signs in and does the encryption. Only builds from source offer it (`./install.sh`
  turns it on with `CLOUDDROP_EXPERIMENTAL_PROVIDERS=1`); the PPA, snap and Store builds
  don't, until Proton opens its SDK to third-party apps. This is a third-party application not
  officially supported by Proton. Tested against a fake of Proton's CLI, not a real account
  yet ([docs/PROVIDERS.md](docs/PROVIDERS.md#proton-drive)).
- Command line: `clouddrop providers`, `setup --provider <id> --set … --secret …`, `check`;
  `login` signs in to whichever provider is set up.
- **Several folders, several clouds**: upload another folder to a cloud of its own, e.g.
  `~/CloudDrop` to Google Drive and `~/Work` to a Nextcloud (*Add Another Folder…* in the app,
  or `clouddrop connections add`). The window switches between them, the top-bar icon lists
  them all, each folder is its own cloud folder in File Explorer, and *Remove This Folder…*
  stops uploading one without deleting anything. Existing installations carry on unchanged.
- Command line: `clouddrop connections [add|remove]`, `--connection NAME` on every command,
  `status --all`.

- **Appearance**: Settings opens with a light or dark style (or the system's) and an accent
  color, in both apps; it applies at once and is the same for every folder (`theme` and
  `accent` in config.toml).
- New logo: a cloud on a sky-blue tile with a drop cut through it, on Linux, Windows, the
  Microsoft Store and the notification-area icons.
- Home: a status card in the logo's colours that shows overall progress, upload speed and
  time left while uploading, and the latest activity with *See All*.
- The status is on every screen: an icon in the header bar on Linux, a line under the logo
  in the navigation pane on Windows.
- Activity can show just uploads, freed space, downloads or problems.
- An empty folder in Files is a drop zone; *Free Up Space* has its own broom icon.
- About CloudDrop (main menu on Linux, Settings on Windows): version and links.
- Setup assistant: refreshed welcome page; on Windows, the steps are named.
- Linux and Windows on ARM64: CI builds and tests CloudDrop natively on arm64 as well as
  x64 (Linux tests, Debian package and snap; Windows engine, Cloud Files test, app and
  packages). Releases carry `CloudDrop-<version>-windows-arm64.zip` next to the x64 zip.
  `snap/snapcraft.yaml` and `debian/` now build for arm64, and the Microsoft Store
  package declares the processor architecture it was built for.
- Snap (strict, amd64 and arm64): the upload engine and the top-bar icon start with the
  desktop session as autostart apps, since a snap has no systemd user service, and the
  setup assistant's "start at sign-in" switches them on and off.
- Only one upload engine runs at a time: a second `clouddrop run` exits with "CloudDrop
  is already running" instead of uploading in parallel, and only one top-bar icon is
  shown when more than one CloudDrop process is running.
- The desktop app needs libadwaita 1.5 instead of 1.6 (GNOME 46), so it also runs on
  older desktops.

## 0.2.0 — 2026-10-15

CloudDrop for Windows.

- Windows 10 (version 1809 or later) and Windows 11. The CloudDrop folder is a File
  Explorer cloud folder, in the navigation pane with Explorer's own status icons:
  uploaded files get the green check; **Free up space** keeps a file listed with a
  cloud icon and downloads it again when you open it; **Always keep on this device**
  downloads cloud-only files back and protects them from automatic space saving.
  The same Drive checksum check applies before any local data is removed.
- Windows app in Fluent design: setup assistant, Home, Files, Activity and Settings,
  plus a notification-area icon with pause/resume. CloudDrop starts at sign-in.
- Free in the Microsoft Store, signed and with the CloudDrop Google client built in.
  The zip on GitHub is unsigned and needs your own Google client, like source builds.
- Command line: `clouddrop logout`; `status --json` also works before setup and
  reports `configured`, `config_error`, `paused` and `root_id`;
  `service status --json`; `reset-cloud` restarts the service itself.

## 0.1.0 — 2026-10-14

First release.

- Upload-only sync of `~/CloudDrop` to a `CloudDrop` folder in Google Drive, keeping
  the folder structure; local renames and moves are mirrored without re-uploading,
  edits become new versions, and local deletes never delete in Drive.
- Resumable uploads that survive network drops, restarts and crashes; no duplicate
  files or folders after a crash or a lost local database.
- Free Up Space by hand or automatically (right after upload or after 7/30/90 days),
  with "always keep on this computer" folders; local copies are removed only after
  Google Drive's checksum matches. Download cloud-only files back at any time.
- Desktop app: setup assistant, Home (status, Google storage, space freed), Files
  browser with search, filters, multi-select and drag & drop, Activity history and
  Settings.
- Top-bar status icon with pause/resume.
- GNOME Files integration: status emblems, a Google Drive column, and right-click
  actions.
- `clouddrop` command-line tool for everything above.
- Uses only the `drive.file` permission: CloudDrop sees just the files it creates.

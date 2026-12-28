CloudDrop for Windows
=====================

Install
  Double-click install.cmd. CloudDrop installs for your Windows user only (no
  administrator rights) into %LOCALAPPDATA%\Programs\CloudDrop, adds a Start
  menu entry and opens the setup assistant. Running install.cmd again upgrades.

Sign in
  Builds from GitHub have no Google sign-in key built in. In that case the setup
  assistant asks for one: pick the client_secret_....json you downloaded from
  Google Cloud for CloudDrop (the assistant shows how to make one). OneDrive and
  Dropbox need a client id of your own in this build (docs/PROVIDERS.md on
  GitHub); the Microsoft Store version has all three built in. Nextcloud, WebDAV,
  S3, SFTP and MEGA need nothing extra.

Using it
  - Put files in the CloudDrop folder (File Explorer > CloudDrop in the left pane).
    They upload to the CloudDrop folder in your cloud with the same folders.
  - Right-click a file > "Free up space": it stays listed with a cloud icon and
    downloads again when you open it. Deleting a file never deletes it in the cloud.
  - The CloudDrop icon in the notification area shows progress and can pause.

Uninstall
  Settings > Apps > Installed apps > CloudDrop > Uninstall. Nothing is deleted
  from your cloud. Files with a copy on this PC stay in the CloudDrop folder.

Smart App Control
  This build isn't signed. If Windows Smart App Control is on, it may refuse to
  run it; the Microsoft Store build is signed by Microsoft and isn't affected.

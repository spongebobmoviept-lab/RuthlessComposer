# Packages, updates, going back

| what | how | state |
|---|---|---|
| Linux `.deb` and portable `.tar.gz` | `linux/package.sh [folder]`, then `linux/test.sh <folder>` (an empty Debian without network) | tried |
| Windows `.zip` and `.tar.gz` | built on Linux with the same layout and tried on Windows; `windows/package.ps1` on a Windows computer | the script itself is not tried yet |
| macOS `.dmg` and `.tar.gz` | `macos/package.sh` on a Mac | tried |
| Launcher | `launcher/` (`cargo test` there) | tried on Linux |
| Keychain | `test-keychain.sh` (a private keychain, never yours) | tried on Linux |

There is one program: the window, and with `composer --mcp` the connection for an AI. Build the Linux package on the
oldest Linux it has to run on (Dec 25: in a container of Ubuntu 22.04; built on mini itself it needs glibc 2.43).

Nothing here uploads, installs or signs in anywhere.

## A release

1. Raise `version` in `app/Cargo.toml`: three numbers, nothing else.
2. Run the script of each system. Put the `.tar.gz` files in one folder and make one `SHA256SUMS` over all of them
   (`sha256sum *.tar.gz > SHA256SUMS`). The names stay as they are: the program looks for
   `composer-<version>-<system>-<processor>.tar.gz`.
3. Make a release in the private repository with the tag `v<version>`, those files, and what changed as its text.
   The program shows that text. Drafts and pre-releases are not offered.

## What is on the computer

```
<installed>/composer            the launcher
<installed>/app/composer-app    the version of the package, with app/VERSION, app/lib
~/.local/share/c4composer/app   choice, versions/<v>/      (Windows: %LOCALAPPDATA%\c4composer\app)
```

An update is unpacked next to the installed version, never over it, so it needs no administrator. The launcher starts
the chosen one. A new version is on trial for its first 30 seconds: if it stops with an error, the one before
starts right away and the Updates page says so. A newer package installed by hand wins over an older update.

The installed launcher is never replaced: it is what the shortcuts start, and its folder is often not writable. From 0.2.28 on
it hands over to the launcher that came with the version it starts, once that version passed its trial. The first time it
stays and watches; `launcher=<v> ok <sum of that file>` stands in `choice` when the program ran for 30 seconds or ended well, `bad` when not. With
`bad`, or when that launcher cannot be started, the installed one starts the program itself. A package of 0.2.27 or before does
not know this: the Updates page says so.

## GitHub

Signing in with a code needs a GitHub App (not an OAuth App: that would open every repository of the account).
Device flow on, permissions Contents and Issues: read and write, installed on the one repository. Its client id is public;
build with `COMPOSER_GITHUB_CLIENT_ID=<id>`, or put `"client_id"` in `~/.config/c4composer/field.json`. Without
it the page offers a fine-grained key for one repository instead.

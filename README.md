<div align="center"><img src="docs/banner.svg" width="100%" alt="tapeur"/></div>

<div align="center">

![Linux](https://img.shields.io/badge/Linux-d3869b?style=for-the-badge) ![Rust](https://img.shields.io/badge/Rust-7caea3?style=for-the-badge) ![libmpv](https://img.shields.io/badge/libmpv-f1e9da?style=for-the-badge)

</div>

**Tapeur** is a native Linux client for X. Read your timeline, reply in a thread, post photos from the clipboard and return to the same spot in your feed.

[Download v0.16.0](https://github.com/rainmuststay/tapeur/releases/download/v0.16.0/tapeur-v0.16.0-linux-x86_64.bin) · [All releases](https://github.com/rainmuststay/tapeur/releases) · [Build from source](#build)

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="install"></a>
<div align="center"><img src="docs/title-install.svg" alt="Install"/></div>

Download the Linux x86-64 binary, then run it from the download directory:

```sh
chmod +x tapeur-v0.16.0-linux-x86_64.bin
./tapeur-v0.16.0-linux-x86_64.bin --sample
```

The sample uses fictional accounts and local media. It does not connect to X or publish anything. Omit `--sample` to sign in.

**Runtime:** GTK4, WebKitGTK 6.0, libsoup 3, OpenSSL, libdbus and libmpv. Remembered sign-in needs an unlocked desktop Secret Service. Zenity is optional for choosing files. Embedded Messages expects Electron 44 at `/usr/lib/electron44/electron`.

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="signing-in-without-surprises"></a>
<div align="center"><img src="docs/title-sign-in.svg" alt="Sign in"/></div>

Open **Account → Sign in to X**. Complete sign-in on X's page. Tapeur restores the saved session on launch and shows the verified account at the bottom left. If restoration fails, use **Restore saved sign-in** or sign in again.

**Posting, liking and reposting take effect immediately** when connected. There is no second confirmation on X. Without a connected account, supported actions open on X for confirmation instead. If a request times out, check your profile before retrying.

The default connection does not require a paid developer account. Official API accounts are a separate opt-in in Account settings. X may charge the connected developer project for those requests.

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="what-it-does"></a>
<div align="center"><img src="docs/title-features.svg" alt="Features"/></div>

| Task | How it works |
|---|---|
| Browse | Home includes recommendations. Following is chronological. **Fetch new tweets** adds unseen posts above your reading position. Click the logo to return to the top of Home. |
| Search | **Ctrl+K** focuses search. Type a name or handle to see known accounts, with confirmed follows first. Select a suggestion for a profile or press Enter to search posts. |
| Read threads | Click a post to open replies. Branch lines connect nested replies. Quotes appear in compact cards. Web links open in your browser, with short links expanded when X provides a destination. |
| Write | Use the inline draft on Home or Following. **Ctrl+N** or **Post** opens a separate draft. The speech bubble starts a reply; the repost menu includes Quote. |
| Attach media | Paste with **Ctrl+V**, use the clipboard icon, or drop files. Attach up to four photos, one GIF or one MP4. Use the arrow to reorder photos and × to remove one. Upload starts on submission. |
| Find GIFs | Set `GIPHY_API_KEY` before launching for GIPHY search and trending GIFs. Local GIF files work without a key. |
| Watch | Browse photo strips with the edge arrows. Click for a larger view. Videos play inline or fullscreen. Hover over the speaker to adjust volume, or click to mute. |
| Check activity | **Notifications** shows mentions, replies and changes in like and repost totals. The badge and short alerts under search start after the first checks each session. Opening Notifications clears the badge. Use **Pause notification checks** to stop them. |
| Chat | **Messages** embeds X Chat with its own sign-in. Choose **Remember Messages on this device** or **Just this session**. You can also choose an external browser in Account settings. |

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="honest-limits"></a>
<div align="center"><img src="docs/title-limits.svg" alt="Limits"/></div>

- Notifications are not X's complete activity history. Counts come from recent posts, not a list of everyone who reacted. Search suggestions use up to 2,000 accounts encountered during this session.
- Tapeur uses undocumented X web interfaces that can change or be rate limited. Unofficial access may affect your account. The official API inbox covers legacy messages, not encrypted X Chat.
- Playback uses MP4 files up to 64 MiB, not HLS or DRM. Video rendering is capped at 720p. GIFs and videos depend on the formats X provides.

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="privacy"></a>
<div align="center"><img src="docs/title-privacy.svg" alt="Privacy"/></div>

The main session is saved in the desktop keyring. Use **Sign out** to remove it. The embedded Chat profile and optional X browsing profile are separate. Sign out inside X Chat to end a remembered Chat session. Leaving Messages pauses rendering, not network activity.

Notification checks run periodically while connected. GIPHY receives GIF searches when configured. Draft text sent through a browser fallback can appear in browser history. Never share session cookies, HAR files or API keys.

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="version-history"></a>
<div align="center"><img src="docs/title-releases.svg" alt="Releases"/></div>

Download the named Linux binary on each [release page](https://github.com/rainmuststay/tapeur/releases). Versions v0.10.0 through v0.15.7 are archived builds. Their tags share the v0.16.0 source snapshot, not separate historical source trees. Public binaries have local build paths anonymized.

| Version | Changes |
|---|---|
| [v0.16.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.16.0) | Promoted the notification and compact quote update to a minor release. No additional feature changes. |
| [v0.15.7](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.7) | Added unread badges and notification popups. Made quoted posts more compact. |
| [v0.15.6](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.6) | Moved volume to a vertical slider above the speaker. |
| [v0.15.5](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.5) | Fixed video controls on narrow clips. |
| [v0.15.4](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.4) | Added horizontal photo browsing, sharper video playback and faster scrolling. |
| [v0.15.3](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.3) | Placed portrait photos side by side when space allows. |
| [v0.15.2](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.2) | Grouped threaded replies, fixed browser links and improved Home recommendations. |
| [v0.15.1](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.1) | Improved account display, notification summaries and profile tab transitions. Added GIPHY search. |
| [v0.15.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.15.0) | Added native mentions and replies, remembered Chat profiles and left-aligned media. |
| [v0.14.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.14.0) | Added Notifications and account suggestions. Simplified post actions. |
| [v0.13.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.13.0) | Embedded X Chat inside Messages. |
| [v0.12.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.12.0) | Added inline posting and improved reply, quote and repost styling. |
| [v0.11.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.11.0) | Refreshed navigation and branding. Added shortcuts and photo reordering. |
| [v0.10.4](https://github.com/rainmuststay/tapeur/releases/tag/v0.10.4) | Improved preview layouts and removal controls. |
| [v0.10.3](https://github.com/rainmuststay/tapeur/releases/tag/v0.10.3) | Added attachment previews in the composer. |
| [v0.10.2](https://github.com/rainmuststay/tapeur/releases/tag/v0.10.2) | Added media attachments and clipboard image paste. |
| [v0.10.1](https://github.com/rainmuststay/tapeur/releases/tag/v0.10.1) | Added automatic sign-in restoration. |
| [v0.10.0](https://github.com/rainmuststay/tapeur/releases/tag/v0.10.0) | Added direct posting, replies, likes, quotes and reposts. |

<a name="build"></a>
<div align="center"><img src="docs/title-build.svg" alt="Build"/></div>

```sh
cargo run --release --locked -j3 -- --sample
```

Built on CachyOS against installed GTK4, WebKitGTK 6.0, libsoup 3, OpenSSL, libdbus and libmpv (software render API). Remembered sign-in needs an unlocked Secret Service such as GNOME Keyring or KWallet.

```sh
cargo test --offline --locked -j3
cargo clippy --offline --locked --all-targets -j3 -- -D warnings
```

The live checks contact X and are ignored by default; run them only if you mean to.

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<a name="license"></a>
<div align="center"><img src="docs/title-license.svg" alt="License"/></div>

No license has been chosen yet, so default copyright applies. Ask before reusing.

<sub>Not affiliated with X Corp. X and Twitter are trademarks of their respective owners.</sub>

<div align="center"><img src="docs/divider.svg" width="100%" alt=""/></div>

<div align="center"><img src="docs/footer.svg" width="100%" alt="Read your feed without losing your place."/></div>

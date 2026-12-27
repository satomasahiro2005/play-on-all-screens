# Play on all screens

[![Chrome Web Store](https://img.shields.io/chrome-web-store/v/opfkdmcljdmdbongjlfpmicdelbnjepp?label=Chrome%20Web%20Store)](https://chromewebstore.google.com/detail/opfkdmcljdmdbongjlfpmicdelbnjepp)
[![Windows app](https://img.shields.io/github/v/release/satomasahiro2005/play-on-all-screens?label=Windows%20app)](https://github.com/satomasahiro2005/play-on-all-screens/releases/latest)
[![License](https://img.shields.io/github/license/satomasahiro2005/play-on-all-screens)](LICENSE)

A browser extension for Windows that plays the video in your tab on every screen at once. Line up what comes next from the browser or your phone.

![The popup and the phone remote](docs/screenshot.png)

## Install

Needs Windows 10 or 11 (64-bit) and Chrome, Edge, Brave or Vivaldi.

1. Add the extension from the [Chrome Web Store](https://chromewebstore.google.com/detail/opfkdmcljdmdbongjlfpmicdelbnjepp).
2. A setup page opens. Download the Windows app from it and run it. No administrator rights are needed.
3. Open a YouTube video and click the extension.

The app is not code-signed, so Windows may warn about it. Choose More info, then Run anyway. If it then asks about network access, allow it: the phone remote needs it. To remove the app, go to Settings > Apps.

## Use

| | |
|---|---|
| Play now, Play next, Add to queue | In the popup. `Alt+M` is Play now |
| Buttons in YouTube's player | Turn on Buttons on YouTube in the popup |
| Phone remote | Scan the QR code in the popup, or type the address next to it |
| Reorder, remove | Drag the handle. On a phone, swipe right to play next, left to remove |
| Work in front of it | Put any window on top. Click mpv in the taskbar to bring every screen back to the front |
| Repeat | `L` in the player: all, one, off |
| Close the player | `Esc`. The queue and your place in it are kept |

Anyone on your network can open the phone remote. It has no password.

## How it works

The extension hands the link to mpv-bridge, the Windows app: a small server on your PC. The server keeps the queue, finds the video with [yt-dlp](https://github.com/yt-dlp/yt-dlp) and streams it to a single [mpv](https://mpv.io) window. The other screens show a live copy of that window, so they stay in step and your display layout is left alone.

Setup downloads mpv, yt-dlp and [Node.js](https://nodejs.org) from their own releases and verifies their checksums.

## Develop

```
powershell -File scripts\install.ps1         use this folder instead of the installed app
powershell -File scripts\server.ps1 -Start   restart after editing host\
powershell -File scripts\package.ps1         build the installer and the store zip into dist\
node --test test/*.test.js
```

`install.ps1` expects mpv, yt-dlp and Node.js to be installed already.

[Privacy](PRIVACY.md) · [MIT License](LICENSE)

# Privacy

mpv-bridge has no account, no analytics and no server of its own. Nothing is sent to the developer.

- **The page you play.** When you press a play button, the address and title of that tab go to the mpv-bridge app on your own PC. The app asks that site for the video.
- **Your queue** is kept on your PC, in `%LOCALAPPDATA%\mpv-bridge`.
- **Your YouTube sign-in** is used only if you press "Use my YouTube sign-in", which appears when YouTube refuses a video without one. The extension then passes your YouTube cookies to the app on your PC, which sends them only to YouTube. You can take the permission back in the extension's settings.
- **The phone remote** is served by your PC to devices on your own network. It has no password: anyone on that network can open it, see the queue and control playback.
- Titles and thumbnails come from YouTube. Setup downloads Node.js, mpv and yt-dlp from nodejs.org and github.com, and yt-dlp checks github.com for updates once a day.

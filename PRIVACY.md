# Privacy

mpv-bridge has no account, no analytics and no server of its own. Nothing is sent to the developer.

- **The page you play.** When you press a play button, the address and title of that tab go to the mpv-bridge app on your own PC. The app asks that site for the video.
- **Your queue** is kept on your PC, in `%LOCALAPPDATA%\mpv-bridge`.
- **Your sign-in** to YouTube or Niconico is used only if you press "Use my YouTube sign-in" (or Niconico), which appears when the site refuses a video without one, and allow it. From then on, when you play a video from that site, and whenever YouTube renews your sign-in while the browser is open, the extension passes your cookies for it to the app on your PC, which keeps them there and sends them only to that site. You can take the permission back in the extension's settings.
- **Buttons on YouTube** are off until you turn them on in the popup. They need access to youtube.com, which Chrome asks you about, and only add two buttons to the player there.
- **The phone remote** is served by your PC to devices on your own network. It has no password: anyone on that network can open it, see the queue and control playback.
- Titles and thumbnails come from YouTube. Setup downloads Node.js, mpv and yt-dlp from nodejs.org and github.com, and yt-dlp checks github.com for updates once a day.

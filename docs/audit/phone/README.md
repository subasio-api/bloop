# Phone transfers and device groups

## 1. Choose files — improved
The old page fired one link per selected item with 900 ms between links. Safari could prompt for each one. Select photos or mixed files and prepare a single download. A single selection keeps its original filename. Large multi-file selections need free temporary space on the computer roughly equal to the files selected. One batch is cached per session. An active batch cannot be replaced during streaming.

![Mixed file selection](smallwkmobile.png)

## 2. Save multiple photos — one browser download
On iPhone, download the ZIP and open Downloads in Files. [Apple explains how to uncompress a ZIP](https://support.apple.com/guide/iphone/iphab82e0798/ios). Open the extracted folder, select the images together and use Share → Save Images if offered. The Files and Photos handoff needs testing on hardware. HTTP on a private LAN cannot use the [secure-context Web Share API](https://developer.mozilla.org/en-US/docs/Web/API/Web_Share_API) to present native multi-file sharing directly.

![One selected ZIP ready](smallwkready.png)

## 3. Recover or retry — partial
Closing the desktop window and a visibility change previously revoked the session. The bridge now survives both. Stop sharing from the desktop or tray. Quitting or reaching 12 hours ends the link. Keep the host awake and on the same network. The session uses unencrypted HTTP. An IP address change, network isolation or sleep can still make the computer unreachable. The reported Safari errors could have multiple causes.

A batch accepts byte ranges. The page retries progress checks and restores the active batch and completed selections from this browser on reload. Sent records bytes offered by the bridge, not delivery to iOS storage. A canceled download can still appear sent if buffered. Reselect it to retry. History doesn't follow a new URL or another browser. The app never removes desktop originals.

![One remaining file after reload](smallwksent.png)

## 4. Upload — improved
The page sends files sequentially, reports browser upload progress and retries only the failed or unattempted files while the page remains open. A retry after a lost response compares content before acknowledging an existing file. A different file with the same name stays protected. Interrupted uploads restart the affected file. A reload requires reselecting source files.

## 5. Filter groups — improved
Search and the group picker have a common height and spacing. Membership is visible on recipient buttons. Long group lists wrap in the editor. Group selection filters recipients. It never broadcasts to everyone.

![Minimum desktop width](darkgroup.png)
![Wrapped membership editor](lightedit.png)

## Verification scope
WebKit and Chromium at a 375 × 780 mobile viewport exercised a live loopback bridge with synthetic file contents. Both downloaded three selected items as a single ZIP and retained one unsent item on reload. ZIP integrity was checked with unzip. Both uploaded two files. Rust HTTP tests cover invalid selections, duplicate archive names, range assembly, progress, retries, conflicts and session revocation. Desktop screenshots use a 660 × 680 viewport with simulated peer data. No physical iPhone, Windows tray, campus network or Photos library was tested.

A WebKit network interception test replayed the second file with the original test bytes and dropped the successful response. Retry received HTTP 204 for that file and saved the third, without repeating the first. A separate reload restored a prepared ZIP. Some scripted mobile pointer actions after scrolling timed out in WebKit. Check real Safari touch targets and the Files handoff before release.

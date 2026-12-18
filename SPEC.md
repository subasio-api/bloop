# Desktop 0.3 workflow contract
- Discovery suggests a public key. Compare a grouped 16-hex identifier on both screens before saving. Save upserts a route. Forget removes the route, trust and personalization. Only explicit trust enables auto-accept.
- Settings extend existing JSON with optional local device name and per-key group lists. Serialize mutations, persist before publishing. Search and groups filter recipients without changing send semantics.
- Visible windows participate in Dock/taskbar. Close hides and ends browser sharing. Quit exits. Opening a .bloop UTF-8 ticket stages it for review only.
- Clipboard beam is opt-in, limited to a saved last recipient. Watch automation requires explicit destination and atomic file delivery.
- Native transfer checkpoints are hints. Recheck disk bytes on resume and verify the complete file before publication. Preserve authenticated iroh paths.
- Signed desktop releases download in normal mode, install on explicit idle quit only. Preserve application storage. Never display remote release text as HTML.

## Phone session
Desktop sharing is explicit and survives minimizing and closing to the tray. Stop, Quit or expiry revokes access. Browser selection is a list of unique staged indices. POST batch returns an opaque job id. GET progress reports preparing, ready, sending, sent or failed. One cached batch per session. A single item keeps its name, multiple items use a stored ZIP with unique flat names. Ranges refer to that same snapshot. Sent means all bytes streamed from the bridge, never proof that iOS saved to Photos. Keep retry and manual reselection available. Upload success requires a committed file on disk.

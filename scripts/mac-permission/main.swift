// A tiny app for one question: does macOS keep a permission across updates
// signed with Bloop's certificate? See try.sh. It asks for Screen Recording,
// never captures anything, and never talks to a network.
import AppKit

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "?"
let allowed = CGPreflightScreenCaptureAccess()
if !allowed && build == "1" { CGRequestScreenCaptureAccess() }
let alert = NSAlert()
alert.messageText = "Build \(build): Screen Recording is \(allowed ? "allowed" : "not allowed")"
alert.informativeText =
  allowed
  ? "macOS knows this build."
  : build == "1"
    ? "Turn on “Bloop Permission Test” in System Settings, under Privacy & Security, Screen Recording. Then run the next step."
    : "macOS treats this update as another app."
app.activate(ignoringOtherApps: true)
alert.runModal()

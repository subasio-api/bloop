"""Build a Finder Quick Action without changing the current user's Services."""
import plistlib
from pathlib import Path
from uuid import uuid4

name = "Send with Bloop"
bundle = Path("target", name + ".workflow", "Contents")
bundle.mkdir(parents=True, exist_ok=True)
finder = {"NSApplicationIdentifier": "com.apple.finder"}
info = {"NSServices": [{
    "NSMenuItem": {"default": name},
    "NSMessage": "runWorkflowAsService",
    "NSPortName": name,
    "NSRequiredContext": finder,
    "NSSendFileTypes": ["public.item"],
}]}
action_path = Path("/System/Library/Automator/Run Shell Script.action")
with (action_path / "Contents/Info.plist").open("rb") as f:
    spec = plistlib.load(f)
action = {
    "ActionBundlePath": str(action_path),
    "ActionName": "Run Shell Script",
    "ActionParameters": {
        "COMMAND_STRING": Path(__file__).with_name("send-macos.sh").read_text(),
        "inputMethod": 1, "shell": "/bin/sh",
    },
    "BundleIdentifier": spec["CFBundleIdentifier"],
    "AMAccepts": spec["AMAccepts"], "AMProvides": spec["AMProvides"],
    "Class Name": spec["NSPrincipalClass"], "isViewVisible": True,
    **{k: str(uuid4()) for k in ("InputUUID", "OutputUUID", "UUID")},
}
workflow = {
    "AMDocumentVersion": "2", "actions": [{"action": action}],
    "connectors": {}, "workflowMetaData": {
        "applicationBundleID": "com.apple.finder",
        "applicationBundleIDsByIdentifier": {"com.apple.finder": "Finder"},
        "serviceInputTypeIdentifier": "com.apple.Automator.fileSystemObject",
        "serviceOutputTypeIdentifier": "com.apple.Automator.nothing",
        "serviceProcessesInput": 0,
        "workflowTypeIdentifier": "com.apple.Automator.servicesMenu",
    },
}
for file, data in [("Info.plist", info), ("document.wflow", workflow)]:
    (bundle / file).write_bytes(plistlib.dumps(data))
print(bundle.parent)

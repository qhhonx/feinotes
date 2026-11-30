#!/usr/bin/env python3
"""Build an isolated, local-only Fei Notes preview for clipper testing on Mac."""

import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile

REPO = Path(__file__).resolve().parents[3]
BUNDLE = "local.feinotes.clipper-preview"
NAME = "Fei Notes Clipper Preview"


def build():
    env = os.environ | {"FEI_BUNDLE_ID": BUNDLE, "FEI_CLOUD_ENVIRONMENT": "Development",
                        "FEI_CLOUD_CONTAINER": "iCloud.app.quietmd.cloudlab",
                        "FEI_MAC_UPSTREAM_PREVIEW": "0"}
    env.pop("FEI_TESTFLIGHT_BETA", None)
    command = ["cargo", "build", "--locked", "--bin", "quiet_md", "--features",
               "cloudkit-sync,devtools", "--message-format=json"]
    binary = out = None
    with subprocess.Popen(command, cwd=REPO, env=env, stdout=subprocess.PIPE, text=True) as cargo:
        for line in cargo.stdout:
            message = json.loads(line)
            reason = message["reason"]
            if reason == "compiler-message":
                print(message["message"]["rendered"] or "", end="", file=sys.stderr)
            if reason == "compiler-artifact" and message["target"]["name"] == "quiet_md" and message["executable"]:
                binary = Path(message["executable"])
            if reason == "build-script-executed" and message["package_id"].split("#")[-1].startswith("quiet_md@"):
                out = Path(message["out_dir"])
        if cargo.wait() != 0 or binary is None or out is None:
            raise SystemExit("Failed to build the Fei Notes Clipper Preview")
    return binary, out / "libQuietCloudRestore.dylib"


def main():
    version = json.loads((Path(__file__).resolve().parents[1] / "manifest.json").read_text())["version"]
    binary, bridge = build()
    # The local-only QA startup validates this prefix before opening its library.
    preview = Path(tempfile.mkdtemp(prefix="quiet-sync-qa-clipper.", dir="/private/tmp"))
    # Launch Services must not dispatch a new build's clip to an older preview.
    bundle_id = BUNDLE + "." + preview.name.split(".")[-1].replace("_", "-")
    (preview / "use-local-library").touch()
    contents = preview / f"{NAME}.app/Contents"
    macos = contents / "MacOS"
    frameworks = contents / "Frameworks"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    frameworks.mkdir()
    resources.mkdir()
    subprocess.run(["/bin/sh", str(REPO / "packaging/macos/build-fei-icon.sh"),
                    str(resources / "FeiNotes.icns")], check=True)
    shutil.copy2(binary, macos / "quiet_md")
    shutil.copy2(bridge, frameworks / bridge.name)
    (contents / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": bundle_id, "CFBundleName": NAME, "CFBundleDisplayName": NAME,
        "CFBundleExecutable": "launch", "CFBundlePackageType": "APPL", "CFBundleVersion": version,
        "CFBundleShortVersionString": version,
        "CFBundleIconFile": "FeiNotes",
        "LSMinimumSystemVersion": "14.0", "NSHighResolutionCapable": True,
        "CFBundleURLTypes": [{"CFBundleURLName": bundle_id, "CFBundleTypeRole": "Viewer",
                              "CFBundleURLSchemes": ["feinotes"]}],
    }))
    subprocess.run([sys.executable, str(Path(__file__).with_name("bundle-extension.py")),
                    str(resources), version], check=True)
    # Launch Services expects a native executable. Keep the local test
    # environment attached to this bundle for both cold starts and URL opens.
    source = f"""
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/stat.h>

int main(int argc, char **argv) {{
    umask(077);
    if (setenv("QUIET_SYNC_QA_ROOT", {json.dumps(str(preview))}, 1) ||
        setenv("QUIET_SYNC_QA_LOCAL_FIRST", "1", 1) ||
        setenv("QUIET_MD_LOG_DIR", {json.dumps(str(preview / "logs"))}, 1) ||
        setenv("FEI_NOTES_CLIP_INBOX", {json.dumps(str(preview / "inbox"))}, 1)) return 1;
    unsetenv("QUIET_SYNC_QA_CHANNEL");
    unsetenv("QUIET_SYNC_QA_MIGRATION");
    unsetenv("QUIET_SYNC_QA_SHARED_SESSIONS");
    unsetenv("FDL_SCRIPT");
    argv[0] = {json.dumps(str(macos / "quiet_md"))};
    execv(argv[0], argv);
    perror("Fei Notes Clipper Preview");
    return 1;
}}
"""
    subprocess.run(["/usr/bin/xcrun", "clang", "-x", "c", "-", "-o", str(macos / "launch")],
                   input=source, text=True, check=True)
    subprocess.run(["/usr/bin/codesign", "--force", "--deep", "--sign", "-", str(contents.parent)], check=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(contents.parent)], check=True)
    print(preview)


if __name__ == "__main__":
    main()

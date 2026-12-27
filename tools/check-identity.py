#!/usr/bin/env python3
"""Offline checks for a LinkX source tree and an optional unlaunched macOS binary."""
from pathlib import Path
import argparse
import json
import plistlib
import re
import struct
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


def check(label, result):
    if not result:
        raise SystemExit("FAIL " + label)
    print("PASS " + label)


def read(name):
    return (ROOT / name).read_text(encoding="utf-8")


def contains(text, *values):
    return all(value in text for value in values)


def png_size(data):
    return data[:8] == b"\x89PNG\r\n\x1a\n" and struct.unpack_from(">II", data, 16)


def ico_entries(data):
    if struct.unpack_from("<HHH", data) != (0, 1, 6):
        return False
    pos = 6 + 6 * 16
    for index, size in enumerate((16, 24, 32, 48, 64, 256)):
        w, h, _, _, planes, depth, length, start = struct.unpack_from("<BBBBHHII", data, 6 + 16*index)
        if (w or 256, h or 256, planes, depth, start) != (size, size, 1, 32, pos):
            return False
        if size == 256:
            if png_size(data[start:]) != (256, 256):
                return False
        elif struct.unpack_from("<IiiHH", data, start) != (40, size, size*2, 1, 32):
            return False
        pos += length
    return pos == len(data)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--mac-binary", type=Path)
args = parser.parse_args()
version = re.search(r'(?m)^version = "(\d+\.\d+\.\d+)"$', read("Cargo.toml"))[1]
check("workspace-version", all("version.workspace = true" in read(f) for f in ("client/Cargo.toml", "crates/ui/Cargo.toml"))
      and 'name = "linkx"' in read("client/Cargo.toml"))
check("license", "Copyright (c) 2026 jizizr" in read("LICENSE") and
      all("UULAN-LICENSE.txt" in read(f) for f in ("tools/package-mac.sh", "installer/LinkX.nsi")))
mac = plistlib.loads((ROOT / "client/macos/Info.plist").read_bytes())
check("mac-bundle", mac["CFBundleIdentifier"] == "wang.cai2.linkx" and
      all(mac[key] == "LinkX" for key in ("CFBundleDisplayName", "CFBundleName", "CFBundleExecutable")))
check("mac-resources", (ROOT / "client/macos" / (mac["CFBundleIconFile"] + ".icns")).read_bytes()[:4] == b"icns")
pre = read("installer/macos/scripts/preinstall")
post = read("installer/macos/scripts/postinstall")
check("mac-installer", all(contains(t, "wang.cai2.linkx", "/LinkX.app", "/var/run/linkx-install")
                           and "uulan.app" not in t for t in (pre, post)) and r"/LinkX\.app/Contents/MacOS/LinkX" in pre)
xml = ET.fromstring(read("installer/macos/distribution.xml"))
check("mac-pkg", xml.findtext("title") == "LinkX" and
      contains(read("tools/package-mac-pkg.sh"), "LinkX-app.pkg", "wang.cai2.linkx", "LinkX.app"))
check("mac-diagnostics", "Library/Logs/LinkX" in read("host/Sources/UulanMac/SelfTest.swift") and
      "Application Support/LinkX/awdl-down" in read("host/Sources/UulanMac/Awdl.swift") and
      "Application Support/LinkX/awdl-down" in read("tools/awdl-permission.sh"))

nsis = read("installer/LinkX.nsi")
service = read("client/src/host/service.rs")
instance = read("client/src/win/instance.rs")
setup = read("client/src/setup.rs")
autorun = read("client/src/autostart.rs")
vdd = read("client/src/host/vdisplay.rs")
check("win-resource", ico_entries((ROOT / "installer/LinkX.ico").read_bytes()) and
      "LinkX.ico" in read("client/build.rs") and 'ICON "LinkX.ico"' in nsis)
check("desktop-update-assets", "linkx-windows-x64-setup.exe" in read("tools/package-windows.ps1")
      and "linkx-macos-$arch.pkg" in read("tools/package-mac-pkg.sh")
      and all(name in read("crates/ui/src/update.rs") for name in ("linkx-macos-arm64.pkg", "linkx-windows-x64-setup.exe", "SHA256SUMS")))
check("win-installer", contains(read("tools/package-windows.ps1"), "installer\\LinkX.nsi", "linkx.exe", "LinkX.exe")
      and contains(nsis, r"$PROGRAMFILES64\LinkX", r"$INSTDIR\LinkX.exe", "LinkX.lnk", r'Uninstall\LinkX'))
check("win-app-service", contains(service, 'NAME: PCWSTR = w!("LinkX")', "LinkX 被控服务", 'join("LinkX.exe")')
      and contains(nsis, "sc.exe query LinkX", '"LinkX"', "LINKX_SETUP_LOG")
      and contains(setup, "LinkX.exe", "LINKX_SETUP_LOG") and 'w!("LinkX")' in autorun)
check("win-single-instance", all(r"Local\\LinkX-app" in text for text in (service, instance))
      and "LinkX-app-instance" in instance)
check("win-no-upstream-targets", all(not re.search(r'uulan\.exe|Software\\+uulan|Uninstall\\+uulan|uulan-app', text, re.I)
                                      for text in (nsis, service, setup, instance, autorun, vdd)))
check("win-driver-ownership", contains(vdd, 'const DEVICE: &str = "LINKXVDD"', r'Root\MttVDD',
                                      'if found.other.is_some()', 'if !others', r'Software\LinkX'))
manifest = json.loads(read("crates/web/page/app.webmanifest"))
check("web-identity", manifest["short_name"] == "LinkX" and
      png_size((ROOT / "crates/web/page/icon.png").read_bytes()) == (180, 180) and
      contains(read("crates/web/page/index.html"), "<title>LinkX 网页控制</title>", "<strong>LinkX</strong>"))
check("web-preferences", "linkx.theme" in read("crates/web/page/theme.js") and
      read("crates/web/page/home.js").count("linkx.$") == 2 and "linkx-received-" in read("crates/web/page/save.js"))
check("web-audio", all("linkx-sound" in read("crates/web/page/" + n) for n in ("main.js", "sound.js")))
if args.mac_binary:
    raw = args.mac_binary.read_bytes()
    check("mac-embed-identity", all(s.encode() in raw for s in (version, "LinkX", "开源许可与致谢",
          "保持原始分辨率传输", "Library/Logs/LinkX", "LinkX 本机自测", "LinkX 虚拟屏幕")))
    check("mac-linkx-updater", all(s.encode() in raw for s in ("https://api.github.com/repos/Cai2w/linkx/releases?per_page=40",
          "https://github.com/Cai2w/linkx/releases", "linkx-macos-arm64.pkg", "SHA256SUMS", "立即更新", "软件更新")))
    check("mac-no-upstream-or-sparkle", not any(s.encode() in raw for s in ("io.github.jizizr.uulan",
          "Library/Logs/uulan", "uulan-macos-arm64.pkg", "github.com/jizizr/uulan/releases", "Sparkle.framework")))

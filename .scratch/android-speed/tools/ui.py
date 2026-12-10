"""Read and tap the patcher's screen over adb: `ui.py dump`, `ui.py tap <text prefix>`, `ui.py check <tag>`."""
import re
import subprocess
import sys

ADB = [r"D:\Projects\hok-ace-android-en\resources\adb\adb.exe", "-s", "ebad528e"]


def nodes():
    xml = subprocess.run(ADB + ["exec-out", "uiautomator dump /dev/tty"], capture_output=True, text=True,
                         encoding="utf-8", errors="replace").stdout
    for node in re.findall(r"<node [^>]*>", xml):
        attrs = dict(re.findall(r'(\w[\w-]*)="([^"]*)"', node))
        yield attrs


def center(attrs):
    x0, y0, x1, y1 = map(int, re.findall(r"\d+", attrs["bounds"]))
    return (x0 + x1) // 2, (y0 + y1) // 2


def main():
    command = sys.argv[1]
    if command == "dump":
        for a in nodes():
            text = a.get("text") or a.get("content-desc")
            if text:
                flags = "".join(f for f, k in (("C", "clickable"), ("E", "enabled"), ("K", "checked")) if a.get(k) == "true")
                print(f"{flags:3} {a['bounds']:24} {a.get('resource-id','').split('/')[-1]:18} {text[:110]}")
        return
    wanted = sys.argv[2]
    for a in nodes():
        if (a.get("text") or a.get("content-desc") or "").startswith(wanted):
            x, y = center(a)
            subprocess.run(ADB + ["shell", "input", "tap", str(x), str(y)], check=True)
            print(f"tapped {wanted!r} at {x},{y}")
            return
    sys.exit(f"no node starting {wanted!r}")


if __name__ == "__main__":
    main()

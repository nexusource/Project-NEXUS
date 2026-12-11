# Minecraft のランチャーと同じ場所へ、Mojang の Java を置く（パックの確かめ用）。
# 使い方：python3 mc_java.py <java-runtime-delta など>
# Linux は ~/.minecraft/runtime、Mac は ~/Library/Application Support/minecraft/runtime。
import json, os, platform, sys, urllib.request

component = sys.argv[1]
ALL = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json"
get = lambda u: urllib.request.urlopen(u).read()
arm = platform.machine().lower() in ("arm64", "aarch64")
if sys.platform == "darwin":
    plat = "mac-os-arm64" if arm else "mac-os"
    root = os.path.expanduser("~/Library/Application Support/minecraft/runtime")
else:
    plat = "linux"
    root = os.path.expanduser("~/.minecraft/runtime")
entries = json.loads(get(ALL)).get(plat, {}).get(component) or []
if not entries:
    sys.exit(f"{plat} の {component} は Mojang に無い")
entry = entries[0]
files = json.loads(get(entry["manifest"]["url"]))["files"]
home = os.path.join(root, component, plat, component)
for name, f in files.items():
    path = os.path.join(home, name)
    if f["type"] == "directory":
        os.makedirs(path, exist_ok=True)
    elif f["type"] == "file":
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as out:
            out.write(get(f["downloads"]["raw"]["url"]))
        if f.get("executable"):
            os.chmod(path, 0o755)
    elif f["type"] == "link":
        os.makedirs(os.path.dirname(path), exist_ok=True)
        os.symlink(f["target"], path)
print(component, plat, entry["version"]["name"], "→", home)

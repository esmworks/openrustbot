#!/usr/bin/env python3
"""Copies the names of the apps' settings, in every language, to where the server reads them.

A bot says where a setting is by the names its person sees (`crates/server/src/setting_places.rs`), but the server is
built without the apps' folders. `places.json` lists the settings by the desktop's text keys and the phone's English
texts; this writes the names of those into `names.json` beside it. A key or text that an app no longer has stops it, and
so does a section of an app's settings that `places.json` leaves out: a bot would say there is no such setting.

    python3 scripts/setting_names.py           writes names.json
    python3 scripts/setting_names.py --check   fails when names.json is not what the apps say (CI)
"""

import glob
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HERE = os.path.join(ROOT, "crates", "server", "src", "setting_places")
DESKTOP = os.path.join(ROOT, "apps", "desktop", "text")
PHONE = os.path.join(ROOT, "apps", "ios", "App", "Localizable.xcstrings")
# Where each app lists its settings' sections, and how a section's name is written there.
SECTIONS = {
    "desktop": (os.path.join(ROOT, "apps", "desktop", "src", "settings", "sections.rs"), r'Section \{ tab: [\w:]+, name: t!\("(\w+)"\)'),
    "phone": (os.path.join(ROOT, "apps", "ios", "App", "SettingsIndex.swift"), r'case \.\w+: String\(localized: "([^"]+)"\)'),
}


def read(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def desktop():
    """Every text of the desktop app by its key, then its language."""
    texts = {}
    for language in sorted(os.listdir(DESKTOP)):
        for area in sorted(glob.glob(os.path.join(DESKTOP, language, "*.json"))):
            for key, text in read(area).items():
                texts.setdefault(key, {})[language] = text
    return texts


def phone():
    """Every text of the phone app by its English, then its language."""
    texts = {}
    for text, entry in read(PHONE)["strings"].items():
        said = {l.split("-")[0]: v["stringUnit"]["value"] for l, v in entry.get("localizations", {}).items() if "stringUnit" in v}
        texts[text] = {**said, "en": said.get("en", text)}
    return texts


def sections(app):
    """The names of the sections of an app's settings, as its source gives them."""
    path, form = SECTIONS[app]
    with open(path, encoding="utf-8") as f:
        source = f.read()
    # The phone's file goes on with the headings and the words of a search, written the same way.
    found = re.findall(form, source.split("var group:")[0])
    if not found:
        sys.exit(f"no sections found in {os.path.relpath(path, ROOT)}; this script reads them as they were written before")
    return found


def names():
    places = read(os.path.join(HERE, "places.json"))
    out, missing = {}, []
    for app, texts in (("desktop", desktop()), ("phone", phone())):
        used = sorted({step for place in places for step in place.get(app, []) if not step.startswith("@")})
        missing += [f"{app}: {step}" for step in used if step not in texts]
        missing += [f"{app}, a section places.json leaves out: {name}" for name in sections(app) if name not in used]
        out[app] = {step: dict(sorted(texts[step].items())) for step in used if step in texts}
    if missing:
        sys.exit("places.json and the apps do not agree:\n  " + "\n  ".join(missing))
    return json.dumps(out, ensure_ascii=False, indent=1) + "\n"


def main():
    path = os.path.join(HERE, "names.json")
    text = names()
    if "--check" not in sys.argv[1:]:
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return
    kept = ""
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            kept = f.read()
    if kept != text:
        sys.exit("the apps' settings are named differently now; run `python3 scripts/setting_names.py`")


if __name__ == "__main__":
    main()

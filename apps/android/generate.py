#!/usr/bin/env python3
"""Writes what the Android app shares with the iPhone app: its words in every language, its icons, and the bots' faces.

Each is kept in one place and written out for Android, so a word translated or an icon changed there is the same here.
Run it from anywhere after one of them changes, or after a word or an icon is added to the lists below:

    python3 apps/android/generate.py
"""

import json
import os
import re
import shutil
from xml.sax.saxutils import escape

HERE = os.path.dirname(os.path.abspath(__file__))
PHONE = os.path.join(HERE, "..", "ios", "App")
RES = os.path.join(HERE, "app", "src", "main", "res")
OUT = os.path.join(HERE, "app", "src", "main", "kotlin", "com", "openrustbot", "phone", "ui")

# The words the app shows: their name here, and their English, which is their key in the iPhone app's catalog.
WORDS = """
connect_title = Connect to the server
connect_hint = On the desktop, scan the QR code in Settings > Phone. The code is valid for two minutes and works once.
connect_scan = Scan the QR code
connect_paste = Paste the link
connect_by_hand = Enter the address by hand
connect_no_link = There is no link on the clipboard.
connect_not_link = This is not a pairing link.
hand_title = Connect by hand
hand_hint = Write the server's address and the owner's access key. On the server, `openrustbot access-key` shows the key; it is also in the access-key file in the server's data folder.
hand_address = Address
hand_key = Access key
hand_code = Code from the authenticator app
hand_http = Plain http works only for a server on this network or on Tailscale; a server on the internet needs https.
connect = Connect
cancel = Cancel
close = Close
back = Back
more = More
list_waiting = Waiting for you
list_group_chats = Group chats
list_private = Private
list_shared = Shared with you
list_no_bots = No bots yet.
list_no_match = No bot matches the search.
list_search = Search bots
search = Search
clear = Clear
folded = Folded
unfolded = Open
connecting = Connecting
connecting_to = Connecting…
unreachable = Unreachable
settings = Settings
new_messages = New messages
paused = Paused
asked_question = Asked a question
error_line = Error: %@
you_line = You: %@
voice_note = Voice note
message = Message
secret_answer = Secret answer
send = Send
stop = Stop
attach = Attach
file = File
photo = Photo
remove = Remove
reply = Reply
copy = Copy
go_on = Continue
earlier = Earlier messages
to_latest = Go to the latest message
not_sent = Could not send the message: %@
answer = Answer
skip = Skip
skipped = Skipped.
expired = Closed before an answer came.
owner_answers = Only the chat's owner can answer this.
secret_question = Secret question: write the answer in the field below; it is not saved as a message.
answered_in_chat = Answered in the chat: %@
card_unknown = A card this app cannot show.
card_waits = Answer the card that waits first; a message now would be taken as its answer.
choose = Choose
yes = Yes
no = No
whole_turn = Whole conversation
answer_only = Answer only
doing_summing = Summing up the conversation, this can take a minute or two
doing_writing = Writing
doing_thinking = Thinking
doing_tools = Using its tools
doing_reading = Reading files
doing_editing = Editing files
doing_command = Running a command
doing_web = Searching the web
doing_planning = Planning
doing_working = Working
interrupted = The reply was interrupted: the server restarted.
stopped = Stopped.
failed = The reply failed.
file_too_large = %@ is larger than 25 MB.
file_unread = %@ could not be read: %@
needs_newer = This server needs OpenRustBot %@ or newer; update the app to keep using it.
quick_answers = Quick answers
sign_out = Sign out
servers = Servers
notifications = Notifications
notices_account = Sign in on openrustbot.com
notices_account_out = Sign out of openrustbot.com
notices_account_failed = Could not sign in to openrustbot.com: %@
notices_account_ended = This phone is signed out of openrustbot.com; sign in again in Settings.
notices_test = Send a test notification
notices_tested = The test notification was sent.
notices_tested_none = The test notification went to no phone.
notices_refused = Notifications are not allowed. Allow them to hear when bots answer or are waiting for you.
allow = Allow
add_server = Add a server
new_chat = New chat
chats = Chats
open_link = Open link
no_access = You no longer have access to this server.
mark_run_going = Running routine
mark_run_done = Routine ran
mark_created = Routine created
mark_updated = Routine updated
mark_deleted = Routine deleted
mark_stopped = Routine turned off after failing again and again
theme = Theme
theme_system = look.system
theme_light = look.light
theme_dark = look.dark
"""

# The phone's languages by the catalog's name, and the folder Android reads each from.
FOLDERS = {"zh-Hans": "values-b+zh+Hans", "id": "values-in"}

ICONS = """archive arrowUp bell check chevronDown chevronLeft chevronRight chevronUp circle circleCheck circleQuestionMark
circleX clock copy ellipsis file image layoutGrid link2 messageCircle moveRight pause play plug plus reply search settings square
sun terminal trendingDown trendingUp triangleAlert users x""".split()

NOTE = "// Written by generate.py from what the iPhone app draws; change it there, not here.\n"


def read(name):
    with open(os.path.join(PHONE, name), encoding="utf-8") as f:
        return f.read()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def android(text):
    """A catalog's words as Android reads them: numbered places, and its own marks written out."""
    at = 0

    def place(m):
        nonlocal at
        at += 1
        return f"%{m.group(1) or at}${'d' if m.group(2) == 'lld' else 's'}"

    text = re.sub(r"%(?:(\d+)\$)?(@|lld)", place, text)
    text = text.replace("\\", "\\\\").replace("'", "\\'").replace('"', '\\"').replace("\n", "\\n")
    text = escape(text)
    return "\\" + text if text[:1] in "@?" else text


def words():
    strings = json.loads(read("Localizable.xcstrings"))["strings"]
    named = [line.split(" = ", 1) for line in WORDS.strip().splitlines()]
    languages = sorted({l for _, key in named for l in strings[key]["localizations"]} | {"en"})
    for language in languages:
        lines = []
        for name, key in named:
            unit = strings[key]["localizations"].get(language, {}).get("stringUnit")
            if unit is None and language != "en":
                raise SystemExit(f"{key!r} has no {language} words")
            lines.append(f'    <string name="{name}">{android(unit["value"] if unit else key)}</string>')
        folder = "values" if language == "en" else FOLDERS.get(language, f"values-{language}")
        head = '<?xml version="1.0" encoding="utf-8"?>\n<!-- Written by generate.py; change the words in the iPhone app\'s catalog. -->\n'
        write(os.path.join(RES, folder, "strings.xml"), head + "<resources>\n" + "\n".join(lines) + "\n</resources>\n")
    write(os.path.join(RES, "resources.properties"), "unqualifiedResLocale=en-US\n")


def glyphs():
    source = read("Glyphs.swift")
    out = [NOTE, "// Lucide, ISC License, Copyright (c) 2026 Lucide Icons and Contributors: see THIRD_PARTY_NOTICES.md.\n\n"]
    out.append("package com.openrustbot.phone.ui\n\n/** An icon's outline in a 24 by 24 box, each path an SVG path's `d`. */\n")
    out.append("enum class Glyph(vararg val outline: String) {\n")
    for icon in ICONS:
        found = re.search(rf"case \.{icon}: \[(.*)\]\n", source)
        if not found:
            raise SystemExit(f"no icon {icon}")
        out.append(f"    {icon[0].upper() + icon[1:]}({found.group(1)}),\n")
    write(os.path.join(OUT, "Glyphs.kt"), "".join(out) + "}\n")


def faces():
    drawn = re.findall(
        r'Face\(id: "([^"]+)", eyes: \(x: ([\d.]+), y: ([\d.]+), spacing: ([\d.]+), scale: ([\d.]+)\),\s*path: "([^"]+)"\)', read("Faces.swift"))
    source = read("Mascots.swift")
    figures = re.findall(r'\("(mascot-[a-z-]+)", "(#[0-9a-f]{6})"\)', source)
    retired = re.findall(r'"(mascot-[a-z-]+)": "(mascot-[a-z-]+)"', source)
    if not drawn or not figures or not retired:
        raise SystemExit("the faces could not be read")
    out = [NOTE, "\npackage com.openrustbot.phone.ui\n\n"]
    out.append("/** A drawn face: its outline in a 100 by 100 box, and its eyes' middle, the gap between them and their size. */\n")
    out.append("class Face(val eyeX: Float, val eyeY: Float, val apart: Float, val scale: Float, val outline: String)\n\n")
    out.append("val faces = mapOf(\n")
    out += [f'    "{i}" to Face({x}f, {y}f, {gap}f, {scale}f, "{path}"),\n' for i, x, y, gap, scale, path in drawn]
    out.append(")\n\n/** The figures a bot can be and the colour each brings. */\nval figures = mapOf(\n")
    out += [f'    "{i}" to "{color}",\n' for i, color in figures]
    out.append(")\n\n/** Figures no longer offered, and the one drawn in the place of each. */\nval retiredFigures = mapOf(\n")
    out += [f'    "{a}" to "{b}",\n' for a, b in retired]
    write(os.path.join(OUT, "Faces.kt"), "".join(out) + ")\n")


def icon():
    """The launcher's layers, and the mark alone for the line of notices."""
    for layer in ("background", "foreground", "monochrome"):
        folder = os.path.join(RES, "drawable-nodpi")
        os.makedirs(folder, exist_ok=True)
        shutil.copyfile(os.path.join(HERE, "..", "..", "assets", "icon", "android", f"android-icon-{layer}.png"), os.path.join(folder, f"icon_{layer}.png"))
    shutil.copyfile(os.path.join(HERE, "..", "..", "assets", "icon", "logo.png"), os.path.join(folder, "logo.png"))


words()
glyphs()
faces()
icon()

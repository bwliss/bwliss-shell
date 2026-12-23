#!/usr/bin/env python3
"""build Bwliss emoji.json extending Lucid's registry with MIT emojibase Discord shortcodes.

sources:
- Unicode emoji-test.txt & CLDR annotations (via Lucid's emoji.json, Unicode License v3)
- emojibase-data v18 (MIT License, Copyright 2017-2019 Miles Johnson)
  - en/data.json (labels, tags, emoticons, skin tone variants, newer Unicode emoji)
  - en/shortcodes/joypixels.json (Discord-aligned preset)
  - en/shortcodes/emojibase.json
  - en/shortcodes/cldr.json
"""
from __future__ import annotations

import json
import re
import sys
import tempfile
import urllib.request
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent
OUT = REPO_ROOT / "assets" / "emoji.json"
NOTICE_OUT = REPO_ROOT / "assets" / "EMOJI-NOTICE.md"
LUCID_EMOJI = (
    REPO_ROOT.parent / "references" / "lucid-frozen" / "quickshell" / "lucidmoji" / "emoji.json"
)
CACHE = Path(tempfile.gettempdir()) / "bwliss-emoji-src"

EMOJIBASE_URLS = {
    "emojibase_joypixels.json": "https://cdn.jsdelivr.net/npm/emojibase-data@18.0.0/en/shortcodes/joypixels.json",
    "emojibase_discord_raw.json": "https://cdn.jsdelivr.net/npm/emojibase-data@18.0.0/en/shortcodes/emojibase.json",
    "emojibase_cldr.json": "https://cdn.jsdelivr.net/npm/emojibase-data@18.0.0/en/shortcodes/cldr.json",
    "emojibase_data.json": "https://cdn.jsdelivr.net/npm/emojibase-data@18.0.0/en/data.json",
    "emojibase_license.txt": "https://cdn.jsdelivr.net/npm/emojibase-data@18.0.0/LICENSE",
}

# emojibase group indices map to Lucid's 9 groups (emojibase 2 is Component).
EMOJIBASE_GROUP_TO_LUCID = {
    0: 0,  # Smileys & Emotion
    1: 1,  # People & Body
    3: 2,  # Animals & Nature
    4: 3,  # Food & Drink
    5: 4,  # Travel & Places
    6: 5,  # Activities
    7: 6,  # Objects
    8: 7,  # Symbols
    9: 8,  # Flags
}

# Extra everyday/Discord search aliases and slang keyed by FE0F-stripped glyph.
EXTRA_SYNONYMS: dict[str, tuple[list[str], list[str]]] = {
    "😀": (["smiley"], ["grin", "happy", "smile", "cheerful"]),
    "😃": (["smiley"], ["happy", "excited", "big_smile"]),
    "😄": (["smile"], ["happy", "glad", "joy"]),
    "😁": (["grin"], ["happy", "cheesy", "teeth"]),
    "😆": (["laughing", "satisfied"], ["haha", "xd", "lol", "squint"]),
    "😅": (["sweat_smile"], ["phew", "nervous", "awkward", "relief"]),
    "🤣": (["rofl"], ["lmao", "lmfao", "dying", "laughing", "hilarious"]),
    "😂": (["joy"], ["lmao", "lol", "funny", "crying_laughing", "hilarious"]),
    "🙂": (["slight_smile"], ["ok", "fine", "passive_aggressive", "smile"]),
    "🙃": (["upside_down"], ["sarcasm", "ironic", "silly", "oof"]),
    "🫠": (["melting_face"], ["melt", "awkward", "cringe", "hot", "dying_inside", "fade"]),
    "😉": (["wink"], ["flirt", "joke", "kidding"]),
    "😊": (["blush"], ["warm", "sweet", "wholesome", "happy"]),
    "😇": (["innocent"], ["angel", "halo", "pure", "wholesome"]),
    "🥰": (["smiling_face_with_3_hearts"], ["adore", "love", "wholesome", "affection"]),
    "😍": (["heart_eyes"], ["love", "crush", "obsessed", "adore"]),
    "🤩": (["star_struck"], ["amazed", "wow", "hyped", "excited", "fan"]),
    "😘": (["kissing_heart"], ["kiss", "love", "muah", "affection"]),
    "🥲": (["smiling_face_with_tear"], ["pain", "grateful", "bittersweet", "proud", "copium"]),
    "🤔": (["thinking"], ["hmm", "wonder", "sus", "ponder", "curious"]),
    "🫡": (["saluting_face"], ["salute", "respect", "yes_sir", "aye", "understood", "o7"]),
    "🤫": (["shushing_face"], ["shh", "quiet", "secret", "hush", "mewing"]),
    "🙄": (["rolling_eyes"], ["eyeroll", "annoyed", "whatever", "bruh"]),
    "😬": (["grimacing"], ["yikes", "awkward", "oof", "cringe", "eek"]),
    "😴": (["sleeping"], ["sleep", "tired", "zzz", "nap", "bored", "snooze"]),
    "🤧": (["sneezing_face"], ["sick", "allergy", "tissue", "bless_you", "cold"]),
    "🥵": (["hot_face"], ["hot", "sweating", "heat", "spicy"]),
    "🥶": (["cold_face"], ["cold", "freezing", "chill", "ice"]),
    "🤯": (["exploding_head"], ["mindblown", "mind_blown", "shocked", "woah", "whoa"]),
    "🥳": (["partying_face"], ["party", "celebrate", "congrats", "birthday", "woohoo"]),
    "😎": (["sunglasses"], ["cool", "swag", "shades", "chill", "boss"]),
    "🤓": (["nerd"], ["geek", "glasses", "actually", "um_actually", "smart"]),
    "🧐": (["monocle"], ["inspect", "suspicious", "classy", "hmm"]),
    "😕": (["confused"], ["unsure", "meh", "huh"]),
    "😳": (["flushed"], ["embarrassed", "shy", "blush", "oops", "wide_eyes"]),
    "🥺": (["pleading_face"], ["please", "puppy_eyes", "shy", "uwu", "beg", "cute"]),
    "🥹": (["face_holding_back_tears"], ["touched", "emotional", "proud", "thankful", "aww"]),
    "😖": (["confounded"], ["frustrated", "ugh", "stressed", "scrunch"]),
    "😢": (["cry"], ["sad", "tear", "upset", "hurt"]),
    "😭": (["sob"], ["crying", "sad", "loud", "bawl", "funny", "dead", "laughing"]),
    "😤": (["triumph"], ["huff", "determined", "angry", "proud", "steam"]),
    "😡": (["rage"], ["angry", "mad", "furious", "annoyed", "pissed"]),
    "🤬": (["cursing_face"], ["swear", "angry", "furious", "profanity", "rage"]),
    "😱": (["scream"], ["shocked", "scared", "omg", "horrified", "panic"]),
    "💀": (["skull"], ["dead", "ded", "rip", "funny", "lmao", "cringe", "spooky"]),
    "🤡": (["clown"], ["fool", "silly", "ratio", "bozo", "joke"]),
    "👻": (["ghost"], ["boo", "spooky", "halloween", "ghosted"]),
    "🔥": (["fire"], ["lit", "hot", "flame", "streak", "based", "epic"]),
    "💯": (["100"], ["hundred", "perfect", "facts", "real", "true", "keep_it_100"]),
    "✨": (["sparkles"], ["magic", "shiny", "aesthetic", "clean", "new", "stars"]),
    "❤": (["heart", "red_heart"], ["love", "like", "fav", "favorite", "wholesome"]),
    "💔": (["broken_heart"], ["heartbreak", "sad", "pain", "oof", "betrayal"]),
    "👍": (["thumbsup", "+1"], ["yes", "approve", "good", "ok", "okay", "nice", "lgtm", "agree"]),
    "👎": (["thumbsdown", "-1"], ["no", "dislike", "bad", "disagree", "nope"]),
    "👏": (["clap"], ["applause", "bravo", "congrats", "well_done", "gg"]),
    "🙏": (["pray"], ["please", "thanks", "thank_you", "grateful", "hope", "high_five", "beg"]),
    "🤝": (["handshake"], ["deal", "agree", "partner", "dap", "truce"]),
    "🤷": (["shrug"], ["idk", "whatever", "dunno", "maybe", "who_knows"]),
    "🤦": (["facepalm"], ["smh", "duh", "oops", "cringe", "sigh"]),
    "👀": (["eyes"], ["look", "looking", "watching", "tea", "drama", "sus", "peeking"]),
    "🚀": (["rocket"], ["launch", "ship", "shipit", "fast", "moon", "deploy", "boost"]),
    "✅": (["white_check_mark"], ["check", "done", "yes", "pass", "ok", "verified", "approved"]),
    "❌": (["x"], ["no", "fail", "wrong", "cross", "cancel", "delete", "error"]),
    "⚠": (["warning"], ["warn", "caution", "alert", "danger", "careful"]),
    "⚡": (["zap"], ["lightning", "fast", "power", "energy", "electric", "flash"]),
    "💭": (["thought_balloon"], ["think", "thought", "idea", "dream", "mind"]),
    "🎉": (["tada"], ["party", "confetti", "celebrate", "congrats", "hype", "woohoo", "gg"]),
    "🐐": (["goat"], ["greatest", "legend", "best", "king"]),
    "🧠": (["brain"], ["smart", "big_brain", "iq", "think", "mind"]),
    "🧢": (["billed_cap"], ["cap", "lie", "lying", "no_cap", "hat"]),
    "☕": (["coffee"], ["tea", "caffeine", "morning", "brew", "cafe", "java"]),
    "💻": (["computer"], ["laptop", "code", "coding", "dev", "programming", "work", "pc"]),
    "🐛": (["bug"], ["glitch", "issue", "error", "debug", "insect"]),
    "📌": (["pushpin"], ["pin", "note", "important", "bookmark", "save"]),
    "🔒": (["lock"], ["locked", "private", "secure", "security", "password"]),
    "🔓": (["unlock"], ["unlocked", "open", "public", "access"]),
    "🎯": (["dart"], ["target", "goal", "bullseye", "accurate", "focus", "spot_on"]),
    "💤": (["zzz"], ["sleep", "tired", "nap", "snore", "bored"]),
    "💬": (["speech_balloon"], ["chat", "message", "comment", "talk", "reply"]),
    "⭐": (["star"], ["favorite", "fav", "rating", "gold", "bookmark"]),
    "🌟": (["star2"], ["glow", "shiny", "special", "amazing", "sparkle"]),
    "🎵": (["musical_note"], ["music", "song", "audio", "sound", "vibe"]),
    "🎶": (["notes"], ["music", "songs", "melody", "singing", "vibes"]),
    "🎧": (["headphones"], ["music", "audio", "listen", "podcast", "beats"]),
    "🎮": (["video_game"], ["gaming", "game", "controller", "play", "gg"]),
    "🌙": (["crescent_moon"], ["night", "moon", "dark", "sleep", "evening"]),
    "☀": (["sunny"], ["sun", "bright", "day", "warm", "light", "morning"]),
    "🌈": (["rainbow"], ["pride", "colors", "lgbtq", "sky", "happy"]),
    "🍀": (["four_leaf_clover"], ["luck", "lucky", "clover", "green"]),
    "💩": (["poop", "hankey", "shit"], ["crap", "bad", "stinky", "poo"]),
    "🎉": (["tada"], ["party", "confetti", "celebrate", "congrats", "hype", "woohoo", "gg"]),
    "😮‍💨": (["face_exhaling"], ["sigh", "relief", "phew", "exhausted", "exhale", "tired"]),
    "🫩": (["face_with_bags_under_eyes"], ["tired", "exhausted", "sleep_deprived", "burnt_out", "dead", "insomnia"]),
    "🦠": (["microbe"], ["virus", "germ", "covid", "sick", "bacteria", "ill"]),
    "💲": (["heavy_dollar_sign"], ["money", "dollar", "cash", "price", "cost", "rich"]),
}


def ensure_cache() -> None:
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, url in EMOJIBASE_URLS.items():
        dest = CACHE / name
        if dest.exists() and dest.stat().st_size > 0:
            continue
        print(f"fetching {name}", file=sys.stderr)
        req = urllib.request.Request(url, headers={"User-Agent": "bwliss-emoji-builder/1.0"})
        with urllib.request.urlopen(req, timeout=25) as resp:
            dest.write_bytes(resp.read())


def strip_fe0f(text: str) -> str:
    return text.replace("\ufe0f", "").replace("\ufe0e", "")


def normalize_list(val: Any) -> list[str]:
    if isinstance(val, str):
        return [val] if val else []
    if isinstance(val, list):
        return [str(v) for v in val if isinstance(v, str) and v]
    return []


def clean_shortcode(sc: str) -> str:
    sc = sc.strip().strip(":").lower()
    sc = re.sub(r"\s+", "_", sc)
    return sc


def slug_from_name(name: str) -> str:
    cleaned = re.sub(r"[^a-z0-9]+", "_", name.lower()).strip("_")
    return cleaned


def hex_lookup(sc_map: dict[str, Any], hexcode: str) -> list[str]:
    if hexcode in sc_map:
        return normalize_list(sc_map[hexcode])
    stripped = hexcode.replace("-FE0F", "")
    if stripped in sc_map:
        return normalize_list(sc_map[stripped])
    with_fe0f = f"{stripped}-FE0F"
    if with_fe0f in sc_map:
        return normalize_list(sc_map[with_fe0f])
    return []


def unique_keep_order(items: list[str]) -> list[str]:
    seen: set[str] = set()
    out: list[str] = []
    for item in items:
        if not item or item in seen:
            continue
        seen.add(item)
        out.append(item)
    return out


def build() -> None:
    ensure_cache()
    lucid = json.loads(LUCID_EMOJI.read_text(encoding="utf-8"))
    eb_data = json.loads((CACHE / "emojibase_data.json").read_text(encoding="utf-8"))
    eb_joypixels = json.loads((CACHE / "emojibase_joypixels.json").read_text(encoding="utf-8"))
    eb_raw = json.loads((CACHE / "emojibase_discord_raw.json").read_text(encoding="utf-8"))
    eb_cldr = json.loads((CACHE / "emojibase_cldr.json").read_text(encoding="utf-8"))

    eb_by_glyph: dict[str, dict[str, Any]] = {}
    eb_by_nofe: dict[str, dict[str, Any]] = {}
    for item in eb_data:
        glyph = item.get("emoji")
        if not glyph:
            continue
        eb_by_glyph[glyph] = item
        eb_by_nofe.setdefault(strip_fe0f(glyph), item)

    groups: list[str] = list(lucid["groups"])
    entries: list[dict[str, Any]] = []
    seen_nofe: set[str] = set()

    def enrich(
        glyph: str,
        name: str,
        group_idx: int,
        lucid_keywords: str,
        lucid_tones: list[str] | None,
        eb_item: dict[str, Any] | None,
    ) -> dict[str, Any]:
        hexcode = eb_item.get("hexcode", "") if eb_item else ""
        if not hexcode:
            hexcode = "-".join(f"{ord(ch):X}" for ch in glyph)

        jp_codes = [clean_shortcode(s) for s in hex_lookup(eb_joypixels, hexcode)]
        raw_codes = [clean_shortcode(s) for s in hex_lookup(eb_raw, hexcode)]
        cldr_codes = [clean_shortcode(s) for s in hex_lookup(eb_cldr, hexcode)]

        extra_sc, extra_kw = EXTRA_SYNONYMS.get(strip_fe0f(glyph), ([], []))
        extra_sc_clean = [clean_shortcode(s) for s in extra_sc]

        # Prioritize Discord/JoyPixels shortcodes first, then curated aliases, then emojibase, then CLDR.
        shortcodes = unique_keep_order(
            extra_sc_clean + jp_codes + raw_codes + cldr_codes + [slug_from_name(name)]
        )
        # Keep the primary display shortcode Discord-first (JoyPixels first when present).
        primary = jp_codes[0] if jp_codes else (extra_sc_clean[0] if extra_sc_clean else shortcodes[0])
        # Ensure primary sits at index 0.
        shortcodes = unique_keep_order([primary] + shortcodes)

        kw_tokens: list[str] = []
        for token in lucid_keywords.split():
            kw_tokens.append(token.lower().strip())
        if eb_item:
            for tag in eb_item.get("tags", []) or []:
                for token in str(tag).lower().split():
                    kw_tokens.append(token.strip())
            label = str(eb_item.get("label", "")).lower().strip()
            for token in label.split():
                kw_tokens.append(token.strip())
        for kw in extra_kw:
            kw_tokens.append(kw.lower().replace("_", " ").strip())
            if "_" in kw:
                kw_tokens.append(kw.lower().strip())
        for sc in shortcodes:
            for part in sc.split("_"):
                if len(part) >= 2 or part in ("x", "v", "o", "a", "b"):
                    kw_tokens.append(part)

        name_words = set(re.findall(r"[a-z0-9]+", name.lower()))
        keywords = unique_keep_order(
            [t for t in kw_tokens if t and t not in name_words and t != name.lower()]
        )

        record: dict[str, Any] = {
            "e": glyph,
            "n": name.lower(),
            "g": group_idx,
            "d": primary,
            "s": shortcodes,
        }
        if keywords:
            record["k"] = " ".join(keywords)

        emoticons: list[str] = []
        if eb_item and eb_item.get("emoticon"):
            emoticons = unique_keep_order(normalize_list(eb_item["emoticon"]))
        if emoticons:
            record["m"] = emoticons

        tones: list[str] = []
        if lucid_tones and len(lucid_tones) == 5 and all(lucid_tones):
            tones = list(lucid_tones)
        elif eb_item and isinstance(eb_item.get("skins"), list):
            single_skins = [s.get("emoji") for s in eb_item["skins"] if isinstance(s, dict) and s.get("tone") in (1, 2, 3, 4, 5)]
            if len(single_skins) == 5 and all(single_skins):
                tones = single_skins
        if tones:
            record["t"] = tones

        return record

    for item in lucid["emoji"]:
        glyph = item["e"]
        nofe = strip_fe0f(glyph)
        eb_item = eb_by_glyph.get(glyph) or eb_by_nofe.get(nofe)
        entries.append(
            enrich(
                glyph=glyph,
                name=item["n"],
                group_idx=int(item["g"]),
                lucid_keywords=item.get("k", ""),
                lucid_tones=item.get("t"),
                eb_item=eb_item,
            )
        )
        seen_nofe.add(nofe)

    # Append newer Unicode emoji present in emojibase (skipping Component/skin-tone modifiers).
    added = 0
    for eb_item in eb_data:
        group_raw = eb_item.get("group")
        if group_raw not in EMOJIBASE_GROUP_TO_LUCID:
            continue
        glyph = eb_item.get("emoji")
        label = eb_item.get("label")
        if not glyph or not label:
            continue
        nofe = strip_fe0f(glyph)
        if nofe in seen_nofe:
            continue
        entries.append(
            enrich(
                glyph=glyph,
                name=str(label),
                group_idx=EMOJIBASE_GROUP_TO_LUCID[group_raw],
                lucid_keywords="",
                lucid_tones=None,
                eb_item=eb_item,
            )
        )
        seen_nofe.add(nofe)
        added += 1

    OUT.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "v": "16.0+emojibase18",
        "groups": groups,
        "emoji": entries,
    }
    OUT.write_text(json.dumps(payload, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")

    notice = """# Emoji Data Notice

`assets/emoji.json` is generated by `scripts/build-emoji-registry.py` from:

1. **Lucid `lucidmoji/emoji.json`** (built from Unicode `emoji-test.txt` and CLDR annotations).
   - Unicode data is governed by the Unicode License v3: https://www.unicode.org/license.txt
2. **`emojibase-data` v18.0.0** (Discord-aligned `joypixels` shortcode preset, `emojibase` and `cldr` shortcodes, tags, emoticons, skin tone metadata, and newer Unicode entries).
   - Copyright (c) 2017-2019 Miles Johnson
   - License: MIT License

No proprietary emoji font binaries (such as Apple Color Emoji) are stored in this repository.
At runtime, Bwliss renders emoji using the system's configured fontconfig emoji font.
"""
    NOTICE_OUT.write_text(notice, encoding="utf-8")

    with_tones = sum(1 for e in entries if "t" in e)
    with_emoticons = sum(1 for e in entries if "m" in e)
    print(
        f"wrote {OUT} ({OUT.stat().st_size} bytes): {len(entries)} entries "
        f"({len(lucid['emoji'])} retained from Lucid + {added} added from emojibase18), "
        f"{with_tones} with skin tones, {with_emoticons} with emoticons",
        file=sys.stderr,
    )


if __name__ == "__main__":
    build()

#!/usr/bin/env python3
"""Check that no window gives two of its controls the same Alt key.

When two do, Windows only moves the focus between them instead of pressing
either, so a clash quietly costs both controls their key. Each language is
checked, because a translation picks its own letters. Run from the repo root:

    python scripts/check_mnemonics.py            # list the clashes, if any
    python scripts/check_mnemonics.py --all      # list every key as well
"""
import re
import sys
from collections import defaultdict

from check_msgids import PO_PATH, ROOT, TR_RE, unescape

APP = ROOT / "crates" / "launchtype-app" / "src"
FUNCTION_RE = re.compile(r"^(?:pub(?:\(crate\))? )?fn (\w+)", re.MULTILINE)
# A helper that puts controls into a dialog is handed the dialog. The dialogs a
# button opens are handed the frame, and have Alt keys of their own.
HELPER_RE = re.compile(r"\b(\w+)\(\s*&?dialog\b")
MNEMONIC_RE = re.compile(r"&([^&\s])")


def translations() -> dict:
    """msgid -> msgstr, for the entries that have one."""
    found, texts, field = {}, {"msgid": "", "msgstr": ""}, None
    for line in PO_PATH.read_text(encoding="utf-8").splitlines() + [""]:
        line = line.strip()
        if match := re.match(r'(msgid|msgstr) (".*")$', line):
            field = match.group(1)
            texts[field] = eval(match.group(2))  # noqa: S307 - po string literal
        elif line.startswith('"') and field:
            texts[field] += eval(line)  # noqa: S307
        elif not line:
            if texts["msgstr"]:
                found[texts["msgid"]] = texts["msgstr"]
            texts, field = {"msgid": "", "msgstr": ""}, None
    return found


def functions(text: str) -> dict:
    """Name -> source of every top-level function, tests left out."""
    text = text.split("#[cfg(test)]")[0]
    starts = list(FUNCTION_RE.finditer(text))
    ends = [match.start() for match in starts[1:]] + [len(text)]
    return {match.group(1): text[match.start() : end] for match, end in zip(starts, ends)}


def labels(name: str, sources: dict, seen=()) -> set:
    """Every label `name` shows, those its helpers add included."""
    body = sources[name]
    found = {unescape(match.group(1)) for match in TR_RE.finditer(body)}
    for helper in set(HELPER_RE.findall(body)) & sources.keys() - {name, *seen}:
        found |= labels(helper, sources, (*seen, name))
    return found


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    spanish = translations()
    languages = {"English": lambda text: text, "Spanish": lambda text: spanish.get(text, text)}
    clashes = 0
    for path in sorted(APP.glob("*.rs")):
        sources = functions(path.read_text(encoding="utf-8"))
        for name, body in sources.items():
            # Only what builds a whole window, not the helpers it is made of.
            if "Dialog::builder(" not in body and "Frame::builder(" not in body:
                continue
            for language, translate in languages.items():
                keys = defaultdict(list)
                for label in sorted(labels(name, sources)):
                    if match := MNEMONIC_RE.search(translate(label).replace("&&", "")):
                        keys[match.group(1).lower()].append(translate(label))
                for key, users in sorted(keys.items()):
                    clash = len(users) > 1
                    clashes += clash
                    if clash or "--all" in sys.argv:
                        print(f"{name}, {language}, Alt+{key.upper()}: {' | '.join(users)}")
    print(f"{clashes} Alt key clashes")
    return 1 if clashes else 0


if __name__ == "__main__":
    sys.exit(main())

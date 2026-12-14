"""Expand game format tokens that the client would otherwise fill with Chinese labels.

Card descriptions keep tokens such as {Energy}, {LordExp} and {LordHp}. The client substitutes
resource display names at render time, and those names are still Chinese in the shipped tables, so
translated strings render hybrid ("Gain 1能量"). The catalog cannot be fixed instead: translate_table
compares placeholders between source and target, so substituting there rejects the record. The
substitution happens here, on the staged replacements after translation.

The terms are the patch language's: `languages.Language.resource_terms` holds one table per catalog,
and every entry point here takes it as <terms>, defaulting to English.
"""
from __future__ import annotations

import re

import pb_text
from pb_text import NotMessage

# The English terms; other languages' tables live in `languages`.
RESOURCE_TOKENS = {
    "{Energy}": "Energy",
    "{LordExp}": "Chessplayer EXP",
    "{LordHp}": "Chessplayer HP",
}

# Any brace token; only names in RESOURCE_TOKENS are rewritten, so dynamic tokens such as
# {HeroName} and numeric {0|1} pass through untouched.
_TOKEN_RE = re.compile(r"\{[A-Za-z][A-Za-z0-9_]*\}")

# The catalog glued the token to the words around it, because the Chinese expansion needs no space
# ("获得{0|1}{Energy}。"). An English term does, so a space is inserted at those boundaries. A signed
# delta counts as one boundary: the catalog writes a sign before a placeholder with a leading space
# (" +{" 441 times, " -{" 23 times), so {LordExp}+{3|2} becomes "Chessplayer EXP +{3|2}".
_SPACE_BEFORE = re.compile(r"[A-Za-z0-9}]")
_SPACE_AFTER = re.compile(r"[A-Za-z]")


def _tail(text: str, end: int) -> str:
    """The space <text> needs after a term ending at <end>: before a word, or before a signed value.

    A hyphen inside a compound ("Energy-Saving") is not a sign and is left alone, so a sign only earns
    a space when a digit or a placeholder follows it.
    """
    if end >= len(text):
        return ""
    following = text[end]
    if _SPACE_AFTER.match(following):
        return " "
    if following in "+-" and end + 1 < len(text) and (text[end + 1].isdigit() or text[end + 1] == "{"):
        return " "
    return ""


def expand_resource_tokens(text: str, terms: dict[str, str] = RESOURCE_TOKENS) -> str:
    """Return <text> with resource tokens replaced by <terms> (English unless a language passes its own).

    A space is inserted where the term would otherwise run into the preceding character (a letter,
    digit or placeholder) or into a following word or signed value. Anything else — punctuation,
    markup, a hyphen inside a compound — keeps the catalog's own spacing.
    """
    if not text or "{" not in text:
        return text
    out: list[str] = []
    index = 0
    while index < len(text):
        found = width = -1
        term = ""
        for token, name in terms.items():
            at = text.find(token, index)
            if at >= 0 and (found < 0 or at < found):
                found, term, width = at, name, len(token)
        if found < 0:
            out.append(text[index:])
            break
        end = found + width
        lead = " " if found and _SPACE_BEFORE.match(text[found - 1]) else ""
        out.append(f"{text[index:found]}{lead}{term}{_tail(text, end)}")
        index = end
    return "".join(out)


def expand_tokens_in_message(data: bytes, terms: dict[str, str] = RESOURCE_TOKENS) -> tuple[bytes, int]:
    """Return (<data> with resource tokens expanded, number of string fields changed).

    Walks the protobuf framing the way <data>'s reader does, but visits a string whenever it carries
    a resource token rather than whenever it carries CJK: the strings that need expanding are the
    already-translated ones. Raises NotMessage when <data> is not a well-formed message.

    A string field's bytes sit unbroken in its message at any depth, so <data> holding none of the
    tokens in <terms> has nothing to expand: it comes back as it is, unwalked and so unchecked. Most
    staged tables hold no token (337 of 388 on the 1.10.1.2 data).
    """
    if not any(token.encode("utf-8") in data for token in terms):
        return bytes(data), 0
    return pb_text.walk_strings(data, _TOKEN_RE.search, lambda text: expand_resource_tokens(text, terms))


def expand_tokens(data: bytes, log=None, terms: dict[str, str] = RESOURCE_TOKENS) -> bytes:
    """<data> with resource tokens expanded, or <data> unchanged when it is not a message we can walk.

    The prime-rebuild and extra-text passes translate assets the staged-replacement pass never sees,
    so they need the same substitution, and the same tolerance: a token left unexpanded is cosmetic,
    while refusing the asset would lose the translation with it.
    """
    try:
        expanded, _count = expand_tokens_in_message(data, terms)
    except Exception as error:  # noqa: BLE001 - a shape we cannot walk is left alone, not raised
        if log is not None:
            log(f"  token expand skipped: {error}")
        return data
    return expanded


def expand_staged(plans, log, terms: dict[str, str]) -> int:
    """Bake the language's resource terms (<terms>) into the staged replacements, after translation.

    <plans> is `adaptive.scan`'s first result: `(package, replacements directory, per-asset counts)`
    per package. translate_table requires source and target to carry identical placeholders, so the
    catalog keeps {Energy}/{LordExp}/{LordHp} and the client would otherwise expand them to Chinese at
    render time. Rewriting the materialized replacements keeps validation intact and still covers every
    staging path that reads them: on the mobile edition full mode copies the directory and fit-only takes
    its subset from it; on the PC edition the engine stages from it (`engine_hooks`' `scan` hook). Both
    editions call this one function. Returns the number of strings changed.
    """
    changed = 0
    for _package, replacements, _per_asset in plans:
        for path in sorted(replacements.glob("*.assets")):
            raw = path.read_bytes()
            try:
                expanded, count = expand_tokens_in_message(raw, terms)
            except Exception as error:  # an asset we cannot parse is left byte-for-byte alone
                log(f"token expand skipped {path.name}: {error}")
                continue
            if count:
                path.write_bytes(expanded)
                changed += count
    if changed:
        log(f"expanded resource tokens in {changed} replacement strings")
    return changed

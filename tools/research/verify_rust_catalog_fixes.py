"""Compare the Rust catalog fixer with Python using only disposable catalog copies."""
from __future__ import annotations

import argparse
import gzip
import json
import shutil
import subprocess
import sys
import tempfile
from itertools import islice
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESEARCH = ROOT / "tools" / "research"
CATALOGS = {"en": "catalog", "id": "catalog_id"}
Command = tuple[str | Path, ...]


def _catalog(root: Path, lang: str) -> Path:
    return root / "resources" / CATALOGS[lang] / "catalog.json.gz"


def _run(*command: str | Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8")


def _compare(command: Command, reference: Command, label: str) -> str:
    expected = _run(*reference)
    actual = _run(*command)
    assert expected.returncode == 0 and not expected.stderr, expected.stderr
    assert actual.returncode == 0 and not actual.stderr, actual.stderr
    assert actual.stdout == expected.stdout, f"{label}: Rust and Python reports differ"
    return actual.stdout


def _compare_catalogs(python: Path, rust: Path, lang: str) -> None:
    with gzip.open(_catalog(python, lang), "rb") as expected, gzip.open(_catalog(rust, lang), "rb") as actual:
        while chunk := expected.read(1 << 20):
            assert actual.read(len(chunk)) == chunk, f"{lang}: decompressed JSON bytes differ"
        assert not actual.read(1), f"{lang}: Rust catalog has trailing JSON bytes"


def _write_catalog(path: Path, data: dict) -> None:
    with gzip.open(path, "wt", encoding="utf-8", newline="") as handle:
        json.dump(data, handle, ensure_ascii=False)


def _load_catalog(path: Path) -> dict:
    with gzip.open(path, "rt", encoding="utf-8") as handle:
        return json.load(handle)


def _exercise_edits(
    python: Path, rust: Path, lang: str, rewrites: dict, additions: dict, english: dict
) -> tuple[str, str, str]:
    path = _catalog(python, lang)
    data = _load_catalog(path)
    unique = data["unique"]
    rewrite = next(zh for zh, entry in rewrites.items() if lang in entry and zh not in additions)
    eligible = (zh for zh, entry in additions.items() if lang in entry and zh not in rewrites)
    absent, upstream = islice(eligible, 2)
    unique[rewrite] = 'Old "translation"\nwith a line break\\'
    unique.pop(absent, None)
    unique[upstream] = "An alternative upstream translation"
    unique["香香 fixture"] = "Xiangxiang's Attack +20%"
    unique["Xiang Yu fixture"] = "Xiang Yu"
    data["english_updates"][1][2:5] = ["Previous fixture text", "Xiangxiang", "香香"]
    if lang == "en":
        old = next(iter(english))
        unique["Verification fixture"] = old
        data["english_updates"][0][2:4] = [old, old]
    else:
        unique["棋手"] = "Old Chessplayer"
        unique.pop("指定1名英雄，场上和其品阶相同的英雄等级+4。", None)
        yao = next(zh for zh in unique if zh.startswith("你的英雄<a href=13>") and zh.endswith("提升的等级+1。"))
        unique[yao] = unique[yao].replace("<b>Combine</b>", "<b>ditingkatkan</b>")
        snowman = next(zh for zh in unique if zh.startswith("持有时每场战斗后累积奖励：\n胜利：钻石")
                       and "{810299Diamond:0|0}" in zh)
        del unique[snowman]
    _write_catalog(path, data)
    shutil.copyfile(path, _catalog(rust, lang))
    return rewrite, absent, upstream


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scratch", type=Path, help="existing parent for disposable catalog copies")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="hokace-catalog-fixes-", dir=args.scratch) as directory:
        python = Path(directory) / "python"
        rust = Path(directory) / "rust"
        reference_script = python / "tools" / "research" / "apply_catalog_fixes.py"
        reference_script.parent.mkdir(parents=True)
        shutil.copyfile(RESEARCH / reference_script.name, reference_script)
        rules = {}
        for name in ("additions", "rewrites", "english_fixes"):
            source = RESEARCH / f"catalog_{name}.json"
            shutil.copyfile(source, reference_script.with_name(source.name))
            rules[name] = json.loads(source.read_bytes())
        reference = (sys.executable, "-I", "-B", "-X", "utf8", reference_script)
        command = (binary, "--resources", rust / "resources")
        for root in (python, rust):
            for lang in CATALOGS:
                path = _catalog(root, lang)
                path.parent.mkdir(parents=True)
                shutil.copyfile(_catalog(ROOT, lang), path)

        _compare(command, reference, "checkout copies")
        for lang in CATALOGS:
            _compare_catalogs(python, rust, lang)
        print("PASS checkout copies, exact decompressed JSON and reports")

        for lang in CATALOGS:
            rewrite, absent, upstream = _exercise_edits(python, rust, lang, rules["rewrites"],
                                                        rules["additions"], rules["english_fixes"])
            report = _compare((*command, lang), (*reference, lang), f"edited {lang}")
            _compare_catalogs(python, rust, lang)
            assert f"upstream now translates {upstream[:30]!r}; its translation kept" in report
            result = _load_catalog(_catalog(rust, lang))
            assert result["unique"][rewrite] == rules["rewrites"][rewrite][lang]
            assert result["unique"][absent] == rules["additions"][absent][lang]
            assert result["unique"][upstream] == "An alternative upstream translation"
            assert result["unique"]["香香 fixture"] == "Xiang Xiang's Attack +20%"
            assert result["unique"]["Xiang Yu fixture"] == "Xiang Yu"
            assert result["english_updates"][1][2:5] == ["Previous fixture text", "Xiang Xiang", "香香"]
            assert "2 chessplayer names fixed" in report
            if lang == "en":
                old = next(iter(rules["english_fixes"]))
                new = rules["english_fixes"][old]
                assert result["unique"]["Verification fixture"] == new
                assert result["english_updates"][0][2:4] == [old, new]
            else:
                assert result["unique"]["棋手"] == "Chessplayer"
                assert any("{810299Diamond:0|0}" in zh and "+{0|10}" in text
                           for zh, text in result["unique"].items())
            print(f"PASS {lang} edits, exact decompressed JSON and reports")

        timestamps = {_catalog(root, lang): _catalog(root, lang).stat().st_mtime_ns
                      for root in (python, rust) for lang in CATALOGS}
        _compare(command, reference, "second pass")
        for path, timestamp in timestamps.items():
            assert path.stat().st_mtime_ns == timestamp, f"second pass rewrote {path}"
        print("PASS second pass, matching reports and no file writes")

        # Delete a required rewrite to exercise the upstream schema guard.
        path = _catalog(python, "en")
        data = _load_catalog(path)
        zh = next(zh for zh, entry in rules["rewrites"].items() if "en" in entry)
        del data["unique"][zh]
        _write_catalog(path, data)
        before = path.read_bytes()
        rust_path = _catalog(rust, "en")
        rust_path.write_bytes(before)
        for invocation in (reference, command):
            result = _run(*invocation, "en")
            assert result.returncode != 0 and not result.stdout
            assert f"upstream no longer has {zh!r}; drop its rewrite" in result.stderr, result.stderr
        assert path.read_bytes() == rust_path.read_bytes() == before
        print("PASS missing rewrite, matching refusal and original bytes preserved")


if __name__ == "__main__":
    main()

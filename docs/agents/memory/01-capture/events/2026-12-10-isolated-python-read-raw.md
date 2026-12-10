# 2026-12-10 · `read_raw` returns None under `python -I`

**What happened:** A scratch read-back script run with `py -3.12 -I` got `None` from
`qts_relocate.read_raw` for every asset, including staged and pristine copies of
`F79FB1A213A9DA90`. The same script run without `-I` read every asset.
`read_raw` catches decoder failures and returns `None`, so the import failure
looked the same as an unreadable asset.

**Scope:** Any ad hoc script that reads QtsVFS payloads through `codec_backend`.
Run repo tooling with `.venv\Scripts\python.exe` or `py -3.12` without `-I`.
Keep `-I` for code that reads untrusted downloads.

**Also seen:** The S2 official lineup bin in the downloaded layer has 100 rows. The
S2 APK's package `1` copy has 97 rows. For pristine read-backs, compare staged
output with `artifacts/s2-translation/text-snapshot`, not the census work folder's
`prime/1`.

**Source:** [S2 official lineup text](../../../../evidence/2026-12-10-s2-apk.md#s2-official-lineup-text).

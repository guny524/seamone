import json
from pathlib import Path

import pytest

from seamone_research import measure

MODEL = "whisper-small"
FIRST = {"set": "fleurs_ko", "wall_seconds": 12.5}
SECOND = {"set": "fleurs_en", "wall_seconds": 9.0}


@pytest.mark.parametrize("existing", [False, True])
def test_interrupted_timing_write_keeps_last_complete_history(monkeypatch, tmp_path, existing):
    monkeypatch.setattr(measure, "hypothesis_dir", lambda model: tmp_path)
    path = tmp_path / "timing.json"
    if existing:
        measure.append_timing(MODEL, FIRST)
    before = path.read_bytes() if existing else None
    original_write = Path.write_text

    def interrupted_write(self, text, *args, **kwargs):
        original_write(self, text[:5], *args, **kwargs)
        raise OSError("simulated disk write failure")

    with monkeypatch.context() as fault:
        fault.setattr(Path, "write_text", interrupted_write)
        with pytest.raises(OSError, match="simulated disk write failure"):
            measure.append_timing(MODEL, SECOND)

    if existing:
        assert path.read_bytes() == before
    else:
        assert not path.exists()
    measure.append_timing(MODEL, SECOND)
    expected = [FIRST, SECOND] if existing else [SECOND]
    assert json.loads(path.read_text(encoding="utf-8")) == expected
    assert sorted(p.name for p in tmp_path.iterdir()) == ["timing.json"]


def test_normal_timing_appends_in_order(monkeypatch, tmp_path):
    monkeypatch.setattr(measure, "hypothesis_dir", lambda model: tmp_path)
    measure.append_timing(MODEL, FIRST)
    measure.append_timing(MODEL, SECOND)
    path = tmp_path / "timing.json"
    assert json.loads(path.read_text(encoding="utf-8")) == [FIRST, SECOND]

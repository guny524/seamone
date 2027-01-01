import sys
from types import SimpleNamespace

import pytest

from seamone_research import memory


@pytest.mark.parametrize(
    ("platform", "raw_rss"),
    [("linux", 1536), ("darwin", 1572864)],
)
def test_peak_rss_uses_platform_units(monkeypatch, platform, raw_rss):
    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setattr(
        memory.resource, "getrusage", lambda who: SimpleNamespace(ru_maxrss=raw_rss)
    )
    assert memory.peak_process_mib() == pytest.approx(1.5)


def test_peak_rss_rejects_unknown_units(monkeypatch):
    monkeypatch.setattr(sys, "platform", "unknown")
    monkeypatch.setattr(memory.resource, "getrusage", lambda who: SimpleNamespace(ru_maxrss=1024))
    with pytest.raises(RuntimeError, match="unsupported RSS units"):
        memory.peak_process_mib()

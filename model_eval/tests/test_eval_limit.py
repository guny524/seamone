import pytest

from seamone_research import data
from tests.fl_fixtures import EVAL_IDS, use_temporary_places, write_eval_audio, write_eval_ids

SET = "fleurs_ko"


@pytest.fixture
def pinned(monkeypatch, tmp_path):
    use_temporary_places(monkeypatch, tmp_path)
    write_eval_ids()
    return len(EVAL_IDS[SET])


@pytest.mark.parametrize("limit", [-5, -1, 0, True, False, 1.5, "2", "big"])
def test_invalid_limit_is_rejected_before_references_are_read(pinned, limit):
    limit = pinned + 1 if limit == "big" else limit
    # No references.json exists, so reaching it would raise FileNotFoundError instead.
    with pytest.raises(ValueError, match="평가할 발화 수"):
        data.load_eval_set(SET, limit)


@pytest.mark.parametrize("limit", [-1, 0, True, "big"])
def test_training_preflight_uses_the_same_limit_rule(pinned, limit):
    limit = pinned + 1 if limit == "big" else limit
    with pytest.raises(ValueError, match="평가할 발화 수"):
        data.verify_eval_sets({SET: limit})


def test_valid_limits_keep_the_pinned_order(pinned):
    write_eval_audio()
    ids = EVAL_IDS[SET]
    assert [u.id for u in data.load_eval_set(SET, 1)] == ids[:1]
    assert [u.id for u in data.load_eval_set(SET, pinned)] == ids
    assert [u.id for u in data.load_eval_set(SET)] == ids

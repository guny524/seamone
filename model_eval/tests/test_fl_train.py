import numpy as np
import pytest
import torch

from seamone_research.fl_train import Student, add_noise, spec_augment


def test_add_noise_keeps_length_and_adds_noise_at_the_asked_level():
    rng = np.random.default_rng(0)
    wave = np.sin(np.linspace(0, 400, 16_000)).astype(np.float32)
    noisy = add_noise(wave, rng, snr_db=20.0)
    assert noisy.shape == wave.shape
    noise_power = float(np.mean((noisy - wave) ** 2))
    assert noise_power == np.float32(noise_power)
    ratio = float(np.mean(wave**2)) / noise_power
    assert ratio == pytest.approx(100, rel=0.1)


def test_spec_augment_masks_without_touching_the_input():
    rng = np.random.default_rng(0)
    features = torch.randn(2, 80, 300)
    before = features.clone()
    out = spec_augment(features, rng, [300, 200])
    assert out.shape == features.shape
    assert torch.equal(features, before)
    assert (out != features).any()


def test_spec_augment_time_masks_stay_inside_the_audio():
    """소리가 끝난 뒤의 프레임에는 주파수 띠만 걸리므로, 그 프레임마다 가린 멜 칸이 같다."""
    rng = np.random.default_rng(1)
    features = torch.randn(1, 80, 3000)
    changed = spec_augment(features, rng, [100]) != features
    after_audio = changed[0, :, 100:]
    assert bool((after_audio == after_audio[:, :1]).all())


def make_student():
    student = Student.__new__(Student)
    student.params = {
        "lora_a": torch.nn.Parameter(torch.full((2, 2), 1.0)),
        "lora_b": torch.nn.Parameter(torch.full((2,), 2.0, dtype=torch.float16)),
    }
    return student


@pytest.mark.parametrize(
    "fault", ["missing", "extra", "broadcast", "wrong_shape", "nan", "overflow", "integer"]
)
def test_invalid_adapter_state_never_changes_any_parameter(fault):
    student = make_student()
    before = student.lora_state()
    incoming = {"lora_a": torch.full((2, 2), 3.0), "lora_b": torch.full((2,), 4.0)}
    if fault == "missing":
        del incoming["lora_b"]
    elif fault == "extra":
        incoming["lora_extra"] = torch.ones(1)
    elif fault == "broadcast":
        incoming["lora_b"] = torch.tensor(5.0)
    elif fault == "wrong_shape":
        incoming["lora_b"] = torch.ones(3)
    elif fault == "nan":
        incoming["lora_b"] = torch.full((2,), float("nan"))
    elif fault == "overflow":
        incoming["lora_b"] = torch.full((2,), 100_000.0)
    else:
        incoming["lora_b"] = torch.ones(2, dtype=torch.int64)
    failure = None
    try:
        student.load_lora_state(incoming)
    except (ValueError, KeyError, RuntimeError) as error:
        failure = error
    assert all(torch.equal(student.lora_state()[name], value) for name, value in before.items())
    assert isinstance(failure, ValueError)


def test_valid_adapter_state_loads_all_parameters_without_owning_source():
    student = make_student()
    incoming = {"lora_a": torch.full((2, 2), 3.0), "lora_b": torch.full((2,), 4.0)}
    student.load_lora_state(incoming)
    assert all(torch.equal(student.lora_state()[name], value) for name, value in incoming.items())
    assert student.params["lora_b"].dtype == torch.float16
    incoming["lora_b"].zero_()
    assert torch.equal(student.lora_state()["lora_b"], torch.full((2,), 4.0))


def test_state_is_staged_before_copying_aliases():
    student = make_student()
    student.params["lora_b"] = torch.nn.Parameter(torch.full((2, 2), 2.0))
    before = student.lora_state()
    student.load_lora_state(
        {"lora_a": student.params["lora_b"], "lora_b": student.params["lora_a"]}
    )
    after = student.lora_state()
    assert torch.equal(after["lora_a"], before["lora_b"])
    assert torch.equal(after["lora_b"], before["lora_a"])


@pytest.mark.parametrize("frames", [0, 1, 5, 12])
def test_short_utterance_time_masks_never_touch_the_padded_tail(frames):
    features = torch.arange(80 * 100, dtype=torch.float32).reshape(1, 80, 100)
    before = features.clone()
    changed = spec_augment(features, np.random.default_rng(1), [frames]) != features
    padding = changed[0, :, frames:]
    assert bool((padding == padding[:, :1]).all())
    if frames:
        assert bool((changed[0, :, :frames] != padding[:, :1]).any())
    assert torch.equal(features, before)


def test_frequency_masks_fit_a_small_feature_axis():
    features = torch.arange(4 * 100, dtype=torch.float32).reshape(1, 4, 100)
    before = features.clone()
    out = spec_augment(features, np.random.default_rng(1), [100])
    assert out.shape == features.shape
    assert torch.equal(features, before)
    assert bool((out != features).any())


def test_normal_seeded_masks_keep_their_existing_spans():
    features = torch.arange(80 * 100, dtype=torch.float32).reshape(1, 80, 100)
    expected = features.clone()
    fill = features.mean()
    expected[:, 38:43, :] = fill
    expected[:, 69:77, :] = fill
    expected[:, :, 14:15] = fill
    expected[:, :, 56:97] = fill
    result = spec_augment(features, np.random.default_rng(1), [100])
    assert torch.equal(result, expected)

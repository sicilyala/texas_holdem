"""Check that RL and the native engine use the same runtime settings."""

import json
from pathlib import Path

import pytest

from poker_rl.config import load_config


def test_default_config_matches_source() -> None:
    path = Path(__file__).resolve().parents[2] / "config" / "game.json"
    assert load_config() == json.loads(path.read_text())


def test_config_snapshot_and_explicit_path(tmp_path: Path) -> None:
    settings = load_config()
    path = tmp_path / "game.json"
    path.write_text(json.dumps(settings))
    original = load_config(path)
    settings["initial_stack"] = 2000
    settings["big_blind"] = 10
    settings["small_blind"] = 5
    path.write_text(json.dumps(settings))
    assert original["initial_stack"] == 5000
    assert load_config(path) == settings


def test_invalid_or_missing_config(tmp_path: Path) -> None:
    path = tmp_path / "game.json"
    with pytest.raises(OSError):
        load_config(path)
    path.write_text("{")
    with pytest.raises(ValueError):
        load_config(path)

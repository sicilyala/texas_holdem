"""Load game settings once when an RL session starts."""

from pathlib import Path
from typing import TypedDict, cast

import poker_engine


class GameConfig(TypedDict):
    ruleset_id: str
    min_player_count: int
    max_player_count: int
    default_player_count: int
    chip_unit: int
    small_blind: int
    big_blind: int
    initial_chips: int
    action_timeout_seconds: int


def load_config(config_path: Path | None = None) -> GameConfig:
    """Return a validated snapshot. Explicit paths also support installed packages."""
    path = (
        config_path
        if config_path is not None
        else Path(__file__).resolve().parents[3] / "config" / "game.json"
    )
    return cast(GameConfig, poker_engine.load_config(str(path)))

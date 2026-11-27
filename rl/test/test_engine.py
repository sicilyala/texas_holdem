import poker_engine


def test_protocol_version() -> None:
    assert poker_engine.protocol_version() == 1

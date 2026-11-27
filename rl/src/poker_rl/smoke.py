"""Smoke test entry point verifying the native Rust poker_engine binding."""

import poker_engine


def main() -> None:
    print(f"Rust protocol version: {poker_engine.protocol_version()}")


if __name__ == "__main__":
    main()

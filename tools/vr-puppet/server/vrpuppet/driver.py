"""Talks to the driver inside vrserver: one UDP datagram each way, on 127.0.0.1."""

from __future__ import annotations

import json
import socket

from . import COMMAND_PORT


class DriverUnavailable(RuntimeError):
    """Nothing answered on the port: SteamVR is closed or the driver is off."""


class DriverRefused(RuntimeError):
    """The driver answered `err ...` to a command."""


class Driver:
    def __init__(self, port: int = COMMAND_PORT, timeout: float = 0.5):
        self.port = port
        self.timeout = timeout

    def ask(self, *lines: str) -> list[str]:
        """Sends the commands in one datagram and returns one answer per command."""
        if not lines:
            return []
        payload = "\n".join(lines).encode("ascii")
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.settimeout(self.timeout)
            try:
                s.sendto(payload, ("127.0.0.1", self.port))
                data, _ = s.recvfrom(65536)
            except (TimeoutError, ConnectionError, OSError) as error:
                raise DriverUnavailable(
                    f"the vrpuppet driver does not answer on 127.0.0.1:{self.port} ({error.__class__.__name__}). "
                    "SteamVR has to be running with the emulation enabled."
                ) from error
        answers = data.decode("utf-8", "replace").split("\n")
        if len(answers) != len(lines):
            raise DriverRefused(f"{len(lines)} commands, {len(answers)} answers: {answers!r}")
        return answers

    def do(self, *lines: str) -> None:
        """Like ask, for commands that answer `ok`: raises on any other answer."""
        for line, answer in zip(lines, self.ask(*lines)):
            if answer != "ok":
                raise DriverRefused(f"`{line}` -> {answer}")

    def alive(self) -> bool:
        try:
            return self.ask("ping")[0].startswith("pong vrpuppet")
        except (DriverUnavailable, DriverRefused):
            return False

    def state(self) -> dict:
        return json.loads(self.ask("state")[0])

    def haptics(self, clear: bool = False) -> dict:
        return json.loads(self.ask("haptics clear" if clear else "haptics")[0])
